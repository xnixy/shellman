//! Where the panel goes: under the text caret of the window in front, or the pointer when that
//! window shows no caret; above it when there is no room below; always inside the monitor's work
//! area. Pure, in physical pixels.

/// `[left, top, right, bottom]`.
pub type Rect = [i32; 4];

/// The gap between the caret (or pointer) and the panel, in pixels at 100 %.
pub const GAP: i32 = 6;

/// The place (`x, y, w, h`) of a panel `w` by `h` pixels next to `anchor` (the caret's rectangle,
/// or a point as an empty one), inside `work`, with a gap of `gap` pixels; smaller only on a
/// screen too small for it.
pub fn panel_at(anchor: Rect, work: Rect, (w, h): (i32, i32), gap: i32) -> (i32, i32, i32, i32) {
    let [ax, top, _, bottom] = anchor;
    let w = w.min(work[2] - work[0]);
    let h = h.min(work[3] - work[1]);
    let below = bottom + gap;
    let y = if below + h <= work[3] {
        below
    } else if top - gap - h >= work[1] {
        top - gap - h
    } else {
        // Neither fits whole: as low as it can go.
        work[3] - h
    };
    let x = ax.clamp(work[0], work[2] - w);
    (x, y.max(work[1]), w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Rect = [0, 48, 3840, 2043];

    #[test]
    fn under_the_caret_starting_where_it_is() {
        assert_eq!(panel_at([500, 300, 502, 320], WORK, (570, 720), 9), (500, 329, 570, 720));
    }

    #[test]
    fn above_when_the_bottom_is_near() {
        assert_eq!(panel_at([500, 1900, 502, 1920], WORK, (570, 720), 9).1, 1900 - 9 - 720);
    }

    #[test]
    fn pulled_inside_at_the_right_and_left_edges() {
        assert_eq!(panel_at([3800, 300, 3800, 300], WORK, (570, 720), 9).0, 3840 - 570);
        let left = [-3840, 48, 0, 2043];
        assert_eq!(panel_at([-5000, 300, -5000, 300], left, (570, 720), 9).0, -3840);
    }

    #[test]
    fn a_short_screen_keeps_it_inside() {
        let short = [0, 0, 1000, 600];
        assert_eq!(panel_at([10, 290, 12, 310], short, (570, 720), 9), (10, 0, 570, 600));
    }
}
