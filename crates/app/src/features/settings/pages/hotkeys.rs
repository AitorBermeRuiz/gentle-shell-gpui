//! Read-only, searchable reference of the default keyboard shortcuts (the
//! same declarations that bind them; `keymap.json` entries are not shown).

use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::*;

use crate::app::shortcuts::{self, Shortcut};
use crate::shared::ui;

use super::super::{SettingsView, layout::section};

pub(super) fn render(view: &SettingsView, cx: &App) -> Div {
    let query = view.shortcut_search.read(cx).value().to_string();
    let rows = shortcuts::catalog();
    let matches: Vec<_> = rows.into_iter().filter(|row| row.matches(&query)).collect();
    let mut body = v_flex()
        .gap_3()
        .child(
            ui::field()
                .child(Icon::new(IconName::Search).small().text_color(ui::faint()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&view.shortcut_search).appearance(false).small()),
                ),
        )
        .child(
            h_flex()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(ui::muted())
                        .child(if cfg!(target_os = "macos") {
                            "macOS · Default shortcuts"
                        } else if cfg!(target_os = "windows") {
                            "Windows · Default shortcuts"
                        } else {
                            "Linux · Default shortcuts"
                        }),
                )
                .child(ui::chip(
                    format!("{} shortcuts", matches.len()),
                    ui::muted(),
                )),
        );
    if matches.is_empty() {
        return body.child(
            div()
                .py_6()
                .text_sm()
                .text_color(ui::muted())
                .child("No matching shortcuts."),
        );
    }
    for (group, icon) in [
        ("Workspaces & tabs", IconName::Layers),
        ("Agents", IconName::Bot),
        ("Navigation", IconName::Command),
        ("Interface", IconName::Settings),
        ("File explorer", IconName::Folder),
        ("File editor", IconName::FileText),
        ("Canvas", IconName::PenTool),
    ] {
        let group_rows: Vec<_> = matches
            .iter()
            .copied()
            .filter(|row| row.group == group)
            .collect();
        if !group_rows.is_empty() {
            body =
                body.child(section(icon, group).children(group_rows.into_iter().map(shortcut_row)));
        }
    }
    body.child(
        div().text_xs().text_color(ui::muted()).whitespace_normal().child(
            "Shortcuts depend on the focused view. On Windows and Linux, some Ctrl combinations belong to the terminal while it has focus. This reference lists the Desktop's default bindings, before keymap.json changes them, not the terminal application's own shortcuts.",
        ),
    )
}

fn shortcut_row(shortcut: Shortcut) -> Div {
    h_flex()
        .min_w_0()
        .gap_2()
        .py_2()
        .border_b_1()
        .border_color(ui::border().opacity(0.5))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .text_color(ui::fg())
                .whitespace_normal()
                .child(shortcut.label),
        )
        .child(
            div()
                .flex_shrink_0()
                .rounded_md()
                .border_1()
                .border_color(ui::border())
                .bg(ui::well())
                .px_2()
                .py_1()
                .font_family(ui::mono())
                .text_xs()
                .text_color(ui::fg())
                .child(shortcut.display()),
        )
}
