//! Remote access: this machine as a host (on or off, where it listens and
//! the address other machines reach it by), its pairing code and its paired
//! devices. Listening, pairing and revoking are `features::remote`'s.

use gentle_core::remote_host::{RemoteHost, parse_listen, parse_port, parse_reach};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Icon, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::SettingsView;
use super::layout::{control, section};
use crate::features::remote;
use crate::shared::{qr, ui};

/// The fields a person types into, in the order shown.
#[derive(Clone, Copy)]
enum Field {
    Address,
    Port,
    Reach,
}

impl Field {
    const ALL: [Field; 3] = [Field::Address, Field::Port, Field::Reach];

    /// Its place in [`Self::ALL`], and in [`RemoteUi`]'s arrays.
    fn index(self) -> usize {
        match self {
            Field::Address => 0,
            Field::Port => 1,
            Field::Reach => 2,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Field::Address => "Listen on",
            Field::Port => "Port",
            Field::Reach => "Reached at",
        }
    }

    fn text(self, setting: &RemoteHost) -> String {
        match self {
            Field::Address => setting.listen.to_string(),
            Field::Port => setting.port.to_string(),
            Field::Reach => setting.reach.clone(),
        }
    }

    /// `setting` with this field set to `text`, or why `text` is refused.
    fn apply(self, setting: RemoteHost, text: &str) -> Result<RemoteHost, &'static str> {
        Ok(match self {
            Field::Address => RemoteHost {
                listen: parse_listen(text)?,
                ..setting
            },
            Field::Port => RemoteHost {
                port: parse_port(text)?,
                ..setting
            },
            Field::Reach => RemoteHost {
                reach: parse_reach(text)?,
                ..setting
            },
        })
    }
}

pub(super) struct RemoteUi {
    /// One input per [`Field`], in its order.
    inputs: [Entity<InputState>; Field::ALL.len()],
    /// Why the text in each field was refused; the setting kept its value.
    refused: [Option<&'static str>; Field::ALL.len()],
    _inputs: Vec<Subscription>,
}

impl RemoteUi {
    pub(super) fn new(window: &mut Window, cx: &mut Context<SettingsView>) -> Self {
        let setting = remote::get(cx).map(|remote| remote.setting().clone());
        let inputs = Field::ALL.map(|field| {
            let text = setting.as_ref().map(|s| field.text(s)).unwrap_or_default();
            cx.new(|cx| {
                let mut state = InputState::new(window, cx);
                state.set_value(text, window, cx);
                state
            })
        });
        let subscriptions = Field::ALL
            .iter()
            .zip(&inputs)
            .map(|(field, input)| {
                let field = *field;
                cx.subscribe(input, move |this, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        this.apply_remote_field(field, cx);
                    }
                })
            })
            .collect();
        Self {
            inputs,
            refused: [None; Field::ALL.len()],
            _inputs: subscriptions,
        }
    }
}

impl SettingsView {
    /// Open on Remote access (the title bar's Host chip).
    pub(crate) fn show_remote_access(&mut self, cx: &mut Context<Self>) {
        self.navigate_to(super::navigation::SettingsPage::RemoteAccess, cx);
    }

    /// Take what was typed in `field`: a valid value is saved and applied,
    /// an invalid one is refused with the reason and changes nothing.
    fn apply_remote_field(&mut self, field: Field, cx: &mut Context<Self>) {
        let Some(setting) = remote::get(cx).map(|remote| remote.setting().clone()) else {
            return;
        };
        let text = self.remote.inputs[field.index()]
            .read(cx)
            .value()
            .to_string();
        let applied = field.apply(setting, &text);
        self.remote.refused[field.index()] = applied.as_ref().err().copied();
        if let Ok(setting) = applied {
            remote::set(setting, cx);
        }
        cx.notify();
    }

    pub(super) fn remote_host_section(&self, cx: &mut Context<Self>) -> Div {
        let Some(state) = remote::get(cx) else {
            return section(IconName::Server, "This machine").child(
                div()
                    .text_xs()
                    .text_color(ui::muted())
                    .child("Remote access isn't available in this window."),
            );
        };
        let setting = state.setting().clone();
        let listening = state.listening();
        let error = state.error().map(str::to_string);
        let unsaved = state.save_error().map(|error| {
            status_line(
                IconName::CircleAlert,
                ui::danger(),
                format!("Applies until the app closes, but couldn't be saved: {error}"),
            )
        });
        // Switching on with no address to be reached at is refused under
        // that field, as a typed value is.
        let switch = cx.listener(|this, index: &usize, _, cx| {
            if let Some(setting) = remote::get(cx).map(|remote| remote.setting().clone()) {
                match setting.switched(*index == 1) {
                    Ok(setting) => {
                        // A refusal from an earlier On no longer applies.
                        this.remote.refused[Field::Reach.index()] = None;
                        remote::set(setting, cx)
                    }
                    Err(reason) => this.remote.refused[Field::Reach.index()] = Some(reason),
                }
            }
            cx.notify();
        });
        let status = match (listening, error) {
            (Some(address), _) => Some(status_line(
                IconName::CircleCheck,
                ui::success(),
                format!("Listening on {address}. Paired devices can connect."),
            )),
            (None, Some(error)) => Some(status_line(
                IconName::CircleAlert,
                ui::danger(),
                format!("Not listening: {error}"),
            )),
            (None, None) => None,
        };
        section(IconName::Server, "This machine")
            .child(control(
                "Host",
                false,
                ui::segmented(
                    "remote-host",
                    &["Off", "On"],
                    Some(usize::from(setting.enabled)),
                    switch,
                ),
            ))
            .children(unsaved)
            .children(status)
            .children(Field::ALL.map(|field| self.remote_field(field)))
            .child(div().pt_2().text_xs().text_color(ui::faint()).child(
                "Press Enter to apply a change. Other machines dial the Reached at \
                 address, which goes into the pairing link: a listen address such as \
                 0.0.0.0 isn't one they can reach. Any address that reaches this machine \
                 works: on your local network, over a VPN, or a host name.",
            ))
    }

    fn remote_field(&self, field: Field) -> Div {
        let refused = self.remote.refused[field.index()];
        control(
            field.label(),
            false,
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    ui::field().w_full().h(rems(30. / 16.)).child(
                        Input::new(&self.remote.inputs[field.index()])
                            .appearance(false)
                            .small(),
                    ),
                )
                .children(
                    refused.map(|reason| div().text_xs().text_color(ui::danger()).child(reason)),
                ),
        )
    }

    pub(super) fn remote_pairing_section(&self, cx: &mut Context<Self>) -> Div {
        let section = section(IconName::Link, "Pair a device");
        let Some(state) = remote::get(cx).filter(|remote| remote.listening().is_some()) else {
            return section.child(
                div()
                    .text_xs()
                    .text_color(ui::muted())
                    .child("Switch this machine on as a host to pair a device."),
            );
        };
        let shown = state.pairing();
        let code: AnyElement = match shown {
            None => div().into_any_element(),
            Some(Err(error)) => {
                status_line(IconName::CircleAlert, ui::danger(), error.clone()).into_any_element()
            }
            Some(Ok(pairing)) => {
                let link = pairing.link.clone();
                h_flex()
                    .pt_3()
                    .gap_4()
                    .flex_wrap()
                    .items_start()
                    .child(qr::view(pairing.qr.clone(), rems(184. / 16.)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(rems(200. / 16.))
                            .gap_2()
                            .child(div().text_xs().text_color(ui::muted()).child(
                                "Scan the code on the other device, or open the link there.",
                            ))
                            .child(
                                div()
                                    .id("remote-pairing-link")
                                    .p_2()
                                    .rounded_md()
                                    .bg(ui::well())
                                    .text_size(ui::code_rems(12.))
                                    .font_family(ui::mono())
                                    .text_color(ui::fg())
                                    .child(link.clone()),
                            )
                            .child(
                                h_flex().child(
                                    Button::new("remote-copy-link")
                                        .ghost()
                                        .small()
                                        .icon(Icon::new(IconName::Copy))
                                        .label("Copy link")
                                        .on_click(move |_, window, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                link.clone(),
                                            ));
                                            window.push_notification(
                                                Notification::success("Copied to the clipboard."),
                                                cx,
                                            );
                                        }),
                                ),
                            )
                            .child(div().text_xs().text_color(ui::faint()).child(format!(
                                "Valid for {} minutes and works once. A new code replaces \
                                 this one.",
                                pi_rpc::remote::CODE_LIFETIME.as_secs() / 60
                            ))),
                    )
                    .into_any_element()
            }
        };
        section
            .child(
                h_flex().child(
                    Button::new("remote-new-code")
                        .ghost()
                        .small()
                        .icon(Icon::new(IconName::Link))
                        .label(if matches!(shown, Some(Ok(_))) {
                            "New code"
                        } else {
                            "Create a pairing code"
                        })
                        .on_click(|_, _, cx| remote::new_pairing(cx)),
                ),
            )
            .child(code)
    }

    pub(super) fn remote_devices_section(&self, cx: &mut Context<Self>) -> Div {
        let section = section(IconName::Smartphone, "Paired devices");
        let Some(state) = remote::get(cx) else {
            return section;
        };
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        let rows = state.devices().iter().enumerate().map(|(ix, device)| {
            let key = device.key.clone();
            let short: String = device.key.chars().take(12).collect();
            let added = gentle_core::sessions::relative_time(now_ms, device.added as i64 * 1000);
            h_flex()
                .py_1()
                .gap_2()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_sm()
                                .text_color(ui::fg())
                                .child(device.name.clone()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(ui::faint())
                                .child(format!("Added {added} · key {short}…")),
                        ),
                )
                .child(
                    Button::new(("remote-revoke", ix))
                        .ghost()
                        .xsmall()
                        .icon(Icon::new(IconName::Unlink))
                        .label("Revoke")
                        .tooltip("Remove this device; it can't connect until it pairs again")
                        .on_click(move |_, _, cx| remote::revoke(&key, cx)),
                )
        });
        section
            .children(
                state
                    .devices_error()
                    .map(|error| status_line(IconName::CircleAlert, ui::danger(), error.into())),
            )
            .when(state.devices().is_empty(), |section| {
                section.child(
                    div()
                        .text_xs()
                        .text_color(ui::muted())
                        .child("No devices yet. A device that pairs shows here."),
                )
            })
            .children(rows)
    }
}

/// A status line under a control: an icon and wrapping text in `color`.
fn status_line(icon: IconName, color: Hsla, text: String) -> Div {
    h_flex()
        .pt_2()
        .gap_2()
        .items_start()
        .text_xs()
        .text_color(color)
        .child(Icon::new(icon).xsmall().flex_none())
        .child(div().flex_1().min_w_0().child(text))
}
