//! A bot's daily work in its sheet: what it does each day, the plain
//! sentence of when that runs, Save and Turn off. Its server keeps the rule
//! and runs it.

use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use super::settings::BotSheet;
use crate::features::remote;
use crate::shared::{button::ActionButton, language, ui};

impl BotSheet {
    /// Read the rule (`set` is `None`), save `Some(text)` or turn it off.
    pub(super) fn request(&mut self, set: Option<Option<String>>, cx: &mut Context<Self>) {
        let set = set.as_ref().map(Option::as_deref);
        self.send_error = remote::request_bot_daily(&self.target, &self.bot, set, cx).err();
        cx.notify();
    }

    pub(super) fn save(&mut self, cx: &mut Context<Self>) {
        if self.pending(cx) {
            return;
        }
        if let Some((_, editor)) = &self.editor {
            let text = editor.read(cx).value().to_string();
            self.request(Some(Some(text)), cx);
        }
    }

    pub(super) fn turn_off(&mut self, cx: &mut Context<Self>) {
        if !self.pending(cx) && self.daily_text(cx).is_some() {
            self.request(Some(None), cx);
        }
    }

    pub(super) fn pending(&self, cx: &App) -> bool {
        super::machine(&self.target, cx)
            .and_then(|m| m.bot_daily(&self.bot))
            .is_some_and(|daily| daily.is_pending())
    }

    /// The daily work's text while it is on, once read.
    pub(super) fn daily_text(&self, cx: &App) -> Option<String> {
        super::machine(&self.target, cx)?
            .bot_daily(&self.bot)?
            .rule
            .clone()?
            .map(|rule| rule.text)
    }

    /// The daily work's part: what it does each day, when it runs, and Save
    /// and Turn off; `None` where the machine has no daily work.
    pub(super) fn daily(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(Div, Div)> {
        let machine = super::machine(&self.target, cx).filter(|m| m.daily_online())?;
        let state = machine.bot_daily(&self.bot);
        let pending = state.is_some_and(|state| state.is_pending());
        let refused = state.and_then(|state| state.refused.clone());
        let rule = state.and_then(|state| state.rule.clone());
        let label = |tag: &'static str, key: &'static str, cx: &App| {
            div()
                .text_xs()
                .text_color(ui::muted())
                .whitespace_normal()
                .debug_selector(move || format!("bot-daily-{tag}"))
                .child(language::text(cx, key))
        };
        let mut section = v_flex()
            .min_w_0()
            .gap_1()
            .pt_2()
            .child(ui::section_label(language::text(cx, "bots.daily.title")))
            .child(label("hint", "bots.daily.hint", cx));
        let error = refused
            .map(|why| language::text(cx, "bots.daily.refused").replace("{}", &why))
            .or_else(|| self.send_error.map(|key| language::text(cx, key)))
            .map(|message| {
                div()
                    .text_xs()
                    .text_color(ui::warning())
                    .whitespace_normal()
                    .debug_selector(|| "bot-daily-error".into())
                    .child(message)
            });
        let Some(rule) = rule else {
            let loading = pending.then(|| label("loading", "bots.daily.loading", cx));
            return Some((section.children(loading).children(error), h_flex()));
        };
        let text = rule.map(|rule| rule.text);
        if self.editor.as_ref().is_none_or(|(from, _)| *from != text) {
            let editor = cx.new(|cx| {
                let field = TextareaState::new(window, cx)
                    .auto_grow(2, 5)
                    .placeholder(language::text(cx, "bots.daily.placeholder"));
                match &text {
                    Some(text) => field.default_value(text.clone()),
                    None => field,
                }
            });
            // The first editor takes the keyboard, and one refilled after a
            // change keeps it, or takes it from Turn off, which goes.
            let had = self.off_focus.is_focused(window)
                || self.editor.as_ref().is_some_and(|(_, old)| {
                    old.read(cx).focus_handle(cx).contains_focused(window, cx)
                });
            if self.editor.is_none() || had {
                editor.update(cx, |input, cx| input.focus(window, cx));
            }
            self._subscription = Some(cx.subscribe(&editor, |_, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    cx.notify();
                }
            }));
            self.editor = Some((text.clone(), editor));
        }
        let editor = &self.editor.as_ref().unwrap().1;
        section = section
            .child(if text.is_some() {
                label("on", "bots.daily.on", cx)
            } else {
                label("none", "bots.daily.off", cx)
            })
            .child(
                div()
                    .rounded_lg()
                    .bg(ui::well())
                    .border_1()
                    .border_color(ui::input())
                    .debug_selector(|| "bot-daily-editor".into())
                    .child(Textarea::new(editor).appearance(false)),
            )
            .children(pending.then(|| label("pending", "bots.assignments.pending", cx)))
            .children(error);
        let ring = |focus: &FocusHandle| {
            div()
                .flex_none()
                .track_focus(focus)
                .rounded_lg()
                .border_1()
                .border_color(transparent_black())
                .focus_visible(|s| s.border_color(ui::petal()))
        };
        let turn_off = text.is_some().then(|| {
            ring(&self.off_focus).child(
                ActionButton::new("bot-daily-turn-off")
                    .secondary()
                    .small()
                    .label(language::text(cx, "bots.daily.turn_off"))
                    .disabled(pending)
                    .debug_selector(|| "bot-daily-turn-off".into())
                    .on_click(cx.listener(|this, _, _, cx| this.turn_off(cx))),
            )
        });
        let empty = editor.read(cx).value().trim().is_empty();
        let save = ring(&self.save_focus).child(
            ActionButton::new("bot-daily-save")
                .primary()
                .small()
                .label(language::text(cx, "bots.daily.save"))
                .disabled(pending || empty)
                .loading(pending)
                .debug_selector(|| "bot-daily-save".into())
                .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
        );
        Some((section, h_flex().gap_2().children(turn_off).child(save)))
    }
}
