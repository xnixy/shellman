//! A titled slider row over a 0..1 range, used by Mouse & keyboard and Accessibility.

use crate::page;
use gpui::{div, px, AnyElement, App, ElementId, IntoElement, ParentElement, Styled, Window};
use shellman_gpui::slider;
use shellman_gpui::theme::Palette;

/// Renders a row with `title` on the left, slider (`at` in `0.0..=1.0`) and `shown` label on the right.
pub fn show(
    id: impl Into<ElementId>,
    key: u64,
    title: &str,
    at: f32,
    shown: &str,
    p: &Palette,
    on_change: impl Fn(f32, &mut Window, &mut App) + Clone + 'static,
) -> AnyElement {
    let slider_el = div().w(px(210.)).child(slider::slider(
        id,
        key,
        at.clamp(0.0, 1.0),
        false,
        p.accent,
        p,
        on_change,
    ));
    let val_el = div()
        .min_w(px(80.))
        .text_size(px(12.5))
        .text_color(p.muted)
        .flex()
        .justify_end()
        .child(shown.to_owned());
    page::row(
        title,
        "",
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(slider_el)
            .child(val_el),
        p,
    )
    .into_any_element()
}
