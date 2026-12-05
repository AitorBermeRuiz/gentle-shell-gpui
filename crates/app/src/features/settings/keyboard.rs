//! Keyboard section for Configuration → Keyboard: Vim keys, the keymap file,
//! and every action with its keys, changed through `keymap.json`.

use crate::shared::button::ActionButton;
use gentle_core::keymap::{self as core_keymap, ActionRow, Edit, Source};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::layout::{Tone, actions, note, row, section, section_described, setting, switch};
use super::{SettingsEvent, SettingsView};
use crate::shared::{keymap, language, ui, vim_keys};

/// The shortcuts list: its search, the key capture and the last save's
/// error.
pub(super) struct KeymapUi {
    search: Entity<InputState>,
    query: String,
    capture: Option<Capture>,
    /// Why the last change wasn't saved (a file that can't be parsed, a
    /// write that failed).
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

/// "Change" waiting for the new keys of one action.
struct Capture {
    action: String,
    label: String,
    /// The context the entry is written in.
    context: Option<String>,
    keys: Option<String>,
    /// What those keys run now, when something else does.
    conflict: Option<String>,
}

impl KeymapUi {
    pub(super) fn new(window: &mut Window, cx: &mut Context<SettingsView>) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(language::text(cx, "settings.keyboard.search"))
        });
        let weak = cx.entity().downgrade();
        let subscriptions = vec![
            cx.subscribe(&search, |this, input, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    this.keymap.query = input.read(cx).value().to_string();
                    cx.notify();
                }
            }),
            // While capturing, every key is the new shortcut: none of them
            // runs its action, Esc included (it cancels).
            cx.intercept_keystrokes(move |event, _, cx| {
                let consumed = weak
                    .update(cx, |this, cx| this.capture_key(&event.keystroke, cx))
                    .unwrap_or(false);
                if consumed {
                    cx.stop_propagation();
                }
            }),
        ];
        Self {
            search,
            query: String::new(),
            capture: None,
            error: None,
            _subscriptions: subscriptions,
        }
    }

    /// A language chosen later: the shortcuts search keeps the prompt it was
    /// made with until it is given the new one.
    pub(super) fn refresh_placeholder(
        &mut self,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) {
        let search = language::text(cx, "settings.keyboard.search");
        self.search
            .update(cx, |state, cx| state.set_placeholder(search, window, cx));
    }

    /// Leaving the page stops waiting for keys.
    pub(super) fn cancel_capture(&mut self) {
        self.capture = None;
    }
}

/// `cmd-shift-b ctrl-space f` as the platform shows keys (`⌘⇧B ⌃Space F`).
fn display_keys(keys: &str) -> String {
    let os = if cfg!(target_os = "macos") {
        OperatingSystem::Mac
    } else if cfg!(target_os = "windows") {
        OperatingSystem::Windows
    } else {
        OperatingSystem::Linux
    };
    keys.split_whitespace()
        .map(|stroke| {
            Keystroke::parse_with_os(stroke, os)
                .map(|k| k.display(os).to_string())
                .unwrap_or_else(|_| stroke.to_string())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// An action's name in the interface language; the id stays as it is.
fn action_title(row: &ActionRow, cx: &App) -> String {
    language::text_or(cx, &core_keymap::action_text_key(&row.action), &row.label)
}

impl SettingsView {
    /// One keystroke while "Change" waits: Esc cancels, a modifier alone
    /// waits for its key, anything else becomes the new keys. Returns
    /// whether the keystroke was taken.
    fn capture_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        if self.keymap.capture.is_none() {
            return false;
        }
        if keystroke.is_modifier_key() {
            return true;
        }
        if keystroke.key == "escape" && !keystroke.modifiers.modified() {
            self.keymap.capture = None;
            cx.notify();
            return true;
        }
        // `cmd-` names the platform key on every system.
        let stroke = keystroke.unparse(OperatingSystem::Mac);
        let leader = crate::app::leader(cx);
        let live = crate::app::live_keymap(cx);
        if let Some(capture) = self.keymap.capture.as_mut() {
            let keys =
                core_keymap::capture_next(capture.keys.as_deref(), &stroke, leader.as_deref());
            capture.conflict = core_keymap::conflict(
                &capture.action,
                &keys,
                capture.context.as_deref(),
                &live.defaults,
                &live.user,
            );
            capture.keys = Some(keys);
        }
        cx.notify();
        true
    }

    fn start_capture(&mut self, row: &ActionRow, cx: &mut Context<Self>) {
        self.keymap.error = None;
        self.keymap.capture = Some(Capture {
            action: row.action.clone(),
            label: action_title(row, cx),
            context: row.context.clone(),
            keys: None,
            conflict: None,
        });
        cx.notify();
    }

    /// Writes the change into `keymap.json` (created from the template when
    /// missing) and reloads the keymap; a file that can't be parsed is left
    /// alone and the reason shown.
    fn save_keymap_edit(&mut self, action: &str, edit: Edit, cx: &mut Context<Self>) {
        let leader = crate::app::leader(cx);
        let live = crate::app::live_keymap(cx);
        let saved = keymap::edit(
            || crate::app::keymap_template(&leader, cx),
            |text| core_keymap::edit(text, action, &edit, &live.defaults),
        );
        match saved {
            Ok(()) => {
                self.keymap.error = None;
                self.keymap.capture = None;
                cx.emit(SettingsEvent::ReloadKeymap);
            }
            Err(e) => self.keymap.error = Some(e),
        }
        cx.notify();
    }

    pub(super) fn keyboard_section(&self, cx: &mut Context<Self>) -> Div {
        let enabled = vim_keys::enabled(cx);
        let path = keymap::path()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| language::text(cx, "settings.keyboard.no_data_folder"));
        section(
            IconName::Keyboard,
            language::text(cx, "settings.keyboard.section"),
        )
        .child(setting(
            language::text(cx, "settings.keyboard.vim_keys"),
            Some(language::text(cx, "settings.keyboard.vim_hint").into()),
            switch(
                "vim-keys",
                enabled,
                cx.listener(|_, on: &bool, _, cx| vim_keys::set_enabled(*on, cx)),
            ),
        ))
        .child(row(
            language::text(cx, "settings.keyboard.keymap_file"),
            path,
        ))
        .child(
            actions()
                .child(
                    ActionButton::new("settings-reload-keymap")
                        .secondary()
                        .small()
                        .icon(Icon::new(IconName::RefreshCw))
                        .label(language::text(cx, "settings.keyboard.reload_keymap"))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::ReloadKeymap))),
                )
                .child(
                    ActionButton::new("settings-open-keymap")
                        .primary()
                        .small()
                        .icon(Icon::new(IconName::ExternalLink))
                        .label(language::text(cx, "settings.keyboard.open_keymap"))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::OpenKeymap))),
                ),
        )
    }

    /// Every action a shortcut can run, with its keys now: the app's
    /// defaults, and what the user's `keymap.json` changed.
    pub(super) fn shortcuts_section(&self, cx: &mut Context<Self>) -> Div {
        let live = crate::app::live_keymap(cx);
        let rows: Vec<ActionRow> = core_keymap::rows(&live.actions, &live.defaults, &live.user)
            .into_iter()
            .filter(|row| {
                // The English name matches too, in any interface language.
                row.matches(&self.keymap.query)
                    || ActionRow {
                        label: action_title(row, cx),
                        ..row.clone()
                    }
                    .matches(&self.keymap.query)
            })
            .collect();
        let mut body = section_described(
            IconName::Command,
            language::text(cx, "settings.keyboard.shortcuts.section"),
            language::text(cx, "settings.keyboard.shortcuts.note"),
        )
        .child(
            div().pt_2().child(
                ui::field()
                    .child(Icon::new(IconName::Search).small().text_color(ui::faint()))
                    .child(Input::new(&self.keymap.search).appearance(false).small()),
            ),
        );
        if let Some(error) = &self.keymap.error {
            body = body.child(
                v_flex()
                    .pt_2()
                    .child(note(Tone::Danger, error.clone()))
                    .child(
                        actions().mt_2().child(
                            ActionButton::new("shortcuts-open-keymap")
                                .secondary()
                                .small()
                                .label(language::text(cx, "settings.keyboard.open_keymap"))
                                .on_click(
                                    cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::OpenKeymap)),
                                ),
                        ),
                    ),
            );
        }
        // The box that waits for keys opens under the row being changed; a
        // search that hides that row leaves it above the list.
        let capture = self.keymap.capture.as_ref();
        let in_list = capture.is_some_and(|c| rows.iter().any(|row| row.action == c.action));
        if let Some(capture) = capture.filter(|_| !in_list) {
            body = body.child(self.capture_panel(capture, cx));
        }
        if rows.is_empty() {
            return body.child(div().pt_2().child(note(
                Tone::Info,
                language::text(cx, "settings.keyboard.no_match"),
            )));
        }
        let mut list = v_flex().pt_2();
        for row in rows {
            let under = capture.filter(|c| c.action == row.action);
            list = list.child(self.shortcut_row(row, cx));
            if let Some(capture) = under {
                list = list.child(div().px_3().pb_2().child(self.capture_panel(capture, cx)));
            }
        }
        body.child(list)
    }

    fn capture_panel(&self, capture: &Capture, cx: &mut Context<Self>) -> Div {
        let keys = capture.keys.clone();
        let action = capture.action.clone();
        v_flex()
            .debug_selector(|| "shortcut-capture".into())
            .mt_2()
            .p_3()
            .gap_2()
            .rounded_lg()
            .bg(ui::well())
            .child(div().text_sm().text_color(ui::fg()).child(format!(
                "{} {}",
                language::text(cx, "settings.keyboard.shortcuts.press_keys"),
                capture.label
            )))
            .child(
                h_flex().gap_2().items_center().child(match &keys {
                    Some(keys) => ui::kbd(display_keys(keys)).into_any_element(),
                    None => div()
                        .text_xs()
                        .text_color(ui::faint())
                        .child(language::text(cx, "settings.keyboard.shortcuts.waiting"))
                        .into_any_element(),
                }),
            )
            .when_some(capture.conflict.clone(), |panel, conflict| {
                panel.child(note(Tone::Warning, conflict))
            })
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        ui::key_button("shortcut-capture-esc", "esc").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.keymap.capture = None;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(ui::muted())
                            .child(language::text(cx, "settings.keyboard.shortcuts.cancel")),
                    )
                    .child(div().flex_1())
                    .child(
                        ActionButton::new("shortcut-capture-save")
                            .primary()
                            .small()
                            .label(language::text(cx, "settings.keyboard.shortcuts.save"))
                            .disabled(keys.is_none())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(keys) = keys.clone() {
                                    this.save_keymap_edit(&action, Edit::Change(keys), cx);
                                }
                            })),
                    ),
            )
    }

    fn shortcut_row(&self, row: ActionRow, cx: &mut Context<Self>) -> Stateful<Div> {
        let action = row.action.clone();
        let id = move |what: &str| ElementId::Name(format!("shortcut-{what}-{action}").into());
        let capturing = self
            .keymap
            .capture
            .as_ref()
            .is_some_and(|c| c.action == row.action);
        let mut name = row.action.clone();
        if let Some(context) = &row.context {
            name.push_str(&format!(
                " · {} {context}",
                language::text(cx, "settings.keyboard.shortcuts.in_context")
            ));
        }
        let keys = if row.keys.is_empty() {
            vec![
                div()
                    .text_xs()
                    .text_color(ui::faint())
                    .child(language::text(cx, "settings.keyboard.shortcuts.no_keys"))
                    .into_any_element(),
            ]
        } else {
            row.keys
                .iter()
                .map(|key| {
                    let cap = ui::kbd(display_keys(&key.keys));
                    match key.source {
                        Source::Default => cap.into_any_element(),
                        Source::User => cap
                            .border_color(ui::champagne())
                            .text_color(ui::fg())
                            .into_any_element(),
                    }
                })
                .collect()
        };
        let reset_row = row.clone();
        let unbind_row = row.clone();
        let change_row = row.clone();
        let customized = row.customized;
        let bound = !row.keys.is_empty();
        // One line per action: its name (and the id under it), its keys, and
        // its tools as quiet icons; the row lights up under the mouse, and
        // a click anywhere on it (as on the pencil) waits for new keys, edged
        // with the accent while it does.
        h_flex()
            .id(id("row"))
            .debug_selector({
                let action = row.action.clone();
                move || format!("shortcut-row-{action}")
            })
            .px_3()
            .py_2()
            .gap_4()
            .items_center()
            .rounded_lg()
            .border_1()
            .cursor_pointer()
            .on_click(cx.listener({
                let row = row.clone();
                move |this, _, _, cx| this.start_capture(&row, cx)
            }))
            .map(|r| {
                if capturing {
                    r.bg(ui::accent().opacity(0.08))
                        .border_color(ui::accent().opacity(0.45))
                } else {
                    r.border_color(gpui_kit::transparent_black())
                        .hover(|s| s.bg(ui::surface_hover()))
                }
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .text_color(ui::fg())
                                    .child(action_title(&row, cx)),
                            )
                            .when(customized, |r| {
                                r.child(
                                    ui::chip(
                                        language::text(cx, "settings.keyboard.shortcuts.custom"),
                                        ui::accent(),
                                    )
                                    .flex_none(),
                                )
                            }),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(ui::mono())
                            .text_size(ui::code_rems(10.5))
                            .text_color(ui::faint())
                            .child(name),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .max_w(relative(0.45))
                    .flex_wrap()
                    .justify_end()
                    .gap_1()
                    .children(keys),
            )
            .child(
                h_flex()
                    .flex_none()
                    .gap_0p5()
                    .child(
                        ActionButton::new(id("change"))
                            .ghost()
                            .xsmall()
                            .selected(capturing)
                            .icon(Icon::new(IconName::Pencil))
                            .tooltip(language::text(cx, "settings.keyboard.shortcuts.change"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.start_capture(&change_row, cx);
                            })),
                    )
                    .child(
                        ActionButton::new(id("reset"))
                            .debug_selector({
                                let action = row.action.clone();
                                move || format!("shortcut-reset-{action}")
                            })
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(IconName::Undo2))
                            .disabled(!customized)
                            .tooltip(format!(
                                "{}: {}",
                                language::text(cx, "settings.keyboard.shortcuts.reset"),
                                language::text(cx, "settings.keyboard.shortcuts.reset_tooltip")
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.save_keymap_edit(&reset_row.action, Edit::Reset, cx);
                            })),
                    )
                    .child(
                        ActionButton::new(id("unbind"))
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(IconName::Unlink))
                            .disabled(!bound)
                            .tooltip(format!(
                                "{}: {}",
                                language::text(cx, "settings.keyboard.shortcuts.unbind"),
                                language::text(cx, "settings.keyboard.shortcuts.unbind_tooltip")
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.save_keymap_edit(&unbind_row.action, Edit::Unbind, cx);
                            })),
                    ),
            )
    }
}
