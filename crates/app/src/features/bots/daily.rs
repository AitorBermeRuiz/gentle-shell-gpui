//! The selected bot's one daily rule; its server keeps it and runs it.

use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use super::{BotsView, machine};
use crate::features::remote;
use crate::shared::{button::ActionButton, language, ui};

#[derive(Default)]
pub(super) struct Panel {
    bot: Option<String>,
    /// The editor, and the rule text it was filled with.
    editor: Option<(Option<String>, Entity<TextareaState>)>,
    send_error: Option<&'static str>,
}

/// Read the rule (`set` is `None`), save `Some(text)` or turn it off.
fn request(view: &mut BotsView, set: Option<Option<String>>, cx: &mut Context<BotsView>) {
    let Some(bot) = view.selected.clone() else {
        return;
    };
    let set = set.as_ref().map(Option::as_deref);
    view.daily.send_error = remote::request_bot_daily(&view.target, &bot, set, cx).err();
    cx.notify();
}

fn label(tag: &'static str, key: &'static str, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(ui::muted())
        .whitespace_normal()
        .debug_selector(move || format!("bot-daily-{tag}"))
        .child(language::text(cx, key))
}

pub(super) fn render(
    view: &mut BotsView,
    bot: &str,
    window: &mut Window,
    cx: &mut Context<BotsView>,
) -> Option<Div> {
    // Peers without the API show nothing here, as before.
    if !machine(&view.target, cx).is_some_and(|m| m.daily_online()) {
        return None;
    }
    if view.daily.bot.as_deref() != Some(bot) {
        view.daily = Panel {
            bot: Some(bot.to_owned()),
            ..Panel::default()
        };
        let weak = cx.entity().downgrade();
        let bot = bot.to_owned();
        cx.defer(move |cx| {
            let _ = weak.update(cx, |view, cx| {
                if view.selected.as_deref() == Some(bot.as_str()) {
                    request(view, None, cx);
                }
            });
        });
    }
    let state = machine(&view.target, cx)?.bot_daily(bot);
    let pending = state.is_some_and(|state| state.is_pending());
    let refused = state.and_then(|state| state.refused.clone());
    let rule = state.and_then(|state| state.rule.clone());
    let mut section = v_flex()
        .min_w_0()
        .gap_2()
        .child(ui::section_label(language::text(cx, "bots.daily.title")))
        .child(label("hint", "bots.daily.hint", cx));
    let error = refused
        .map(|why| language::text(cx, "bots.daily.refused").replace("{}", &why))
        .or_else(|| view.daily.send_error.map(|key| language::text(cx, key)))
        .map(|message| {
            div()
                .text_color(ui::warning())
                .whitespace_normal()
                .debug_selector(|| "bot-daily-error".into())
                .child(message)
        });
    let Some(rule) = rule else {
        let loading = pending.then(|| label("loading", "bots.daily.loading", cx));
        return Some(section.children(loading).children(error));
    };
    let text = rule.map(|rule| rule.text);
    if view
        .daily
        .editor
        .as_ref()
        .is_none_or(|(from, _)| *from != text)
    {
        let editor = cx.new(|cx| {
            let field = TextareaState::new(window, cx)
                .auto_grow(2, 4)
                .placeholder(language::text(cx, "bots.daily.placeholder"));
            match &text {
                Some(text) => field.default_value(text.clone()),
                None => field,
            }
        });
        view.daily.editor = Some((text.clone(), editor));
    }
    let editor = &view.daily.editor.as_ref().unwrap().1;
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
                .debug_selector(|| "bot-daily-editor".into())
                .child(Textarea::new(editor).appearance(false)),
        )
        .children(pending.then(|| label("pending", "bots.assignments.pending", cx)))
        .children(error);
    let save = ActionButton::new("bot-daily-save")
        .primary()
        .small()
        .label(language::text(cx, "bots.daily.save"))
        .disabled(pending)
        .debug_selector(|| "bot-daily-save".into())
        .on_click(cx.listener(|view, _, _, cx| {
            if let Some((_, editor)) = &view.daily.editor {
                let text = editor.read(cx).value().to_string();
                request(view, Some(Some(text)), cx);
            }
        }));
    let turn_off = text.is_some().then(|| {
        ActionButton::new("bot-daily-turn-off")
            .secondary()
            .small()
            .label(language::text(cx, "bots.daily.turn_off"))
            .disabled(pending)
            .debug_selector(|| "bot-daily-turn-off".into())
            .on_click(cx.listener(|view, _, _, cx| request(view, Some(None), cx)))
    });
    Some(section.child(h_flex().flex_wrap().gap_1().child(save).children(turn_off)))
}
