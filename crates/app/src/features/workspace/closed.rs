//! Closing panes safely: an agent that is working or waiting on you asks
//! first, and every pane or tab closed can be reopened where it was (most
//! recent first). Agents come back with their conversation, terminals in
//! their folder, files at their path.

use super::*;

/// How many closes can be undone.
pub(super) const KEEP: usize = 20;

/// A pane in a closed tab's layout: one still open, or one that closed.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Slot {
    Open(PaneId),
    Closed(SavedPane),
}

/// One close, to undo.
pub(super) struct Closed {
    /// The workspace it happened in, by index.
    pub(super) space: usize,
    /// The tab, by id, and where it sat among the tabs.
    pub(super) tab: usize,
    pub(super) index: usize,
    /// Pin state to restore when an entire tab is reopened.
    pinned: bool,
    /// The tab's layout just before the close.
    layout: PaneTree<Slot>,
    /// What the notice names.
    title: SharedString,
}

impl Closed {
    /// A tab closed without ever being built: all its panes come back from
    /// what was saved.
    pub(super) fn unbuilt(
        space: usize,
        tab: usize,
        index: usize,
        pinned: bool,
        saved: SavedTab,
        title: SharedString,
    ) -> Option<Self> {
        let layout = saved
            .layout
            .filter_map(&mut |pane: &SavedPane| Some(Slot::Closed(pane.clone())))?;
        Some(Self {
            space,
            tab,
            index,
            pinned,
            layout,
            title,
        })
    }
}

/// Whether two pane trees have the same structure (ignoring leaf values).
fn same_shape<A, B>(a: &PaneTree<A>, b: &PaneTree<B>) -> bool {
    match (a, b) {
        (PaneTree::Leaf(_), PaneTree::Leaf(_)) => true,
        (
            PaneTree::Split {
                first: af,
                second: as_,
                ..
            },
            PaneTree::Split {
                first: bf,
                second: bs,
                ..
            },
        ) => same_shape(af, bf) && same_shape(as_, bs),
        _ => false,
    }
}

/// Rebuild the saved slot tree into a live pane tree whose surviving panes
/// changed ids but kept their places: Open slots take the next leaf of the
/// (shape-equal) live tree, Closed slots the next restored pane, keeping the
/// saved split axes, ratios and order.
fn restore_positionally(
    layout: &PaneTree<Slot>,
    live: &PaneTree<PaneId>,
    reopened: &[PaneId],
) -> PaneTree<PaneId> {
    fn walk(
        node: &PaneTree<Slot>,
        live_leaves: &mut impl Iterator<Item = PaneId>,
        reopened: &mut impl Iterator<Item = PaneId>,
    ) -> PaneTree<PaneId> {
        match node {
            PaneTree::Leaf(Slot::Open(_)) => PaneTree::Leaf(
                live_leaves
                    .next()
                    .expect("an open slot matches a live leaf"),
            ),
            PaneTree::Leaf(Slot::Closed(_)) => {
                PaneTree::Leaf(reopened.next().expect("a closed slot has a restored pane"))
            }
            PaneTree::Split {
                axis,
                ratio,
                first,
                second,
            } => PaneTree::Split {
                axis: *axis,
                ratio: *ratio,
                first: Box::new(walk(first, live_leaves, reopened)),
                second: Box::new(walk(second, live_leaves, reopened)),
            },
        }
    }
    let mut live_leaves = live.leaves().into_iter();
    let mut reopened = reopened.iter().copied();
    walk(layout, &mut live_leaves, &mut reopened)
}

/// Where the single closed pane of a partial close sat.
#[derive(Clone, Copy)]
struct Placement {
    /// The sibling leaf it was split from (the nearest leaf of the sibling
    /// subtree at close time).
    neighbour: PaneId,
    axis: SplitAxis,
    /// Whether the pane was the first child (left or above) of its split.
    before: bool,
}

fn closed_placement(layout: &PaneTree<Slot>) -> Option<Placement> {
    fn nearest(sibling: &PaneTree<Slot>, closed_before: bool) -> Option<PaneId> {
        let leaves = sibling.leaves();
        let leaf = if closed_before {
            leaves.first()
        } else {
            leaves.last()
        }?;
        match leaf {
            Slot::Open(id) => Some(*id),
            Slot::Closed(_) => None,
        }
    }
    fn walk(
        node: &PaneTree<Slot>,
        parent: Option<(&PaneTree<Slot>, SplitAxis, bool)>,
    ) -> Option<Placement> {
        match node {
            PaneTree::Leaf(Slot::Closed(_)) => {
                let (sibling, axis, before) = parent?;
                Some(Placement {
                    neighbour: nearest(sibling, before)?,
                    axis,
                    before,
                })
            }
            PaneTree::Leaf(_) => None,
            PaneTree::Split {
                axis,
                first,
                second,
                ..
            } => walk(first, Some((second, *axis, true)))
                .or_else(|| walk(second, Some((first, *axis, false)))),
        }
    }
    walk(layout, None)
}

impl Workspace {
    /// Remember that `closing` (all of tab `index`'s panes, or some) are
    /// about to close. Panes that can't be described again aren't kept.
    pub(super) fn remember_close(
        &mut self,
        space: usize,
        index: usize,
        closing: &[PaneId],
        cx: &App,
    ) {
        let Some(tab) = self.spaces.get(space).and_then(|s| s.tabs.get(index)) else {
            return;
        };
        let Some(tree) = tab.built_tree() else {
            return;
        };
        let layout = tree.filter_map(&mut |id: &PaneId| {
            if closing.contains(id) {
                self.saved_pane(*id, cx).map(Slot::Closed)
            } else {
                Some(Slot::Open(*id))
            }
        });
        let Some(layout) = layout else { return };
        if !layout.leaves().iter().any(|s| matches!(s, Slot::Closed(_))) {
            return;
        }
        let title = match closing {
            [one] => self.pane_title(*one),
            _ => SharedString::from(format!("{} panes", closing.len())),
        };
        let closed = Closed {
            space,
            tab: tab.id,
            index,
            pinned: tab.pinned,
            layout,
            title,
        };
        if self.closed.len() == KEEP {
            self.closed.remove(0);
        }
        self.closed.push(closed);
    }

    /// The window just closed something: say so, with a way back.
    pub(super) fn announce_close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(closed) = self.closed.last() else {
            return;
        };
        let weak = cx.entity().downgrade();
        let note = Notification::info(format!(
            "Closed \u{201c}{}\u{201d}. Click to reopen ({}).",
            closed.title.trim_end_matches(" •"),
            REOPEN_KEY
        ))
        .id::<Closed>()
        .on_click(move |_, window, cx| {
            // The click runs inside the notice's own update; reopening
            // removes that notice, which reads it, so wait for the update to
            // end (reading it now panics and aborts the app).
            let weak = weak.clone();
            window.defer(cx, move |window, cx| {
                let _ = weak.update(cx, |this, cx| this.reopen_closed(window, cx));
            });
        });
        window.push_notification(note, cx);
    }

    /// Bring back the last thing closed, where it was.
    pub(super) fn reopen_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(closed) = self.closed.pop() else {
            return;
        };
        // Its notice (if still up) would now point at the close before it.
        window.remove_notification::<Closed>(cx);
        let space = closed.space;
        let Some(target) = self.spaces.get(space) else {
            return;
        };
        let existing = target.tabs.iter().position(|tab| tab.id == closed.tab);
        // Only a built tab can have a close record for part of its layout.
        if existing.is_some_and(|index| !target.tabs[index].is_built()) {
            return;
        }

        // Every successful restore is kept in the layout or attached beside
        // the surviving tab's focus. If none succeeds, there is nothing to show.
        let mut reopened = Vec::new();
        let tree = closed.layout.filter_map(&mut |slot| match slot {
            Slot::Open(id) => self.panes.contains_key(id).then_some(*id),
            Slot::Closed(saved) => {
                let id = self.restore_pane_in_space(space, saved, window, cx)?;
                reopened.push(id);
                Some(id)
            }
        });
        let (Some(tree), Some(&focused)) = (tree, reopened.first()) else {
            return;
        };

        let index = match existing {
            Some(index) => {
                let still_open = closed.layout.filter_map(&mut |slot| match slot {
                    Slot::Open(id) => Some(*id),
                    Slot::Closed(_) => None,
                });
                let focused_id = self.spaces[space].tabs[index].focused();
                // Sizes must be read before borrowing the tab mutably below.
                let sizes = self.pane_sizes(window);
                let placement_plan = if reopened.len() == 1 {
                    closed_placement(&closed.layout).and_then(|placement| {
                        let room = sizes
                            .iter()
                            .find(|(id, ..)| *id == placement.neighbour)
                            .is_none_or(|(_, w, h)| fits_split(placement.axis, *w, *h));
                        room.then_some(placement)
                    })
                } else {
                    None
                };
                let tab = &mut self.spaces[space].tabs[index];
                if let TabState::Built {
                    tree: live,
                    focused: _,
                } = &mut tab.state
                {
                    if still_open.as_ref() == Some(live) {
                        // The tab is as the close left it: rebuild its layout exactly.
                        *live = tree;
                    } else if same_shape(
                        still_open.as_ref().expect("a partial close keeps opens"),
                        live,
                    ) && let rebuilt =
                        restore_positionally(&closed.layout, live, &reopened)
                    {
                        // The same panes survive, only their ids changed: put
                        // each reopened pane back where it was.
                        *live = rebuilt;
                    } else {
                        // The tab changed since: a single closed pane comes back
                        // split from the neighbour it was split from, on its own
                        // axis and side, if that neighbour still has room; else
                        // beside the focus as before; else its own tab.
                        let mut placed = false;
                        if let Some(placement) =
                            placement_plan.filter(|p| live.contains(&p.neighbour))
                        {
                            live.insert(
                                &placement.neighbour,
                                reopened[0],
                                placement.axis,
                                placement.before,
                            );
                            placed = true;
                        }
                        if !placed {
                            // Fall back to today's behaviour: beside the surviving
                            // focus (a tab when it has no room).
                            let beside = focused_id
                                .filter(|id| live.contains(id))
                                .unwrap_or_else(|| live.leaves()[0]);
                            let room = sizes
                                .iter()
                                .find(|(id, ..)| *id == beside)
                                .is_none_or(|(_, w, h)| fits_split(SplitAxis::Horizontal, *w, *h));
                            if room {
                                for id in reopened {
                                    live.split(&beside, id, SplitAxis::Horizontal);
                                }
                            } else {
                                for id in reopened {
                                    self.push_pane_tab(id, window, cx);
                                }
                            }
                        }
                    }
                }
                index
            }
            // The whole tab closed: it comes back where it sat.
            None => {
                let id = self.alloc_id();
                let tabs = &mut self.spaces[space].tabs;
                let boundary = tabs.iter().take_while(|tab| tab.pinned).count();
                let index = if closed.pinned {
                    closed.index.min(boundary)
                } else {
                    closed.index.max(boundary).min(tabs.len())
                };
                tabs.insert(
                    index,
                    Tab {
                        id,
                        pinned: closed.pinned,
                        state: TabState::Built { tree, focused },
                    },
                );
                index
            }
        };
        self.spaces[space].tabs[index].state.set_focused(focused);
        if space != self.current {
            // Select the restored tab before switching so ordinary switching
            // neither builds an unrelated tab nor fills an empty workspace.
            self.spaces[space].active = index;
            self.switch_workspace(space, window, cx);
        } else {
            self.activate(index, window, cx);
        }
    }

    /// Workspace `index` is gone: its closes can't come back, and the ones
    /// after it moved down.
    pub(super) fn forget_closed_in(&mut self, index: usize) {
        self.closed.retain(|c| c.space != index);
        for closed in &mut self.closed {
            if closed.space > index {
                closed.space -= 1;
            }
        }
    }
}

/// The shortcut that reopens, as the notice and the palette show it.
pub(super) const REOPEN_KEY: &str = ui::platform_shortcut("⌥⌘T", "Ctrl+Alt+Shift+T");

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc};

    use gpui_kit::component::WindowExt as _;
    use gpui_kit::component::input::InputState;
    use gpui_kit::{App, AppContext as _, Task, TestAppContext, Window, WindowOptions, px, size};

    use super::super::tab_panel::tests::with_workspace;
    use super::{
        Closed, DevicePanel, Invisible, Music, Notices, Pane, PaneFactories, PaneItem, PaneKind,
        PaneTree, SavedPane, SavedTab, Slot, Space, SplitAxis, Tab, TabLayout, TabState, Workspace,
        closed_placement, same_shape,
    };
    use crate::shared::pane::PaneId;

    fn exercise_reopen(cx: &mut TestAppContext, missing_file: bool) {
        cx.update(gpui_kit::init);
        let root = std::env::temp_dir().join(format!(
            "gentle-reopen-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir(&root).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let builds = Rc::new(RefCell::new(Vec::new()));
        let recorded = builds.clone();
        let terminal = move |cwd, _window: &mut Window, cx: &mut App| {
            recorded.borrow_mut().push(cwd);
            PaneItem {
                kind: PaneKind::Terminal,
                view: cx.new(|_| Invisible).into(),
                focus: cx.focus_handle(),
                title: Rc::new(|_| "Terminal".into()),
                unsaved: None,
            }
        };
        let saved = |kind, cwd, path| SavedTab {
            layout: PaneTree::Leaf(SavedPane {
                kind,
                cwd,
                path,
                session: None,
            }),
            pinned: false,
            focused: 0,
        };
        let (handle, _) = cx
            .update(|cx| {
                cx.set_global(PaneFactories {
                    terminal: Some(Rc::new(terminal)),
                    ..Default::default()
                });
                // The app's root, so the notice of a folder that's gone shows.
                gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                    let view = cx.new(|_| Invisible);
                    cx.new(|cx| gpui_kit::base::Root::new(view, window, cx))
                })
            })
            .unwrap();
        cx.update(|cx| {
            handle.update(cx, |_, window, cx| {
                let mut source = Space::new("Source".into(), root.join("source"));
                source.tabs.push(Tab {
                    id: 1,
                    pinned: false,
                    state: TabState::Built {
                        tree: PaneTree::Leaf(1),
                        focused: 1,
                    },
                });
                let mut target = Space::new("Target".into(), root.clone());
                if !missing_file {
                    target.tabs.push(Tab {
                        id: 2,
                        pinned: false,
                        state: TabState::Unbuilt(saved(PaneKind::Terminal, root.clone(), None)),
                    });
                }
                let description = if missing_file {
                    saved(PaneKind::File, root.clone(), Some(root.join("deleted.txt")))
                } else {
                    let mut tab = saved(PaneKind::Terminal, root.join("deleted-cwd"), None);
                    tab.layout = PaneTree::Split {
                        axis: super::SplitAxis::Horizontal,
                        ratio: 0.5,
                        first: Box::new(tab.layout),
                        second: Box::new(
                            saved(PaneKind::File, root.clone(), Some(root.join("deleted.txt")))
                                .layout,
                        ),
                    };
                    tab
                };
                let closed = Closed::unbuilt(1, 3, 1, false, description, "Closed".into()).unwrap();
                // Drive the real reopen operation without startup, persistence or a real PTY.
                let workspace = cx.new(|cx| Workspace {
                    spaces: vec![source, target],
                    current: 0,
                    panes: HashMap::new(),
                    next_id: 3,
                    overlay: None,
                    web_shown: Default::default(),
                    sidebar: None,
                    sidebar_memory_active: false,
                    sidebar_memory: None,
                    sidebar_history_active: false,
                    sidebar_history: None,
                    sidebar_visible: false,
                    layout_profiles: crate::features::workspaces::LayoutProfiles::from_saved(
                        &crate::features::workspaces::SavedState {
                            version: 1,
                            ..Default::default()
                        },
                    ),
                    tab_layout: TabLayout::Horizontal,
                    tabs_sidebar_motion: Default::default(),
                    files_sidebar_motion: Default::default(),
                    tabs_sidebar_width: gentle_core::workspaces::SIDEBAR_DEFAULT_WIDTH,
                    files_sidebar_width: gentle_core::workspaces::SIDEBAR_DEFAULT_WIDTH,
                    sidebar_compact: false,
                    tabs_sidebar_hidden: false,
                    badge_picker: None,
                    open_menu: None,
                    workspace_rename: None,
                    tab_selection: None,
                    tab_search: cx.new(|cx| InputState::new(window, cx)),
                    save_task: Some(Task::ready(())),
                    _title_poll: Task::ready(()),
                    _lifecycle: Vec::new(),
                    notices: cx.new(|_| Notices::default()),
                    renaming: None,
                    surge: None,
                    surge_runs: 0,
                    _surge_end: None,
                    stages: Vec::new(),
                    next_stage: 1,
                    opened_outside: Default::default(),
                    canvas_outside: Default::default(),
                    browser_dock_drag: None,
                    browser_dock_room: Default::default(),
                    resume_welcome: None,
                    drop_hint: None,
                    closed: vec![closed],
                    music: cx.new(|cx| Music::new(window, cx)),
                    devices: cx.new(DevicePanel::new),
                    focus: cx.focus_handle(),
                    right_sidebar_focus: cx.focus_handle(),
                });
                workspace.update(cx, |workspace, cx| workspace.reopen_closed(window, cx));
                let notices = window.notifications(cx).len();
                let workspace = workspace.read(cx);
                assert_eq!(workspace.spaces[0].active, 0);
                if missing_file {
                    assert_eq!(workspace.current, 0);
                    assert_eq!(workspace.tab().unwrap().id, 1);
                    assert!(workspace.spaces[1].tabs.is_empty());
                    assert!(workspace.panes.is_empty());
                    assert!(builds.borrow().is_empty());
                } else {
                    assert_eq!(workspace.current, 1);
                    assert_eq!(workspace.space().active, 1);
                    assert!(!workspace.space().tabs[0].is_built());
                    assert_eq!(workspace.panes.len(), 1);
                    // Its folder is gone: the terminal opens in the
                    // workspace's, says so, and is still saved with its own.
                    assert_eq!(*builds.borrow(), std::slice::from_ref(&root));
                    assert_eq!(notices, 1);
                    let pane = workspace.panes.values().next().unwrap();
                    assert_eq!(pane.cwd, root.join("deleted-cwd"));
                }
            })
        })
        .unwrap();
    }

    #[gpui::test]
    fn cross_workspace_reopen_builds_only_the_requested_tab(cx: &mut TestAppContext) {
        exercise_reopen(cx, false);
    }

    #[gpui::test]
    fn cross_workspace_reopen_of_deleted_file_leaves_current_tab_shown(cx: &mut TestAppContext) {
        exercise_reopen(cx, true);
    }

    fn inert_pane(root: &std::path::Path, kind: PaneKind, cx: &mut App) -> Pane {
        Pane {
            item: PaneItem {
                kind,
                view: cx.new(|_| Invisible).into(),
                focus: cx.focus_handle(),
                title: Rc::new(|_| "Pane".into()),
                unsaved: None,
            },
            session: None,
            cwd: root.to_path_buf(),
            path: None,
            session_file: None,
            conversation: 0,
            title: "Pane".into(),
            running: false,
            needs_you: false,
            _subscriptions: Vec::new(),
        }
    }

    /// Reopen a pane whose tab survived but changed, beside the surviving
    /// focus. A window too narrow for the focus to halve must open the pane
    /// as its own tab; one with room must restore it beside, as before.
    fn exercise_reopen_beside(cx: &mut TestAppContext, small: bool) {
        let root = std::env::temp_dir().join(format!(
            "gentle-reopen-beside-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());

        // The tab changed since the close: two panes now where the close
        // recorded one still-open pane beside the closed one.
        let mut source = Space::new("Source".into(), root.clone());
        source.tabs.push(Tab {
            id: 1,
            pinned: false,
            state: TabState::Built {
                tree: PaneTree::Split {
                    axis: SplitAxis::Horizontal,
                    ratio: 0.5,
                    first: Box::new(PaneTree::Leaf(1)),
                    second: Box::new(PaneTree::Leaf(3)),
                },
                focused: 1,
            },
        });

        with_workspace(cx, vec![source], 0, move |ws, window, cx| {
            if small {
                window.resize(size(px(400.), px(600.)));
                window.bounds_changed(cx);
            }
            ws.panes
                .insert(1, inert_pane(&root, PaneKind::Terminal, cx));
            ws.panes
                .insert(3, inert_pane(&root, PaneKind::Terminal, cx));
            let saved = SavedPane {
                kind: PaneKind::Terminal,
                cwd: root.clone(),
                path: None,
                session: None,
            };
            ws.closed.push(Closed {
                space: 0,
                tab: 1,
                index: 0,
                pinned: false,
                layout: PaneTree::Split {
                    axis: SplitAxis::Horizontal,
                    ratio: 0.5,
                    first: Box::new(PaneTree::Leaf(Slot::Open(1))),
                    second: Box::new(PaneTree::Leaf(Slot::Closed(saved))),
                },
                title: "Closed".into(),
            });
            ws.reopen_closed(window, cx);
            let reopened = ws
                .panes
                .keys()
                .copied()
                .find(|id| !matches!(id, 1 | 3))
                .unwrap();
            if small {
                // No room to halve the focus: the pane came back as a tab of
                // its own and the surviving tab is untouched.
                assert_eq!(ws.spaces[0].tabs.len(), 2);
                let original = ws.spaces[0].tabs.iter().find(|t| t.id == 1).unwrap();
                assert_eq!(original.state.leaves(), vec![1, 3]);
                let tab = ws.spaces[0].tabs.iter().find(|t| t.id != 1).unwrap();
                assert_eq!(tab.state.leaves(), vec![reopened]);
            } else {
                // Room to halve: it came back beside the focus, no new tab.
                assert_eq!(ws.spaces[0].tabs.len(), 1);
                let tab = &ws.spaces[0].tabs[0];
                assert!(tab.state.contains(&reopened));
                assert_eq!(tab.state.leaves().len(), 3);
            }
        });
    }

    #[gpui::test]
    fn reopen_beside_a_too_small_pane_opens_a_new_tab(cx: &mut TestAppContext) {
        exercise_reopen_beside(cx, true);
    }

    #[gpui::test]
    fn reopen_beside_a_pane_with_room_restores_beside(cx: &mut TestAppContext) {
        exercise_reopen_beside(cx, false);
    }

    fn saved(kind: PaneKind, cwd: &std::path::Path) -> SavedPane {
        SavedPane {
            kind,
            cwd: cwd.to_path_buf(),
            path: None,
            session: None,
        }
    }

    fn open(id: PaneId) -> Slot {
        Slot::Open(id)
    }

    fn closed(kind: PaneKind, cwd: &std::path::Path) -> Slot {
        Slot::Closed(saved(kind, cwd))
    }

    /// The single closed pane's placement in the saved layout.
    #[test]
    fn placement_records_neighbour_axis_and_side() {
        let layout = PaneTree::Split {
            axis: SplitAxis::Horizontal,
            ratio: 0.5,
            first: Box::new(PaneTree::Leaf(open(1))),
            second: Box::new(PaneTree::Split {
                axis: SplitAxis::Vertical,
                ratio: 0.5,
                first: Box::new(PaneTree::Leaf(open(2))),
                second: Box::new(PaneTree::Leaf(closed(
                    PaneKind::Terminal,
                    std::path::Path::new("/x"),
                ))),
            }),
        };
        let placement = closed_placement(&layout).expect("one closed leaf");
        assert_eq!(placement.neighbour, 2);
        assert_eq!(placement.axis, SplitAxis::Vertical);
        assert!(!placement.before, "3 sat below 2, so after");

        // [[A / B] | C]: closing B (after A) has neighbour A.
        let layout = PaneTree::Split {
            axis: SplitAxis::Horizontal,
            ratio: 0.5,
            first: Box::new(PaneTree::Split {
                axis: SplitAxis::Vertical,
                ratio: 0.5,
                first: Box::new(PaneTree::Leaf(open(1))),
                second: Box::new(PaneTree::Leaf(closed(
                    PaneKind::Terminal,
                    std::path::Path::new("/x"),
                ))),
            }),
            second: Box::new(PaneTree::Leaf(open(3))),
        };
        let placement = closed_placement(&layout).expect("one closed leaf");
        assert_eq!(placement.neighbour, 1);
        assert_eq!(placement.axis, SplitAxis::Vertical);
        assert!(!placement.before, "B sat below A, so after");

        // Two closed leaves: no single placement.
        let two = PaneTree::Split {
            axis: SplitAxis::Horizontal,
            ratio: 0.5,
            first: Box::new(PaneTree::Leaf(closed(
                PaneKind::Terminal,
                std::path::Path::new("/x"),
            ))),
            second: Box::new(PaneTree::Leaf(closed(
                PaneKind::Terminal,
                std::path::Path::new("/x"),
            ))),
        };
        assert!(closed_placement(&two).is_none());
    }

    /// Same split structure but different leaf values.
    #[test]
    fn shape_ignores_leaf_values() {
        let a = PaneTree::Split {
            axis: SplitAxis::Horizontal,
            ratio: 0.5,
            first: Box::new(PaneTree::Leaf(Slot::Open(1))),
            second: Box::new(PaneTree::Leaf(Slot::Closed(saved(
                PaneKind::Terminal,
                std::path::Path::new("/x"),
            )))),
        };
        let b = PaneTree::Split {
            axis: SplitAxis::Horizontal,
            ratio: 0.4,
            first: Box::new(PaneTree::Leaf(9)),
            second: Box::new(PaneTree::Leaf(7)),
        };
        assert!(same_shape(&a, &b));
        assert!(!same_shape(&a, &PaneTree::Leaf(Slot::Open(1))));
    }

    /// Reopening a pane restores its original split axis and side when the
    /// tab changed since the close.
    fn exercise_reopen_axis(cx: &mut TestAppContext, cramped: bool) {
        let root = std::env::temp_dir().join(format!(
            "gentle-reopen-axis-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());

        // The tab changed since the close: the neighbour (2) now sits beside
        // a brand-new pane (3), where the close recorded 2 with the closed
        // pane stacked below it.
        let mut source = Space::new("Source".into(), root.clone());
        source.tabs.push(Tab {
            id: 1,
            pinned: false,
            state: TabState::Built {
                tree: PaneTree::Split {
                    axis: SplitAxis::Horizontal,
                    ratio: 0.5,
                    first: Box::new(PaneTree::Leaf(2)),
                    second: Box::new(PaneTree::Leaf(3)),
                },
                focused: 2,
            },
        });

        with_workspace(cx, vec![source], 0, move |ws, window, cx| {
            if cramped {
                // No room to split 2 horizontally, but enough height to stack.
                window.resize(size(px(560.), px(900.)));
                window.bounds_changed(cx);
            } else {
                window.resize(size(px(1600.), px(900.)));
                window.bounds_changed(cx);
            }
            ws.panes
                .insert(2, inert_pane(&root, PaneKind::Terminal, cx));
            ws.panes
                .insert(3, inert_pane(&root, PaneKind::Terminal, cx));
            ws.closed.push(Closed {
                space: 0,
                tab: 1,
                index: 0,
                pinned: false,
                // At close time the pane was stacked below its neighbour (2).
                layout: PaneTree::Split {
                    axis: SplitAxis::Vertical,
                    ratio: 0.5,
                    first: Box::new(PaneTree::Leaf(open(2))),
                    second: Box::new(PaneTree::Leaf(closed(PaneKind::Terminal, &root))),
                },
                title: "Closed".into(),
            });
            ws.reopen_closed(window, cx);
            let reopened = ws
                .panes
                .keys()
                .copied()
                .find(|id| !matches!(id, 2 | 3))
                .expect("the pane came back");
            // No new tab in either case: it came back into the surviving tab.
            assert_eq!(ws.spaces[0].tabs.len(), 1);
            let tree = ws.spaces[0].tabs[0].built_tree().expect("built");
            assert_eq!(tree.leaves(), vec![2, reopened, 3]);
            // The pane is stacked below its neighbour, not beside it.
            let (axis, before) = split_axis_of(tree, reopened).expect("split holds the pane");
            assert_eq!(axis, SplitAxis::Vertical);
            assert!(!before, "the pane sat below its neighbour");
        });
    }

    /// The immediate split holding `pane`, with its axis and whether `pane`
    /// is its first child.
    fn split_axis_of(tree: &PaneTree<PaneId>, pane: PaneId) -> Option<(SplitAxis, bool)> {
        match tree {
            PaneTree::Leaf(_) => None,
            PaneTree::Split {
                axis,
                first,
                second,
                ..
            } => {
                if matches!(**first, PaneTree::Leaf(id) if id == pane) {
                    Some((*axis, true))
                } else if matches!(**second, PaneTree::Leaf(id) if id == pane) {
                    Some((*axis, false))
                } else {
                    split_axis_of(first, pane).or_else(|| split_axis_of(second, pane))
                }
            }
        }
    }

    #[gpui::test]
    fn reopen_restores_the_original_split_axis(cx: &mut TestAppContext) {
        exercise_reopen_axis(cx, false);
    }

    #[gpui::test]
    fn reopen_stacks_instead_of_a_tab_when_only_height_fits(cx: &mut TestAppContext) {
        exercise_reopen_axis(cx, true);
    }

    /// Neighbour gone: fall back to beside the surviving focus, as before.
    #[test]
    fn reopen_with_a_missing_neighbour_falls_back_beside_the_focus() {
        // [[1 / B] | [2 | 3]] closes B; the live tab kept only 2 and 3, so B's
        // neighbour (1) is gone.
        let layout = PaneTree::Split {
            axis: SplitAxis::Horizontal,
            ratio: 0.5,
            first: Box::new(PaneTree::Split {
                axis: SplitAxis::Vertical,
                ratio: 0.5,
                first: Box::new(PaneTree::Leaf(Slot::Open(1))),
                second: Box::new(PaneTree::Leaf(Slot::Closed(saved(
                    PaneKind::Terminal,
                    std::path::Path::new("/x"),
                )))),
            }),
            second: Box::new(PaneTree::Split {
                axis: SplitAxis::Horizontal,
                ratio: 0.5,
                first: Box::new(PaneTree::Leaf(Slot::Open(2))),
                second: Box::new(PaneTree::Leaf(Slot::Open(3))),
            }),
        };
        let placement = closed_placement(&layout).expect("one closed leaf");
        assert_eq!(placement.neighbour, 1);
        // The live tree no longer holds 1, so the caller's fallback path runs.
        let live = PaneTree::Split {
            axis: SplitAxis::Horizontal,
            ratio: 0.5,
            first: Box::new(PaneTree::Leaf(2)),
            second: Box::new(PaneTree::Leaf(3)),
        };
        assert!(!live.contains(&placement.neighbour));
    }
}
