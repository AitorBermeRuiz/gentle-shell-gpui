//! The app's own action button, so actions don't look like the stock kit's:
//! a primary on an accent gradient with a soft glow, a secondary on a raised
//! surface whose hairline edge and icon pick up the accent, both rounded the
//! same and the same height. `ghost()` asks for the secondary look; a
//! button that should stay bare (screen header icons) keeps the kit's.
//!
//! It follows the kit's builder names (`primary`, `ghost`, `small`,
//! `xsmall`, `icon`, `label`, `tooltip`, `disabled`, `loading`, `on_click`)
//! and is `Selectable`, so it can open a popover.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Icon, Selectable, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{themes, ui};

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Variant {
    Primary,
    Secondary,
}

#[derive(IntoElement)]
pub struct ActionButton {
    id: ElementId,
    variant: Variant,
    xsmall: bool,
    full_width: bool,
    caret: bool,
    muted: bool,
    selected: bool,
    disabled: bool,
    loading: bool,
    icon: Option<Icon>,
    label: Option<SharedString>,
    tooltip: Option<SharedString>,
    on_click: Option<OnClick>,
}

impl ActionButton {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            variant: Variant::Secondary,
            xsmall: false,
            full_width: false,
            caret: false,
            muted: false,
            selected: false,
            disabled: false,
            loading: false,
            icon: None,
            label: None,
            tooltip: None,
            on_click: None,
        }
    }

    /// The group's main action: accent gradient, glow.
    pub fn primary(mut self) -> Self {
        self.variant = Variant::Primary;
        self
    }

    /// A secondary action (the default look).
    pub fn ghost(mut self) -> Self {
        self.variant = Variant::Secondary;
        self
    }

    /// The regular height (32 px).
    pub fn small(mut self) -> Self {
        self.xsmall = false;
        self
    }

    /// The compact height (26 px), for rows and steppers.
    pub fn xsmall(mut self) -> Self {
        self.xsmall = true;
        self
    }

    /// Fill the width it's given, the label at the start (a select's
    /// trigger).
    pub fn w_full(mut self) -> Self {
        self.full_width = true;
        self
    }

    /// A chevron at the end: it opens a list.
    pub fn dropdown_caret(mut self, caret: bool) -> Self {
        self.caret = caret;
        self
    }

    /// Draw the label muted (a placeholder value, like "Default").
    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Working: a spinner takes the icon's place and clicks wait.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl Selectable for ActionButton {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }
}

impl RenderOnce for ActionButton {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let accent = ui::accent();
        let accent_active = ui::petal_active();
        let on_accent = themes::palette(|p| p.on_accent);
        let primary = self.variant == Variant::Primary;
        let height = if self.xsmall { 26. } else { 32. };
        let icon_only = self.label.is_none() && !self.caret;
        let interactive = !self.disabled && !self.loading;
        let icon_color = if primary { on_accent } else { accent };
        let text_color = match (primary, self.muted) {
            (true, _) => on_accent,
            (false, true) => ui::muted(),
            (false, false) => ui::fg(),
        };
        let tooltip = self.tooltip.clone();
        let on_click = self.on_click.clone();

        h_flex()
            .id(self.id)
            .h(rems(height / 16.))
            .flex_none()
            .items_center()
            .gap_1p5()
            .rounded_lg()
            .border_1()
            .whitespace_nowrap()
            .font_weight(FontWeight::MEDIUM)
            .map(|d| {
                if self.xsmall {
                    d.text_xs()
                } else {
                    d.text_sm()
                }
            })
            .map(|d| {
                if icon_only {
                    d.w(rems(height / 16.)).justify_center()
                } else {
                    d.px(rems(if self.xsmall { 10. } else { 14. } / 16.))
                }
            })
            .when(self.full_width, |d| d.w_full().justify_between())
            .when(!self.full_width && !icon_only, |d| d.justify_center())
            .map(|d| {
                if primary {
                    d.bg(linear_gradient(
                        180.,
                        linear_color_stop(accent_active, 0.),
                        linear_color_stop(accent, 1.),
                    ))
                    .border_color(accent_active.opacity(0.7))
                    .text_color(text_color)
                    .shadow(vec![
                        BoxShadow {
                            color: accent.opacity(0.28),
                            offset: point(px(0.), px(2.)),
                            blur_radius: px(10.),
                            spread_radius: px(0.),
                            inset: false,
                        },
                        BoxShadow {
                            color: ui::backdrop().opacity(0.2),
                            offset: point(px(0.), px(1.)),
                            blur_radius: px(2.),
                            spread_radius: px(0.),
                            inset: false,
                        },
                    ])
                } else {
                    d.bg(if self.selected {
                        accent.opacity(0.14)
                    } else {
                        ui::surface()
                    })
                    .border_color(if self.selected {
                        accent.opacity(0.55)
                    } else {
                        ui::border_strong().opacity(0.8)
                    })
                    .text_color(text_color)
                    .shadow(vec![BoxShadow {
                        color: ui::backdrop().opacity(0.14),
                        offset: point(px(0.), px(1.)),
                        blur_radius: px(2.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                }
            })
            .when(interactive, |d| {
                d.cursor_pointer()
                    .map(|d| {
                        if primary {
                            d.hover(|s| s.bg(accent_active))
                        } else {
                            d.hover(|s| s.bg(ui::surface_hover()).border_color(accent.opacity(0.5)))
                        }
                    })
                    .active(|s| s.opacity(0.85))
                    .when_some(on_click, |d, handler| {
                        d.on_click(move |event, window, cx| handler(event, window, cx))
                    })
            })
            .when(self.disabled, |d| d.opacity(0.45))
            .when_some(tooltip, |d, text| {
                d.tooltip(move |window, cx| ui::tooltip(text.clone()).build(window, cx))
            })
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .items_center()
                    .map(|d| {
                        if self.loading {
                            d.child(Spinner::new().xsmall().color(icon_color))
                        } else {
                            d.when_some(self.icon, |d, icon| {
                                d.child(icon.xsmall().text_color(icon_color))
                            })
                        }
                    })
                    .when_some(self.label, |d, label| {
                        d.child(div().min_w_0().truncate().child(label))
                    }),
            )
            .when(self.caret, |d| {
                d.child(Icon::new(IconName::ChevronDown).xsmall().text_color(accent))
            })
    }
}
