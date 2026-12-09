//! Desktop navigation and manual intake for the owning server's private bots.

mod assignments;
mod daily;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::*;
use pi_rpc::remote::relay::BotSpec;

use crate::features::remote::{self, BotCreateError, Machine, MachineState};
use crate::shared::{button::ActionButton, language, ui, ui::ScrollArea as _};

pub(crate) fn machine<'a>(target: &str, cx: &'a App) -> Option<&'a Machine> {
    remote::get(cx)?
        .machines()
        .iter()
        .find(|m| m.saved.fingerprint == target)
}

struct Draft {
    name: Entity<InputState>,
    cwd: Entity<InputState>,
    instructions: Entity<TextareaState>,
    saving: bool,
    error: Option<BotCreateError>,
}

pub(crate) struct BotsView {
    target: String,
    selected: Option<String>,
    draft: Option<Draft>,
    assignments: assignments::Panel,
    daily: daily::Panel,
}

pub(crate) enum Event {
    Close,
    OpenSession(remote::SessionRef),
}
impl EventEmitter<Event> for BotsView {}

impl BotsView {
    pub(crate) fn new(target: String, selected: Option<String>) -> Self {
        Self {
            target,
            selected,
            draft: None,
            assignments: assignments::Panel::default(),
            daily: daily::Panel::default(),
        }
    }

    fn new_bot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = cx.new(|cx| InputState::new(window, cx));
        name.update(cx, |input, cx| input.focus(window, cx));
        self.draft = Some(Draft {
            name,
            cwd: cx.new(|cx| InputState::new(window, cx)),
            instructions: cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 5)),
            saving: false,
            error: None,
        });
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = &mut self.draft else { return };
        if draft.saving || matches!(draft.error, Some(BotCreateError::Unconfirmed)) {
            return;
        }
        let spec = BotSpec {
            name: draft.name.read(cx).value().to_string(),
            cwd: draft.cwd.read(cx).value().to_string(),
            instructions: draft.instructions.read(cx).value().to_string(),
        };
        match remote::create_bot(&self.target, &spec, cx) {
            Err(error) => draft.error = Some(error),
            Ok(reply) => {
                draft.error = None;
                draft.saving = true;
                cx.spawn(async move |view, cx| {
                    let outcome = reply
                        .recv()
                        .await
                        .unwrap_or(Err(BotCreateError::Unconfirmed));
                    let _ = view.update(cx, |this, cx| {
                        match outcome {
                            Ok(id) => {
                                this.selected = Some(id);
                                this.draft = None;
                            }
                            Err(error) => {
                                if let Some(draft) = &mut this.draft {
                                    draft.saving = false;
                                    draft.error = Some(error);
                                }
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }
}

impl Render for BotsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let machine = machine(&self.target, cx);
        let title = match machine {
            Some(m) if !m.saved.is_this_machine() => {
                language::text(cx, "bots.on_machine").replace("{}", &m.saved.name)
            }
            Some(_) => language::text(cx, "bots.on_machine")
                .replace("{}", &language::text(cx, "settings.remote.this_machine")),
            None => language::text(cx, "bots.title"),
        };
        let online = machine.is_some_and(Machine::bots_online);
        let listed = machine.and_then(|m| m.bots.listed.as_ref());
        let status = match machine {
            Some(m) if m.state == MachineState::Connecting => {
                Some(language::text(cx, "bots.connecting"))
            }
            Some(m) if m.state != MachineState::Connected => {
                Some(language::text(cx, "bots.offline"))
            }
            Some(_) if !online => Some(language::text(cx, "bots.unavailable")),
            Some(m) if m.bots.list_failed => Some(language::text(cx, "bots.list_failed")),
            Some(_) if listed.is_none() => Some(language::text(cx, "bots.loading")),
            _ if machine.is_none() => Some(language::text(cx, "bots.unavailable")),
            _ => None,
        };
        let mut body = v_flex()
            .id("bots-body")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .scroll_y()
            .p_4()
            .gap_3();
        if let Some(status) = status {
            body = body.child(div().text_sm().text_color(ui::muted()).child(status));
        }
        let (back, panel) = ui::workspace_screen(None);
        let back_button =
            (self.selected.is_some() || self.draft.as_ref().is_some_and(|d| !d.saving)).then(
                || {
                    ActionButton::new("bots-back")
                        .ghost()
                        .small()
                        .icon(Icon::new(IconName::ArrowLeft))
                        .tooltip(language::text(
                            cx,
                            if self.assignments.reply_open() {
                                "bots.replies.back"
                            } else {
                                "bots.back"
                            },
                        ))
                        .debug_selector(|| "bots-back".into())
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.assignments.close_reply() {
                                cx.notify();
                                return;
                            }
                            if this.draft.as_ref().is_some_and(|d| {
                                matches!(d.error, Some(BotCreateError::Unconfirmed))
                            }) {
                                remote::refresh_bots(&this.target, cx);
                            }
                            this.draft = None;
                            this.selected = None;
                            this.assignments = assignments::Panel::default();
                            this.daily = daily::Panel::default();
                            cx.notify();
                        }))
                },
            );
        let header_tip = SharedString::from(title.clone());
        let header = ui::screen_header()
            .flex_none()
            .children(back_button)
            .child(
                div()
                    .id("bots-title")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(header_tip.clone())
                            .build(window, cx)
                    })
                    .child(title),
            )
            .child(
                ActionButton::new("bots-close")
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::X))
                    .tooltip(language::text(cx, "bots.close"))
                    .debug_selector(|| "bots-close".into())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Close))),
            );
        let mut assignment_actions = None;
        let action = if let Some(draft) = &self.draft {
            body = body
                .child(ui::section_label(language::text(cx, "bots.new")))
                .child(language::text(cx, "bots.name"))
                .child(
                    ui::field()
                        .debug_selector(|| "bots-name".into())
                        .child(Input::new(&draft.name).appearance(false)),
                )
                .child(language::text(cx, "bots.cwd"))
                .child(
                    ui::field()
                        .debug_selector(|| "bots-cwd".into())
                        .child(Input::new(&draft.cwd).appearance(false)),
                )
                .child(language::text(cx, "bots.instructions"))
                .child(
                    div()
                        .rounded_lg()
                        .bg(ui::well())
                        .debug_selector(|| "bots-instructions".into())
                        .child(Textarea::new(&draft.instructions).appearance(false)),
                );
            let unconfirmed = matches!(draft.error, Some(BotCreateError::Unconfirmed));
            if let Some(error) = &draft.error {
                let message = match error {
                    BotCreateError::Unavailable => language::text(cx, "bots.unavailable"),
                    BotCreateError::Busy => language::text(cx, "bots.busy"),
                    BotCreateError::NotSent => language::text(cx, "bots.not_sent"),
                    BotCreateError::Rejected(why) => {
                        language::text(cx, "bots.create_failed").replace("{}", why)
                    }
                    BotCreateError::Unconfirmed => language::text(cx, "bots.unconfirmed"),
                };
                body = body.child(
                    div()
                        .text_color(ui::warning())
                        .child(message)
                        .debug_selector(move || {
                            if unconfirmed {
                                "bots-create-unconfirmed"
                            } else {
                                "bots-create-error"
                            }
                            .into()
                        }),
                );
            }
            (!unconfirmed).then(|| {
                ActionButton::new("bots-save")
                    .primary()
                    .small()
                    .label(language::text(cx, "bots.create"))
                    .loading(draft.saving)
                    .disabled(!online || listed.is_none())
                    .debug_selector(|| "bots-save".into())
                    .on_click(cx.listener(|this, _, _, cx| this.save(cx)))
            })
        } else if let Some(id) = &self.selected {
            if let Some(bot) = listed.and_then(|bots| bots.iter().find(|bot| &bot.id == id)) {
                let selector = format!("bot-details-{}-{id}", self.target);
                let (id, name, cwd, instructions) = (
                    id.clone(),
                    bot.spec.name.clone(),
                    bot.spec.cwd.clone(),
                    bot.spec.instructions.clone(),
                );
                let (intake, actions) = assignments::render(self, &id, window, cx);
                assignment_actions = actions;
                let daily = (!self.assignments.reply_open())
                    .then(|| daily::render(self, &id, window, cx))
                    .flatten();
                body = body.child(
                    v_flex()
                        .min_w_0()
                        .gap_2()
                        .debug_selector(move || selector)
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(name),
                        )
                        .child(intake)
                        .children(daily)
                        .child(ui::section_label(language::text(cx, "bots.cwd")))
                        .child(div().child(cwd))
                        .child(ui::section_label(language::text(cx, "bots.instructions")))
                        .child(div().whitespace_normal().child(instructions)),
                );
            } else if listed.is_some() {
                body = body.child(language::text(cx, "bots.not_found"));
            }
            None
        } else {
            if let Some(list) = listed {
                if list.is_empty() {
                    body = body.child(language::text(cx, "bots.empty"));
                }
                for bot in list {
                    let id = bot.id.clone();
                    body = body.child(
                        ui::option_row(SharedString::from(id.clone()), false)
                            .child(div().min_w_0().truncate().child(bot.spec.name.clone()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selected = Some(id.clone());
                                cx.notify();
                            })),
                    );
                }
            }
            if online && machine.is_some_and(|m| m.bots.list_failed) {
                Some(
                    ActionButton::new("bots-reload")
                        .secondary()
                        .small()
                        .label(language::text(cx, "bots.reload"))
                        .on_click(
                            cx.listener(|this, _, _, cx| remote::refresh_bots(&this.target, cx)),
                        ),
                )
            } else {
                (online && listed.is_some()).then(|| {
                    ActionButton::new("bots-new")
                        .primary()
                        .small()
                        .label(language::text(cx, "bots.new"))
                        .debug_selector(|| "bots-new".into())
                        .on_click(cx.listener(|this, _, window, cx| this.new_bot(window, cx)))
                })
            }
        };
        let footer = action
            .map(IntoElement::into_any_element)
            .or(assignment_actions)
            .map(|action| {
                h_flex()
                    .flex_none()
                    .justify_end()
                    .px_4()
                    .py_2()
                    .border_t_1()
                    .border_color(ui::border())
                    .child(action)
            });
        let selector = format!("bots-screen-{}", self.target);
        back.occlude().child(
            panel
                .debug_selector(move || selector)
                .max_w(rems(560. / 16.))
                .max_h(rems(580. / 16.))
                .text_sm()
                .text_color(ui::fg())
                .child(header)
                .child(body)
                .children(footer),
        )
    }
}
