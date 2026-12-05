//! Appearance's sections, one page each: Workspace (layout, composer, task
//! list, language), Tool placement, Typography, Themes, Visual effects and
//! Terminal (read only, from Gentle Shell's configuration).

use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::*;

use super::super::{
    SettingsView,
    layout::{or_dash, row, section},
    navigation::AppearanceSection,
    snapshot::Snapshot,
};
use crate::shared::{language, ui};

/// Every section but Terminal draws without the configuration snapshot.
pub(super) fn render(
    view: &SettingsView,
    section: AppearanceSection,
    snapshot: Option<&Snapshot>,
    cx: &mut Context<SettingsView>,
) -> Option<Div> {
    let page = v_flex().gap_3();
    Some(match section {
        AppearanceSection::Workspace => page
            .child(view.layout_section(cx))
            .child(view.input_style_section(cx))
            .child(view.todo_style_section(cx))
            .child(view.language_section(cx)),
        AppearanceSection::Tools => page.child(view.tool_placement_section(cx)),
        AppearanceSection::Typography => page.child(view.typography_section(cx)),
        AppearanceSection::Themes => page.child(
            // A `.gentletheme` file dropped anywhere on the library imports it.
            div()
                .id("theme-drop")
                .rounded_xl()
                .drag_over::<ExternalPaths>(|style, _, _, _| style.bg(ui::surface_hover()))
                .on_drop(
                    cx.listener(|this, paths: &ExternalPaths, _, cx| this.theme_drop(paths, cx)),
                )
                .child(view.theme_library_section(cx)),
        ),
        AppearanceSection::Effects => page.child(view.effects_section(cx)),
        AppearanceSection::Terminal => page.child(terminal(snapshot?, cx)),
    })
}

fn terminal(snapshot: &Snapshot, cx: &mut Context<SettingsView>) -> Div {
    let default_theme = language::text(cx, "settings.appearance.terminal.default");
    let banner = snapshot
        .banner
        .as_ref()
        .map(|banner| super::super::snapshot::describe_banner(banner, cx))
        .unwrap_or_else(|| language::text(cx, "settings.appearance.terminal.banner_default"));
    section(
        IconName::SquareTerminal,
        language::text(cx, "settings.appearance.terminal.section"),
    )
    .child(row(
        language::text(cx, "settings.appearance.terminal.theme"),
        or_dash(&snapshot.theme, &default_theme),
    ))
    .child(row(
        language::text(cx, "settings.appearance.terminal.banner"),
        banner,
    ))
    .child(
        div()
            .pt_2()
            .text_xs()
            .text_color(ui::faint())
            .child(language::text(cx, "settings.appearance.terminal.note")),
    )
}
