//! Configuration's snapshot, loaded in phases so the dialog never waits on
//! processes or the network: the files first (shown at once), then the
//! launcher probe, then the checks only the page that shows them needs
//! (Claude Code's sign-in for Models, the Gentle Shell and Engram update
//! checks for Updates).
//!
//! Every reload bumps a generation and replaces the phase tasks; dropping a
//! task cancels it, and a result from an older generation is ignored too, so
//! a newer reload always wins over one still running.

use gpui_kit::*;

use super::{SettingsView, navigation::SettingsPage, services};

/// Which phases ran for which reload, and their tasks.
pub(super) struct SnapshotLoad {
    /// Bumped by every reload.
    generation: u64,
    /// The update check may use the npm path: the active tab's Shell does
    /// not report its update status.
    npm_updates: bool,
    /// The generation each phase last finished for; 0 for never. A nonzero
    /// value means the snapshot holds that phase's answer (a reload keeps
    /// the last one until its own arrives).
    files_in: u64,
    probed_in: u64,
    claude_in: u64,
    updates_in: u64,
    /// Models / Updates (or a refresh asking for updates) was opened in
    /// this dialog: its checks run, and run again on each reload.
    claude_wanted: bool,
    updates_wanted: bool,
    _files: Task<()>,
    _probe: Task<()>,
    _claude: Task<()>,
    _updates: Task<()>,
}

impl Default for SnapshotLoad {
    fn default() -> Self {
        Self {
            generation: 0,
            npm_updates: false,
            files_in: 0,
            probed_in: 0,
            claude_in: 0,
            updates_in: 0,
            claude_wanted: false,
            updates_wanted: false,
            _files: Task::ready(()),
            _probe: Task::ready(()),
            _claude: Task::ready(()),
            _updates: Task::ready(()),
        }
    }
}

impl SnapshotLoad {
    /// The launcher probe answered (for this or an earlier reload).
    pub(super) fn probed(&self) -> bool {
        self.probed_in != 0
    }

    /// Claude Code's sign-in was checked.
    pub(super) fn claude_checked(&self) -> bool {
        self.claude_in != 0
    }

    /// The Gentle Shell and Engram update checks answered.
    pub(super) fn updates_checked(&self) -> bool {
        self.updates_in != 0
    }
}

impl SettingsView {
    /// Read the files again, then run the phases after them. `npm_updates`:
    /// the update check may use the npm path; `refresh_updates`: run the
    /// update checks even if Updates was not opened.
    pub(super) fn start_load(
        &mut self,
        npm_updates: bool,
        refresh_updates: bool,
        cx: &mut Context<Self>,
    ) {
        let load = &mut self.load;
        load.generation += 1;
        load.npm_updates = npm_updates;
        load.updates_wanted |= refresh_updates;
        load._probe = Task::ready(());
        load._claude = Task::ready(());
        load._updates = Task::ready(());
        let generation = load.generation;
        let cwd = self.cwd.clone();
        load._files = cx.spawn(async move |this, cx| {
            let snapshot = cx
                .background_executor()
                .spawn(async move { services::snapshot::read_files(&cwd) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.load.generation != generation {
                    return;
                }
                let mut snapshot = snapshot;
                if let Some(previous) = &this.snapshot {
                    snapshot.keep_checks_of(previous, this.load.npm_updates);
                }
                this.snapshot = Some(snapshot);
                this.load.files_in = generation;
                this.adopt_shell(cx);
                this.start_probe(cx);
                if this.load.claude_wanted {
                    this.start_claude(cx);
                }
            });
        });
    }

    /// Opening `page` runs the checks only it shows, once per dialog (a
    /// reload runs them again).
    pub(super) fn page_opened(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        let load = &mut self.load;
        match page {
            SettingsPage::Models if !load.claude_wanted => {
                load.claude_wanted = true;
                if load.files_in == load.generation {
                    self.start_claude(cx);
                }
            }
            SettingsPage::Updates if !load.updates_wanted => {
                load.updates_wanted = true;
                if load.probed_in == load.generation {
                    self.start_updates(cx);
                }
            }
            _ => {}
        }
    }

    fn start_probe(&mut self, cx: &mut Context<Self>) {
        let generation = self.load.generation;
        let cwd = self.cwd.clone();
        self.load._probe = cx.spawn(async move |this, cx| {
            let probed = cx
                .background_executor()
                .spawn(async move { services::snapshot::probe_launcher(&cwd) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.load.generation != generation {
                    return;
                }
                if let Some(snapshot) = this.snapshot.as_mut() {
                    snapshot.adopt_probe(probed);
                }
                this.load.probed_in = generation;
                if this.load.updates_wanted {
                    this.start_updates(cx);
                }
                cx.notify();
            });
        });
    }

    fn start_claude(&mut self, cx: &mut Context<Self>) {
        let generation = self.load.generation;
        let has_bridge = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.has_package("npm:pi-claude-bridge"));
        self.load._claude = cx.spawn(async move |this, cx| {
            let claude_code = cx
                .background_executor()
                .spawn(async move { services::snapshot::claude_code(has_bridge) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.load.generation != generation {
                    return;
                }
                if let Some(snapshot) = this.snapshot.as_mut() {
                    snapshot.claude_code = claude_code;
                }
                this.load.claude_in = generation;
                cx.notify();
            });
        });
    }

    fn start_updates(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let generation = self.load.generation;
        let versions = snapshot.versions.clone();
        let managed = snapshot.managed;
        let npm_updates = self.load.npm_updates;
        self.load._updates = cx.spawn(async move |this, cx| {
            let (update, engram_update) =
                cx.background_executor()
                    .spawn(async move {
                        services::snapshot::check_updates(&versions, managed, npm_updates)
                    })
                    .await;
            let _ = this.update(cx, |this, cx| {
                if this.load.generation != generation {
                    return;
                }
                if let Some(snapshot) = this.snapshot.as_mut() {
                    snapshot.update = update;
                    snapshot.engram_update = engram_update;
                }
                this.load.updates_in = generation;
                cx.notify();
            });
        });
    }
}
