//! The composer's voice dictation wiring: the mic toggle's round trip, the
//! install confirmation, Esc's cancel and the transcript's insertion, on a
//! real tab whose Desktop channel is fed the records Gentle Shell would
//! send. No backend runs: while an action is asked the shared slot is held
//! by another request, so the intent queues exactly as it does behind a
//! permission dialog, and the pump's request is taken by hand.

use super::{SessionView, composer_text, drawn, response, rooted_tab, type_text, widget};
use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use pi_rpc::desktop_rpc::{DesktopMethod, PROMPT_COMMAND, SCHEMA, WIDGET_KEY};
use serde_json::{Value, json};

fn status(installed: bool, recording: bool, transcribing: bool) -> Value {
    json!({
        "installed": installed, "installing": false, "download": null,
        "recording": recording, "transcribing": transcribing, "error": null,
    })
}

fn event(seq: u64, data: Value) -> pi_rpc::UiRequest {
    widget(json!({
        "schema": SCHEMA, "kind": "event", "seq": seq, "event": "voice_update", "data": data,
    }))
}

/// A tab whose channel advertises the voice domain and whose first status
/// read has landed.
fn voice_tab(
    installed: bool,
    cx: &mut TestAppContext,
) -> (Entity<SessionView>, &mut VisualTestContext) {
    let (view, cx) = rooted_tab(cx);
    view.update(cx, |view, _| {
        let desktop = &mut view.desktop;
        let probe = desktop.ready(true).sends.remove(0);
        let snapshot = desktop
            .ui(&response(
                probe.request.request_id(),
                json!({
                    "schema": SCHEMA, "command": PROMPT_COMMAND, "widget": WIDGET_KEY,
                    "methods": ["capabilities", "get_snapshot", "voice_status",
                                "voice_install", "voice_start", "voice_stop", "voice_cancel"],
                    "events": ["voice_update"],
                }),
            ))
            .sends
            .remove(0);
        desktop.ui(&response(
            snapshot.request.request_id(),
            json!({"schema": SCHEMA, "sequence": 1, "state": {}}),
        ));
        let seed = desktop.voice_pump().sends.remove(0);
        assert_eq!(seed.request.method().as_str(), "voice_status");
        desktop.voice_apply(&response(
            seed.request.request_id(),
            status(installed, false, false),
        ));
    });
    (view, cx)
}

/// Hold the shared slot, as a permission dialog would: the next voice
/// action queues instead of reaching a transport this test does not run.
fn occupy(view: &Entity<SessionView>, cx: &mut VisualTestContext) {
    view.update(cx, |view, _| {
        view.desktop
            .session()
            .issue(DesktopMethod::GetSnapshot)
            .unwrap();
    });
}

/// Free the slot and take the request the voice pump sends, as (id, wire
/// method), without handing it to a transport.
fn pump(view: &Entity<SessionView>, cx: &mut VisualTestContext) -> (String, String) {
    view.update(cx, |view, _| {
        view.desktop.session().abandon();
        let applied = view.desktop.voice_pump();
        let send = applied.sends.into_iter().next().expect("one request");
        (
            send.request.request_id().to_string(),
            send.request.method().as_str().to_string(),
        )
    })
}

/// Answer the pending voice request and run the wiring's effects.
fn answer(view: &Entity<SessionView>, cx: &mut VisualTestContext, id: &str, data: Value) {
    feed(view, cx, &response(id, data));
}

/// Feed one record through the slice and the wiring's effects.
fn feed(view: &Entity<SessionView>, cx: &mut VisualTestContext, request: &pi_rpc::UiRequest) {
    view.update(cx, |view, cx| {
        let applied = view.desktop.voice_apply(request);
        view.apply_voice(applied, cx);
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_toggle_round_trip_inserts_the_transcript_without_sending(cx: &mut TestAppContext) {
    let (view, cx) = voice_tab(true, cx);
    view.read_with(cx, |view, _| {
        assert!(view.desktop.voice().available());
    });

    occupy(&view, cx);
    view.update(cx, |view, cx| view.toggle_voice(cx));
    let (id, method) = pump(&view, cx);
    assert_eq!(method, "voice_start");
    answer(&view, cx, &id, json!({"ok": true}));
    feed(&view, cx, &event(2, status(true, true, false)));

    occupy(&view, cx);
    view.update(cx, |view, cx| view.toggle_voice(cx));
    let (id, method) = pump(&view, cx);
    assert_eq!(method, "voice_stop");
    answer(&view, cx, &id, json!({"ok": true}));
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.desktop.voice().machine().phase(),
            gentle_core::voice::VoicePhase::Transcribing
        );
    });

    let mut idle = status(true, false, false);
    idle["transcript"] = json!({"text": "hola mundo", "truncated": false});
    feed(&view, cx, &event(3, idle));
    assert_eq!(composer_text(&view, cx), "hola mundo");
    // Inserted, never sent: no prompt went anywhere, and a later payload
    // never re-inserts the one-shot transcript.
    feed(&view, cx, &event(4, status(true, false, false)));
    assert_eq!(composer_text(&view, cx), "hola mundo");
    view.read_with(cx, |view, _| assert!(view.pasted.is_empty()));
}

#[gpui::test]
fn a_long_transcript_becomes_a_paste_chip(cx: &mut TestAppContext) {
    let (view, cx) = voice_tab(true, cx);
    occupy(&view, cx);
    view.update(cx, |view, cx| view.toggle_voice(cx));
    let (id, _) = pump(&view, cx);
    answer(&view, cx, &id, json!({"ok": true}));
    feed(&view, cx, &event(2, status(true, true, false)));
    occupy(&view, cx);
    view.update(cx, |view, cx| view.toggle_voice(cx));
    let (id, _) = pump(&view, cx);
    answer(&view, cx, &id, json!({"ok": true}));

    let long = "dictated line\n".repeat(8);
    let mut idle = status(true, false, false);
    idle["transcript"] = json!({"text": long, "truncated": true});
    feed(&view, cx, &event(3, idle));
    // The paste path's own semantics: the token chip at the cursor, the
    // text kept for the send, nothing auto-sent.
    assert!(composer_text(&view, cx).contains("[Pasted text #1]"));
    view.read_with(cx, |view, _| {
        assert_eq!(view.pasted.len(), 1);
        assert_eq!(view.pasted[0].text, long);
    });
}

#[gpui::test]
fn first_use_confirms_the_download_before_any_install(cx: &mut TestAppContext) {
    let (view, cx) = voice_tab(false, cx);
    // The toggle opens the app's confirmation; nothing is sent.
    view.update(cx, |view, cx| view.toggle_voice(cx));
    view.update(cx, |view, _| {
        assert!(view.desktop.voice().confirming());
        assert!(view.desktop.session().pending().is_none());
    });
    // Declining sends nothing.
    view.update(cx, |view, cx| view.dismiss_voice_install(cx));
    view.update(cx, |view, cx| view.toggle_voice(cx));
    occupy(&view, cx);
    view.update(cx, |view, cx| view.confirm_voice_install(cx));
    let (id, method) = pump(&view, cx);
    assert_eq!(method, "voice_install");
    answer(&view, cx, &id, json!({"started": true}));
    view.read_with(cx, |view, _| {
        assert!(view.desktop.voice().machine().installing());
    });

    let mut progress = status(false, false, false);
    progress["installing"] = json!(true);
    progress["download"] = json!({"done_bytes": 100, "total_bytes": 670});
    feed(&view, cx, &event(2, progress));
    view.read_with(cx, |view, _| {
        let download = view.desktop.voice().machine().download().expect("progress");
        assert_eq!(download.done_bytes, 100);
        assert_eq!(download.total_bytes, 670);
    });
    feed(&view, cx, &event(3, status(true, false, false)));
    view.read_with(cx, |view, _| {
        assert!(view.desktop.voice().machine().installed());
    });
}

#[gpui::test]
fn esc_while_recording_cancels_and_preserves_the_draft(cx: &mut TestAppContext) {
    let (view, cx) = voice_tab(true, cx);
    type_text(&view, cx, "draft text");
    occupy(&view, cx);
    view.update(cx, |view, cx| view.toggle_voice(cx));
    let (id, _) = pump(&view, cx);
    answer(&view, cx, &id, json!({"ok": true}));
    feed(&view, cx, &event(2, status(true, true, false)));

    // Esc closes the recording first: the cancel queues behind the held
    // slot, exactly as a stop would.
    occupy(&view, cx);
    view.update_in(cx, |view, window, cx| {
        view.abort(&super::super::Abort, window, cx);
    });
    let (id, method) = pump(&view, cx);
    assert_eq!(method, "voice_cancel");
    answer(&view, cx, &id, json!({"ok": true}));
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.desktop.voice().machine().phase(),
            gentle_core::voice::VoicePhase::Idle
        );
    });
    assert_eq!(composer_text(&view, cx), "draft text");
}

#[gpui::test]
fn a_peer_without_voice_or_before_the_seed_shows_no_mic(cx: &mut TestAppContext) {
    // No voice domain at all.
    let (view, cx) = rooted_tab(cx);
    view.update(cx, |view, _| {
        let desktop = &mut view.desktop;
        let probe = desktop.ready(true).sends.remove(0);
        let snapshot = desktop
            .ui(&response(
                probe.request.request_id(),
                json!({
                    "schema": SCHEMA, "command": PROMPT_COMMAND, "widget": WIDGET_KEY,
                    "methods": ["capabilities", "get_snapshot"], "events": [],
                }),
            ))
            .sends
            .remove(0);
        desktop.ui(&response(
            snapshot.request.request_id(),
            json!({"schema": SCHEMA, "sequence": 1, "state": {}}),
        ));
    });
    view.update(cx, |view, cx| view.toggle_voice(cx));
    view.update(cx, |view, _| {
        assert!(!view.desktop.voice().available());
        assert!(view.desktop.session().pending().is_none());
        assert!(view.desktop.voice_pump().sends.is_empty());
    });

    // The domain offered, but the first status not answered yet.
    let (view, cx) = rooted_tab(cx);
    view.update(cx, |view, _| {
        let desktop = &mut view.desktop;
        let probe = desktop.ready(true).sends.remove(0);
        let snapshot = desktop
            .ui(&response(
                probe.request.request_id(),
                json!({
                    "schema": SCHEMA, "command": PROMPT_COMMAND, "widget": WIDGET_KEY,
                    "methods": ["capabilities", "get_snapshot", "voice_status",
                                "voice_install", "voice_start", "voice_stop", "voice_cancel"],
                    "events": ["voice_update"],
                }),
            ))
            .sends
            .remove(0);
        desktop.ui(&response(
            snapshot.request.request_id(),
            json!({"schema": SCHEMA, "sequence": 1, "state": {}}),
        ));
        assert!(!desktop.voice().available(), "no mic before the seed");
        let seed = desktop.voice_pump().sends.remove(0);
        assert_eq!(seed.request.method().as_str(), "voice_status");
    });
}

#[gpui::test]
fn an_error_event_notifies_and_preserves_the_draft(cx: &mut TestAppContext) {
    let (view, cx) = voice_tab(true, cx);
    type_text(&view, cx, "draft text");
    occupy(&view, cx);
    view.update(cx, |view, cx| view.toggle_voice(cx));
    let (id, _) = pump(&view, cx);
    answer(&view, cx, &id, json!({"ok": true}));
    feed(&view, cx, &event(2, status(true, true, false)));

    let mut failed = status(true, false, false);
    failed["error"] = json!("capture_failed");
    feed(&view, cx, &event(3, failed));
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.desktop.voice().machine().error(),
            Some(gentle_core::voice::VoiceError::CaptureFailed)
        );
        assert_eq!(
            view.desktop.voice().machine().phase(),
            gentle_core::voice::VoicePhase::Idle
        );
    });
    assert_eq!(composer_text(&view, cx), "draft text");
}

#[gpui::test]
fn the_live_line_shows_partials_and_leaves_when_recording_ends(cx: &mut TestAppContext) {
    let (view, cx) = voice_tab(true, cx);
    type_text(&view, cx, "draft text");
    occupy(&view, cx);
    view.update(cx, |view, cx| view.toggle_voice(cx));
    let (id, _) = pump(&view, cx);
    answer(&view, cx, &id, json!({"ok": true}));

    // The mic opens: the button pulses before any text is recognized.
    feed(&view, cx, &event(2, status(true, true, false)));
    assert!(drawn(cx, "voice-recording-pulse"));
    assert!(!drawn(cx, "voice-live-line"));

    // The first partial shows as the quiet line; the draft is untouched.
    let mut speaking = status(true, true, false);
    speaking["partial"] = json!("hola");
    feed(&view, cx, &event(3, speaking));
    assert!(drawn(cx, "voice-live-line"));
    assert_eq!(composer_text(&view, cx), "draft text");
    // The next partial replaces it.
    let mut more = status(true, true, false);
    more["partial"] = json!("hola mundo");
    feed(&view, cx, &event(4, more));
    view.read_with(cx, |view, _| {
        assert_eq!(view.desktop.voice().machine().partial(), Some("hola mundo"));
    });
    assert!(drawn(cx, "voice-live-line"));

    // Stop: the line and the pulse leave; the final text still inserts
    // through the paste path, at the cursor, with the draft preserved.
    occupy(&view, cx);
    view.update(cx, |view, cx| view.toggle_voice(cx));
    let (id, _) = pump(&view, cx);
    answer(&view, cx, &id, json!({"ok": true}));
    assert!(!drawn(cx, "voice-live-line"));
    assert!(!drawn(cx, "voice-recording-pulse"));
    let mut idle = status(true, false, false);
    idle["transcript"] = json!({"text": "hola mundo", "truncated": false});
    feed(&view, cx, &event(5, idle));
    // Inserted at the cursor, whole: the draft survives beside the text.
    let text = composer_text(&view, cx);
    assert!(text.contains("draft text"), "{text}");
    assert!(text.contains("hola mundo"), "{text}");
    assert_eq!(text.len(), "draft text".len() + "hola mundo".len());
    assert!(!drawn(cx, "voice-live-line"));
}
