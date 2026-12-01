//! Task list for Configuration → Appearance: where agent tabs show the
//! agent's todo list, and its two extras. The choice lives in
//! `session::todo_style`.

use gentle_core::todo_view::TodoStyle;
use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::*;

use super::SettingsView;
use super::layout::section;
use crate::features::session::todo_style;
use crate::shared::ui;

impl SettingsView {
    pub(super) fn todo_style_section(&self, cx: &mut Context<Self>) -> Div {
        let current = todo_style::style(cx);
        let labels = TodoStyle::ALL.map(TodoStyle::label);
        let label = |text: &'static str| {
            div()
                .w(rems(120. / 16.))
                .flex_shrink_0()
                .text_xs()
                .text_color(ui::muted())
                .child(text)
        };
        let switch = |id: &'static str, on: bool, set: fn(bool, &mut App)| {
            ui::segmented(
                id,
                &["Off", "On"],
                Some(usize::from(on)),
                cx.listener(move |_, index: &usize, _, cx| {
                    set(*index == 1, cx);
                    cx.notify();
                }),
            )
        };
        let hint = |text: &'static str| {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_xs()
                .text_color(ui::faint())
                .child(text)
        };
        section(IconName::ListTodo, "Task list")
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .pt_2()
                    .gap_3()
                    .items_center()
                    .child(label("Show it as"))
                    .child(
                        ui::segmented(
                            "todo-style",
                            &labels,
                            TodoStyle::ALL.iter().position(|s| *s == current),
                            cx.listener(|_, index: &usize, _, cx| {
                                todo_style::set_style(TodoStyle::ALL[*index], cx);
                                cx.notify();
                            }),
                        )
                        // Seven choices: in a narrow Configuration they
                        // wrap onto a second line instead of overflowing.
                        .flex_shrink(1.)
                        .min_w_0()
                        .flex_wrap(),
                    ),
            )
            .child(
                div()
                    .pt_2()
                    .text_xs()
                    .text_color(ui::faint())
                    .child(current.summary()),
            )
            .child(
                h_flex()
                    .pt_3()
                    .gap_3()
                    .items_center()
                    .child(label("Progress on tab"))
                    .child(switch(
                        "todo-tab-progress",
                        todo_style::tab_progress(cx),
                        todo_style::set_tab_progress,
                    ))
                    .child(hint("A ring on the agent's tab; hover it for the list.")),
            )
            .child(
                h_flex()
                    .pt_2()
                    .gap_3()
                    .items_center()
                    .child(label("Task notices"))
                    .child(switch(
                        "todo-toasts",
                        todo_style::toasts(cx),
                        todo_style::set_toasts,
                    ))
                    .child(hint("A notice when a task finishes or blocks.")),
            )
    }
}
