//! The small labels above the grid's sections ("MOST USED", "ALL APPS"): muted, small,
//! upper-case and letter-spaced. The font has no semibold, so spacing carries the emphasis.

use gpui::{div, px, AnyElement, IntoElement, ParentElement, Styled};
use shellman_gpui::Palette;

/// Room added after each letter, in logical pixels.
const SPACING: f32 = 0.9;

/// `title` at the left of a box `height` tall, a little below its middle (so it sits near what it
/// labels). GPUI's text has no letter spacing, so each letter is a box of its own.
pub fn label(title: &str, height: f32, p: &Palette) -> AnyElement {
    let letters: Vec<_> = title
        .to_uppercase()
        .chars()
        .map(|c| {
            // A plain space as a text of its own would shape to nothing.
            let c = if c == ' ' { '\u{00A0}' } else { c };
            div().mr(px(SPACING)).child(c.to_string())
        })
        .collect();
    div()
        .size_full()
        .flex()
        .items_center()
        .pt(px(6.0))
        .h(px(height))
        .text_size(px(11.0))
        .text_color(p.muted)
        .whitespace_nowrap()
        .children(letters)
        .into_any_element()
}
