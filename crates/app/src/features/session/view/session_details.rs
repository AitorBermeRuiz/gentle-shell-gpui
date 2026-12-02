//! Compact dashboard inside the composer's existing context popover.
//! Keep the live context estimate separate from cumulative RPC totals.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::shared::ui;

/// A row the panel draws itself: its label, already in the interface language,
/// and its value.
type Row = (String, String);

/// A row of Pi's `get_session_stats`: its label is the one
/// [`gentle_core::session_stats::rows`] emits, in English, since [`value_for`]
/// finds it by that name. Those labels are never translated here; the whole
/// statistics block stays in English with them.
type Stat = (&'static str, String);

/// The panel's own text, read where a context is in hand: its callers draw it
/// inside the popover's body, which runs again on every frame without one.
pub(super) struct DetailsText {
    /// The card's heading, and the label of its first row.
    pub conversation: String,
    pub project: String,
    pub backend: String,
    pub model: String,
    pub reasoning_effort: String,
    /// The copy button's tooltip, before the row's label.
    pub copy: String,
    pub unavailable: String,
    pub none_reported: String,
    pub loading: String,
}

/// Live usage is the primary figure, with the two supporting values beside it.
pub(super) fn context_metrics(
    rows: &[(&'static str, String, Option<String>); 3],
    color: Hsla,
) -> Div {
    let metric = |index: usize, prominent: bool| {
        let (id, label, value) = &rows[index];
        let value = value.clone();
        let selector = value
            .as_ref()
            .map(|value| format!("context-ring-{id}-{value}"));
        v_flex()
            .flex_1()
            .min_w_0()
            .gap_0p5()
            .child(ui::section_label(label.clone()))
            .child(
                div()
                    .when_some(selector, |d, selector| {
                        d.debug_selector(move || selector.clone())
                    })
                    .font_family(ui::mono())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(ui::code_rems(if prominent { 23. } else { 15. }))
                    .text_color(if prominent && value.is_some() {
                        color
                    } else if value.is_some() {
                        ui::fg()
                    } else {
                        ui::muted()
                    })
                    .child(value.unwrap_or_else(|| "—".into())),
            )
    };
    h_flex()
        .w_full()
        .gap_3()
        .items_center()
        .child(metric(2, true))
        .child(metric(0, false))
        .child(metric(1, false))
}

fn value_for<'a>(rows: &'a [Stat], label: &str) -> Option<&'a str> {
    rows.iter()
        .find(|(key, _)| *key == label)
        .map(|(_, value)| value.as_str())
}

fn metric_tile(label: &'static str, value: &str, color: Hsla) -> Div {
    let selector = format!("context-session-detail-{label}-{value}");
    ui::card()
        .flex_1()
        .min_w_0()
        .gap_1()
        .px_2()
        .py_2()
        .child(ui::section_label(label))
        .child(
            div()
                .debug_selector(move || selector.clone())
                .font_family(ui::mono())
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(ui::code_rems(17.))
                .text_color(color)
                .whitespace_normal()
                .child(value.to_owned()),
        )
}

/// Pair related metrics rather than laying every number out vertically.
/// An unreported value stays absent, including from partial responses.
fn metrics(rows: &[Stat], labels: &[&'static str]) -> Div {
    let values: Vec<_> = labels
        .iter()
        .filter_map(|&label| value_for(rows, label).map(|value| (label, value)))
        .collect();
    v_flex().gap_1p5().children(values.chunks(2).map(|pair| {
        let mut line = h_flex().w_full().gap_1p5().items_start();
        for &(label, value) in pair {
            let color = if label == "Reported cost (USD)" {
                ui::champagne()
            } else {
                ui::fg()
            };
            line = line.child(metric_tile(label, value, color));
        }
        if pair.len() == 1 {
            line = line.child(div().flex_1().min_w_0());
        }
        line
    }))
}

fn breakdown(rows: &[Stat], title: &'static str, labels: &[&'static str]) -> Option<Div> {
    let values: Vec<_> = labels
        .iter()
        .filter_map(|&label| value_for(rows, label).map(|value| (label, value)))
        .collect();
    if values.is_empty() {
        return None;
    }
    let cell = |label: &'static str, value: &str| {
        let selector = format!("context-session-detail-{label}-{value}");
        v_flex()
            .flex_1()
            .min_w_0()
            .gap_0p5()
            .child(div().text_xs().text_color(ui::muted()).child(label))
            .child(
                div()
                    .debug_selector(move || selector.clone())
                    .font_family(ui::mono())
                    .text_size(ui::code_rems(12.))
                    .text_color(ui::fg())
                    .child(value.to_owned()),
            )
    };
    Some(
        v_flex().gap_1p5().child(ui::section_label(title)).child(
            ui::well_box()
                .p_2()
                .gap_2()
                .children(values.chunks(2).map(|pair| {
                    let mut line = h_flex().w_full().gap_2();
                    for &(label, value) in pair {
                        line = line.child(cell(label, value));
                    }
                    if pair.len() == 1 {
                        line = line.child(div().flex_1().min_w_0());
                    }
                    line
                })),
        ),
    )
}

/// Long paths and identifiers don't determine the card width; the tooltip
/// and copy button retain access to the complete value.
fn metadata_row(label: &str, value: &str, copy: &str) -> Div {
    let selector = format!("context-session-detail-{label}-{value}");
    let full = value.to_owned();
    let copied = full.clone();
    h_flex()
        .w_full()
        .min_w_0()
        .gap_2()
        .items_center()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(div().text_xs().text_color(ui::muted()).child(label))
                .child(
                    div()
                        .id(SharedString::from(format!("session-metadata-{label}")))
                        .debug_selector(move || selector.clone())
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(ui::fg())
                        .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
                        .child(value.to_owned()),
                ),
        )
        .child(
            Button::new(SharedString::from(format!("session-copy-{label}")))
                .ghost()
                .xsmall()
                .icon(Icon::new(IconName::Copy))
                .tooltip(format!("{copy} {label}"))
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                }),
        )
}

pub(super) fn render_session_details(
    details: &[Row],
    stats: Option<&[Stat]>,
    failed: bool,
    texts: &DetailsText,
) -> AnyElement {
    let values = stats.unwrap_or_default();
    let mut body = v_flex()
        .debug_selector(|| "context-session-details".into())
        .min_w_0()
        .gap_3();
    // The statistics stay in English with the labels `Stat` carries: a heading
    // alone in the interface language would sit over rows naming themselves in
    // English.
    if let Some(values) = stats.filter(|values| !values.is_empty()) {
        body = body
            .child(ui::section_label("Session totals"))
            .child(metrics(
                values,
                &[
                    "Total tokens",
                    "Reported cost (USD)",
                    "Total messages",
                    "Tool calls",
                ],
            ))
            .children(breakdown(
                values,
                "Token breakdown",
                &["Input tokens", "Output tokens", "Cache read", "Cache write"],
            ))
            .children(breakdown(
                values,
                "Message breakdown",
                &["User messages", "Assistant messages", "Tool results"],
            ));
    } else {
        let message = if failed {
            &texts.unavailable
        } else if stats.is_some() {
            &texts.none_reported
        } else {
            &texts.loading
        };
        body = body.child(
            div()
                .text_xs()
                .text_color(ui::muted())
                .child(message.clone()),
        );
    }
    body.child(
        v_flex()
            .gap_1p5()
            .child(ui::section_label(texts.conversation.clone()))
            .child(
                ui::card()
                    .p_2()
                    .gap_2()
                    .children(
                        details
                            .iter()
                            .map(|(label, value)| metadata_row(label, value, &texts.copy)),
                    )
                    .children(
                        ["Session ID", "Session file"]
                            .into_iter()
                            .filter_map(|label| {
                                value_for(values, label)
                                    .map(|value| metadata_row(label, value, &texts.copy))
                            }),
                    ),
            ),
    )
    .into_any_element()
}
