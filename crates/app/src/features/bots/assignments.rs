//! Manual intake in the selected bot's details; the relay owns the history.

use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use pi_rpc::remote::relay::Activity;

use super::{BotsView, Event, machine};
use crate::features::remote::{
    self, AssignmentDelivery, AssignmentHistory, AssignmentRun, Machine,
};
use crate::shared::{button::ActionButton, language, ui};

#[derive(Default)]
pub(super) struct Panel {
    opened: bool,
    editor: Option<Entity<TextareaState>>,
    send_error: Option<&'static str>,
    reply: Option<ReplyPanel>,
}

struct ReplyPanel {
    assignment: String,
    opened: bool,
    editor: Option<Entity<TextareaState>>,
    send_error: Option<&'static str>,
}

impl Panel {
    pub(super) fn reply_open(&self) -> bool {
        self.reply.is_some()
    }

    pub(super) fn close_reply(&mut self) -> bool {
        self.reply.take().is_some()
    }
}

fn send(view: &mut BotsView, retry: bool, cx: &mut Context<BotsView>) {
    let Some(bot) = view.selected.as_deref() else {
        return;
    };
    let text = if retry {
        None
    } else {
        let Some(editor) = &view.assignments.editor else {
            return;
        };
        Some(editor.read(cx).value().to_string())
    };
    match remote::submit_assignment(&view.target, bot, text.as_deref(), cx) {
        Ok(()) => {
            view.assignments.editor = None;
            view.assignments.send_error = None;
        }
        Err(key) => view.assignments.send_error = Some(key),
    }
    cx.notify();
}

pub(super) fn render(
    view: &mut BotsView,
    bot: &str,
    window: &mut Window,
    cx: &mut Context<BotsView>,
) -> (Div, Option<AnyElement>) {
    let Some(owner) = machine(&view.target, cx) else {
        return (div(), None);
    };
    if !owner.assignments_online() {
        view.assignments.opened = false;
        return (
            div()
                .text_color(ui::muted())
                .debug_selector(|| "bot-assignments-unavailable".into())
                .child(language::text(cx, "bots.assignments.unavailable")),
            None,
        );
    }
    let state = owner.assignments(bot);
    let history = state
        .map(|state| &state.history)
        .unwrap_or(&AssignmentHistory::Unread);
    let refresh = !view.assignments.opened || matches!(history, AssignmentHistory::Unread);
    let replies_online = owner.assignment_replies_online();
    if view.assignments.reply_open() {
        if refresh {
            load_assignments(view, bot, cx);
        }
        return render_reply(view, bot, window, cx);
    }
    let mut composer = v_flex()
        .min_w_0()
        .gap_2()
        .child(ui::section_label(language::text(
            cx,
            "bots.assignments.new",
        )));
    let rejected = state.and_then(|state| state.rejected.clone());
    let actions = if let Some(attempt) = state.and_then(|state| state.attempt.as_ref()) {
        composer = composer.child(div().whitespace_normal().child(attempt.text.clone()));
        if attempt.is_pending() {
            composer = composer.child(
                div()
                    .text_color(ui::muted())
                    .debug_selector(|| "bot-assignment-pending".into())
                    .child(language::text(cx, "bots.assignments.pending")),
            );
            None
        } else {
            composer = composer.child(
                div()
                    .text_color(ui::warning())
                    .debug_selector(|| "bot-assignment-unconfirmed".into())
                    .child(language::text(cx, "bots.assignments.unconfirmed")),
            );
            Some(
                h_flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .child(
                        ActionButton::new("bot-assignment-new")
                            .secondary()
                            .small()
                            .label(language::text(cx, "bots.assignments.start_new"))
                            .debug_selector(|| "bot-assignment-new".into())
                            .on_click(cx.listener(|view, _, _, cx| {
                                if let Some(bot) = view.selected.as_deref() {
                                    remote::start_new_assignment(&view.target, bot, cx);
                                    view.assignments.send_error = None;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        ActionButton::new("bot-assignment-retry")
                            .primary()
                            .small()
                            .label(language::text(cx, "bots.assignments.retry"))
                            .debug_selector(|| "bot-assignment-retry".into())
                            .on_click(cx.listener(|view, _, _, cx| send(view, true, cx))),
                    )
                    .into_any_element(),
            )
        }
    } else {
        Some(
            ActionButton::new("bot-assignment-submit")
                .primary()
                .small()
                .label(language::text(cx, "bots.assignments.submit"))
                .debug_selector(|| "bot-assignment-submit".into())
                .on_click(cx.listener(|view, _, _, cx| send(view, false, cx)))
                .into_any_element(),
        )
    };

    let mut list = v_flex()
        .min_w_0()
        .gap_2()
        .child(ui::section_label(language::text(
            cx,
            "bots.assignments.history",
        )));
    match history {
        AssignmentHistory::Unread | AssignmentHistory::Loading(_) => {
            list = list.child(
                div()
                    .text_color(ui::muted())
                    .child(language::text(cx, "bots.assignments.loading")),
            );
        }
        AssignmentHistory::Failed => {
            list = list.child(
                div()
                    .text_color(ui::warning())
                    .debug_selector(|| "bot-assignments-failed".into())
                    .child(language::text(cx, "bots.assignments.failed")),
            );
        }
        AssignmentHistory::Ready if state.is_some_and(|s| s.records.is_empty()) => {
            list = list.child(
                div()
                    .text_color(ui::muted())
                    .debug_selector(|| "bot-assignments-empty".into())
                    .child(language::text(cx, "bots.assignments.empty")),
            );
        }
        AssignmentHistory::Ready => {}
    }
    if !matches!(
        history,
        AssignmentHistory::Unread | AssignmentHistory::Loading(_)
    ) {
        list = list.child(
            ActionButton::new("bot-assignments-refresh")
                .secondary()
                .small()
                .label(language::text(cx, "bots.assignments.refresh"))
                .debug_selector(|| "bot-assignments-refresh".into())
                .on_click(cx.listener(|view, _, _, cx| {
                    if let Some(bot) = view.selected.as_deref() {
                        remote::refresh_assignments(&view.target, bot, cx);
                    }
                })),
        );
    }
    for record in state.into_iter().flat_map(|state| &state.records) {
        let selector = format!("bot-assignment-{}", record.id);
        let reply = replies_online.then(|| {
            let assignment = record.id.clone();
            let selector = format!("bot-reply-open-{assignment}");
            ActionButton::new(SharedString::from(selector.clone()))
                .secondary()
                .small()
                .label(language::text(cx, "bots.replies.open"))
                .debug_selector(move || selector)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.assignments.reply = Some(ReplyPanel {
                        assignment: assignment.clone(),
                        opened: false,
                        editor: None,
                        send_error: None,
                    });
                    cx.notify();
                }))
        });
        list = list.child(
            v_flex()
                .min_w_0()
                .p_2()
                .rounded_lg()
                .bg(ui::well())
                .gap_1()
                .debug_selector(move || selector)
                .children((!owner.assignment_runs_online()).then(|| {
                    div()
                        .text_xs()
                        .text_color(ui::muted())
                        .child(language::text(cx, "bots.assignments.queued"))
                }))
                .child(div().whitespace_normal().child(record.text.clone()))
                .child(render_run(owner, bot, &record.id, reply, cx)),
        );
    }

    if state.is_none_or(|state| state.attempt.is_none()) {
        let editor = view.assignments.editor.get_or_insert_with(|| {
            cx.new(|cx| {
                let field = TextareaState::new(window, cx)
                    .auto_grow(2, 4)
                    .placeholder(language::text(cx, "bots.assignments.placeholder"));
                match &rejected {
                    Some(text) => field.default_value(text.clone()),
                    None => field,
                }
            })
        });
        composer = composer.child(
            div()
                .rounded_lg()
                .bg(ui::well())
                .debug_selector(|| "bot-assignment-editor".into())
                .child(Textarea::new(editor).appearance(false)),
        );
        if rejected.is_some() {
            composer = composer.child(
                div()
                    .text_color(ui::warning())
                    .debug_selector(|| "bot-assignment-rejected".into())
                    .child(language::text(cx, "bots.assignments.rejected")),
            );
        }
    }
    if let Some(key) = view.assignments.send_error {
        composer = composer.child(
            div()
                .text_color(ui::warning())
                .debug_selector(|| "bot-assignment-send-error".into())
                .child(language::text(cx, key)),
        );
    }
    if refresh {
        load_assignments(view, bot, cx);
    }
    (
        v_flex().min_w_0().gap_3().child(composer).child(list),
        actions,
    )
}

fn render_run(
    owner: &Machine,
    bot: &str,
    assignment: &str,
    reply: Option<ActionButton>,
    cx: &Context<BotsView>,
) -> Div {
    let mut actions = h_flex().flex_wrap().gap_1();
    let mut status = v_flex().min_w_0().gap_1();
    if owner.assignment_runs_online() {
        let run = owner.assignment_run(bot, assignment);
        let mut queued = false;
        match run {
            Some(AssignmentRun::Pending(_)) => {
                status = status.child(run_label("pending", "bots.run.pending", cx));
            }
            Some(AssignmentRun::Unconfirmed(reason)) => {
                status = status.child(run_label(
                    "status-unconfirmed",
                    "bots.run.status_unconfirmed",
                    cx,
                ));
                status = status.children(
                    reason
                        .iter()
                        .map(|reason| div().whitespace_normal().child(reason.clone())),
                );
            }
            Some(AssignmentRun::Confirmed(run)) => {
                queued = run.state == AssignmentDelivery::Queued;
                // One label: a delivered run says what its live session does
                // now. Idle only says it rests, not that the work succeeded.
                let (tag, key) = match run.state {
                    AssignmentDelivery::Queued => ("queued", "bots.status.queued"),
                    AssignmentDelivery::NotDelivered => {
                        ("not-delivered", "bots.status.not_delivered")
                    }
                    AssignmentDelivery::Unconfirmed => {
                        ("delivery-unconfirmed", "bots.status.unconfirmed")
                    }
                    AssignmentDelivery::Delivered if !run.session_available => {
                        ("session-unavailable", "bots.status.session_unavailable")
                    }
                    AssignmentDelivery::Delivered => {
                        match owner.assignment_activity(bot, assignment) {
                            Some(Activity::Working) => ("working", "bots.status.working"),
                            Some(Activity::Waiting) => ("waiting", "bots.status.waiting"),
                            Some(Activity::Idle) => ("idle", "bots.status.idle"),
                            _ => ("delivered", "bots.status.delivered"),
                        }
                    }
                };
                status = status.child(run_label(tag, key, cx));
                let unavailable = (!queued && !run.session_available)
                    .then_some(run.unavailable_reason.as_ref())
                    .flatten();
                status = status.children(
                    run.reason
                        .iter()
                        .chain(unavailable)
                        .map(|reason| div().whitespace_normal().child(reason.clone())),
                );
            }
            None => {}
        }
        for (start, id, key) in [
            (true, "start", "bots.run.start"),
            (false, "status", "bots.run.check_status"),
        ] {
            if start && !queued {
                continue;
            }
            let (bot, assignment) = (bot.to_owned(), assignment.to_owned());
            let selector = format!("bot-run-{id}-{assignment}");
            actions = actions.child(
                ActionButton::new(SharedString::from(selector.clone()))
                    .secondary()
                    .small()
                    .label(language::text(cx, key))
                    .debug_selector(move || selector)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if view.selected.as_deref() == Some(bot.as_str()) {
                            remote::request_assignment_run(
                                &view.target,
                                &bot,
                                &assignment,
                                start,
                                cx,
                            );
                        }
                    })),
            );
        }
        if owner.assignment_session(bot, assignment).is_some() {
            let (bot, assignment) = (bot.to_owned(), assignment.to_owned());
            let selector = format!("bot-run-open-{assignment}");
            actions = actions.child(
                ActionButton::new(SharedString::from(selector.clone()))
                    .secondary()
                    .small()
                    .label(language::text(cx, "bots.run.open_session"))
                    .debug_selector(move || selector)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if view.selected.as_deref() == Some(bot.as_str())
                            && let Some(at) = machine(&view.target, cx)
                                .and_then(|m| m.assignment_session(&bot, &assignment))
                        {
                            cx.emit(Event::OpenSession(at));
                        }
                    })),
            );
        }
    }
    status.child(actions.children(reply))
}

fn run_label(tag: &'static str, key: &'static str, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(ui::muted())
        .whitespace_normal()
        .debug_selector(move || format!("bot-run-{tag}"))
        .child(language::text(cx, key))
}

fn load_assignments(view: &mut BotsView, bot: &str, cx: &mut Context<BotsView>) {
    view.assignments.opened = true;
    let weak = cx.entity().downgrade();
    let bot = bot.to_owned();
    cx.defer(move |cx| {
        let _ = weak.update(cx, |view, cx| {
            if view.draft.is_none() && view.selected.as_deref() == Some(&bot) {
                remote::refresh_assignments(&view.target, &bot, cx);
            }
        });
    });
}

fn send_reply(view: &mut BotsView, retry: bool, cx: &mut Context<BotsView>) {
    let (Some(bot), Some(panel)) = (view.selected.as_deref(), &mut view.assignments.reply) else {
        return;
    };
    let text = if retry {
        None
    } else {
        let Some(editor) = &panel.editor else { return };
        Some(editor.read(cx).value().to_string())
    };
    match remote::append_assignment_reply(&view.target, bot, &panel.assignment, text.as_deref(), cx)
    {
        Ok(()) => {
            panel.editor = None;
            panel.send_error = None;
        }
        Err(key) => panel.send_error = Some(key),
    }
    cx.notify();
}

fn refresh_reply(view: &BotsView, cx: &mut Context<BotsView>) {
    if let (Some(bot), Some(panel)) = (view.selected.as_deref(), &view.assignments.reply) {
        remote::refresh_assignment_replies(&view.target, bot, &panel.assignment, cx);
    }
}

fn render_reply(
    view: &mut BotsView,
    bot: &str,
    window: &mut Window,
    cx: &mut Context<BotsView>,
) -> (Div, Option<AnyElement>) {
    let panel = view.assignments.reply.as_mut().unwrap();
    let owner = machine(&view.target, cx).unwrap();
    let mut body = v_flex()
        .min_w_0()
        .gap_2()
        .child(ui::section_label(language::text(
            cx,
            "bots.replies.history",
        )));
    if !owner.assignment_replies_online() {
        return (
            body.child(language::text(cx, "bots.replies.unavailable")),
            None,
        );
    }
    let assignments = owner.assignments(bot);
    let Some(parent) =
        assignments.and_then(|state| state.records.iter().find(|row| row.id == panel.assignment))
    else {
        let key = if assignments.is_none_or(|state| {
            matches!(
                state.history,
                AssignmentHistory::Unread | AssignmentHistory::Loading(_)
            )
        }) {
            "bots.assignments.loading"
        } else {
            "bots.replies.unavailable"
        };
        return (body.child(language::text(cx, key)), None);
    };
    body = body.child(div().whitespace_normal().child(parent.text.clone()));
    let state = owner.assignment_replies(bot, &panel.assignment);
    let history = state
        .map(|state| &state.history)
        .unwrap_or(&AssignmentHistory::Unread);
    let refresh = !panel.opened || matches!(history, AssignmentHistory::Unread);
    let attempt = state.and_then(|state| state.attempt.as_ref());
    let pending = attempt.is_some_and(|attempt| attempt.is_pending());
    if let Some(attempt) = attempt {
        body = body
            .child(div().whitespace_normal().child(attempt.text.clone()))
            .child(if pending {
                div()
                    .text_color(ui::muted())
                    .debug_selector(|| "bot-reply-pending".into())
                    .child(language::text(cx, "bots.assignments.pending"))
            } else {
                div()
                    .text_color(ui::warning())
                    .child(language::text(cx, "bots.replies.unconfirmed"))
            });
    }
    let retry = attempt.is_some();
    let rejected = state.and_then(|state| state.rejected.clone());
    let status = match history {
        AssignmentHistory::Unread | AssignmentHistory::Loading(_) => {
            Some(language::text(cx, "bots.replies.loading"))
        }
        AssignmentHistory::Failed => Some(language::text(cx, "bots.replies.failed")),
        AssignmentHistory::Ready if state.is_some_and(|state| state.records.is_empty()) => {
            Some(language::text(cx, "bots.replies.empty"))
        }
        AssignmentHistory::Ready => None,
    };
    let mut list = v_flex()
        .min_w_0()
        .gap_2()
        .children(status.map(|message| div().text_color(ui::muted()).child(message)));
    if matches!(
        history,
        AssignmentHistory::Ready | AssignmentHistory::Failed
    ) {
        list = list.child(
            ActionButton::new("bot-replies-refresh")
                .secondary()
                .small()
                .label(language::text(cx, "bots.assignments.refresh"))
                .debug_selector(|| "bot-replies-refresh".into())
                .on_click(cx.listener(|view, _, _, cx| refresh_reply(view, cx))),
        );
    }
    for record in state.into_iter().flat_map(|state| &state.records) {
        let selector = format!("bot-reply-{}", record.reply_id);
        list = list.child(
            v_flex()
                .min_w_0()
                .p_2()
                .rounded_lg()
                .bg(ui::well())
                .gap_1()
                .debug_selector(move || selector)
                .child(
                    div()
                        .text_xs()
                        .text_color(ui::muted())
                        .child(language::text(cx, "bots.assignments.queued")),
                )
                .child(div().whitespace_normal().child(record.text.clone())),
        );
    }
    if !retry {
        let editor = panel.editor.get_or_insert_with(|| {
            cx.new(|cx| {
                let field = TextareaState::new(window, cx)
                    .auto_grow(2, 4)
                    .placeholder(language::text(cx, "bots.replies.placeholder"));
                match &rejected {
                    Some(text) => field.default_value(text.clone()),
                    None => field,
                }
            })
        });
        body = body.child(
            div()
                .rounded_lg()
                .bg(ui::well())
                .debug_selector(|| "bot-reply-editor".into())
                .child(Textarea::new(editor).appearance(false)),
        );
    }
    if rejected.is_some() {
        body = body.child(
            div()
                .text_color(ui::warning())
                .child(language::text(cx, "bots.replies.rejected")),
        );
    }
    if let Some(error) = panel.send_error {
        body = body.child(
            div()
                .text_color(ui::warning())
                .child(language::text(cx, error)),
        );
    }
    if refresh {
        panel.opened = true;
        let weak = cx.entity().downgrade();
        let (bot, assignment) = (bot.to_owned(), panel.assignment.clone());
        cx.defer(move |cx| {
            let _ = weak.update(cx, |view, cx| {
                if view.selected.as_deref() == Some(bot.as_str())
                    && view
                        .assignments
                        .reply
                        .as_ref()
                        .is_some_and(|panel| panel.assignment == assignment)
                {
                    refresh_reply(view, cx);
                }
            });
        });
    }
    let action = (!pending).then(|| {
        let (id, label) = if retry {
            ("bot-reply-retry", language::text(cx, "bots.replies.retry"))
        } else {
            (
                "bot-reply-submit",
                language::text(cx, "bots.replies.submit"),
            )
        };
        ActionButton::new(id)
            .primary()
            .small()
            .label(label)
            .debug_selector(move || id.into())
            .on_click(cx.listener(move |view, _, _, cx| send_reply(view, retry, cx)))
            .into_any_element()
    });
    (body.child(list), action)
}
