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
use crate::shared::{language, ui};

impl SettingsView {
    pub(super) fn todo_style_section(&self, cx: &mut Context<Self>) -> Div {
        let current = todo_style::style(cx);
        let labels = TodoStyle::ALL.map(TodoStyle::label);
        let label = |text: SharedString| {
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
        let hint = |text: SharedString| {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_xs()
                .text_color(ui::faint())
                .child(text)
        };
        section(
            IconName::ListTodo,
            language::text(cx, "settings.appearance.task_list.section"),
        )
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .pt_2()
                .gap_3()
                .items_center()
                .child(label(
                    language::text(cx, "settings.appearance.task_list.show_as").into(),
                ))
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
                .child(label(
                    language::text(cx, "settings.appearance.task_list.progress").into(),
                ))
                .child(switch(
                    "todo-tab-progress",
                    todo_style::tab_progress(cx),
                    todo_style::set_tab_progress,
                ))
                .child(hint(
                    language::text(cx, "settings.appearance.task_list.progress_hint").into(),
                )),
        )
        .child(
            h_flex()
                .pt_2()
                .gap_3()
                .items_center()
                .child(label(
                    language::text(cx, "settings.appearance.task_list.notices").into(),
                ))
                .child(switch(
                    "todo-toasts",
                    todo_style::toasts(cx),
                    todo_style::set_toasts,
                ))
                .child(hint(
                    language::text(cx, "settings.appearance.task_list.notices_hint").into(),
                )),
        )
    }
}
