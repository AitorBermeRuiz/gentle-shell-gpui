//! The command rows: the app's screens and pane commands, and the rows of
//! the backend's slash commands.

use gpui_kit::assets::IconName;
use gpui_kit::{Action, App};

use gentle_core::commands::{self, SlashCommand};

use crate::features::{session, workspace as ws};
use crate::shared::ui;

use super::{BrowserCard, CardCommand, PaletteAction, Row, TabLayout};

/// The app's own rows; a row whose command has a shortcut names the keys
/// bound to it right now (see `ui::action_keys`).
pub(super) fn screen_rows(tab_layout: TabLayout, cx: &App) -> Vec<Row> {
    let keyed = |detail: &str, action: &dyn Action| -> String {
        ui::with_action_keys(detail, action, None, cx).into()
    };
    let row = |icon, title: &str, detail: &str, action| Row {
        icon,
        title: title.into(),
        meta: String::new(),
        detail: detail.into(),
        group: "Gentle Shell",
        action,
        workspace: None,
        current: false,
    };
    let mut rows = vec![
        row(
            IconName::Users,
            "Agents",
            &ui::with_action_keys(
                "Helpers working for this session",
                &session::ToggleAgents,
                Some(session::CONTEXT),
                cx,
            ),
            PaletteAction::Agents,
        ),
        row(
            IconName::Route,
            "Profiles",
            "Model and effort per agent; profiles as tabs",
            PaletteAction::Profiles,
        ),
        row(
            IconName::RotateCcwClock,
            "Sessions",
            &keyed("Resume a previous conversation", &ws::OpenSessions),
            PaletteAction::Sessions,
        ),
        row(
            IconName::Brain,
            "Memory",
            "Browse and search Engram, the persistent memory",
            PaletteAction::Memory,
        ),
        row(
            IconName::BookOpen,
            "Architecture docs",
            "ADRs, C4, data, states and flows, written and kept current by the agent",
            PaletteAction::Docs,
        ),
        row(
            IconName::GitGraph,
            "Git",
            "Commits as a graph, branches, tags, pull, push, cherry-pick, revert and reset",
            PaletteAction::History,
        ),
        row(
            IconName::Smartphone,
            "Devices",
            "Launch an Android emulator or iOS simulator and watch it",
            PaletteAction::Devices,
        ),
        row(
            IconName::Gauge,
            "Usage & stats",
            "Subscription windows and local token/cost stats",
            PaletteAction::Usage,
        ),
        row(
            IconName::KeyRound,
            "Providers",
            "Sign in with a subscription or an API key",
            PaletteAction::Providers,
        ),
        row(
            IconName::Settings,
            "Settings",
            &keyed("Gentle Shell configuration", &ws::OpenSettings),
            PaletteAction::Settings,
        ),
        row(
            IconName::Settings,
            "Open keymap file",
            "Your shortcuts and the leader key (keymap.json)",
            PaletteAction::OpenKeymap,
        ),
        row(
            IconName::RotateCcwClock,
            "Reload keymap",
            "Apply keymap.json now, without restarting",
            PaletteAction::ReloadKeymap,
        ),
        row(
            IconName::CircleCheck,
            "Setup & requirements",
            "Check Node, Gentle Shell, providers and extras; install what's missing",
            PaletteAction::Setup,
        ),
        row(
            IconName::Sparkles,
            "Welcome screen",
            "The first-run screen: the intro, then the install sequence",
            PaletteAction::Welcome,
        ),
        row(
            IconName::Folder,
            "Browse folders",
            &keyed(
                "Open Gentle Shell in any folder, oil-style",
                &ws::OpenExplorer,
            ),
            PaletteAction::OpenExplorer,
        ),
        row(
            IconName::Terminal,
            "Install `gsd` command",
            "Type gsd in any terminal folder to open it here as a workspace",
            PaletteAction::InstallGsd,
        ),
        #[cfg(target_os = "linux")]
        row(
            IconName::Terminal,
            "Install desktop entry",
            "Add Gentle Shell to your application launcher",
            PaletteAction::DesktopEntry { install: true },
        ),
        #[cfg(target_os = "linux")]
        row(
            IconName::Terminal,
            "Remove desktop entry",
            "Remove Gentle Shell from your application launcher",
            PaletteAction::DesktopEntry { install: false },
        ),
        row(
            IconName::Plus,
            "New session",
            &ui::with_action_keys(
                "A fresh conversation in a new agent tab",
                &ws::NewTab,
                Some(session::CONTEXT),
                cx,
            ),
            PaletteAction::NewTab,
        ),
        row(
            IconName::Bot,
            "New agent tab",
            &keyed("Another agent in the same folder", &ws::NewTab),
            PaletteAction::NewTab,
        ),
        row(
            IconName::SquareTerminal,
            "New terminal tab",
            &keyed("A shell in the same folder", &ws::NewTerminalTab),
            PaletteAction::NewTerminalTab,
        ),
        row(
            IconName::PenTool,
            "New canvas tab",
            &keyed(
                "A whiteboard for ink, shapes, notes and images",
                &ws::NewCanvasTab,
            ),
            PaletteAction::NewCanvasTab,
        ),
        row(
            IconName::Building2,
            "Gentle Tower",
            "Every session as a floor of its project's building: tasks, talk, artifacts, cost",
            PaletteAction::Screen(gentle_core::commands::Screen::Tower),
        ),
        row(
            IconName::LayoutDashboard,
            "New pane (tiled)",
            &keyed(
                "Same kind of pane, tiled beside the focused one",
                &ws::TilePane,
            ),
            PaletteAction::TilePane,
        ),
        row(
            IconName::Columns2,
            "Split right",
            &keyed(
                "Same kind of pane to the right of this one",
                &ws::SplitRight,
            ),
            PaletteAction::SplitRight,
        ),
        row(
            IconName::Columns2,
            "Split left",
            &keyed("Same kind of pane to the left of this one", &ws::SplitLeft),
            PaletteAction::SplitLeft,
        ),
        row(
            IconName::Rows2,
            "Split down",
            &keyed("Same kind of pane below this one", &ws::SplitDown),
            PaletteAction::SplitDown,
        ),
        row(
            IconName::Rows2,
            "Split up",
            &keyed("Same kind of pane above this one", &ws::SplitUp),
            PaletteAction::SplitUp,
        ),
        row(
            IconName::ArrowLeft,
            "Focus pane left",
            &keyed("Move focus to the pane on the left", &ws::FocusPaneLeft),
            PaletteAction::FocusPaneLeft,
        ),
        row(
            IconName::ArrowRight,
            "Focus pane right",
            &keyed("Move focus to the pane on the right", &ws::FocusPaneRight),
            PaletteAction::FocusPaneRight,
        ),
        row(
            IconName::ArrowUp,
            "Focus pane up",
            &keyed("Move focus to the pane above", &ws::FocusPaneUp),
            PaletteAction::FocusPaneUp,
        ),
        row(
            IconName::ArrowDown,
            "Focus pane down",
            &keyed("Move focus to the pane below", &ws::FocusPaneDown),
            PaletteAction::FocusPaneDown,
        ),
        row(
            IconName::ArrowLeftRight,
            "Resize pane left",
            &keyed("Move the focused pane's left edge", &ws::ResizePaneLeft),
            PaletteAction::ResizePaneLeft,
        ),
        row(
            IconName::ArrowLeftRight,
            "Resize pane right",
            &keyed("Move the focused pane's right edge", &ws::ResizePaneRight),
            PaletteAction::ResizePaneRight,
        ),
        row(
            IconName::ArrowUpDown,
            "Resize pane up",
            &keyed("Move the focused pane's top edge", &ws::ResizePaneUp),
            PaletteAction::ResizePaneUp,
        ),
        row(
            IconName::ArrowUpDown,
            "Resize pane down",
            &keyed("Move the focused pane's bottom edge", &ws::ResizePaneDown),
            PaletteAction::ResizePaneDown,
        ),
        row(
            IconName::LayoutDashboard,
            "Pane mode",
            &keyed(
                "Sticky keys: hjkl move, HJKL resize, v s split, x close, Esc exits",
                &ws::TogglePaneMode,
            ),
            PaletteAction::TogglePaneMode,
        ),
        row(
            IconName::Bot,
            "New agent pane",
            &keyed(
                "Split with an agent beside the focused pane",
                &ws::NewAgentPane,
            ),
            PaletteAction::NewAgentPane,
        ),
        row(
            IconName::SquareTerminal,
            "New terminal pane",
            &keyed(
                "Split with a terminal beside the focused pane",
                &ws::NewTerminalPane,
            ),
            PaletteAction::NewTerminalPane,
        ),
        row(
            IconName::ExternalLink,
            "Move pane to new tab",
            "The focused pane leaves this split for a tab of its own",
            PaletteAction::MoveToNewTab,
        ),
        row(
            IconName::Ungroup,
            "Unsplit tab",
            "Every pane of this tab in a tab of its own",
            PaletteAction::UnsplitTab,
        ),
        row(
            IconName::X,
            "Close pane",
            &keyed("The last pane closes its tab", &ws::ClosePane),
            PaletteAction::ClosePane,
        ),
        row(
            IconName::RotateCcwClock,
            "Reopen closed pane",
            &keyed(
                "The last pane or tab closed, where it was",
                &ws::ReopenClosed,
            ),
            PaletteAction::ReopenClosed,
        ),
        match tab_layout {
            TabLayout::Horizontal => row(
                IconName::PanelLeft,
                "View: Show tabs vertically",
                "Move tabs from the top bar into the left sidebar",
                PaletteAction::SetTabLayout(TabLayout::Vertical),
            ),
            TabLayout::Vertical => row(
                IconName::List,
                "View: Show tabs horizontally",
                "Move tabs from the sidebar back into the top bar",
                PaletteAction::SetTabLayout(TabLayout::Horizontal),
            ),
        },
        row(
            IconName::PanelRight,
            "View: Minimal layout",
            "Switch to the saved Minimal preset",
            PaletteAction::SetLayoutPreset(crate::features::workspaces::LayoutPreset::Minimal),
        ),
        row(
            IconName::LayoutDashboard,
            "View: Expanded layout",
            "Switch to the saved Expanded preset",
            PaletteAction::SetLayoutPreset(crate::features::workspaces::LayoutPreset::Expanded),
        ),
        row(
            IconName::Files,
            "Files",
            "Show or hide the Files panel",
            PaletteAction::OpenFiles,
        ),
        row(
            IconName::GitBranch,
            "Git changes",
            "Show or hide Changes and Branches",
            PaletteAction::OpenGit,
        ),
        row(
            IconName::PanelRight,
            "Toggle Files sidebar",
            &keyed(
                "Show or hide Files / Changes / Branches on the right",
                &ws::ToggleSidebar,
            ),
            PaletteAction::ToggleSidebar,
        ),
        row(
            IconName::MessageSquare,
            "Focus composer",
            &keyed("Focus the active agent pane's composer", &ws::FocusComposer),
            PaletteAction::FocusComposer,
        ),
        row(
            IconName::Files,
            "Focus Files",
            &keyed(
                "Show the Files sidebar and focus the file tree",
                &ws::FocusFiles,
            ),
            PaletteAction::FocusFiles,
        ),
        row(
            IconName::Diff,
            "Focus Git changes",
            &keyed(
                "Show the Files sidebar and focus the changes list",
                &ws::FocusChanges,
            ),
            PaletteAction::FocusChanges,
        ),
        row(
            IconName::ArrowRight,
            "Next tab",
            &keyed("Switch to the next tab in this workspace", &ws::NextTab),
            PaletteAction::NextTab,
        ),
        row(
            IconName::ArrowLeft,
            "Previous tab",
            &keyed("Switch to the previous tab in this workspace", &ws::PrevTab),
            PaletteAction::PrevTab,
        ),
        row(
            IconName::ArrowRight,
            "Next workspace",
            &keyed(
                "Switch to the next workspace in the sidebar",
                &ws::NextWorkspace,
            ),
            PaletteAction::NextWorkspace,
        ),
        row(
            IconName::ArrowLeft,
            "Previous workspace",
            &keyed(
                "Switch to the previous workspace in the sidebar",
                &ws::PrevWorkspace,
            ),
            PaletteAction::PrevWorkspace,
        ),
        row(
            IconName::Bot,
            "Next agent",
            &keyed(
                "Switch to the next agent tab in this workspace",
                &ws::NextAgent,
            ),
            PaletteAction::NextAgent,
        ),
        row(
            IconName::Bot,
            "Previous agent",
            &keyed(
                "Switch to the previous agent tab in this workspace",
                &ws::PrevAgent,
            ),
            PaletteAction::PrevAgent,
        ),
        row(
            IconName::ArrowDown,
            "Focus next pane",
            &keyed(
                "Move focus to the next pane in this tab",
                &ws::FocusNextPane,
            ),
            PaletteAction::FocusNextPane,
        ),
        row(
            IconName::ArrowUp,
            "Focus previous pane",
            &keyed(
                "Move focus to the previous pane in this tab",
                &ws::FocusPrevPane,
            ),
            PaletteAction::FocusPrevPane,
        ),
    ];
    let tabs: [&dyn Action; 9] = [
        &ws::ActivateTab1,
        &ws::ActivateTab2,
        &ws::ActivateTab3,
        &ws::ActivateTab4,
        &ws::ActivateTab5,
        &ws::ActivateTab6,
        &ws::ActivateTab7,
        &ws::ActivateTab8,
        &ws::ActivateTab9,
    ];
    for (n, action) in (1..=9).zip(tabs) {
        rows.push(row(
            IconName::Hash,
            &format!("Go to tab {n}"),
            &keyed("Switch to a tab by number; 9 is the last tab", action),
            PaletteAction::ActivateTab(n),
        ));
    }
    rows.push(row(
        IconName::PanelLeft,
        "Browse tabs",
        &keyed(
            "Move through the tab sidebar with the arrows; Enter opens a tab",
            &ws::BrowseTabs,
        ),
        PaletteAction::BrowseTabs,
    ));
    if tab_layout == TabLayout::Vertical {
        rows.push(row(
            IconName::PanelLeft,
            "Compact or expand the tab sidebar",
            &keyed(
                "Switch the tab sidebar between its icon rail and the full panel",
                &ws::ToggleCompactSidebar,
            ),
            PaletteAction::ToggleCompactSidebar,
        ));
    }
    rows
}

/// The rows of the browser card that had the keyboard: what it can do now.
/// A maximized card restores, a floating one maximizes (a docked one stays
/// in its column); any hides or closes.
pub(super) fn card_rows(card: BrowserCard) -> Vec<Row> {
    let BrowserCard {
        stage,
        title,
        maximized,
        docked,
    } = card;
    let row = |icon, name: &str, detail: String, command| Row {
        icon,
        title: name.into(),
        meta: String::new(),
        detail,
        group: "Browser card",
        action: PaletteAction::BrowserCard { stage, command },
        workspace: None,
        current: false,
    };
    let mut rows = Vec::new();
    if maximized {
        rows.push(row(
            IconName::Minimize2,
            "Restore browser card",
            format!("{title} back to its size and place (Esc)"),
            CardCommand::Restore,
        ));
    } else if !docked {
        rows.push(row(
            IconName::Maximize2,
            "Maximize browser card",
            format!("{title} fills the window (or double-click its header)"),
            CardCommand::Maximize,
        ));
    }
    rows.push(row(
        IconName::Minus,
        "Hide browser card",
        format!("{title} waits in the instance tray"),
        CardCommand::Hide,
    ));
    rows.push(row(
        IconName::X,
        "Close browser card",
        format!("{title} closes, page and all"),
        CardCommand::Close,
    ));
    rows
}

/// The row of a slash command: `None` for commands that do nothing over RPC;
/// terminal-only Gentle Shell ones open their native screen if available;
/// unsupported commands stay visible as disabled SOON rows.
pub(super) fn command_row(command: SlashCommand) -> Option<Row> {
    let pending = command.is_soon();
    let SlashCommand {
        name,
        description: detail,
        ..
    } = command;
    if commands::hidden(&name) {
        return None;
    }
    let (group, icon) = if name.starts_with("skill:") {
        ("Skills", IconName::Zap)
    } else if name.starts_with("gentle:") {
        ("Gentle commands", IconName::Command)
    } else {
        ("Commands", IconName::Command)
    };
    let action = match commands::route(&name) {
        Some(screen) => PaletteAction::Screen(screen),
        None => PaletteAction::Command(name.clone()),
    };
    Some(Row {
        icon,
        title: format!("/{name}"),
        meta: if pending {
            "SOON".to_string()
        } else {
            String::new()
        },
        detail,
        group,
        action,
        workspace: None,
        current: false,
    })
}

#[cfg(test)]
mod tests {
    use gentle_core::commands::{Screen, SlashCommand};
    use gpui_kit::{KeyBinding, TestAppContext};

    use super::super::{BrowserCard, CardCommand, PaletteAction, TabLayout};
    use super::{card_rows, command_row, screen_rows};
    use crate::features::session;
    use crate::features::workspace::{
        NewTab, NextAgent, NextWorkspace, ToggleCompactSidebar, ToggleSidebar,
    };

    /// A row's detail and action, from the rows for `layout` right now.
    fn row(
        cx: &mut TestAppContext,
        layout: TabLayout,
        title: &str,
    ) -> Option<(String, PaletteAction)> {
        cx.update(|cx| {
            screen_rows(layout, cx)
                .into_iter()
                .find(|row| row.title == title)
                .map(|row| (row.detail, row.action))
        })
    }

    fn command(name: &str, detail: &str, terminal: bool) -> SlashCommand {
        SlashCommand {
            name: name.into(),
            description: detail.into(),
            terminal,
            pending: false,
        }
    }

    fn action(name: &str) -> Option<PaletteAction> {
        command_row(command(name, "detail", false)).map(|row| row.action)
    }

    #[gpui::test]
    fn tab_placement_command_matches_current_layout(cx: &mut TestAppContext) {
        for (current, expected_title, target, absent) in [
            (
                TabLayout::Horizontal,
                "View: Show tabs vertically",
                TabLayout::Vertical,
                "View: Show tabs horizontally",
            ),
            (
                TabLayout::Vertical,
                "View: Show tabs horizontally",
                TabLayout::Horizontal,
                "View: Show tabs vertically",
            ),
        ] {
            let rows = cx.update(|cx| screen_rows(current, cx));
            assert!(rows.iter().any(|row| {
                row.title == expected_title && row.action == PaletteAction::SetTabLayout(target)
            }));
            assert!(!rows.iter().any(|row| row.title == absent));
        }
    }

    /// The workspace and agent commands show the keys bound to them now
    /// (read from the live keymap), and none when unbound.
    #[gpui::test]
    fn workspace_and_agent_commands_show_their_live_keys(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.bind_keys([
                KeyBinding::new("ctrl-alt-]", NextWorkspace, None),
                KeyBinding::new("ctrl-space ]", NextAgent, None),
            ])
        });
        let (chord, sequence) = if cfg!(target_os = "macos") {
            ("⌃⌥]", "⌃Space ]")
        } else {
            ("Ctrl+Alt+]", "Ctrl+Space ]")
        };
        let layout = TabLayout::Horizontal;
        assert_eq!(
            row(cx, layout, "Next workspace"),
            Some((
                format!("Switch to the next workspace in the sidebar ({chord})"),
                PaletteAction::NextWorkspace
            ))
        );
        assert_eq!(
            row(cx, layout, "Previous workspace"),
            Some((
                "Switch to the previous workspace in the sidebar".to_string(),
                PaletteAction::PrevWorkspace
            ))
        );
        assert_eq!(
            row(cx, layout, "Next agent"),
            Some((
                format!("Switch to the next agent tab in this workspace ({sequence})"),
                PaletteAction::NextAgent
            ))
        );
        assert_eq!(
            row(cx, layout, "Previous agent"),
            Some((
                "Switch to the previous agent tab in this workspace".to_string(),
                PaletteAction::PrevAgent
            ))
        );
    }

    #[test]
    fn backend_commands_skip_dead_ones_and_open_native_screens() {
        assert_eq!(action("gentle:desktop"), None);
        assert_eq!(action("gentle-ui:event"), None);
        assert_eq!(action("gentle:guide"), None);
        assert_eq!(action("gentle:panel"), None);
        assert_eq!(
            command_row(command("tree", "Pending", false)).unwrap().meta,
            "SOON"
        );
        let mut future = command("gentle:future-terminal", "Future", false);
        future.pending = gentle_core::commands::extension_pending(&future.name, Some(false));
        assert_eq!(command_row(future).unwrap().meta, "SOON");
        let mut external = command("custom:command", "Third-party command", false);
        external.pending = gentle_core::commands::extension_pending(&external.name, Some(false));
        let row = command_row(external).unwrap();
        assert!(row.meta.is_empty());
        assert_eq!(row.action, PaletteAction::Command("custom:command".into()));
        assert_eq!(
            action("gentle:usage"),
            Some(PaletteAction::Screen(Screen::Usage))
        );
        assert_eq!(
            action("gentle:profiles"),
            Some(PaletteAction::Screen(Screen::Profiles))
        );
        assert_eq!(
            action("gentle:doctor"),
            Some(PaletteAction::Command("gentle:doctor".into()))
        );
        let row = command_row(command("gentle:stats", "Local stats", false)).unwrap();
        assert_eq!(
            (row.title.as_str(), row.detail.as_str(), row.meta.as_str()),
            ("/gentle:stats", "Local stats", "")
        );
    }

    #[test]
    fn browser_card_offers_what_it_can_do_now() {
        let actions = |maximized, docked| {
            card_rows(BrowserCard {
                stage: 3,
                title: "localhost:5173".into(),
                maximized,
                docked,
            })
            .into_iter()
            .map(|row| row.action)
            .collect::<Vec<_>>()
        };
        let card = |command| PaletteAction::BrowserCard { stage: 3, command };
        let (hide, close) = (card(CardCommand::Hide), card(CardCommand::Close));
        assert_eq!(
            actions(false, false),
            [card(CardCommand::Maximize), hide.clone(), close.clone()]
        );
        assert_eq!(
            actions(true, false),
            [card(CardCommand::Restore), hide.clone(), close.clone()]
        );
        assert_eq!(actions(false, true), [hide, close]);
    }

    /// "New session" opens it in a new agent tab (⌘N in an agent), never in
    /// place of the conversation shown.
    #[gpui::test]
    fn new_session_opens_a_new_agent_tab(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.bind_keys([
                KeyBinding::new("ctrl-alt-t", NewTab, None),
                KeyBinding::new("ctrl-alt-n", NewTab, Some(session::CONTEXT)),
            ])
        });
        let keys = if cfg!(target_os = "macos") {
            "⌃⌥N"
        } else {
            "Ctrl+Alt+N"
        };
        assert_eq!(
            row(cx, TabLayout::Horizontal, "New session"),
            Some((
                format!("A fresh conversation in a new agent tab ({keys})"),
                PaletteAction::NewTab
            ))
        );
    }

    /// A row names the keys bound to its command right now: none while
    /// nothing runs it, the bound keys once something does. Compacting the
    /// tab sidebar is offered only with vertical tabs.
    #[gpui::test]
    fn rows_name_their_commands_live_keys(cx: &mut TestAppContext) {
        let files = "Show or hide Files / Changes / Branches on the right";
        let compact = "Switch the tab sidebar between its icon rail and the full panel";
        assert_eq!(
            row(cx, TabLayout::Horizontal, "Toggle Files sidebar"),
            Some((files.to_string(), PaletteAction::ToggleSidebar))
        );
        assert_eq!(
            row(cx, TabLayout::Vertical, "Compact or expand the tab sidebar"),
            Some((compact.to_string(), PaletteAction::ToggleCompactSidebar))
        );
        assert_eq!(
            row(
                cx,
                TabLayout::Horizontal,
                "Compact or expand the tab sidebar"
            ),
            None
        );
        cx.update(|cx| {
            cx.bind_keys([
                KeyBinding::new("ctrl-alt-7", ToggleSidebar, None),
                KeyBinding::new("ctrl-space shift-b", ToggleCompactSidebar, None),
            ])
        });
        let (seven, leader) = if cfg!(target_os = "macos") {
            ("⌃⌥7", "⌃Space ⇧B")
        } else {
            ("Ctrl+Alt+7", "Ctrl+Space Shift+B")
        };
        assert_eq!(
            row(cx, TabLayout::Vertical, "Toggle Files sidebar"),
            Some((format!("{files} ({seven})"), PaletteAction::ToggleSidebar))
        );
        assert_eq!(
            row(cx, TabLayout::Vertical, "Compact or expand the tab sidebar"),
            Some((
                format!("{compact} ({leader})"),
                PaletteAction::ToggleCompactSidebar
            ))
        );
    }

    #[test]
    fn terminal_only_pi_built_ins_are_marked() {
        let row = command_row(command("tree", "Navigate session tree", true)).unwrap();
        assert_eq!(row.meta, "SOON");
        assert_eq!(row.action, PaletteAction::Command("tree".into()));
        assert_eq!(
            command_row(command("tree", "Tree", false)).unwrap().meta,
            "SOON"
        );
    }

    #[test]
    fn native_pi_screens_are_not_marked_terminal() {
        for (name, screen) in [
            ("model", Screen::Model),
            ("thinking", Screen::Thinking),
            ("settings", Screen::Settings),
            ("resume", Screen::Resume),
            ("login", Screen::Login),
            ("logout", Screen::Logout),
            ("session", Screen::SessionInfo),
            ("fork", Screen::Fork),
            ("hotkeys", Screen::Hotkeys),
            ("changelog", Screen::Changelog),
            ("bug", Screen::Bug),
            ("gentle:music", Screen::Music),
            ("gentle:customize", Screen::Settings),
            ("history", Screen::PromptHistory),
            ("gentle:persona", Screen::Persona),
            ("gentle:status", Screen::Status),
            ("gentle:mode", Screen::Permission),
            ("gentle:yolo", Screen::Permission),
            ("gentle:review-mode", Screen::ReviewMode),
        ] {
            let row = command_row(command(name, "Picker", true)).unwrap();
            assert!(row.meta.is_empty());
            assert_eq!(row.action, PaletteAction::Screen(screen));
        }
    }
}
