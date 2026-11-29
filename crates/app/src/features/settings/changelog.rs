//! Version history in Updates. Fetch only the selected public source.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{SettingsView, layout::section, navigation::SettingsPage};
use super::services::changelog::{self, Note, Project};
use crate::shared::ui;

#[derive(Default)]
pub(super) struct Changelog {
    project: Project,
    loading: bool,
    result: Option<Result<Vec<Note>, String>>,
    expanded: Option<usize>,
    request: u64,
    _task: Option<Task<()>>,
}

impl Changelog {
    pub(super) fn needs_load(&self) -> bool {
        !self.loading && self.result.is_none()
    }
}

impl SettingsView {
    pub(crate) fn show_changelog(&mut self, cx: &mut Context<Self>) {
        self.navigate_to(SettingsPage::Updates, cx);
    }

    pub(super) fn load_changelog(&mut self, cx: &mut Context<Self>) {
        let project = self.changelog.project;
        self.changelog.loading = true;
        self.changelog.result = None;
        self.changelog.expanded = None;
        self.changelog.request = self.changelog.request.wrapping_add(1);
        let request = self.changelog.request;
        self.changelog._task = Some(cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move {
                changelog::fetch(project)
            }).await;
            let _ = this.update(cx, |this, cx| {
                if this.changelog.request == request {
                    this.changelog.loading = false;
                    this.changelog.expanded = result.as_ref().ok().filter(|rows| !rows.is_empty()).map(|_| 0);
                    this.changelog.result = Some(result);
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    pub(super) fn changelog_section(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.changelog;
        let project = state.project;
        let source = project.notes_url();
        let header = h_flex().flex_wrap().gap_1()
            .children(Project::ALL.into_iter().enumerate().map(|(index, target)| {
                Button::new(("changelog-project", index))
                    .small()
                    .map(|button| if target == project { button.primary() } else { button.ghost() })
                    .label(target.name())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.changelog.project != target {
                            this.changelog.project = target;
                            this.load_changelog(cx);
                        }
                    }))
            }));
        let body: AnyElement = if state.loading {
            h_flex().gap_2().py_3().text_xs().text_color(ui::muted())
                .child(Spinner::new().small().color(ui::accent()))
                .child("Loading public release notes…").into_any_element()
        } else {
            match &state.result {
                None => div().text_xs().text_color(ui::muted()).child("Load release notes to see what's new.").into_any_element(),
                Some(Err(error)) => div().text_xs().text_color(ui::warning()).child(error.clone()).into_any_element(),
                Some(Ok(notes)) if notes.is_empty() => div().text_xs().text_color(ui::muted()).child("No published notes found.").into_any_element(),
                Some(Ok(notes)) => v_flex().gap_2().children(notes.iter().enumerate().map(|(index, note)| {
                    let expanded = state.expanded == Some(index);
                    v_flex().min_w_0().gap_2().p_2().rounded_md()
                        .border_1().border_color(ui::border())
                        .child(h_flex().id(("changelog-version", index)).gap_2().cursor_pointer()
                            .child(Icon::new(if expanded { IconName::ChevronDown } else { IconName::ChevronRight }).small().text_color(ui::muted()))
                            .child(div().flex_1().min_w_0().text_sm().text_color(ui::fg()).child(note.title.clone()))
                            .child(div().flex_shrink_0().text_xs().text_color(ui::muted()).child(note.date.clone()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.changelog.expanded = if expanded { None } else { Some(index) };
                                cx.notify();
                            })))
                        .when(expanded, |card| {
                            card.child(div().min_w_0().text_sm().text_color(ui::fg())
                                .child(if note.body.is_empty() {
                                    "No description published.".to_string()
                                } else {
                                    note.body.clone()
                                }))
                        })
                })).into_any_element(),
            }
        };
        section(IconName::FileText, "What's new")
            .child(header)
            .child(div().text_xs().text_color(ui::muted()).child(
                "Recent public releases, not limited to the version installed on this computer.",
            ))
            .child(h_flex().gap_2().flex_wrap()
                .child(Button::new("changelog-refresh").ghost().small()
                    .icon(Icon::new(IconName::RefreshCw))
                    .label("Refresh notes").disabled(state.loading)
                    .on_click(cx.listener(|this, _, _, cx| this.load_changelog(cx))))
                .child(Button::new("changelog-source").ghost().small()
                    .icon(Icon::new(IconName::ExternalLink)).label("Open full history")
                    .on_click(move |_, _, cx| cx.open_url(&source))))
            .child(body)
    }
}
