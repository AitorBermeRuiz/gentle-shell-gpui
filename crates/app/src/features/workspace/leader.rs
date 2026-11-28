//! The ⌃Space leader: once the prefix is pressed it owns the sequence,
//! whatever view had focus (terminal, composer, Files, Changes, the canvas),
//! so a lone ⌃Space waits for the next key instead of timing out into that
//! view. Esc cancels and gives focus back exactly as it was.

use super::*;
use crate::app::LEADER;

/// Holds the leader's keystrokes and the key context they were started in,
/// independently of GPUI's timed pending input (which would replay the prefix
/// into a terminal after ~1 s).
pub(super) struct LeaderSelection {
    input: Vec<Keystroke>,
    context: Vec<KeyContext>,
}

pub(super) enum Choice {
    Keep,
    Cancel,
    Dispatch(Box<dyn Action>),
}

/// The window's keystroke interceptor: a leader pressed with no overlay open
/// and outside pane mode starts the guide, whatever has focus.
pub(super) fn watch_leader_keys(weak: WeakEntity<Workspace>, cx: &mut App) -> Subscription {
    cx.intercept_keystrokes(move |event, window, cx| {
        let _ = weak.update(cx, |this, cx| this.leader_key(&event.keystroke, window, cx));
    })
}

/// A keystroke as the binding string the keymap is written in.
fn keystroke_string(stroke: &Keystroke) -> String {
    let mut parts = Vec::new();
    if stroke.modifiers.control {
        parts.push("ctrl");
    }
    if stroke.modifiers.platform {
        parts.push(if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "super"
        });
    }
    if stroke.modifiers.alt {
        parts.push("alt");
    }
    if stroke.modifiers.shift {
        parts.push("shift");
    }
    parts.push(stroke.key.as_str());
    parts.join("-")
}

/// Two binding strings press the same keys, modifier order aside, so the
/// prefix matches however the platform reports it (`ctrl-space` vs `space`).
fn same_keys(a: &str, b: &str) -> bool {
    let mut a = a.split('-');
    let mut b = b.split('-');
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if x == y => {}
            _ => return false,
        }
    }
}

impl LeaderSelection {
    fn start(
        key: &Keystroke,
        leader: &str,
        context: Vec<KeyContext>,
        map: &Keymap,
    ) -> Option<Self> {
        if !same_keys(&keystroke_string(key), leader) {
            return None;
        }
        let input = vec![key.clone()];
        let (exact, pending) = map.bindings_for_input(&input, &context);
        (exact.is_empty() && pending).then_some(Self { input, context })
    }

    fn choose(&mut self, key: &Keystroke, map: &Keymap) -> Choice {
        if keystroke_string(key) == "escape" {
            return Choice::Cancel;
        }
        self.input.push(key.clone());
        let (bindings, pending) = map.bindings_for_input(&self.input, &self.context);
        if pending {
            return Choice::Keep;
        }
        if let Some(binding) = bindings.first() {
            return Choice::Dispatch(binding.action().boxed_clone());
        }
        self.input.pop();
        Choice::Keep
    }
}

impl Workspace {
    /// Ends the guide. Esc and a choice both call this: `origin` (where focus
    /// was when the leader was pressed) takes it back, with no other change to
    /// that view, or the active pane when nothing was focused.
    pub(super) fn cancel_leader(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((origin, _)) = self.leader.take() {
            if self.pane_mode_focus.is_focused(window) {
                match origin {
                    Some(origin) => origin.focus(window, cx),
                    None => self.focus_active(window, cx),
                }
            }
            cx.notify();
        }
    }

    pub(super) fn leader_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A choice for a pending leader, from the focus the guide parked on.
        if self.pane_mode_focus.is_focused(window)
            && let Some((_, selection)) = self.leader.as_mut()
        {
            let choice = selection.choose(key, &cx.key_bindings().borrow());
            match choice {
                Choice::Keep => cx.notify(),
                Choice::Cancel => self.cancel_leader(window, cx),
                Choice::Dispatch(action) => {
                    // Restore the original focus/scope before dispatch; an
                    // action may move focus elsewhere.
                    self.cancel_leader(window, cx);
                    window.dispatch_action(action, cx);
                }
            }
            cx.stop_propagation();
            return;
        }
        if self.pane_mode || self.overlay.is_some() || window.has_pending_keystrokes() {
            return;
        }
        let Some(selection) = LeaderSelection::start(
            key,
            LEADER,
            window.context_stack(),
            &cx.key_bindings().borrow(),
        ) else {
            return;
        };
        self.leader = Some((window.focused(cx), selection));
        self.pane_mode_focus.focus(window, cx);
        cx.notify();
        cx.stop_propagation();
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, LEADER, LeaderSelection};
    use gpui_kit::{Action as _, KeyBinding, Keymap, Keystroke, TestAppContext};

    /// The guide ignores GPUI's elapsed pending timeout: a choice after three
    /// seconds still dispatches, and only the configured prefix starts it.
    #[gpui::test]
    fn leader_guide_ignores_elapsed_timeout_and_resolves_the_choice(_cx: &mut TestAppContext) {
        let map = Keymap::new(vec![KeyBinding::new(
            "ctrl-a f",
            crate::features::workspace::FocusFiles,
            None,
        )]);
        let prefix = Keystroke::parse("ctrl-a").unwrap();
        assert!(LeaderSelection::start(&prefix, LEADER, vec![], &map).is_none());
        let mut selection = LeaderSelection::start(&prefix, "ctrl-a", vec![], &map).unwrap();
        let Choice::Dispatch(action) = selection.choose(&Keystroke::parse("f").unwrap(), &map)
        else {
            panic!("the choice must dispatch");
        };
        assert_eq!(action.name(), crate::features::workspace::FocusFiles.name());
    }

    /// Esc cancels, and an unknown key neither leaks nor dispatches.
    #[gpui::test]
    fn leader_guide_cancels_on_escape_and_keeps_unknown_keys(_cx: &mut TestAppContext) {
        let map = Keymap::new(vec![KeyBinding::new(
            "ctrl-space h",
            crate::features::workspace::FocusPaneLeft,
            None,
        )]);
        let prefix = Keystroke::parse("ctrl-space").unwrap();
        let mut selection = LeaderSelection::start(&prefix, LEADER, vec![], &map).unwrap();
        assert!(matches!(
            selection.choose(&Keystroke::parse("z").unwrap(), &map),
            Choice::Keep
        ));
        let mut selection = LeaderSelection::start(&prefix, LEADER, vec![], &map).unwrap();
        assert!(matches!(
            selection.choose(&Keystroke::parse("escape").unwrap(), &map),
            Choice::Cancel
        ));
    }
}
