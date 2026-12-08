//! The panel's one island: its controls on a piece of glass exactly as big as what it holds (the
//! shell hands the rectangle to the window's `GlassPanel` in the same frame). Where the glass is
//! not composed (over Remote Desktop, in high contrast), the panel paints the island itself
//! (`shellman_gpui::surface::solid_islands`).

use super::kit::R;

/// Corner radius of the island, in points: the panel's.
pub const RADIUS: f32 = crate::place::RADIUS;
/// The padding inside the island, in points.
pub const PAD: f32 = 16.0;

/// What the visible part of an island `content_h` tall is, in the window's points, scrolled by
/// `scroll_y` (0 or less) in a window `view` (width, height) big. None when none of it shows.
pub fn visible(view: (f32, f32), content_h: f32, scroll_y: f32) -> Option<R> {
    let top = scroll_y.max(0.0);
    let bottom = (content_h + scroll_y).min(view.1);
    (view.0 > 1.0 && bottom - top > 1.0).then(|| R::new(0.0, top, view.0, bottom - top))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_shows_is_glass() {
        assert_eq!(visible((360.0, 500.0), 400.0, 0.0), Some(R::new(0.0, 0.0, 360.0, 400.0)));
        // Taller than the window and scrolled: cut at both ends of the window.
        assert_eq!(visible((360.0, 500.0), 900.0, -100.0), Some(R::new(0.0, 0.0, 360.0, 500.0)));
        assert_eq!(visible((1.0, 1.0), 400.0, 0.0), None);
    }
}
