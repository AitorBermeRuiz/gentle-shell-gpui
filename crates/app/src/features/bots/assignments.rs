//! Manual intake in the selected bot's details; the relay owns the history.

use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use super::{BotsView, machine};
use crate::features::remote::{self, AssignmentHistory};
use crate::shared::{button::ActionButton, language, ui};

#[derive(Default)]
pub(super) struct Panel {
    opened: bool,
    editor: Option<Entity<TextareaState>>,
    send_error: Option<&'static str>,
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
    (
        v_flex().min_w_0().gap_3().child(composer).child(list),
        actions,
    )
}
