//! Local report draft and links to the appropriate issue tracker.
//! No session data, credentials or diagnostic files are uploaded.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::services::changelog::Project;
use super::{SettingsView, layout::section, navigation::SettingsPage};
use crate::shared::ui;

pub(super) struct BugReport {
    target: Project,
    description: Entity<TextareaState>,
    _subscription: Subscription,
    copied: bool,
}

impl BugReport {
    pub(super) fn new(window: &mut Window, cx: &mut Context<SettingsView>) -> Self {
        let description = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 8)
                .placeholder("Describe the problem and steps to reproduce…")
        });
        let subscription = cx.subscribe(&description, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.bug_report.copied = false;
                cx.notify();
            }
        });
        Self {
            target: Project::Desktop,
            description,
            _subscription: subscription,
            copied: false,
        }
    }
}

fn report(target: Project, description: &str, desktop_version: &str) -> String {
    format!(
        "## Component\n{}\n\n## Description\n{}\n\n## Environment\n- Desktop: {}\n- OS: {} ({})\n",
        target.name(),
        description.trim(),
        desktop_version,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

impl SettingsView {
    pub(crate) fn show_bug_report(
        &mut self,
        hint: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.navigate_to(SettingsPage::General, cx);
        self.bug_report.description.update(cx, |state, cx| {
            state.set_value(hint, window, cx);
            state.focus(window, cx);
        });
    }

    pub(super) fn bug_report_section(&self, cx: &mut Context<Self>) -> Div {
        let target = self.bug_report.target;
        let description = self.bug_report.description.read(cx).value().to_string();
        let version = super::app::version();
        let draft = report(target, &description, &version);
        let issues = target.issues_url();
        section(IconName::Info, "Report a bug")
            .child(div().text_xs().text_color(ui::muted()).child(
                "Choose the affected project. Prepare a local report, then open its issue tracker to submit it yourself.",
            ))
            .child(h_flex().gap_1().flex_wrap()
                .children(Project::REPORTS.into_iter().enumerate().map(|(index, project)| {
                    Button::new(("bug-project", index)).small()
                        .map(|button| if project == target { button.primary() } else { button.ghost() })
                        .label(project.name())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.bug_report.target = project;
                            this.bug_report.copied = false;
                            cx.notify();
                        }))
                })))
            .child(ui::section_label("Description"))
            .child(div().w_full().min_w_0().child(Textarea::new(&self.bug_report.description)))
            .child(v_flex().gap_1().p_2().rounded_md().bg(ui::well())
                .child(ui::section_label("Environment included in the draft"))
                .child(div().text_xs().text_color(ui::fg()).child(format!("Desktop {version}")))
                .child(div().text_xs().text_color(ui::muted()).child(format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH))))
            .child(div().text_xs().text_color(ui::muted()).child(
                "Only the description and environment above are copied. Diagnostics below are optional; inspect any file before attaching it manually. No transcript is collected or uploaded.",
            ))
            .child(h_flex().gap_2().flex_wrap()
                .child(Button::new("bug-copy").ghost().small().icon(Icon::new(IconName::Copy))
                    .label(if self.bug_report.copied { "Copied" } else { "Copy report" })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(draft.clone()));
                        this.bug_report.copied = true;
                        cx.notify();
                    })))
                .child(Button::new("bug-open").primary().small().icon(Icon::new(IconName::ExternalLink))
                    .label("Open issue tracker")
                    .on_click(move |_, _, cx| cx.open_url(&issues))))
    }
}

#[cfg(test)]
mod tests {
    use super::{Project, report};

    #[test]
    fn draft_contains_only_explicit_description_and_environment() {
        let draft = report(Project::Pi, "  Reproduction steps  ", "0.1.28");
        assert!(draft.contains("## Component\nPi"));
        assert!(draft.contains("## Description\nReproduction steps\n"));
        assert!(draft.contains("Desktop: 0.1.28"));
        assert!(!draft.contains("sessionFile"));
    }
}
