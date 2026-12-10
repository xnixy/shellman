//! Interactive horizontal pill slider (`24 px` hit target, `6 px` pill track, `14 px` thumb disc)
//! built on GPUI `canvas` + mouse events with smooth cross-frame drag tracking.
//!
//! [`slider`] makes one; [`Slider::focused`] draws its keyboard focus ring and
//! [`Slider::on_release`] hears the end of a drag. Keys are the window's to route: [`step`] says
//! where an arrow, Home or End takes the value.

use crate::theme::Palette;
use gpui::{
    canvas, div, fill, point, px, size, AnyElement, App, Bounds, DispatchPhase, ElementId, InteractiveElement,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Rgba, Styled, Window,
};
use std::cell::Cell;
use std::rc::Rc;

thread_local! {
    static ACTIVE_SLIDER: Cell<Option<u64>> = const { Cell::new(None) };
}

/// How far one arrow key moves a slider.
pub const STEP: f32 = 0.05;

/// The wrap's height: the hit target, and the focus ring's.
const HEIGHT: f32 = 24.0;

type OnChange = Rc<dyn Fn(f32, &mut Window, &mut App)>;
type OnRelease = Rc<dyn Fn(&mut Window, &mut App)>;

/// A slider's value after `key` (a GPUI key name): Left / Right (and Down / Up) move it by
/// [`STEP`], Home and End go to the ends. None for any other key.
pub fn step(value: f32, key: &str) -> Option<f32> {
    let v = match key {
        "left" | "down" => value - STEP,
        "right" | "up" => value + STEP,
        "home" => 0.0,
        "end" => 1.0,
        _ => return None,
    };
    Some(v.clamp(0.0, 1.0))
}

/// Interactive horizontal slider in `0.0..=1.0`.
pub fn slider(
    id: impl Into<ElementId>,
    key: u64,
    value: f32,
    disabled: bool,
    fill_color: Rgba,
    p: &Palette,
    on_change: impl Fn(f32, &mut Window, &mut App) + 'static,
) -> Slider {
    Slider {
        id: id.into(),
        key,
        value,
        disabled,
        fill_color,
        p: *p,
        on_change: Rc::new(on_change),
        on_release: None,
        focused: false,
    }
}

/// A slider being built: see [`slider`].
pub struct Slider {
    id: ElementId,
    key: u64,
    value: f32,
    disabled: bool,
    fill_color: Rgba,
    p: Palette,
    on_change: OnChange,
    on_release: Option<OnRelease>,
    focused: bool,
}

impl Slider {
    /// Draws the keyboard focus ring around it: a pill of the text colour, 2 px past each end.
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// Called when the pointer lets go after dragging this slider (anywhere in the window).
    pub fn on_release(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_release = Some(Rc::new(f));
        self
    }

    fn build(self) -> impl IntoElement {
        let Self { id, key, value, disabled, fill_color, p, on_change: cb, on_release, focused } = self;
        let val = value.clamp(0.0, 1.0);
        // A translucent line of the text colour, so the track shows over any glass and any card.
        let track_bg = p.border_strong;
        let thumb_bg = if p.high_contrast { p.accent_text } else { p.text };
        let thumb_ring = p.bg;
        let border_col = p.text;
        let hc = p.high_contrast;

        let mut wrap = div().id(id).relative().w_full().h(px(HEIGHT)).flex().items_center();
        if disabled {
            wrap = wrap.opacity(0.45);
        } else {
            wrap = wrap.cursor_pointer();
        }

        let wrap = wrap.child(
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<Pixels>, _, window, _| {
                    let left = f32::from(bounds.left());
                    let w = f32::from(bounds.size.width).max(1.0);
                    let top = f32::from(bounds.top());
                    let h = f32::from(bounds.size.height);
                    let cy = top + h * 0.5;
                    let track_h = 6.0_f32;
                    let track_top = cy - track_h * 0.5;

                    // Full track
                    let track_bounds = Bounds::new(point(px(left), px(track_top)), size(px(w), px(track_h)));
                    window.paint_quad(fill(track_bounds, track_bg).corner_radii(px(track_h * 0.5)));
                    if hc {
                        let mut border = fill(track_bounds, gpui::transparent_black());
                        border.border_color = border_col.into();
                        border.border_widths = gpui::Edges::all(px(1.0));
                        window.paint_quad(border.corner_radii(px(track_h * 0.5)));
                    }

                    // Active fill
                    let usable = (w - 14.0).max(1.0);
                    let thumb_cx = left + 7.0 + usable * val;
                    // Not `clamp`: a slider drawn narrower than its track is high (a window not yet
                    // sized) would panic.
                    let fill_w = (thumb_cx - left).max(track_h).min(w);
                    let active_bounds = Bounds::new(point(px(left), px(track_top)), size(px(fill_w), px(track_h)));
                    window.paint_quad(fill(active_bounds, fill_color).corner_radii(px(track_h * 0.5)));

                    // Thumb disc (14x14)
                    let thumb_d = 14.0_f32;
                    let thumb_bounds = Bounds::new(
                        point(px(thumb_cx - thumb_d * 0.5), px(cy - thumb_d * 0.5)),
                        size(px(thumb_d), px(thumb_d)),
                    );
                    let mut quad = fill(thumb_bounds, thumb_bg).corner_radii(px(thumb_d * 0.5));
                    quad.border_color = thumb_ring.into();
                    quad.border_widths = gpui::Edges::all(px(1.5));
                    window.paint_quad(quad);

                    if disabled {
                        return;
                    }

                    let emit = move |pos_x: f32, win: &mut Window, cx: &mut App, cb: &OnChange| {
                        let t = ((pos_x - (left + 7.0)) / usable).clamp(0.0, 1.0);
                        cb(t, win, cx);
                    };

                    let cb_down = cb.clone();
                    window.on_mouse_event(move |ev: &MouseDownEvent, phase, win, cx| {
                        if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left && bounds.contains(&ev.position) {
                            ACTIVE_SLIDER.with(|s| s.set(Some(key)));
                            emit(f32::from(ev.position.x), win, cx, &cb_down);
                        }
                    });

                    let cb_move = cb.clone();
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, win, cx| {
                        if phase == DispatchPhase::Bubble && ev.pressed_button == Some(MouseButton::Left) {
                            let active = ACTIVE_SLIDER.with(|s| s.get() == Some(key));
                            if active {
                                emit(f32::from(ev.position.x), win, cx, &cb_move);
                            }
                        }
                    });

                    let on_release = on_release.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, win, cx| {
                        if phase == DispatchPhase::Bubble {
                            let was_active = ACTIVE_SLIDER.with(|s| {
                                let active = s.get() == Some(key);
                                if active {
                                    s.set(None);
                                }
                                active
                            });
                            if let (true, Some(f)) = (was_active, &on_release) {
                                f(win, cx);
                            }
                        }
                    });
                },
            )
            .w_full()
            .h_full(),
        );
        if focused {
            wrap.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(-2.0))
                    .right(px(-2.0))
                    .rounded(px(HEIGHT / 2.0))
                    .border_2()
                    .border_color(p.text),
            )
        } else {
            wrap
        }
    }
}

impl IntoElement for Slider {
    type Element = AnyElement;

    fn into_element(self) -> Self::Element {
        self.build().into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_step_a_slider() {
        assert!((step(0.5, "right").unwrap() - 0.55).abs() < 1e-6);
        assert!((step(0.5, "up").unwrap() - 0.55).abs() < 1e-6);
        assert!((step(0.5, "down").unwrap() - 0.45).abs() < 1e-6);
        assert_eq!(step(0.02, "left"), Some(0.0));
        assert_eq!(step(0.99, "right"), Some(1.0));
        assert_eq!(step(0.3, "end"), Some(1.0));
        assert_eq!(step(0.3, "home"), Some(0.0));
        assert_eq!(step(0.3, "a"), None);
    }
}
