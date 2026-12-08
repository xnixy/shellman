//! Vector sparkline & performance chart widget built on GPUI `canvas` + `PathBuilder`.

use crate::theme::Palette;
use gpui::{
    canvas, div, fill, point, px, size, Bounds, Hsla, IntoElement, ParentElement, PathBuilder,
    Pixels, Rgba, Styled,
};

/// Draws a live time-series chart with optional horizontal guide lines and a soft translucent fill
/// under the line, plus an optional secondary dashed series (used for Network send rate).
pub fn sparkline(
    values: Vec<f32>,
    dashed: Option<Vec<f32>>,
    history_cap: usize,
    max: f32,
    height_px: f32,
    stroke_color: Rgba,
    grid: bool,
    p: &Palette,
) -> impl IntoElement {
    let bg = p.surface0;
    let border = p.border;
    let high_contrast = p.high_contrast;
    let text_col = p.text;
    let muted_col = p.muted;
    let fill_col: Hsla = {
        let mut h: Hsla = stroke_color.into();
        h.a = if p.is_light { 0.18 } else { 0.22 };
        h
    };
    let grid_col: Hsla = {
        let mut h: Hsla = muted_col.into();
        h.a = if high_contrast { 0.45 } else { 0.14 };
        h
    };
    let dashed_col: Hsla = {
        let mut h: Hsla = text_col.into();
        h.a = 0.65;
        h
    };

    div()
        .w_full()
        .h(px(height_px))
        .rounded(px(10.))
        .bg(bg)
        .border_1()
        .border_color(if high_contrast { text_col } else { border })
        .overflow_hidden()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<Pixels>, _, window, _| {
                    let w = f32::from(bounds.size.width).max(1.0);
                    let h = f32::from(bounds.size.height).max(1.0);
                    if grid {
                        for i in 1..4 {
                            let y = f32::from(bounds.top()) + h * (i as f32 / 4.0);
                            window.paint_quad(fill(
                                Bounds::new(point(bounds.left() + px(4.), px(y)), size(px((w - 8.0).max(1.0)), px(1.))),
                                grid_col,
                            ));
                        }
                    }

                    let cap = history_cap.max(2);
                    let denom = (cap - 1) as f32;
                    let max_val = if max > 0.0 { max } else { 1.0 };
                    let pad_y = 3.0_f32;
                    let inner_h = (h - 2.0 * pad_y).max(1.0);
                    let bottom_y = f32::from(bounds.top()) + h - pad_y;

                    let to_pts = |series: &[f32]| -> Vec<gpui::Point<Pixels>> {
                        let n = series.len();
                        let step = w / denom;
                        series
                            .iter()
                            .enumerate()
                            .map(|(i, v)| {
                                let x = f32::from(bounds.right()) - ((n - 1 - i) as f32) * step;
                                let y = bottom_y - (v / max_val).clamp(0.0, 1.0) * inner_h;
                                point(px(x), px(y))
                            })
                            .collect()
                    };

                    let pts = to_pts(&values);
                    if pts.len() >= 2 {
                        if !high_contrast {
                            let mut area = PathBuilder::fill();
                            area.move_to(point(pts[0].x, px(bottom_y)));
                            for pt in &pts {
                                area.line_to(*pt);
                            }
                            area.line_to(point(pts[pts.len() - 1].x, px(bottom_y)));
                            area.close();
                            if let Ok(path) = area.build() {
                                window.paint_path(path, fill_col);
                            }
                        }

                        let mut line = PathBuilder::stroke(px(if high_contrast { 2.0 } else { 1.5 }));
                        line.move_to(pts[0]);
                        for pt in &pts[1..] {
                            line.line_to(*pt);
                        }
                        if let Ok(path) = line.build() {
                            window.paint_path(path, stroke_color);
                        }
                    }

                    if let Some(d) = &dashed {
                        let d_pts = to_pts(d);
                        if d_pts.len() >= 2 {
                            let mut line = PathBuilder::stroke(px(1.5)).dash_array(&[px(5.), px(3.)]);
                            line.move_to(d_pts[0]);
                            for pt in &d_pts[1..] {
                                line.line_to(*pt);
                            }
                            if let Ok(path) = line.build() {
                                window.paint_path(path, dashed_col);
                            }
                        }
                    }
                },
            )
            .w_full()
            .h_full(),
        )
}
