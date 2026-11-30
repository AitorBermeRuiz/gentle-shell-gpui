//! Composition root: starts GPUI, installs themes, key bindings and menus,
//! and opens the window around the workspace.

pub mod integration;
pub(crate) mod shortcuts;

use std::path::PathBuf;

use gentle_core::interface_size;
use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::*;

use crate::features::workspace::{
    ClosePane, CloseTab, FocusNextPane, FocusPrevPane, NewCanvasTab, NewTab, NewTerminalTab,
    NextTab, PrevTab, Quit, ReopenClosed, SplitDown, SplitRight, TilePane, ToggleSidebar,
    Workspace,
};
use crate::features::workspace::{
    ExitPaneMode, FocusPaneDown, FocusPaneLeft, FocusPaneRight, FocusPaneUp, ResizePaneDown,
    ResizePaneLeft, ResizePaneRight, ResizePaneUp,
};
use crate::{
    features::app_update, features::files, features::session, features::workspace,
    platform::instance, shared::assets, shared::themes,
};

actions!(gentle, [ZoomIn, ZoomOut, ActualSize]);

/// Key context of the workspace while pane mode is on.
const PANE_MODE: &str = "GentleWorkspace && pane_mode";

/// Sticky pane mode bindings: active while the workspace root carries the
/// `pane_mode` context flag.
fn pane_mode_bindings() -> Vec<KeyBinding> {
    let c = Some(PANE_MODE);
    vec![
        KeyBinding::new("h", FocusPaneLeft, c),
        KeyBinding::new("j", FocusPaneDown, c),
        KeyBinding::new("k", FocusPaneUp, c),
        KeyBinding::new("l", FocusPaneRight, c),
        KeyBinding::new("shift-h", ResizePaneLeft, c),
        KeyBinding::new("shift-j", ResizePaneDown, c),
        KeyBinding::new("shift-k", ResizePaneUp, c),
        KeyBinding::new("shift-l", ResizePaneRight, c),
        KeyBinding::new("v", SplitRight, c),
        KeyBinding::new("s", SplitDown, c),
        KeyBinding::new("x", ClosePane, c),
        KeyBinding::new("escape", ExitPaneMode, c),
        KeyBinding::new("enter", ExitPaneMode, c),
    ]
}

/// Runs the app until its last window closes. `requests` carries later
/// launches' folders and prompts to this window.
pub fn run(
    folder: Option<PathBuf>,
    prompt: Option<String>,
    url: Option<String>,
    requests: async_channel::Receiver<instance::Incoming>,
) {
    let app = gpui_kit::application().with_assets(assets::AppAssets);
    // Under a Wayland session the window runs on XWayland, where the in-app
    // browser can embed (`platform::display`).
    #[cfg(target_os = "linux")]
    let app = match crate::platform::display::windowing() {
        Some(request) => app.with_windowing(request),
        None => app,
    };
    app.run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        themes::init(cx);
        crate::features::browser::init(cx);
        #[cfg(target_os = "macos")]
        crate::platform::icons::set_dock_icon();
        app_update::init(cx);
        crate::features::hydration::init(cx);
        crate::shared::kisses::init(cx);
        crate::shared::panel_borders::init(cx);
        crate::features::genui::mode::init(cx);
        crate::features::session::input_style::init(cx);
        crate::shared::vim_keys::init(cx);
        crate::features::backend::init(cx);
        workspace::last_tab::init(cx);
        crate::features::diagnostics::start(cx);

        bind_keys(cx);
        cx.on_action(|_: &ZoomIn, cx| step_interface_size(interface_size::bigger, cx));
        cx.on_action(|_: &ZoomOut, cx| step_interface_size(interface_size::smaller, cx));
        cx.on_action(|_: &ActualSize, cx| themes::set_interface_size(interface_size::DEFAULT, cx));
        set_menus(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(size(px(1280.), px(820.)), cx)),
            window_min_size: Some(size(px(720.), px(480.))),
            window_background: WindowBackgroundAppearance::Blurred,
            titlebar: Some(TitlebarOptions {
                title: Some("Gentle Shell".into()),
                appears_transparent: true,
                // Centered in the 36 px title bar (workspace.rs).
                traffic_light_position: Some(point(px(14.), px(11.))),
            }),
            app_id: Some("dev.gentle-shell.gpui".into()),
            #[cfg(target_os = "linux")]
            icon: crate::platform::icons::window_icon(),
            ..TitleBar::window_options()
        };
        integration::register(cx);
        let (handle, workspace) = gpui_kit::open_window(options, cx, |window, cx| {
            let workspace = cx
                .new(|cx| Workspace::new(folder.clone(), prompt.clone(), url.clone(), window, cx));
            integration::attach_sidebar(&workspace, window, cx);
            // Closing the window quits: ask first when work would stop.
            let closing = workspace.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                closing
                    .update(cx, |w, cx| w.may_close(window, cx))
                    .unwrap_or(true)
            });
            workspace
        })
        .expect("failed to open the Gentle Shell window");
        // ⌘Q / Ctrl+Q and the menu's Quit ask first too. A key's action
        // arrives while the window is busy dispatching it: ask after.
        let quitting = workspace.downgrade();
        cx.on_action(move |_: &Quit, cx| {
            let quitting = quitting.clone();
            cx.defer(move |cx| {
                let asked = handle.update(cx, |_, window, cx| {
                    quitting.update(cx, |w, cx| w.request_quit(window, cx))
                });
                if !matches!(asked, Ok(Ok(()))) {
                    cx.quit();
                }
            });
        });
        // Requests from later launches: bring this window forward and act on them.
        // Weak, so quitting releases the workspace (and stops its tabs' backends).
        let workspace = workspace.downgrade();
        cx.spawn(async move |cx| {
            while let Ok(incoming) = requests.recv().await {
                let request = match incoming {
                    instance::Incoming::Open(request) => request,
                    instance::Incoming::Workspace { command, reply } => {
                        let activate = matches!(
                            &command,
                            gentle_core::workspace_commands::Command::Create { .. }
                                | gentle_core::workspace_commands::Command::Switch { .. }
                        );
                        let answered = handle.update(cx, |_, window, cx| {
                            workspace.update(cx, |w, cx| w.workspace_command(command, window, cx))
                        });
                        let result = match answered {
                            Ok(Ok(result)) => result,
                            _ => Err("The window is closed".into()),
                        };
                        if activate && result.is_ok() {
                            cx.update(|cx| cx.activate(true));
                        }
                        let _ = reply.send(result);
                        continue;
                    }
                    // An agent driving a page doesn't pull the window forward.
                    instance::Incoming::Browser { op, reply } => {
                        let answered = handle.update(cx, |_, window, cx| {
                            workspace.update(cx, |w, cx| {
                                w.browser_request(op, reply.clone(), window, cx)
                            })
                        });
                        if !matches!(answered, Ok(Ok(()))) {
                            let _ = reply.send(gentle_core::browser::error(
                                "closed",
                                "the window is closed",
                            ));
                        }
                        continue;
                    }
                };
                // An agent's `gentle-device` doesn't pull the window forward.
                let activate = request.device.is_none();
                let _ = handle.update(cx, |_, window, cx| {
                    if activate {
                        window.activate_window();
                    }
                    let _ = workspace.update(cx, |w, cx| w.open_request(request, window, cx));
                });
                if activate {
                    cx.update(|cx| cx.activate(true));
                }
            }
        })
        .detach();
        cx.activate(true);
    });
}

/// The interface size one step from the current one, in every window.
fn step_interface_size(step: fn(u16) -> u16, cx: &mut App) {
    let now = cx.global::<themes::Themes>().interface_size;
    themes::set_interface_size(step(now), cx);
}

crate::app::shortcuts::define_shortcuts! {
    bind_app_shortcuts, shortcut_catalog;
    ("Workspaces & tabs", "New agent tab", if cfg!(target_os = "macos") { "cmd-t" } else { "ctrl-t" }, NewTab, None),
    ("Workspaces & tabs", "New terminal tab", if cfg!(target_os = "macos") { "cmd-shift-t" } else { "ctrl-shift-t" }, NewTerminalTab, None),
    ("Workspaces & tabs", "New canvas tab", if cfg!(target_os = "macos") { "cmd-shift-e" } else { "ctrl-alt-shift-e" }, NewCanvasTab, None),
    ("Workspaces & tabs", "Close pane", if cfg!(target_os = "macos") { "cmd-w" } else { "ctrl-w" }, ClosePane, None),
    ("Workspaces & tabs", "Close tab", if cfg!(target_os = "macos") { "cmd-shift-w" } else { "ctrl-shift-w" }, CloseTab, None),
    ("Workspaces & tabs", "Reopen closed pane or tab", if cfg!(target_os = "macos") { "cmd-alt-t" } else { "ctrl-alt-shift-t" }, ReopenClosed, None),
    ("Workspaces & tabs", "Next tab", "ctrl-tab", NextTab, None),
    ("Workspaces & tabs", "Previous tab", "ctrl-shift-tab", PrevTab, None),
    ("Workspaces & tabs", "Tile pane", if cfg!(target_os = "macos") { "cmd-d" } else { "ctrl-shift-d" }, TilePane, None),
    ("Workspaces & tabs", "Split down", if cfg!(target_os = "macos") { "cmd-shift-d" } else { "ctrl-shift-e" }, SplitDown, None),
    ("Workspaces & tabs", "Focus next pane", if cfg!(target_os = "macos") { "cmd-]" } else { "ctrl-]" }, FocusNextPane, None),
    ("Workspaces & tabs", "Focus previous pane", if cfg!(target_os = "macos") { "cmd-[" } else { "ctrl-[" }, FocusPrevPane, None),
    #[cfg(not(target_os = "macos"))]
    ("Workspaces & tabs", "Focus next pane (alternative)", "f6", FocusNextPane, None),
    #[cfg(not(target_os = "macos"))]
    ("Workspaces & tabs", "Focus previous pane (alternative)", "shift-f6", FocusPrevPane, None),
    ("Navigation", "Toggle Files sidebar", if cfg!(target_os = "macos") { "cmd-b" } else { "ctrl-b" }, ToggleSidebar, None),
    ("Navigation", "Quit application", if cfg!(target_os = "macos") { "cmd-q" } else { "ctrl-q" }, Quit, None),
    ("Navigation", "Close overlay", "escape", workspace::CloseOverlay, Some("GentleWorkspace")),
    ("Navigation", "Restore maximized browser card", "escape", crate::features::browser::RestoreCard, Some(crate::features::browser::CONTEXT)),
    ("Agents", "Abort or dismiss", "escape", session::Abort, Some("GentleSession && !pane_mode")),
    ("Agents", "Stop response", if cfg!(target_os = "macos") { "cmd-." } else { "ctrl-." }, session::Stop, Some(session::CONTEXT)),
    ("Agents", "Toggle Agents panel", if cfg!(target_os = "macos") { "cmd-shift-a" } else { "ctrl-shift-a" }, session::ToggleAgents, Some(session::CONTEXT)),
    ("Agents", "New session", if cfg!(target_os = "macos") { "cmd-n" } else { "ctrl-n" }, session::NewSession, Some(session::CONTEXT)),
    ("Navigation", "Command palette", if cfg!(target_os = "macos") { "cmd-k" } else { "ctrl-k" }, workspace::OpenPalette, None),
    ("Navigation", "Open folder", if cfg!(target_os = "macos") { "cmd-o" } else { "ctrl-o" }, workspace::OpenExplorer, None),
    ("Navigation", "Switch workspace", if cfg!(target_os = "macos") { "ctrl-cmd-k" } else { "ctrl-alt-k" }, workspace::OpenWorkspaces, None),
    ("Navigation", "Sessions", if cfg!(target_os = "macos") { "cmd-shift-o" } else { "ctrl-shift-o" }, workspace::OpenSessions, None),
    ("Navigation", "Configuration", if cfg!(target_os = "macos") { "cmd-," } else { "ctrl-," }, workspace::OpenSettings, None),
    ("Interface", "", if cfg!(target_os = "macos") { "cmd-=" } else { "ctrl-=" }, ZoomIn, None),
    ("Interface", "Zoom in", if cfg!(target_os = "macos") { "cmd-+" } else { "ctrl-+" }, ZoomIn, None),
    ("Interface", "", if cfg!(target_os = "macos") { "cmd-shift-=" } else { "ctrl-shift-=" }, ZoomIn, None),
    ("Interface", "Zoom out", if cfg!(target_os = "macos") { "cmd--" } else { "ctrl--" }, ZoomOut, None),
    ("Interface", "Reset zoom", if cfg!(target_os = "macos") { "cmd-0" } else { "ctrl-0" }, ActualSize, None),
}

fn bind_keys(cx: &mut App) {
    bind_app_shortcuts(cx);
    cx.bind_keys(pane_mode_bindings());

    // Off macOS these global chords are control keys a shell or vim needs.
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys(
        TERMINAL_KEEPS
            .iter()
            .map(|keys| KeyBinding::new(keys, NoAction, Some("Terminal"))),
    );

    files::bind_keys(cx);
    crate::features::canvas::bind_keys(cx);
}

/// Global chords off macOS that a focused terminal receives instead.
#[cfg(not(target_os = "macos"))]
const TERMINAL_KEEPS: [&str; 8] = [
    "ctrl-t", "ctrl-w", "ctrl-b", "ctrl-k", "ctrl-o", "ctrl-q", "ctrl-[", "ctrl-]",
];

fn set_menus(cx: &mut App) {
    cx.set_menus(vec![Menu {
        name: "Gentle Shell".into(),
        items: vec![
            MenuItem::action("New Tab", NewTab),
            MenuItem::action("New Terminal Tab", NewTerminalTab),
            MenuItem::action("New Canvas Tab", NewCanvasTab),
            MenuItem::action("New Pane (Tiled)", TilePane),
            MenuItem::action("Split Right", SplitRight),
            MenuItem::action("Split Down", SplitDown),
            MenuItem::action("Close Pane", ClosePane),
            MenuItem::action("Close Tab", CloseTab),
            MenuItem::action("Reopen Closed Pane", ReopenClosed),
            MenuItem::separator(),
            MenuItem::action("Toggle Sidebar", ToggleSidebar),
            MenuItem::action("Configuration…", workspace::OpenSettings),
            MenuItem::separator(),
            MenuItem::action("Zoom In", ZoomIn),
            MenuItem::action("Zoom Out", ZoomOut),
            MenuItem::action("Actual Size", ActualSize),
            MenuItem::separator(),
            MenuItem::action("Quit Gentle Shell", Quit),
        ],
        disabled: false,
    }]);
}

#[cfg(test)]
mod tests {
    use super::pane_mode_bindings;
    use gpui_kit::OperatingSystem;

    #[cfg(not(target_os = "macos"))]
    use gpui_kit::TestAppContext;

    #[test]
    fn pane_mode_bindings_map_each_key_to_its_action() {
        let got: Vec<(String, &'static str)> = pane_mode_bindings()
            .iter()
            .map(|binding| {
                let keystrokes = binding.keystrokes();
                assert_eq!(
                    keystrokes.len(),
                    1,
                    "pane-mode bindings are single keystrokes"
                );
                (
                    keystrokes[0].unparse(OperatingSystem::Mac),
                    binding.action().name(),
                )
            })
            .collect();
        let expected: Vec<(String, &str)> = vec![
            ("h".into(), "gentle::FocusPaneLeft"),
            ("j".into(), "gentle::FocusPaneDown"),
            ("k".into(), "gentle::FocusPaneUp"),
            ("l".into(), "gentle::FocusPaneRight"),
            ("shift-h".into(), "gentle::ResizePaneLeft"),
            ("shift-j".into(), "gentle::ResizePaneDown"),
            ("shift-k".into(), "gentle::ResizePaneUp"),
            ("shift-l".into(), "gentle::ResizePaneRight"),
            ("v".into(), "gentle::SplitRight"),
            ("s".into(), "gentle::SplitDown"),
            ("x".into(), "gentle::ClosePane"),
            ("escape".into(), "gentle::ExitPaneMode"),
            ("enter".into(), "gentle::ExitPaneMode"),
        ];
        assert_eq!(got, expected);
    }

    /// Off macOS a focused terminal receives the shell/vim control keys;
    /// elsewhere the same chords keep their command.
    #[cfg(not(target_os = "macos"))]
    #[gpui::test]
    fn terminals_keep_their_control_keys_off_macos(cx: &mut TestAppContext) {
        use gpui::{KeyContext, Keystroke};
        use gpui_kit::Action as _;

        use crate::features::workspace::{
            ClosePane, FocusNextPane, FocusPrevPane, NewTab, NewTerminalTab, OpenExplorer,
            OpenPalette, Quit, ToggleSidebar,
        };

        cx.update(gpui_kit::init);
        cx.update(super::bind_keys);
        let workspace = KeyContext::parse("GentleWorkspace").unwrap();
        let terminal = KeyContext::parse("Terminal").unwrap();
        let resolve = |cx: &mut TestAppContext, keys: &'static str, stack: &[KeyContext]| {
            let input = [Keystroke::parse(keys).unwrap()];
            cx.update(|cx| {
                cx.key_bindings()
                    .borrow()
                    .bindings_for_input(&input, stack)
                    .0
                    .iter()
                    .map(|b| b.action().name().to_string())
                    .collect::<Vec<_>>()
            })
        };
        let in_terminal = [workspace.clone(), terminal];
        let elsewhere = [workspace];
        for (keys, action) in [
            ("ctrl-t", NewTab.name()),
            ("ctrl-w", ClosePane.name()),
            ("ctrl-b", ToggleSidebar.name()),
            ("ctrl-k", OpenPalette.name()),
            ("ctrl-o", OpenExplorer.name()),
            ("ctrl-q", Quit.name()),
            ("ctrl-[", FocusPrevPane.name()),
            ("ctrl-]", FocusNextPane.name()),
        ] {
            assert_eq!(
                resolve(cx, keys, &in_terminal),
                Vec::<String>::new(),
                "{keys}"
            );
            assert_eq!(resolve(cx, keys, &elsewhere), [action], "{keys}");
        }
        // F6 / Shift+F6 stay the app's everywhere: the way out of a terminal
        // pane from the keyboard.
        for (keys, action) in [
            ("f6", FocusNextPane.name()),
            ("shift-f6", FocusPrevPane.name()),
        ] {
            assert_eq!(resolve(cx, keys, &in_terminal), [action], "{keys}");
            assert_eq!(resolve(cx, keys, &elsewhere), [action], "{keys}");
        }
        // Chords with shift stay app commands inside a terminal.
        assert_eq!(
            resolve(cx, "ctrl-shift-t", &in_terminal),
            [NewTerminalTab.name()]
        );
    }
}
