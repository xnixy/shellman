//! Content that dissolves into the panel's bottom edge, instead of being cut off flat.
//!
//! The panel is glass, so a gradient painted over the content would have to be opaque to hide it
//! (and would not match what is behind). Instead the content itself is drawn fainter towards the
//! edge: an item that reaches into the last `ZONE` logical pixels is drawn once per thin
//! horizontal band, each band clipped and with its own opacity. Items above the zone are drawn
//! once, as usual.

use gpui::{div, px, AnyElement, IntoElement, ParentElement, Styled};

/// How tall the fade-out is, in logical pixels.
pub const ZONE: f32 = 28.0;

/// Where the content ends: the y of the panel's bottom edge, in the coordinates the items are
/// placed in, and how tall one band is (one physical pixel).
#[derive(Clone, Copy)]
pub struct Fade {
    pub edge: f32,
    pub step: f32,
}

impl Fade {
    /// No fade: everything is drawn once (the content fits).
    pub fn none() -> Self {
        Self { edge: f32::INFINITY, step: 1.0 }
    }

    /// Place the item that `make` builds (filling its box) at `rect` (`[left, top, width,
    /// height]`): once at full strength when it is clear of the zone, otherwise once per band with
    /// the band's opacity.
    pub fn place(&self, rect: [f32; 4], make: &dyn Fn() -> AnyElement, out: &mut Vec<AnyElement>) {
        let [x, y, w, h] = rect;
        let bottom = y + h;
        let top = self.edge - ZONE;
        if bottom <= top {
            out.push(at(x, y, w, h, make()));
            return;
        }
        if y >= self.edge {
            return;
        }
        if y < top {
            out.push(band(rect, y, top, 1.0, make()));
        }
        // One physical pixel per band: taller bands show as stripes.
        let step = self.step.max(0.25);
        // Bands sit on one grid for every item, so neighbours line up.
        let first = ((y.max(top) - top) / step).floor();
        let mut at_y = top + first * step;
        while at_y < bottom.min(self.edge) {
            out.push(band(rect, at_y, at_y + step, opacity_at(at_y + step / 2.0 - top), make()));
            at_y += step;
        }
    }
}

/// An element in a box of its own at `x, y`.
pub fn at(x: f32, y: f32, w: f32, h: f32, child: AnyElement) -> AnyElement {
    div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).child(child).into_any_element()
}

/// The part of the item at `rect` between `from` and `to`, at `opacity`.
fn band(rect: [f32; 4], from: f32, to: f32, opacity: f32, child: AnyElement) -> AnyElement {
    let [x, y, w, h] = rect;
    let from = from.max(y);
    div()
        .absolute()
        .left(px(x))
        .top(px(from))
        .w(px(w))
        .h(px((to - from).max(0.0)))
        .overflow_hidden()
        .opacity(opacity)
        .child(at(0.0, y - from, w, h, child))
        .into_any_element()
}

/// How visible content is, `depth` logical pixels into the zone: fully at 0, not at all at `ZONE`.
fn opacity_at(depth: f32) -> f32 {
    let t = (depth / ZONE).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opacity_falls_from_one_to_zero() {
        assert_eq!(opacity_at(0.0), 1.0);
        assert_eq!(opacity_at(ZONE), 0.0);
        assert!(opacity_at(ZONE / 2.0) > 0.45 && opacity_at(ZONE / 2.0) < 0.55);
        assert!(opacity_at(4.0) > opacity_at(12.0));
    }
}
