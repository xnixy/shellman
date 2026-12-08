//! The arrangement diagram: every monitor as a numbered card at its place on the desktop,
//! scaled to fit. Click selects; drag moves with edge snapping (`geom::place`).

use crate::app::SettingsView;
use gpui::{div, px, AnyElement, Entity, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Point, Pixels, Styled};
use shellman_core::system::display::geom::{self, Rect};
use shellman_core::system::display::page::{Change, Monitor};
use shellman_gpui::theme::Palette;

#[derive(Clone)]
pub struct Drag {
    pub index: usize,
    pub start_mouse: Point<Pixels>,
    pub orig_pos: (i32, i32),
    pub landing: Option<(i32, i32)>,
}

const WELL_W: f32 = 720.0;
const HEIGHT: f32 = 190.0;
const PAD: f32 = 14.0;
const SNAP_PX: f32 = 14.0;

pub fn show(
    plan: &[Change],
    monitors: &[Monitor],
    selected: usize,
    primary: &str,
    drag: &Option<Drag>,
    p: &Palette,
    view: Entity<SettingsView>,
) -> AnyElement {
    let rects: Vec<Rect> = plan.iter().map(Change::rect).collect();
    if rects.is_empty() {
        return div().h(px(HEIGHT)).w_full().into_any_element();
    }

    let left = rects.iter().map(|r| r.x).min().unwrap_or(0);
    let top = rects.iter().map(|r| r.y).min().unwrap_or(0);
    let right = rects.iter().map(Rect::right).max().unwrap_or(1);
    let bottom = rects.iter().map(Rect::bottom).max().unwrap_or(1);
    let (tw, th) = ((right - left).max(1) as f32, (bottom - top).max(1) as f32);
    let inner_w = WELL_W - 2.0 * PAD;
    let inner_h = HEIGHT - 2.0 * PAD;
    let scale = (inner_w / tw).min(inner_h / th) * 0.82;
    let origin_x = WELL_W / 2.0 - tw * scale / 2.0;
    let origin_y = HEIGHT / 2.0 - th * scale / 2.0;
    let snap = (SNAP_PX / scale).round() as i32;

    let mut well = div()
        .id("display-map-well")
        .w(px(WELL_W))
        .max_w_full()
        .h(px(HEIGHT))
        .mx_auto()
        .rounded(px(10.))
        .bg(p.surface0)
        .border_1()
        .border_color(if p.high_contrast { p.text } else { p.border })
        .relative()
        .overflow_hidden();

    let rects_move = rects.clone();
    let v_move = view.clone();
    well = well.on_mouse_move(move |ev: &MouseMoveEvent, _, cx| {
        if ev.pressed_button != Some(MouseButton::Left) {
            return;
        }
        v_move.update(cx, |this, cx| {
            let Some(d) = this.st.display.drag.as_mut() else {
                return;
            };
            let dx = f32::from(ev.position.x - d.start_mouse.x) / scale;
            let dy = f32::from(ev.position.y - d.start_mouse.y) / scale;
            let want_x = d.orig_pos.0 + dx.round() as i32;
            let want_y = d.orig_pos.1 + dy.round() as i32;
            d.landing = geom::place(&rects_move, d.index, (want_x, want_y), snap);
            cx.notify();
        });
    });

    let v_up = view.clone();
    well = well.on_mouse_up(MouseButton::Left, move |_: &MouseUpEvent, _, cx| {
        v_up.update(cx, |this, cx| {
            if let Some(d) = this.st.display.drag.take() {
                if let Some((lx, ly)) = d.landing {
                    if let Some(s) = this.st.display.staged.get_mut(d.index) {
                        s.x = lx;
                        s.y = ly;
                    }
                    this.st.display.settle_positions();
                }
                cx.notify();
            }
        });
    });

    for (i, r) in rects.iter().enumerate() {
        let landing = drag.as_ref().filter(|d| d.index == i).and_then(|d| d.landing);
        let (x, y) = landing.unwrap_or((r.x, r.y));
        let sx = origin_x + (x - left) as f32 * scale;
        let sy = origin_y + (y - top) as f32 * scale;
        let sw = (r.w as f32 * scale).max(28.0);
        let sh = (r.h as f32 * scale).max(24.0);

        let is_selected = i == selected;
        let is_primary = plan[i].id == primary;
        let fill = if is_selected { p.accent } else { p.surface1 };
        let ink = if is_selected { p.on_accent } else { p.text };
        let sub_ink = if is_selected { p.on_accent } else { p.muted };

        let mon_id = monitors[i].id.clone();
        let orig_x = r.x;
        let orig_y = r.y;
        let v_down = view.clone();

        let big = (sh * 0.40).clamp(12.0, 30.0);
        let mut tile = div()
            .id(("disp-tile", i))
            .absolute()
            .left(px(sx))
            .top(px(sy))
            .w(px(sw))
            .h(px(sh))
            .rounded(px(6.))
            .bg(fill)
            .border_1()
            .border_color(if is_selected { p.accent_border } else { p.border_strong })
            .cursor_grab()
            .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, _, cx| {
                let id_c = mon_id.clone();
                v_down.update(cx, |this, cx| {
                    this.st.display.selected = id_c;
                    this.st.display.drag = Some(Drag {
                        index: i,
                        start_mouse: ev.position,
                        orig_pos: (orig_x, orig_y),
                        landing: None,
                    });
                    cx.notify();
                });
            })
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .child(
                div()
                    .text_size(px(big))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(ink)
                    .child(monitors[i].number.to_string()),
            );

        if is_primary {
            tile = tile.child(
                div()
                    .absolute()
                    .top(px(3.))
                    .left(px(4.))
                    .right(px(4.))
                    .h(px(3.))
                    .rounded(px(1.5))
                    .bg(ink),
            );
        }

        if sw > 70.0 {
            tile = tile.child(
                div()
                    .text_size(px(10.5))
                    .text_color(sub_ink)
                    .overflow_x_hidden()
                    .whitespace_nowrap()
                    .px(px(4.))
                    .child(monitors[i].name.trim().to_owned()),
            );
        }

        well = well.child(tile);
    }

    well.into_any_element()
}
