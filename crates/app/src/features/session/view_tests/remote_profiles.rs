//! A tab of another machine and its Profiles: that machine's Gentle Shell,
//! reached over the relay, and never this computer's files.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use pi_rpc::Incoming;
use pi_rpc::desktop_rpc::{PROMPT_COMMAND, SCHEMA, WIDGET_KEY};
use pi_rpc::remote::relay;
use pi_rpc::remote::{Connection, RemoteSession, Stream};
use serde_json::{Value, json};

use super::super::SessionView;
use super::super::state::{BackendStatus, Link};
use crate::features::profiles::{ConfigSupport, ProfilesView};

/// The attachment number the played host tags the tab's Desktop requests
/// with.
const TAG: u64 = 3;

/// The machine the tab follows, as its tab names it.
const MACHINE: &str = "studio";

/// A tab following session "7" of [`MACHINE`].
fn remote_tab(cx: &mut TestAppContext) -> (Entity<SessionView>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_reduce_motion(true);
    });
    cx.add_window_view(|window, cx| {
        let at = crate::features::remote::SessionRef {
            machine: "ssh://me@studio".into(),
            machine_name: MACHINE.into(),
            session: "7".into(),
            title: "agent".into(),
        };
        let mut view = SessionView::new_remote(std::env::temp_dir(), at, window, cx);
        view.backend.started = true;
        view
    })
}

/// [`MACHINE`]'s server as the tab reaches it: what the tab sends arrives
/// on `host`, and what the host sends is handed to `session`, whose items
/// the tab applies.
struct Played {
    session: Arc<RemoteSession>,
    items: async_channel::Receiver<Incoming>,
    host: async_channel::Receiver<Value>,
    _host: Connection,
    /// Every message the tab sent, in order.
    sent: Vec<Value>,
}

impl Played {
    /// Follow session "7" through a loopback connection, attached.
    fn attach(view: &Entity<SessionView>, cx: &mut VisualTestContext) -> Self {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let tab = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (host, _) = listener.accept().unwrap();
        let tab = Connection::plain(Stream::Tcp(tab), MACHINE.into()).unwrap();
        let host = Connection::plain(Stream::Tcp(host), "tab".into()).unwrap();
        let (session, items) = RemoteSession::new("7");
        session.attach(Arc::new(tab));
        view.update(cx, |view, _| {
            view.backend.status = BackendStatus::Ready(Link::Remote(session.clone()));
        });
        Self {
            session,
            items,
            host: host.incoming(),
            _host: host,
            sent: Vec::new(),
        }
    }

    /// Answer what the tab asks, as `answer` says, and hand it what comes
    /// back, until neither side has anything more.
    fn play(
        &mut self,
        view: &Entity<SessionView>,
        cx: &mut VisualTestContext,
        answer: &dyn Fn(&Value) -> Vec<Value>,
    ) {
        let mut quiet_since = Instant::now();
        while quiet_since.elapsed() < Duration::from_millis(300) {
            cx.run_until_parked();
            let mut moved = false;
            while let Ok(message) = self.host.try_recv() {
                moved = true;
                for reply in answer(&message) {
                    self.session.deliver(&reply);
                }
                self.sent.push(message);
            }
            let items: Vec<Incoming> = std::iter::from_fn(|| self.items.try_recv().ok()).collect();
            if !items.is_empty() {
                moved = true;
                view.update_in(cx, |view, window, cx| view.handle_batch(items, window, cx));
            }
            if moved {
                quiet_since = Instant::now();
            } else {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

/// [`MACHINE`]'s session: a Gentle Shell with the Desktop extension, one
/// model, its two profiles over `get_config`, and `apply_profile`.
fn studio(message: &Value) -> Vec<Value> {
    studio_with(true, message)
}

/// [`studio`], with or without `apply_profile`.
fn studio_with(applies: bool, message: &Value) -> Vec<Value> {
    let id = message["id"].as_str().unwrap_or_default();
    match message["type"].as_str() {
        Some("attach") => vec![relay::snapshot("7", json!([]), json!({}), vec![])],
        Some("request") => {
            let data = match message["command"]["type"].as_str() {
                Some("get_commands") => json!({"commands": [
                    {"name": "gentle:desktop", "description": "Handle a versioned Gentle Desktop RPC request", "source": "extension"},
                ]}),
                Some("get_available_models") => json!({"models": [
                    {"provider": "zai", "id": "glm-5.3", "name": "GLM 5.3", "reasoning": true},
                ]}),
                _ => json!({}),
            };
            vec![relay::response(
                "7",
                id,
                json!({"type": "response", "command": "x", "success": true, "data": data}),
            )]
        }
        Some("desktop") => {
            let payload = message["payload"].as_str().unwrap();
            let tagged = relay::desktop_command(payload, TAG).unwrap();
            let document: Value = serde_json::from_str(
                tagged["message"]
                    .as_str()
                    .unwrap()
                    .strip_prefix(&format!("{PROMPT_COMMAND} "))
                    .unwrap(),
            )
            .unwrap();
            let mut methods = vec!["capabilities", "get_snapshot", "get_config", "set_config"];
            if applies {
                methods.push("apply_profile");
            }
            let answer = match (
                document["method"].as_str(),
                document["params"]["store"].as_str(),
            ) {
                (Some("capabilities"), _) => Ok(json!({
                    "schema": SCHEMA, "command": PROMPT_COMMAND, "widget": WIDGET_KEY,
                    "methods": methods, "events": ["config_changed"],
                })),
                (Some("get_snapshot"), _) => {
                    Ok(json!({"schema": SCHEMA, "sequence": 1, "state": {}}))
                }
                (Some("get_config"), Some("profiles")) => Ok(json!({
                    "store": "profiles", "scope": "global", "readOnly": false, "status": "ok",
                    "revision": "r1",
                    "value": {"kind": "gentle-pi.agent_model_profiles", "version": 1, "active": "openai",
                        "profiles": {
                            "openai": {"orchestrator": {"model": "openai/gpt-6.1-sol"}},
                            "opensource": {},
                        }},
                    "layers": [{"source": "global", "status": "ok"}],
                    "writeTargets": [{"target": "global", "status": "ok", "writeRevision": "w1"}],
                })),
                (Some("get_config"), _) => {
                    Err(json!({"code": "config_unavailable", "message": "not here"}))
                }
                _ => return vec![handled(id)],
            };
            let line = match answer {
                Ok(data) => json!({"schema": SCHEMA, "kind": "response",
                    "requestId": document["requestId"], "ok": true, "data": data}),
                Err(error) => json!({"schema": SCHEMA, "kind": "response",
                    "requestId": document["requestId"], "ok": false, "error": error}),
            };
            let widget = json!({"type": "extension_ui_request", "id": "w", "method": "setWidget",
                "widgetKey": WIDGET_KEY, "widgetLines": [line.to_string()]});
            let record = relay::desktop_record(widget, TAG).expect("the tab's own answer");
            vec![handled(id), relay::event("7", record)]
        }
        _ => Vec::new(),
    }
}

/// The host's answer to a Desktop prompt it accepted.
fn handled(id: &str) -> Value {
    relay::response(
        "7",
        id,
        json!({"type": "response", "command": "prompt", "success": true,
            "data": {"disposition": "handled"}}),
    )
}

/// Open Profiles on `session`, as the workspace does for the shown tab.
fn profiles(session: &Entity<SessionView>, cx: &mut VisualTestContext) -> Entity<ProfilesView> {
    let models = session.read_with(cx, |session, _| {
        session
            .model_choices()
            .into_iter()
            .map(
                |(provider, id, name, reasoning)| crate::features::profiles::ModelChoice {
                    provider,
                    id,
                    name,
                    reasoning,
                },
            )
            .collect()
    });
    let session = session.clone();
    let view = cx.update(|window, cx| {
        cx.new(|cx| ProfilesView::new(std::env::temp_dir(), models, Some(session), window, cx))
    });
    cx.run_until_parked();
    view
}

/// The probe goes over the relay and answers: the tab knows its machine's
/// Gentle Shell serves its config and applies profiles, offers that
/// machine's models, and Profiles reads its stores there.
#[gpui::test]
fn a_remote_tab_reads_its_machines_profiles_over_the_relay(cx: &mut TestAppContext) {
    let (view, cx) = remote_tab(cx);
    let mut played = Played::attach(&view, cx);
    played.play(&view, cx, &studio);
    view.read_with(cx, |view, _| {
        assert_eq!(view.config_support(), ConfigSupport::Rpc);
        assert!(view.profile_apply_supported());
        assert_eq!(
            view.model_choices(),
            [("zai".into(), "glm-5.3".into(), "GLM 5.3".into(), true)]
        );
    });

    let screen = profiles(&view, cx);
    played.play(&view, cx, &studio);
    screen.read_with(cx, |screen, _| {
        assert!(screen.on_rpc());
        assert!(!screen.on_this_computers_files());
        assert_eq!(
            screen.listed(),
            (
                vec!["openai".to_string(), "opensource".to_string()],
                Some("openai")
            )
        );
    });

    // Use in this session is that machine's own apply, for its session.
    screen.update(cx, |screen, cx| screen.press_use_in_session(cx));
    played.play(&view, cx, &studio);
    let applied: Vec<Value> = desktop_requests(&played)
        .into_iter()
        .filter(|document| document["method"] == "apply_profile")
        .map(|document| document["params"].clone())
        .collect();
    assert_eq!(applied, [json!({"profile": "openai", "mode": "session"})]);
    // Nothing went to the session as a model of its own.
    assert!(
        !played
            .sent
            .iter()
            .any(|message| message["command"]["type"] == "set_model")
    );
}

/// The Desktop requests the tab sent, as their documents.
fn desktop_requests(played: &Played) -> Vec<Value> {
    played
        .sent
        .iter()
        .filter(|message| message["type"] == "desktop")
        .map(|message| serde_json::from_str(message["payload"].as_str().unwrap()).unwrap())
        .collect()
}

/// A Gentle Shell there that serves its config but can't apply a profile:
/// Make default says so, naming the machine, and never writes this
/// computer's files for it.
#[gpui::test]
fn make_default_on_a_remote_shell_without_apply_names_the_machine(cx: &mut TestAppContext) {
    let (view, cx) = remote_tab(cx);
    let mut played = Played::attach(&view, cx);
    let studio = |message: &Value| studio_with(false, message);
    played.play(&view, cx, &studio);
    let screen = profiles(&view, cx);
    played.play(&view, cx, &studio);
    screen.update(cx, |screen, cx| screen.press_make_default(cx));
    played.play(&view, cx, &studio);
    screen.read_with(cx, |screen, _| {
        assert!(screen.on_rpc());
        assert!(!screen.on_this_computers_files());
        let status = screen.status().expect("a reason");
        assert!(status.contains(MACHINE), "{status}");
    });
}

/// Profiles on `view` says why it shows nothing, naming [`MACHINE`], and
/// never reads this computer's files instead.
fn names_the_machine(view: &Entity<SessionView>, cx: &mut VisualTestContext) {
    let screen = profiles(view, cx);
    screen.read_with(cx, |screen, _| {
        assert!(!screen.on_this_computers_files());
        let error = screen.error().expect("a reason");
        assert!(error.contains(MACHINE), "{error}");
    });
}

/// A machine whose Gentle Shell can't serve its config (no Desktop
/// extension): Profiles says so, naming the machine.
#[gpui::test]
fn profiles_of_a_remote_shell_without_desktop_name_the_machine(cx: &mut TestAppContext) {
    let (view, cx) = remote_tab(cx);
    view.update(cx, |view, _| {
        let _ = view.desktop.ready(false);
        assert_eq!(view.config_support(), ConfigSupport::Legacy);
    });
    names_the_machine(&view, cx);
}

/// A remote session that is gone: the same, never this computer's files.
#[gpui::test]
fn profiles_of_a_remote_session_that_ended_name_the_machine(cx: &mut TestAppContext) {
    let (view, cx) = remote_tab(cx);
    view.update(cx, |view, _| {
        view.backend.status = BackendStatus::Exited(None)
    });
    names_the_machine(&view, cx);
}
