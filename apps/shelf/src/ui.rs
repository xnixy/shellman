//! Small element helpers the shelf, the widgets and the bar share: boxes placed at a rectangle
//! of the window, one-line text placed as the design has it (by its left edge, middle or right
//! edge, and its middle line), text measuring, the icon font, and the islands painted solid
//! where Windows composes no glass under them.

use crate::geom::{pos2, vec2, Rect};
use gpui::{div, px, Div, FontWeight, ParentElement, Rgba, SharedString, Styled, TextRun, Window};
use shellman_gpui::theme::to_rgba;
use shellman_ui::theme::{colors, Color32};

pub const FONT: &str = "Segoe UI";
pub const ICON_FONT: &str = "Segoe Fluent Icons";

pub fn rgba(c: Color32) -> Rgba {
    to_rgba(c)
}

/// A box placed at `r` (window points).
pub fn at(r: Rect) -> Div {
    div().absolute().left(px(r.left())).top(px(r.top())).w(px(r.width().max(0.0))).h(px(r.height().max(0.0)))
}

/// One line of text in a box `w` wide whose left edge is `x` and whose middle is at `y`, cut
/// with an ellipsis when too long.
pub fn line(x: f32, y: f32, w: f32, text: impl Into<SharedString>, size: f32, weight: FontWeight, color: Rgba) -> Div {
    let h = (size * 1.6).ceil();
    at(Rect::from_min_size(pos2(x, y - h / 2.0), vec2(w.max(0.0), h)))
        .flex()
        .items_center()
        .text_size(px(size))
        .line_height(px(h))
        .font_weight(weight)
        .text_color(color)
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .child(text.into())
}

/// [`line`] centred on `x`.
pub fn centred(x: f32, y: f32, w: f32, text: impl Into<SharedString>, size: f32, weight: FontWeight, color: Rgba) -> Div {
    line(x - w / 2.0, y, w, text, size, weight, color).justify_center()
}

/// [`line`] ending at `x`.
pub fn right(x: f32, y: f32, w: f32, text: impl Into<SharedString>, size: f32, weight: FontWeight, color: Rgba) -> Div {
    line(x - w, y, w, text, size, weight, color).justify_end()
}

/// A glyph of the icon font centred on (x, y).
pub fn glyph_at(x: f32, y: f32, g: char, size: f32, color: Rgba) -> Div {
    centred(x, y, size * 2.0, g.to_string(), size, FontWeight::NORMAL, color).font_family(ICON_FONT)
}

/// A 1 pt line across from `x0` to `x1` at `y`.
pub fn hline(x0: f32, x1: f32, y: f32, color: Rgba) -> Div {
    at(Rect::from_min_max(pos2(x0, y - 0.5), pos2(x1, y + 0.5))).bg(color)
}

/// How wide `text` is in the shelf's font at `size` and `weight` (points).
pub fn measure(window: &Window, text: &str, size: f32, weight: FontWeight) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let mut font = gpui::font(FONT);
    font.weight = weight;
    let run = TextRun { len: text.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().shape_line(text.to_owned().into(), px(size), &[run], None).width)
}

/// `a` toward `b` by `t`, channel by channel.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let (a, b) = (a.to_srgba_unmultiplied(), b.to_srgba_unmultiplied());
    let m = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(m(0), m(1), m(2), m(3))
}

/// One of Glasshouse's faint fills of the text colour (`row_hover`, `field`); none in high
/// contrast, where hovered and open things are outlined instead.
pub fn wash(fill: Color32) -> Color32 {
    if colors().high_contrast {
        return Color32::TRANSPARENT;
    }
    fill
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixing_goes_channel_by_channel() {
        let a = Color32::from_rgba_unmultiplied(0, 100, 200, 255);
        let b = Color32::from_rgba_unmultiplied(100, 100, 0, 255);
        assert_eq!(mix(a, b, 0.5).to_srgba_unmultiplied(), [50, 100, 100, 255]);
        assert_eq!(mix(a, b, 0.0), a);
    }
}
