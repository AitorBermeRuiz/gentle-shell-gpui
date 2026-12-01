//! The tab sidebar from the keyboard: "Browse tabs" highlights the shown
//! tab, the arrows move the highlight through the tabs on screen without
//! opening them, Enter opens one and Esc gives focus back. Nothing here
//! changes a saved preference (tab placement, rail, folded workspaces).

use std::cell::Cell;

use super::*;

actions!(
    tab_list,
    [
        SelectNext,
        SelectPrev,
        SelectFirst,
        SelectLast,
        Open,
        Cancel
    ]
);

/// Arrows, Enter and Esc always work; j/k/gg/G only with the Vim keys on.
pub fn bind_keys(cx: &mut App) {
    let ctx = Some("GentleTabList && !Input");
    let vim = Some("GentleTabList && vim && !Input");
    cx.bind_keys([
        KeyBinding::new("up", SelectPrev, ctx),
        KeyBinding::new("down", SelectNext, ctx),
        KeyBinding::new("enter", Open, ctx),
        KeyBinding::new("escape", Cancel, ctx),
        KeyBinding::new("k", SelectPrev, vim),
        KeyBinding::new("j", SelectNext, vim),
        KeyBinding::new("g g", SelectFirst, vim),
        KeyBinding::new("shift-g", SelectLast, vim),
    ]);
}

pub(in super::super) struct TabList {
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// While browsing: the highlighted tab's id, and where focus was.
    browsing: Option<(Option<usize>, Option<FocusHandle>)>,
    /// The highlight moved: scroll it into view when it is next laid out.
    reveal: Rc<Cell<bool>>,
}

impl TabList {
    pub(in super::super) fn new(cx: &App) -> Self {
        Self {
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            browsing: None,
            reveal: Default::default(),
        }
    }

    pub(super) fn browsing(&self) -> bool {
        self.browsing.is_some()
    }

    fn highlighted(&self) -> Option<usize> {
        self.browsing.as_ref().and_then(|(tab, _)| *tab)
    }
}

impl Workspace {
    /// The tab sidebar takes the keyboard. With horizontal tabs, the rail or
    /// no room for the panel there is no list to browse: the workspace
    /// switcher opens instead.
    pub(in super::super) fn on_browse_tabs(
        &mut self,
        _: &BrowseTabs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scale = f32::from(window.rem_size()) / 16.;
        let width = f32::from(window.viewport_size().width) / scale;
        let layout = self
            .responsive_plan(width, scale, std::time::Instant::now(), cx)
            .layout;
        let listed = self.tab_layout == TabLayout::Vertical
            && self.navigation_visible()
            && !layout.compact
            && layout.tabs.0 > 0.;
        if !listed {
            self.open_palette(Category::Workspaces, window, cx);
            return;
        }
        if self.tab_list.browsing() {
            return;
        }
        let back = window.focused(cx);
        self.tab_list.browsing = Some((None, back));
        let tabs = self.listed_tabs(cx);
        let start = tabs.iter().find(|tab| tab.shown).or(tabs.first());
        self.highlight_tab(start.map(|tab| tab.id), cx);
        self.tab_list.focus.focus(window, cx);
    }

    /// The tabs on screen, in the order the Accordion draws them.
    fn listed_tabs(&self, cx: &App) -> Vec<TabEntry> {
        let searching = self.searching(cx);
        (0..self.spaces.len())
            .filter(|space| searching || self.sidebar_space_listed(*space))
            .flat_map(|space| self.visible_tabs(space, cx))
            .collect()
    }

    /// Whether a workspace's tabs are drawn: it is open, or it is the shown
    /// one, folded, while its tabs are browsed.
    pub(super) fn sidebar_space_listed(&self, index: usize) -> bool {
        self.sidebar_space_open(index) || (self.tab_list.browsing() && index == self.current)
    }

    fn highlight_tab(&mut self, id: Option<usize>, cx: &mut Context<Self>) {
        if let Some((tab, _)) = &mut self.tab_list.browsing {
            *tab = id;
            self.tab_list.reveal.set(true);
            cx.notify();
        }
    }

    fn move_highlight(
        &mut self,
        step: impl Fn(Option<usize>, &[bool]) -> Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let tabs = self.listed_tabs(cx);
        let at = self.tab_list.highlighted();
        let at = tabs.iter().position(|tab| Some(tab.id) == at);
        let next = step(at, &vec![true; tabs.len()]).map(|ix| tabs[ix].id);
        self.highlight_tab(next, cx);
    }

    fn open_highlighted(&mut self, _: &Open, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.tab_list.highlighted();
        let Some(tab) = self
            .listed_tabs(cx)
            .into_iter()
            .find(|tab| Some(tab.id) == at)
        else {
            return;
        };
        self.tab_list.browsing = None;
        if tab.space == self.current {
            self.activate(tab.index, window, cx);
        } else {
            // Its active tab first, so only that one is built.
            self.spaces[tab.space].active = tab.index;
            self.switch_workspace(tab.space, window, cx);
        }
    }

    fn cancel_browsing(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, back)) = self.tab_list.browsing.take() {
            match back {
                Some(back) => back.focus(window, cx),
                None => self.focus_active(window, cx),
            }
            cx.notify();
        }
    }

    /// Browsing lasts while the list is drawn and holds the keyboard (the
    /// leader borrows it). Called on every render.
    pub(in super::super) fn sync_tab_list(
        &mut self,
        drawn: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.tab_list.browsing() || (drawn && self.leader.is_some()) {
            return;
        }
        if !self.tab_list.focus.is_focused(window) {
            self.tab_list.browsing = None;
        } else if !drawn {
            self.cancel_browsing(&Cancel, window, cx);
        }
    }

    /// The list's keyboard, only while browsing: a click on it at any other
    /// time must not take focus from the pane.
    pub(super) fn tab_list_keys(
        &self,
        list: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let list = list.track_scroll(&self.tab_list.scroll);
        if !self.tab_list.browsing() {
            return list;
        }
        list.track_focus(&self.tab_list.focus)
            .key_context(if crate::shared::vim_keys::enabled(cx) {
                "GentleTabList vim"
            } else {
                "GentleTabList"
            })
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| {
                this.move_highlight(gentle_core::list_nav::next, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectPrev, _, cx| {
                this.move_highlight(gentle_core::list_nav::prev, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectFirst, _, cx| {
                this.move_highlight(|_, rows| gentle_core::list_nav::first(rows), cx)
            }))
            .on_action(cx.listener(|this, _: &SelectLast, _, cx| {
                this.move_highlight(|_, rows| gentle_core::list_nav::last(rows), cx)
            }))
            .on_action(cx.listener(Self::open_highlighted))
            .on_action(cx.listener(Self::cancel_browsing))
    }

    pub(super) fn is_tab_highlighted(&self, id: usize) -> bool {
        self.tab_list.highlighted() == Some(id)
    }

    /// An invisible layer over the highlighted row that scrolls the list just
    /// enough to show it, once per move (the wheel stays free after that).
    pub(super) fn reveal_highlight(&self) -> impl IntoElement {
        let (scroll, reveal) = (self.tab_list.scroll.clone(), self.tab_list.reveal.clone());
        canvas(
            move |row, window, _| {
                if !reveal.take() {
                    return;
                }
                let list = scroll.bounds();
                let by = if row.top() < list.top() {
                    list.top() - row.top()
                } else if row.bottom() > list.bottom() {
                    list.bottom() - row.bottom()
                } else {
                    return;
                };
                let mut offset = scroll.offset();
                offset.y += by;
                scroll.set_offset(offset);
                window.on_next_frame(|window, _| window.refresh());
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::view::tests::workspace_window;
    use super::*;
    use crate::features::palette::PaletteView;
    // `super::*` brings gpui's `test` too.
    use core::prelude::v1::test;
    use gpui_kit::{TestAppContext, VisualTestContext};

    /// A pane that holds the keyboard, as the real ones do.
    struct Pane(FocusHandle);

    impl Render for Pane {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().track_focus(&self.0)
        }
    }

    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        cx.run_until_parked();
    }

    /// Workspace A with tabs 11 and 12, B with 21 and 22 (none built until
    /// shown), vertical tabs, both groups open; tab 11 shown and focused.
    fn fixture(cx: &mut TestAppContext) -> (Entity<Workspace>, VisualTestContext) {
        let (workspace, mut cx) = workspace_window(cx);
        cx.update(|window, cx| {
            cx.set_reduce_motion(true);
            crate::features::files::init(cx);
            bind_keys(cx);
            cx.bind_keys([
                KeyBinding::new("ctrl-alt-w", BrowseTabs, None),
                KeyBinding::new("escape", CloseOverlay, Some("GentleWorkspace")),
            ]);
            cx.set_global(PaneFactories {
                terminal: Some(Rc::new(|_, _, cx| {
                    let focus = cx.focus_handle();
                    PaneItem {
                        kind: PaneKind::Terminal,
                        view: cx.new(|_| Pane(focus.clone())).into(),
                        focus,
                        title: Rc::new(|_| "Terminal".into()),
                        unsaved: None,
                    }
                })),
                ..Default::default()
            });
            window.activate_window();
            workspace.update(cx, |ws, cx| {
                for (space, ids) in [(0, [11, 12]), (1, [21, 22])] {
                    ws.spaces[space].sidebar_expanded = true;
                    ws.spaces[space].tabs = ids.map(saved).into();
                }
                ws.next_id = 100;
                ws.save_task = Some(Task::ready(()));
                ws.set_tab_layout(TabLayout::Vertical, cx);
                ws.activate(0, window, cx);
            });
        });
        draw(&mut cx);
        (workspace, cx)
    }

    fn saved(id: usize) -> Tab {
        Tab {
            id,
            pinned: false,
            state: TabState::Unbuilt(SavedTab {
                layout: crate::shared::pane::PaneTree::Leaf(SavedPane {
                    kind: PaneKind::Terminal,
                    cwd: std::env::temp_dir(),
                    path: None,
                    session: None,
                    title: None,
                }),
                pinned: false,
                focused: 0,
            }),
        }
    }

    fn press(cx: &mut VisualTestContext, keys: &str) {
        cx.simulate_keystrokes(keys);
        draw(cx);
    }

    fn shown(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
        ws.read_with(cx, |ws, _| ws.tab().unwrap().id)
    }

    fn highlighted(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<usize> {
        ws.read_with(cx, |ws, _| ws.tab_list.highlighted())
    }

    /// Arrows cross workspaces without opening or building a tab, Esc gives
    /// focus back, Enter opens only the highlighted tab.
    #[::gpui::test]
    fn arrows_highlight_escape_returns_and_enter_opens(cx: &mut TestAppContext) {
        let (ws, mut cx) = fixture(cx);
        let cx = &mut cx;
        let before = cx.update(|window, cx| window.focused(cx));
        press(cx, "ctrl-alt-w");
        assert_eq!(highlighted(&ws, cx), Some(11));
        press(cx, "up");
        assert_eq!(highlighted(&ws, cx), Some(11));
        press(cx, "down down");
        assert_eq!(highlighted(&ws, cx), Some(21));
        assert_eq!(shown(&ws, cx), 11);
        ws.read_with(cx, |ws, _| assert!(!ws.spaces[1].tabs[0].is_built()));
        press(cx, "escape");
        assert_eq!(highlighted(&ws, cx), None);
        assert_eq!(cx.update(|window, cx| window.focused(cx)), before);

        press(cx, "ctrl-alt-w down down enter");
        assert_eq!(shown(&ws, cx), 21);
        ws.read_with(cx, |ws, _| {
            assert_eq!(ws.current, 1);
            assert!(!ws.tab_list.browsing());
            assert!(!ws.spaces[1].tabs[1].is_built());
        });
        cx.update(|window, cx| assert!(!ws.read(cx).tab_list.focus.is_focused(window)));
        press(cx, "ctrl-alt-w down enter");
        assert_eq!(shown(&ws, cx), 22);
    }

    /// j and k move only with the Vim keys on.
    #[::gpui::test]
    fn vim_keys_are_opt_in(cx: &mut TestAppContext) {
        let (ws, mut cx) = fixture(cx);
        let cx = &mut cx;
        press(cx, "ctrl-alt-w j");
        assert_eq!(highlighted(&ws, cx), Some(11));
        cx.update(|_, cx| crate::shared::vim_keys::set_for_test(true, cx));
        ws.update(cx, |_, cx| cx.notify());
        draw(cx);
        press(cx, "j");
        assert_eq!(highlighted(&ws, cx), Some(12));
        press(cx, "shift-g");
        assert_eq!(highlighted(&ws, cx), Some(22));
        press(cx, "k");
        assert_eq!(highlighted(&ws, cx), Some(21));
        press(cx, "g g");
        assert_eq!(highlighted(&ws, cx), Some(11));
    }

    /// The shown workspace, folded, opens only while browsing; a folded one
    /// beside it is skipped.
    #[::gpui::test]
    fn folded_workspaces_keep_their_saved_state(cx: &mut TestAppContext) {
        let (ws, mut cx) = fixture(cx);
        let cx = &mut cx;
        ws.update(cx, |ws, _| {
            ws.spaces
                .iter_mut()
                .for_each(|s| s.sidebar_expanded = false)
        });
        press(cx, "ctrl-alt-w down down");
        assert_eq!(highlighted(&ws, cx), Some(12));
        ws.read_with(cx, |ws, _| {
            assert!(ws.sidebar_space_listed(0));
            assert!(!ws.sidebar_space_listed(1));
        });
        press(cx, "escape");
        ws.read_with(cx, |ws, _| {
            assert!(!ws.sidebar_space_listed(0));
            assert!(ws.spaces.iter().all(|s| !s.sidebar_expanded));
        });
    }

    /// With no list on screen the workspace switcher opens and the layout
    /// stays as the user left it.
    #[::gpui::test]
    fn without_the_list_the_workspace_switcher_opens(cx: &mut TestAppContext) {
        let (ws, mut cx) = fixture(cx);
        let cx = &mut cx;
        let switcher = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
            press(cx, "ctrl-alt-w");
            ws.read_with(cx, |ws, cx| {
                assert!(!ws.tab_list.browsing());
                let Some((Overlay::Palette(view), _)) = &ws.overlay else {
                    panic!("the workspace switcher opens");
                };
                let view: &PaletteView = view.read(cx);
                assert!(view.category() == Category::Workspaces);
            });
            cx.update(|window, cx| ws.update(cx, |ws, cx| ws.close_overlay(window, cx)));
            draw(cx);
        };
        ws.update(cx, |ws, cx| ws.set_sidebar_compact(true, cx));
        draw(cx);
        switcher(&ws, cx);
        ws.read_with(cx, |ws, _| assert!(ws.sidebar_compact));
        ws.update(cx, |ws, cx| ws.set_tab_layout(TabLayout::Horizontal, cx));
        draw(cx);
        switcher(&ws, cx);
        ws.read_with(cx, |ws, _| assert!(ws.tab_layout == TabLayout::Horizontal));
    }

    /// The panel going away while browsing gives the keyboard back.
    #[::gpui::test]
    fn losing_the_list_gives_focus_back(cx: &mut TestAppContext) {
        let (ws, mut cx) = fixture(cx);
        let cx = &mut cx;
        let before = cx.update(|window, cx| window.focused(cx));
        press(cx, "ctrl-alt-w");
        assert!(ws.read_with(cx, |ws, _| ws.tab_list.browsing()));
        ws.update(cx, |ws, cx| ws.set_sidebar_compact(true, cx));
        draw(cx);
        assert!(!ws.read_with(cx, |ws, _| ws.tab_list.browsing()));
        assert_eq!(cx.update(|window, cx| window.focused(cx)), before);
    }

    /// A window too narrow for the panel compacts it without touching the
    /// saved choice; at every interface size that means the switcher.
    #[::gpui::test]
    fn automatic_compaction_counts_as_no_list(cx: &mut TestAppContext) {
        let (ws, mut cx) = fixture(cx);
        let cx = &mut cx;
        for scale in [0.8, 1., 1.5] {
            // The window takes its rem from the theme on every render.
            cx.update(|_, cx| {
                gpui_kit::component::Theme::global_mut(cx).font_size = px(16. * scale)
            });
            for (width, listed) in [(1600., true), (480., false)] {
                cx.simulate_resize(size(px(width * scale), px(800.)));
                draw(cx);
                cx.update(|window, _| assert_eq!(window.rem_size(), px(16. * scale)));
                press(cx, "ctrl-alt-w");
                ws.read_with(cx, |ws, _| {
                    assert_eq!(ws.tab_list.browsing(), listed, "{width} at {scale}");
                    assert_eq!(ws.overlay.is_some(), !listed, "{width} at {scale}");
                    assert!(!ws.sidebar_compact);
                });
                if listed {
                    press(cx, "escape");
                } else {
                    cx.update(|window, cx| ws.update(cx, |ws, cx| ws.close_overlay(window, cx)));
                    draw(cx);
                }
            }
        }
    }

    /// The leader borrows focus before it runs `w`; Esc still goes back to
    /// the pane, not to the guide.
    #[::gpui::test]
    fn the_leader_key_browses_and_escape_returns_to_the_pane(cx: &mut TestAppContext) {
        let (ws, mut cx) = fixture(cx);
        let cx = &mut cx;
        cx.update(|_, cx| {
            cx.bind_keys([KeyBinding::new("ctrl-space w", BrowseTabs, None)]);
            let selection = ws.update(cx, |_, cx| {
                super::super::super::leader::watch_leader_keys(cx.weak_entity(), cx)
            });
            selection.detach();
        });
        let before = cx.update(|window, cx| window.focused(cx));
        press(cx, "ctrl-space");
        assert!(ws.read_with(cx, |ws, _| ws.leader.is_some()));
        press(cx, "w");
        press(cx, "down");
        assert_eq!(highlighted(&ws, cx), Some(12));
        press(cx, "escape");
        assert_eq!(cx.update(|window, cx| window.focused(cx)), before);
    }
}
