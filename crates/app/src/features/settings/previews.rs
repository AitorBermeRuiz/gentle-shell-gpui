//! The Workspace page's choices drawn as miniatures (`miniatures.rs`): a
//! grid of tiles per choice, the chosen one marked, a visible keyboard
//! focus, and a summary that follows the tile under the pointer or the
//! focus. The page measures its own width; fewer columns come first, then
//! the miniatures yield to the segmented controls
//! (`gentle_core::appearance_preview`). Choosing a tile writes the same
//! setting the segmented control does.

use std::cell::Cell;
use std::rc::Rc;

use gentle_core::appearance_preview::{self, Fit, Grid};
use gentle_core::chat_width::ChatWidth;
use gentle_core::input_style::InputStyle;
use gentle_core::list_nav;
use gentle_core::todo_view::TodoStyle;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::SettingsView;
use crate::shared::{language, ui};

/// A row of choices drawn as miniatures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Group {
    Input,
    Width,
    TaskList,
    Tabs,
    Navigator,
}

impl Group {
    const ALL: [Group; 5] = [
        Group::Input,
        Group::Width,
        Group::TaskList,
        Group::Tabs,
        Group::Navigator,
    ];

    fn len(self) -> usize {
        match self {
            Group::Input => InputStyle::ALL.len(),
            Group::Width => ChatWidth::ALL.len(),
            Group::TaskList => TodoStyle::ALL.len(),
            Group::Tabs | Group::Navigator => 2,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Group::Input => "appearance-choice-input",
            Group::Width => "appearance-choice-width",
            Group::TaskList => "appearance-choice-task-list",
            Group::Tabs => "appearance-choice-tabs",
            Group::Navigator => "appearance-choice-navigator",
        }
    }
}

/// One choice: its label and its miniature.
pub(super) struct Choice {
    pub label: SharedString,
    pub thumb: AnyElement,
}

/// What the miniatures keep between frames.
pub(super) struct Previews {
    /// A settings card's content width, measured last frame, in px at
    /// 100 % (0 until measured).
    width: Rc<Cell<f32>>,
    /// The tile under the pointer, or the one the arrows moved to.
    pointed: Option<(Group, usize)>,
    /// One focus handle per tile, by group.
    focus: Vec<Vec<FocusHandle>>,
}

impl Previews {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            width: Rc::default(),
            pointed: None,
            focus: Group::ALL
                .iter()
                .map(|group| (0..group.len()).map(|_| cx.focus_handle()).collect())
                .collect(),
        }
    }

    fn handles(&self, group: Group) -> &[FocusHandle] {
        &self.focus[group as usize]
    }
}

impl SettingsView {
    /// How the Workspace page shows its choices at the width measured last.
    pub(super) fn preview_fit(&self) -> Fit {
        appearance_preview::fit(self.previews.width.get(), &Grid::WORKSPACE)
    }

    /// Put in a settings row (full card width): records that width and
    /// redraws when it changes, so a resize, the category list folding or
    /// the interface size reach the grids.
    pub(super) fn measure_previews(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let width = self.previews.width.clone();
        let view = cx.entity().downgrade();
        canvas(
            move |bounds, window, cx| {
                let measured = f32::from(bounds.size.width) / (f32::from(window.rem_size()) / 16.);
                if (measured - width.get()).abs() >= 0.5 {
                    width.set(measured);
                    view.update(cx, |_, cx| cx.notify()).ok();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// The choices of `group` as a grid of tiles, `columns` per row; a click,
    /// or Enter / Space on the focused tile, runs `pick` with its index. The
    /// arrows move the focus through the tiles.
    pub(super) fn choice_grid(
        &self,
        group: Group,
        columns: usize,
        choices: Vec<Choice>,
        selected: usize,
        pick: fn(usize, &mut SettingsView, &mut Context<SettingsView>),
        cx: &mut Context<Self>,
    ) -> Div {
        let handles = self.previews.handles(group);
        div()
            .w_full()
            .grid()
            .grid_cols(columns as u16)
            .gap_2()
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let forward = match event.keystroke.key.as_str() {
                    "right" | "down" => true,
                    "left" | "up" => false,
                    _ => return,
                };
                let handles = this.previews.handles(group);
                let Some(at) = handles.iter().position(|h| h.is_focused(window)) else {
                    return;
                };
                let next = list_nav::cycle(at, handles.len(), forward);
                let target = handles[next].clone();
                target.focus(window, cx);
                this.previews.pointed = Some((group, next));
                cx.stop_propagation();
                cx.notify();
            }))
            .children(choices.into_iter().enumerate().map(|(index, choice)| {
                let chosen = index == selected;
                div()
                    .id((group.id(), index))
                    .debug_selector(move || format!("{}-{index}", group.id()))
                    .track_focus(&handles[index])
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap_1p5()
                    .p_1p5()
                    .rounded_xl()
                    .border_2()
                    .border_color(transparent_black())
                    .cursor_pointer()
                    .bg(if chosen { ui::raised() } else { ui::well() })
                    .when(!chosen, |d| d.hover(|s| s.bg(ui::surface_hover())))
                    .focus_visible(|s| s.border_color(ui::petal()))
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        let here = Some((group, index));
                        if *hovered && this.previews.pointed != here {
                            this.previews.pointed = here;
                            cx.notify();
                        } else if !*hovered && this.previews.pointed == here {
                            this.previews.pointed = None;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.previews.pointed = None;
                        pick(index, this, cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w_full()
                            .rounded_lg()
                            .overflow_hidden()
                            .child(choice.thumb),
                    )
                    .child(
                        h_flex()
                            .min_w_0()
                            .px_1()
                            .gap_1()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(rems(12.5 / 16.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(ui::fg())
                                    .child(choice.label),
                            )
                            .when(chosen, |d| {
                                d.child(
                                    Icon::new(IconName::Check).xsmall().text_color(ui::accent()),
                                )
                            }),
                    )
            }))
    }

    /// The line under a grid: the chosen option's summary, or the pointed
    /// or focused one's with how to apply it.
    pub(super) fn choice_summary(
        &self,
        group: Group,
        selected: usize,
        summary_key: impl Fn(usize) -> &'static str,
        cx: &App,
    ) -> Div {
        let pointed = self
            .previews
            .pointed
            .filter(|(g, index)| *g == group && *index != selected)
            .map(|(_, index)| index);
        h_flex()
            .flex_wrap()
            .gap_x_1()
            .text_xs()
            .text_color(ui::muted())
            .child(language::text(cx, summary_key(pointed.unwrap_or(selected))))
            .when(pointed.is_some(), |d| {
                d.child(
                    div()
                        .text_color(ui::accent())
                        .child(language::text(cx, "settings.appearance.preview.apply_hint")),
                )
            })
    }
}

/// A grid of choices over its summary line.
pub(super) fn with_summary(grid: Div, summary: Div) -> Div {
    v_flex().w_full().gap_2().child(grid).child(summary)
}

#[cfg(all(test, unix))]
mod tests {
    use gentle_core::appearance_preview::Fit;
    use gentle_core::input_style::InputStyle;
    use gpui_kit::{
        KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext, point,
        px, size,
    };

    use super::super::navigation::SettingsPage;
    use crate::features::session::input_style;

    fn draw(cx: &mut VisualTestContext) {
        // The first frame measures the page; the second draws for it.
        for _ in 0..2 {
            cx.run_until_parked();
            cx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        }
    }

    #[gpui::test]
    fn input_style_miniatures_apply_and_yield_to_the_segmented_control(cx: &mut TestAppContext) {
        use crate::features::workspace::{isolate_test_homes, settings_capture_window};
        if isolate_test_homes(
            "features::settings::previews::tests::input_style_miniatures_apply_and_yield_to_the_segmented_control",
        ) {
            return;
        }
        let (settings, mut cx) = settings_capture_window(cx);
        cx.simulate_resize(size(px(1280.), px(900.)));
        cx.update(|_, cx| {
            settings.update(cx, |this, cx| {
                this.page = SettingsPage::AppearanceWorkspace;
                cx.notify();
            })
        });
        draw(&mut cx);
        assert_eq!(
            settings.read_with(&cx, |s, _| s.preview_fit()),
            Fit::Spacious
        );
        // Bring the composer's grid into the scrolled body.
        let body = cx.debug_bounds("settings-body").expect("settings body");
        let tile = cx
            .debug_bounds("appearance-choice-input-3")
            .expect("input miniatures");
        settings.read_with(&cx, |s, _| {
            s.body_scroll
                .set_offset(point(px(0.), body.top() - tile.top() + px(40.)))
        });
        draw(&mut cx);
        let pill = cx.debug_bounds("appearance-choice-input-3").unwrap();
        cx.simulate_click(pill.center(), Modifiers::none());
        let style = |cx: &mut VisualTestContext| cx.update(|_, cx| input_style::style(cx));
        assert_eq!(
            style(&mut cx),
            InputStyle::Pill,
            "a click applies the style"
        );

        // The arrows move the focus through the styles; Enter applies it.
        cx.simulate_keystrokes("left");
        draw(&mut cx);
        assert_eq!(
            style(&mut cx),
            InputStyle::Pill,
            "moving the focus applies nothing"
        );
        // A key press and its release, as GPUI clicks the focused element.
        let enter = cx.update(|_, cx| Keystroke::parse_with_os("enter", cx.platform_info().os));
        let enter = enter.unwrap();
        cx.simulate_event(KeyDownEvent {
            keystroke: enter.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        cx.simulate_event(KeyUpEvent { keystroke: enter });
        assert_eq!(
            style(&mut cx),
            InputStyle::Prompt,
            "Enter applies the focused one"
        );

        // Narrow: every choice is the segmented control again.
        cx.simulate_resize(size(px(520.), px(900.)));
        draw(&mut cx);
        assert_eq!(
            settings.read_with(&cx, |s, _| s.preview_fit()),
            Fit::Compact
        );
        assert!(cx.debug_bounds("appearance-choice-input-0").is_none());

        // Wide again: the miniatures come back and the choice is kept.
        cx.simulate_resize(size(px(1280.), px(900.)));
        draw(&mut cx);
        assert_eq!(
            settings.read_with(&cx, |s, _| s.preview_fit()),
            Fit::Spacious
        );
        assert!(cx.debug_bounds("appearance-choice-input-2").is_some());
        assert_eq!(style(&mut cx), InputStyle::Prompt);
    }
}
