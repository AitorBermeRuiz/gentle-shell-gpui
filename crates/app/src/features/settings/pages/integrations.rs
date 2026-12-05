//! Integrations' MCP servers and Maestro pages (Maestro with a way to the
//! devices it tests on). Music and Tower are single sections.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::*;

use super::super::{
    SettingsView,
    layout::{row, section},
    navigation::SettingsPage,
    snapshot::Snapshot,
};
use crate::shared::{language, ui};

pub(super) fn mcp(snapshot: &Snapshot, cx: &mut Context<SettingsView>) -> Div {
    section(
        IconName::Bot,
        language::text(cx, "settings.integrations.mcp.section"),
    )
    .child(row(
        language::text(cx, "settings.integrations.mcp.configured"),
        if snapshot.mcp_servers.is_empty() {
            "—".into()
        } else {
            snapshot.mcp_servers.join(", ")
        },
    ))
    .child(
        div()
            .pt_2()
            .text_xs()
            .text_color(ui::faint())
            .child(language::text(cx, "settings.integrations.mcp.note")),
    )
}

pub(super) fn maestro(view: &SettingsView, cx: &mut Context<SettingsView>) -> Div {
    v_flex().gap_3().child(view.maestro_section(cx)).child(
        h_flex().child(
            Button::new("integrations-device-settings")
                .ghost()
                .small()
                .icon(Icon::new(IconName::Smartphone))
                .label(language::text(cx, "settings.integrations.devices"))
                .on_click(
                    cx.listener(|this, _, _, cx| {
                        this.navigate_to(SettingsPage::DevicesDevices, cx)
                    }),
                ),
        ),
    )
}
