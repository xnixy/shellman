//! Graph helpers for Task Manager: time-series coordinate projection and dynamic rate scaling.

use shellman_core::procs::history::{Ring, LEN};

/// Projects each sample of `ring` into `(x, y)` coordinates inside `(width, height)`, newest at the
/// right (`x = width`) and `max` at the top (`y = 0`).
#[allow(dead_code)]
pub fn points_in(ring: &Ring, width: f32, height: f32, max: f32) -> Vec<(f32, f32)> {
    let step = width / (LEN - 1) as f32;
    let n = ring.len();
    let max = if max > 0.0 { max } else { 1.0 };
    ring.iter()
        .enumerate()
        .map(|(i, v)| {
            let x = width - (n - 1 - i) as f32 * step;
            let y = height - (v / max).clamp(0.0, 1.0) * height;
            (x, y)
        })
        .collect()
}

/// The scale for a rate graph: the largest value held, rounded up so the line rarely touches the
/// top, never less than `floor` (an idle disk does not fill the graph with noise).
pub fn scale(ring: &Ring, floor: f32) -> f32 {
    let m = ring.max().max(floor);
    let magnitude = 10f32.powf(m.log10().floor());
    for step in [1.0, 2.0, 5.0, 10.0] {
        if m <= step * magnitude {
            return step * magnitude;
        }
    }
    m
}

/// Collects a `Ring`'s values in chronological order for `shellman_gpui::sparkline::sparkline`.
pub fn series(ring: &Ring) -> Vec<f32> {
    ring.iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_value_is_at_the_right() {
        let mut r = Ring::default();
        for v in [0.0, 50.0, 100.0] {
            r.push(v);
        }
        let p = points_in(&r, 590.0, 100.0, 100.0);
        assert_eq!(p.len(), 3);
        assert_eq!(p[2], (590.0, 0.0));
        assert_eq!(p[1], (580.0, 50.0));
        assert_eq!(p[0], (570.0, 100.0));
    }

    #[test]
    fn values_stay_in_the_graph() {
        let mut r = Ring::default();
        r.push(500.0);
        assert_eq!(points_in(&r, 10.0, 10.0, 100.0)[0].1, 0.0);
        assert_eq!(points_in(&r, 10.0, 10.0, 0.0)[0].1, 0.0, "no scale reads as 1");
    }

    #[test]
    fn scales_round_up() {
        let mut r = Ring::default();
        r.push(3_400.0);
        assert_eq!(scale(&r, 1000.0), 5000.0);
        r.push(9_000.0);
        assert_eq!(scale(&r, 1000.0), 10_000.0);
        assert_eq!(scale(&Ring::default(), 1000.0), 1000.0);
    }
}
