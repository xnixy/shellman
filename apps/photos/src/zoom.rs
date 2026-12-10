//! Where the picture sits in the viewer: how far it is zoomed and where it has been dragged to.
//!
//! Sizes and positions are in the window's logical pixels; "100%" means one picture pixel to one
//! screen (device) pixel, so a picture at 100% looks the same at any display scale. A picture is
//! fitted to the window, but never enlarged past 100% to fit.

/// The zoom steps Ctrl and + or - go through, as percentages.
const STEPS: [f32; 17] = [5.0, 10.0, 12.5, 16.7, 25.0, 33.3, 50.0, 66.7, 100.0, 150.0, 200.0, 300.0, 400.0, 600.0, 800.0, 1600.0, 3200.0];
/// How much one notch of the mouse wheel zooms.
const WHEEL: f32 = 1.2;
/// The furthest in, as a percentage.
const MAX_PERCENT: f32 = 3200.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    /// The picture's size in its own pixels (as shown, so after any turn).
    pub image: (f32, f32),
    /// The area it is shown in.
    pub viewport: (f32, f32),
    /// Device pixels per logical pixel (the display scale: 1.5 at 150%).
    pub scale_factor: f32,
    /// Logical pixels per picture pixel.
    pub scale: f32,
    /// Where the picture's centre is in the viewport.
    pub centre: (f32, f32),
    /// Whether it follows the window's size (fitted) or stays where it was put.
    pub fitted: bool,
}

impl Zoom {
    /// A picture of `image` pixels fitted into `viewport`.
    pub fn new(image: (f32, f32), viewport: (f32, f32), scale_factor: f32) -> Self {
        let mut z = Zoom {
            image: (image.0.max(1.0), image.1.max(1.0)),
            viewport,
            scale_factor: scale_factor.max(0.1),
            scale: 1.0,
            centre: (viewport.0 / 2.0, viewport.1 / 2.0),
            fitted: true,
        };
        z.fit();
        z
    }

    /// The scale that shows the whole picture, no larger than 100%.
    pub fn fit_scale(&self) -> f32 {
        let (vw, vh) = (self.viewport.0.max(1.0), self.viewport.1.max(1.0));
        (vw / self.image.0).min(vh / self.image.1).min(self.actual_scale())
    }

    /// The scale of 100%.
    pub fn actual_scale(&self) -> f32 {
        1.0 / self.scale_factor
    }

    fn min_scale(&self) -> f32 {
        self.fit_scale().min(STEPS[0] / 100.0 / self.scale_factor)
    }

    fn max_scale(&self) -> f32 {
        MAX_PERCENT / 100.0 / self.scale_factor
    }

    /// The zoom as a percentage of the picture's own size (100: one picture pixel per screen pixel).
    pub fn percent(&self) -> f32 {
        self.scale * self.scale_factor * 100.0
    }

    /// Fits the whole picture in, centred.
    pub fn fit(&mut self) {
        self.scale = self.fit_scale();
        self.centre = (self.viewport.0 / 2.0, self.viewport.1 / 2.0);
        self.fitted = true;
    }

    /// The viewport changed size (the window was resized, the info panel opened). A fitted picture
    /// is fitted again; a zoomed one keeps its zoom and its place relative to the middle.
    pub fn set_viewport(&mut self, viewport: (f32, f32)) {
        if viewport == self.viewport {
            return;
        }
        let shift = ((viewport.0 - self.viewport.0) / 2.0, (viewport.1 - self.viewport.1) / 2.0);
        self.viewport = viewport;
        if self.fitted {
            self.fit();
        } else {
            self.centre = (self.centre.0 + shift.0, self.centre.1 + shift.1);
            self.clamp();
        }
    }

    /// Zooms to `scale`, keeping the picture point under `anchor` (a point in the viewport) where it
    /// is. Zooming out as far as the fitted size fits it again.
    pub fn zoom_to(&mut self, scale: f32, anchor: (f32, f32)) {
        let fit = self.fit_scale();
        let new = scale.clamp(self.min_scale(), self.max_scale());
        if (new - fit).abs() < 1e-4 * fit.max(1e-6) && new <= fit {
            self.fit();
            return;
        }
        let k = new / self.scale;
        self.centre = (anchor.0 + (self.centre.0 - anchor.0) * k, anchor.1 + (self.centre.1 - anchor.1) * k);
        self.scale = new;
        self.fitted = false;
        self.clamp();
    }

    /// Zooms by mouse-wheel `notches` (positive zooms in) about `anchor`.
    pub fn wheel(&mut self, notches: f32, anchor: (f32, f32)) {
        self.zoom_to(self.scale * WHEEL.powf(notches), anchor);
    }

    /// The next zoom step in (Ctrl and +) or out (Ctrl and -), about the middle. Zooming out past
    /// the fitted size stops at the fit.
    pub fn step(&mut self, zoom_in: bool) {
        let now = self.percent();
        let fit = self.fit_scale() * self.scale_factor * 100.0;
        let target = if zoom_in {
            STEPS.iter().copied().find(|&s| s > now * 1.01).unwrap_or(MAX_PERCENT)
        } else {
            let down = STEPS.iter().rev().copied().find(|&s| s < now * 0.99).unwrap_or(STEPS[0]);
            // Between the fit and the step below, stop at the fit first.
            if fit < now * 0.99 && fit > down { fit } else { down }
        };
        let middle = (self.viewport.0 / 2.0, self.viewport.1 / 2.0);
        self.zoom_to(target / 100.0 / self.scale_factor, middle);
    }

    /// A double-click: from fitted to 100% about the point clicked, and back.
    pub fn toggle(&mut self, anchor: (f32, f32)) {
        let fit = self.fit_scale();
        if self.fitted && (self.actual_scale() - fit).abs() > 1e-4 {
            self.zoom_to(self.actual_scale(), anchor);
        } else {
            self.fit();
        }
    }

    /// Drags the picture by `delta`, as far as its edges allow.
    pub fn pan(&mut self, delta: (f32, f32)) {
        if self.fitted {
            return;
        }
        self.centre = (self.centre.0 + delta.0, self.centre.1 + delta.1);
        self.clamp();
    }

    /// Whether the picture is larger than the viewport, so a drag moves it.
    pub fn can_pan(&self) -> bool {
        let (w, h) = self.shown_size();
        w > self.viewport.0 + 0.5 || h > self.viewport.1 + 0.5
    }

    /// The picture's size on screen.
    pub fn shown_size(&self) -> (f32, f32) {
        (self.image.0 * self.scale, self.image.1 * self.scale)
    }

    /// The picture's rectangle in the viewport: left, top, width, height.
    pub fn rect(&self) -> (f32, f32, f32, f32) {
        let (w, h) = self.shown_size();
        (self.centre.0 - w / 2.0, self.centre.1 - h / 2.0, w, h)
    }

    /// Keeps the picture covering the viewport where it is larger than it, and centred where it is
    /// smaller.
    fn clamp(&mut self) {
        let (w, h) = self.shown_size();
        let axis = |c: f32, size: f32, view: f32| {
            if size <= view {
                view / 2.0
            } else {
                c.clamp(view - size / 2.0, size / 2.0)
            }
        };
        self.centre = (axis(self.centre.0, w, self.viewport.0), axis(self.centre.1, h, self.viewport.1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn large_pictures_fit_and_small_ones_stay_at_their_size() {
        let z = Zoom::new((4000.0, 3000.0), (800.0, 800.0), 1.0);
        assert!(close(z.scale, 0.2));
        assert_eq!(z.rect(), (0.0, 100.0, 800.0, 600.0));
        let small = Zoom::new((200.0, 100.0), (800.0, 600.0), 1.0);
        assert!(close(small.percent(), 100.0));
        // At 150% display scale, 100% is two thirds of a logical pixel per picture pixel.
        let hi = Zoom::new((200.0, 100.0), (800.0, 600.0), 1.5);
        assert!(close(hi.scale, 1.0 / 1.5));
        assert!(close(hi.percent(), 100.0));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let mut z = Zoom::new((4000.0, 3000.0), (800.0, 600.0), 1.0);
        let anchor = (600.0, 150.0);
        let (l, t, w, h) = z.rect();
        let under = ((anchor.0 - l) / w, (anchor.1 - t) / h);
        z.wheel(3.0, anchor);
        assert!(!z.fitted);
        let (l, t, w, h) = z.rect();
        assert!(close((anchor.0 - l) / w, under.0) && close((anchor.1 - t) / h, under.1));
    }

    #[test]
    fn a_zoomed_picture_is_panned_only_as_far_as_its_edges() {
        let mut z = Zoom::new((4000.0, 3000.0), (800.0, 600.0), 1.0);
        z.zoom_to(1.0, (400.0, 300.0));
        assert!(z.can_pan());
        z.pan((1e6, 1e6));
        let (l, t, _, _) = z.rect();
        assert_eq!((l, t), (0.0, 0.0));
        z.pan((-1e6, -1e6));
        let (l, t, w, h) = z.rect();
        assert_eq!((l + w, t + h), (800.0, 600.0));
        // A picture narrower than the window stays centred across it.
        let mut tall = Zoom::new((100.0, 3000.0), (800.0, 600.0), 1.0);
        tall.zoom_to(1.0, (400.0, 0.0));
        tall.pan((300.0, 0.0));
        assert_eq!(tall.centre.0, 400.0);
    }

    #[test]
    fn double_click_goes_to_100_and_back() {
        let mut z = Zoom::new((4000.0, 3000.0), (800.0, 600.0), 2.0);
        z.toggle((100.0, 100.0));
        assert!(close(z.percent(), 100.0));
        assert!(!z.fitted);
        z.toggle((100.0, 100.0));
        assert!(z.fitted && close(z.scale, 0.2));
    }

    #[test]
    fn steps_go_through_the_ladder_and_stop_at_the_fit() {
        let mut z = Zoom::new((4000.0, 3000.0), (800.0, 600.0), 1.0);
        assert!(close(z.percent(), 20.0));
        z.step(true);
        assert!(close(z.percent(), 25.0));
        z.step(true);
        assert!(close(z.percent(), 33.3));
        z.step(false);
        z.step(false);
        assert!(z.fitted && close(z.percent(), 20.0));
        z.step(false);
        assert!(close(z.percent(), 16.7));
        for _ in 0..40 {
            z.step(true);
        }
        assert!(close(z.percent(), MAX_PERCENT));
        for _ in 0..40 {
            z.step(false);
        }
        assert!(close(z.percent(), 5.0));
    }

    #[test]
    fn resizing_refits_a_fitted_picture_and_keeps_a_zoomed_one() {
        let mut z = Zoom::new((4000.0, 3000.0), (800.0, 600.0), 1.0);
        z.set_viewport((400.0, 300.0));
        assert!(close(z.scale, 0.1));
        z.zoom_to(1.0, (200.0, 150.0));
        let before = z.scale;
        z.set_viewport((1000.0, 700.0));
        assert_eq!(z.scale, before);
        assert!(!z.fitted);
    }
}
