//! Read-only information about the conversation that invoked /session.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::json;

use super::SessionView;
use crate::shared::ui;

pub(crate) struct SessionInfoEvent;

type Rows = Vec<(&'static str, String)>;

pub(crate) struct SessionInfoView {
    details: Rows,
    stats: Option<Result<Rows, String>>,
}

impl EventEmitter<SessionInfoEvent> for SessionInfoView {}

impl SessionInfoView {
    pub(crate) fn new(session: &SessionView) -> Self {
        let mut details = vec![
            ("Conversation", session.title()),
            ("Project", session.cwd().display().to_string()),
            ("Backend", session.credential_backend().label()),
        ];
        if let Some(model) = &session.models.current {
            details.push(("Model", format!("{} / {}", model.provider, model.name)));
            details.push(("Reasoning effort", session.models.thinking.clone()));
        }
        Self {
            details,
            stats: None,
        }
    }

    pub(crate) fn load(view: &Entity<Self>, session: &Entity<SessionView>, cx: &mut App) {
        let target = view.downgrade();
        let sent = session.update(cx, |session, cx| {
            if session.process().is_none() {
                return false;
            }
            let conversation = session.conversation();
            session.request(
                json!({"type": "get_session_stats"}),
                cx,
                move |session, result, cx| {
                    let stats = if session.conversation() != conversation {
                        Err("The conversation changed. Reopen Session information.".into())
                    } else {
                        result
                            .map(|data| gentle_core::session_stats::rows(&data))
                            .map_err(|error| format!("{error:#}"))
                    };
                    let _ = target.update(cx, |view, cx| {
                        if view.stats.is_none() {
                            view.stats = Some(stats);
                            cx.notify();
                        }
                    });
                },
            );
            true
        });
        view.update(cx, |view, cx| {
            if !sent {
                view.stats = Some(Err(
                    "The agent is not ready. Try /session again once it starts.".into(),
                ));
                cx.notify();
                return;
            }
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs(15))
                    .await;
                let _ = this.update(cx, |view, cx| {
                    if view.stats.is_none() {
                        view.stats = Some(Err(
                            "The agent did not return statistics. Try /session again.".into(),
                        ));
                        cx.notify();
                    }
                });
            })
            .detach();
        });
    }
}

fn detail_row(label: &'static str, value: &str) -> Div {
    v_flex()
        .gap_0p5()
        .min_w_0()
        .child(ui::section_label(label))
        .child(
            div()
                .min_w_0()
                .text_sm()
                .text_color(ui::fg())
                .child(value.to_owned()),
        )
}

impl Render for SessionInfoView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = v_flex()
            .gap_3()
            .child(ui::section_label("Conversation"))
            .children(self.details.iter().map(|(label, value)| detail_row(label, value)))
            .child(ui::section_label("Session statistics"));
        match &self.stats {
            None => {
                body = body.child(
                    div()
                        .text_sm()
                        .text_color(ui::muted())
                        .child("Loading statistics…"),
                );
            }
            Some(Ok(rows)) if !rows.is_empty() => {
                body = body.children(rows.iter().map(|(label, value)| detail_row(label, value)));
            }
            Some(Ok(_)) => {
                body = body.child(
                    div()
                        .text_sm()
                        .text_color(ui::muted())
                        .child("No statistics reported."),
                );
            }
            Some(Err(error)) => {
                body = body.child(div().text_sm().text_color(ui::danger()).child(error.clone()));
            }
        }
        let (backdrop, panel) = ui::workspace_screen(Some(560.));
        backdrop.occlude().child(ui::pop_in(
            "session-info-screen",
            panel
                .w_full()
                .max_w(rems(560. / 16.))
                .child(
                    ui::screen_header()
                        .child(Icon::new(IconName::Gauge).small().text_color(ui::muted()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(ui::fg())
                                .child("Session information"),
                        )
                        .child(
                            Button::new("session-info-close")
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(IconName::X))
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(SessionInfoEvent))),
                        ),
                )
                .child(
                    div()
                        .id("session-info-body")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p_4()
                        .child(body),
                ),
        ))
    }
}
