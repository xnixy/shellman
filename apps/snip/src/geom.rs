//! Where things are, in the two units a snip deals in: physical pixels on the virtual desktop
//! (captures, windows, the snip itself) and each overlay's points (what GPUI draws in, its
//! monitor's pixels divided by that monitor's scale). Monitors may each have their own scale, so
//! nothing converts between monitors in points: a point is always turned into pixels by the
//! monitor it lies on. Pure arithmetic, tested without windows.

/// A rectangle in physical pixels on the virtual desktop; `right` and `bottom` are exclusive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }

    /// The pixels between two corner pixels of a drag, both included, whichever way it went.
    pub fn spanning(a: (i32, i32), b: (i32, i32)) -> Self {
        Self::new(a.0.min(b.0), a.1.min(b.1), a.0.max(b.0) + 1, a.1.max(b.1) + 1)
    }

    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub fn is_empty(&self) -> bool {
        self.width() <= 0 || self.height() <= 0
    }

    pub fn contains(&self, (x, y): (i32, i32)) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    /// The part both share, if any.
    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let r = Rect::new(self.left.max(o.left), self.top.max(o.top), self.right.min(o.right), self.bottom.min(o.bottom));
        (!r.is_empty()).then_some(r)
    }

    /// The same rectangle `dx`, `dy` further on.
    pub fn moved(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(self.left + dx, self.top + dy, self.right + dx, self.bottom + dy)
    }

    /// The smallest rectangle holding every point (pixel centres are the points' own pixels).
    pub fn around(points: &[(i32, i32)]) -> Option<Rect> {
        let first = points.first()?;
        let mut r = Rect::spanning(*first, *first);
        for &(x, y) in points {
            r = Rect::new(r.left.min(x), r.top.min(y), r.right.max(x + 1), r.bottom.max(y + 1));
        }
        Some(r)
    }
}

/// One monitor as the overlay sees it: where it is, in physical pixels, and its scale (pixels
/// per point: 1.5 at 150%).
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// Windows' name for it (`\\.\DISPLAY1`).
    pub device: String,
    pub rect: Rect,
    pub scale: f32,
}

impl Screen {
    /// The pixel under a point of this monitor's overlay (points from its top-left corner),
    /// kept on the monitor.
    pub fn pixel(&self, x: f32, y: f32) -> (i32, i32) {
        let px = self.rect.left + (x * self.scale).floor() as i32;
        let py = self.rect.top + (y * self.scale).floor() as i32;
        (px.clamp(self.rect.left, self.rect.right - 1), py.clamp(self.rect.top, self.rect.bottom - 1))
    }

    /// Where a rectangle of the desktop falls on this monitor's overlay, in its points
    /// (`[left, top, width, height]`), cut to the monitor; None if it is elsewhere.
    pub fn points(&self, r: &Rect) -> Option<[f32; 4]> {
        let r = r.intersect(&self.rect)?;
        let s = self.scale;
        Some([
            (r.left - self.rect.left) as f32 / s,
            (r.top - self.rect.top) as f32 / s,
            r.width() as f32 / s,
            r.height() as f32 / s,
        ])
    }

    /// This monitor's size in its own points.
    pub fn size_points(&self) -> (f32, f32) {
        (self.rect.width() as f32 / self.scale, self.rect.height() as f32 / self.scale)
    }
}

/// Which monitor holds a pixel.
pub fn screen_at(screens: &[Screen], p: (i32, i32)) -> Option<usize> {
    screens.iter().position(|s| s.rect.contains(p))
}

/// The part of one monitor's capture that goes into a snip: from `src` (in that capture's own
/// pixels, its top-left corner 0, 0) to `dst` (from the snip's top-left corner).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub screen: usize,
    pub src: Rect,
    pub dst: (i32, i32),
}

/// What each monitor gives to a snip of `rect`, which may span several (a window across two
/// monitors). Pixels of `rect` on no monitor are in no piece.
pub fn pieces(rect: &Rect, screens: &[Screen]) -> Vec<Piece> {
    screens
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let part = rect.intersect(&s.rect)?;
            Some(Piece {
                screen: i,
                src: part.moved(-s.rect.left, -s.rect.top),
                dst: (part.left - rect.left, part.top - rect.top),
            })
        })
        .collect()
}

/// The desktop's pixels that lie on some monitor of `screens`, cut from `rect`: a snip never
/// reaches past the monitors' outer edges.
pub fn on_screens(rect: &Rect, screens: &[Screen]) -> Option<Rect> {
    let parts: Vec<Rect> = screens.iter().filter_map(|s| rect.intersect(&s.rect)).collect();
    let first = *parts.first()?;
    Some(parts.iter().fold(first, |a, r| Rect::new(a.left.min(r.left), a.top.min(r.top), a.right.max(r.right), a.bottom.max(r.bottom))))
}

/// Fits `w` x `h` into `max_w` x `max_h` keeping its shape, never enlarging it.
pub fn fit(w: f32, h: f32, max_w: f32, max_h: f32) -> (f32, f32) {
    if w <= 0.0 || h <= 0.0 {
        return (0.0, 0.0);
    }
    let k = (max_w / w).min(max_h / h).min(1.0);
    (w * k, h * k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This machine's kind of set-up: a 4K monitor at 150% in the middle, a 1440p one at 100%
    /// to its left and a 1080p one at 125% to its right, its top a little lower.
    fn three() -> Vec<Screen> {
        vec![
            Screen { device: r"\\.\DISPLAY1".into(), rect: Rect::new(0, 0, 3840, 2160), scale: 1.5 },
            Screen { device: r"\\.\DISPLAY2".into(), rect: Rect::new(-2560, 0, 0, 1440), scale: 1.0 },
            Screen { device: r"\\.\DISPLAY3".into(), rect: Rect::new(3840, 200, 5760, 1280), scale: 1.25 },
        ]
    }

    #[test]
    fn a_drag_spans_both_corner_pixels_whichever_way_it_went() {
        assert_eq!(Rect::spanning((10, 20), (12, 25)), Rect::new(10, 20, 13, 26));
        assert_eq!(Rect::spanning((12, 25), (10, 20)), Rect::new(10, 20, 13, 26));
        let one = Rect::spanning((5, 5), (5, 5));
        assert_eq!((one.width(), one.height()), (1, 1));
        assert_eq!(Rect::around(&[(3, 9), (1, 4), (7, 6)]), Some(Rect::new(1, 4, 8, 10)));
        assert_eq!(Rect::around(&[]), None);
    }

    #[test]
    fn points_become_pixels_by_their_own_monitors_scale() {
        let s = three();
        // 100 points into the 150% monitor is 150 pixels; into the 125% one, 125 past its corner.
        assert_eq!(s[0].pixel(100.0, 10.0), (150, 15));
        assert_eq!(s[1].pixel(100.0, 10.0), (-2460, 10));
        assert_eq!(s[2].pixel(100.0, 10.0), (3965, 212));
        // The far edge stays on the monitor.
        let (w, h) = s[0].size_points();
        assert_eq!((w, h), (2560.0, 1440.0));
        assert_eq!(s[0].pixel(w, h), (3839, 2159));
        assert_eq!(s[2].pixel(-5.0, -5.0), (3840, 200));
    }

    #[test]
    fn pixels_become_points_on_each_monitor_they_touch() {
        let s = three();
        // A window across the middle and right monitors.
        let window = Rect::new(3540, 300, 4140, 700);
        assert_eq!(s[0].points(&window), Some([2360.0, 200.0, 200.0, 266.66666]));
        assert_eq!(s[2].points(&window), Some([0.0, 80.0, 240.0, 320.0]));
        assert_eq!(s[1].points(&window), None);
        assert_eq!(screen_at(&s, (-1, 0)), Some(1));
        assert_eq!(screen_at(&s, (3840, 199)), None, "above the right monitor's top");
    }

    #[test]
    fn a_snip_across_monitors_takes_a_piece_of_each() {
        let s = three();
        let snip = Rect::new(3740, 150, 3940, 250);
        let p = pieces(&snip, &s);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0], Piece { screen: 0, src: Rect::new(3740, 150, 3840, 250), dst: (0, 0) });
        // The right monitor starts at y 200: its piece goes 50 rows down the snip.
        assert_eq!(p[1], Piece { screen: 2, src: Rect::new(0, 0, 100, 50), dst: (100, 50) });
        assert!(pieces(&Rect::new(-9000, 0, -8000, 10), &s).is_empty());
    }

    #[test]
    fn snips_stop_at_the_monitors_outer_edges() {
        let s = three();
        assert_eq!(on_screens(&Rect::new(-3000, -50, -2400, 100), &s), Some(Rect::new(-2560, 0, -2400, 100)));
        assert_eq!(on_screens(&Rect::new(5000, 100, 6000, 300), &s), Some(Rect::new(5000, 200, 5760, 300)));
        assert_eq!(on_screens(&Rect::new(9000, 0, 9100, 10), &s), None);
    }

    #[test]
    fn fit_keeps_the_shape_and_never_enlarges() {
        assert_eq!(fit(3840.0, 2160.0, 320.0, 320.0), (320.0, 180.0));
        assert_eq!(fit(100.0, 400.0, 320.0, 200.0), (50.0, 200.0));
        assert_eq!(fit(100.0, 50.0, 320.0, 200.0), (100.0, 50.0));
        assert_eq!(fit(0.0, 50.0, 320.0, 200.0), (0.0, 0.0));
    }
}
