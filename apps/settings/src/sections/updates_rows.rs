//! The pieces the Windows Update page is built from: update item row, history row,
//! expandable toggle row, and progress bar.

use crate::page;
use gpui::{div, px, AnyElement, App, ElementId, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use shellman_core::fsops::format_size;
use shellman_core::system::update_history::Entry;
use shellman_core::system::update_logic::Outcome;
use shellman_core::system::updates::Update;
use shellman_gpui::components::pill_badge;
use shellman_gpui::theme::{Palette, Tone};
use shellman_ui::theme::glyph;

pub fn bar(fraction: f32, p: &Palette) -> gpui::Div {
    page::thin_bar(fraction, p.accent, p)
}

fn detail(u: &Update) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(kb) = &u.kb {
        parts.push(kb.clone());
    }
    if let Some(s) = u.size {
        parts.push(format_size(s));
    }
    parts.push(u.facts.status());
    parts.join("  \u{b7}  ")
}

/// One pending update row. If `action` is `Some((label, enabled))`, shows a secondary button.
pub fn update_row(
    idx: usize,
    u: &Update,
    action: Option<(&str, bool)>,
    p: &Palette,
    on_action: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let failed = u.facts.failed.is_some() && u.facts.progress.is_none() && !u.facts.restart_needed();
    let ink = if failed { p.danger_text } else { p.muted };

    let mut left_col = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(
            div()
                .text_size(px(13.5))
                .text_color(p.text)
                .overflow_x_hidden()
                .whitespace_nowrap()
                .child(u.title.clone()),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(ink)
                .overflow_x_hidden()
                .whitespace_nowrap()
                .child(detail(u)),
        );

    if let Some(prog) = u.facts.progress {
        left_col = left_col.child(bar(prog, p));
    }

    let mut right = div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(pill_badge(u.kind.label(), Tone::Neutral, p));

    if let Some((label, enabled)) = action {
        right = right.child(page::action_button(
            ("wu-opt-act", idx),
            label,
            false,
            false,
            enabled,
            p,
            on_action,
        ));
    }

    let content = div()
        .w_full()
        .py(px(4.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(left_col)
        .child(right);

    page::item(("wu-row", idx), false, content, p).into_any_element()
}

/// One past update entry inside history.
pub fn history_row(idx: usize, e: &Entry, date: &str, p: &Palette) -> AnyElement {
    let ink = if matches!(e.outcome, Outcome::Failed(_)) {
        p.danger_text
    } else {
        p.muted
    };
    let content = div()
        .w_full()
        .py(px(3.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_x_hidden()
                        .whitespace_nowrap()
                        .text_size(px(13.5))
                        .text_color(p.text)
                        .child(e.title.clone()),
                )
                .child(div().flex_shrink_0().text_size(px(12.)).text_color(p.muted).child(date.to_owned())),
        )
        .child(div().text_size(px(12.)).text_color(ink).child(e.outcome.text()));

    page::item(("wu-hist", idx), false, content, p).into_any_element()
}

/// Expandable row with chevron right/down.
pub fn toggle_row(
    id: impl Into<ElementId>,
    text: &str,
    open: bool,
    p: &Palette,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let g = if open { '\u{E70D}' } else { glyph::CHEVRON };
    let content = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .child(div().text_size(px(13.5)).text_color(p.text).child(text.to_owned()))
        .child(page::icon_glyph(g, 11.0, p.muted));

    page::item(id, false, content, p)
        .on_click(move |_, window, cx| on_click(window, cx))
        .into_any_element()
}
