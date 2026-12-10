//! The editor: one window per snip opened from the toast, with marks (pen, highlighter, arrow,
//! rectangle, text), crop and undo, and the snip copied, saved, saved as, or shown in Files.
//!
//! What is done is kept as steps on the snip (`marks::Doc`); the picture shown is the snip with
//! every step, drawn again off the UI thread after each one. A mark being drawn is painted over it
//! by GPUI until it is let go.

pub mod marks;
mod pick;
mod view;

pub use view::{open, warm_fonts};

use crate::geom::Rect;

/// Where the snip shows in the editor's canvas, and how its pixels map to the canvas's points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// The picture's top-left corner, in the window's points.
    pub origin: (f32, f32),
    /// Points per snip pixel.
    pub k: f32,
    /// The part of the snip shown (the crop), in its pixels.
    pub kept: Rect,
}

impl Frame {
    /// The kept part of a snip fitted into `area` (`[left, top, width, height]` in points) with
    /// `pad` around it, never larger than one snip pixel to one screen pixel at `scale`.
    pub fn fit(kept: Rect, area: [f32; 4], pad: f32, scale: f32) -> Frame {
        let [l, t, w, h] = area;
        let (kw, kh) = (kept.width().max(1) as f32, kept.height().max(1) as f32);
        let room = ((w - 2.0 * pad).max(1.0), (h - 2.0 * pad).max(1.0));
        let k = (1.0 / scale).min(room.0 / kw).min(room.1 / kh);
        let size = (kw * k, kh * k);
        Frame { origin: (l + (w - size.0) / 2.0, t + (h - size.1) / 2.0), k, kept }
    }

    /// The picture's size in points.
    pub fn size(&self) -> (f32, f32) {
        (self.kept.width() as f32 * self.k, self.kept.height() as f32 * self.k)
    }

    /// A point of the window as a snip pixel (not clamped).
    pub fn to_snip(&self, p: (f32, f32)) -> (f32, f32) {
        (
            (p.0 - self.origin.0) / self.k + self.kept.left as f32,
            (p.1 - self.origin.1) / self.k + self.kept.top as f32,
        )
    }

    /// A snip pixel as a point of the window.
    pub fn to_view(&self, p: (f32, f32)) -> (f32, f32) {
        (
            (p.0 - self.kept.left as f32) * self.k + self.origin.0,
            (p.1 - self.kept.top as f32) * self.k + self.origin.1,
        )
    }

    /// Whether a point of the window is on the picture.
    pub fn contains(&self, p: (f32, f32)) -> bool {
        let (w, h) = self.size();
        p.0 >= self.origin.0 && p.1 >= self.origin.1 && p.0 < self.origin.0 + w && p.1 < self.origin.1 + h
    }

    /// A snip pixel kept inside the shown part.
    pub fn clamp(&self, p: (f32, f32)) -> (f32, f32) {
        (
            p.0.clamp(self.kept.left as f32, self.kept.right as f32),
            p.1.clamp(self.kept.top as f32, self.kept.bottom as f32),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_snip_shows_pixel_for_pixel_and_centred() {
        // 300 x 200 pixels at 150%: 200 x 133.3 points, in a 1000 x 600 area.
        let f = Frame::fit(Rect::new(0, 0, 300, 200), [0.0, 44.0, 1000.0, 600.0], 24.0, 1.5);
        assert!((f.k - 1.0 / 1.5).abs() < 1e-6);
        let (w, h) = f.size();
        assert!((w - 200.0).abs() < 1e-3 && (h - 133.333).abs() < 1e-2);
        assert!((f.origin.0 - 400.0).abs() < 1e-3);
        assert!((f.origin.1 - (44.0 + (600.0 - h) / 2.0)).abs() < 1e-3);
    }

    #[test]
    fn a_large_snip_is_shrunk_to_fit() {
        let f = Frame::fit(Rect::new(0, 0, 3840, 2160), [0.0, 0.0, 1048.0, 600.0], 24.0, 1.0);
        // Height bounds it: 552 points for 2160 pixels.
        assert!((f.k - 552.0 / 2160.0).abs() < 1e-6);
        assert!((f.origin.1 - 24.0).abs() < 1e-3);
    }

    #[test]
    fn points_and_pixels_go_both_ways_through_a_crop() {
        let f = Frame::fit(Rect::new(100, 50, 300, 150), [10.0, 20.0, 400.0, 300.0], 0.0, 1.0);
        assert_eq!(f.k, 1.0);
        assert_eq!(f.origin, (110.0, 120.0));
        assert_eq!(f.to_snip((110.0, 120.0)), (100.0, 50.0));
        assert_eq!(f.to_view((300.0, 150.0)), (310.0, 220.0));
        assert!(f.contains((111.0, 121.0)));
        assert!(!f.contains((109.0, 121.0)));
        assert_eq!(f.clamp((0.0, 999.0)), (100.0, 150.0));
    }
}
