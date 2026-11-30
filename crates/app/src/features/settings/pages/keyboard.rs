//! Shortcuts, the leader key (the keymap file), the Vim keys for lists and
//! the searchable shortcut reference.

use gpui_kit::component::v_flex;
use gpui_kit::*;

use super::super::SettingsView;

pub(super) fn render(view: &SettingsView, cx: &mut Context<SettingsView>) -> Div {
    v_flex()
        .gap_3()
        .child(view.keyboard_section(cx))
        .child(super::hotkeys::render(view, cx))
}
