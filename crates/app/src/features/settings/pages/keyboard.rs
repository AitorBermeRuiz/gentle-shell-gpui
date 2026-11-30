//! The Vim keys for lists, the keymap file (and its leader), every shortcut
//! with a way to change it, and the searchable reference of the defaults.

use gpui_kit::component::v_flex;
use gpui_kit::*;

use super::super::SettingsView;

pub(super) fn render(view: &SettingsView, cx: &mut Context<SettingsView>) -> Div {
    v_flex()
        .gap_3()
        .child(view.keyboard_section(cx))
        .child(view.shortcuts_section(cx))
        .child(super::hotkeys::render(view, cx))
}
