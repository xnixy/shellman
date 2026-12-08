//! How a menu measures and where its pieces go (the Guesthouse popover): a rounded glass island
//! with 6 px of padding, 32 px rows with an icon column, the label and a quiet hint or chevron,
//! 8 px rounded highlights, hairline separators and small headings. A level taller than its
//! monitor scrolls, with a thin bar on the right. Plain arithmetic on logical px, tested on its
//! own; the drawing is in `view`.

use super::model::{Row, RowKind};
use super::place::{self, Px};
use super::Anchor;
use crate::access::Role;

/// The island's padding and corner radius.
pub const PAD: f32 = 6.0;
pub const RADIUS: f32 = 12.0;
pub const ROW_H: f32 = 32.0;
pub const ROW_RADIUS: f32 = 8.0;
pub const SEPARATOR_H: f32 = 9.0;
pub const HEADING_H: f32 = 26.0;
pub const NOTE_H: f32 = 30.0;
/// Inside a row: the left and right padding, the icon column, and the gaps.
pub const SIDE: f32 = 10.0;
pub const ICON_W: f32 = 16.0;
/// A picture in the icon column.
pub const IMAGE: f32 = 16.0;
pub const GAP: f32 = 10.0;
pub const CHEVRON_W: f32 = 10.0;
pub const LABEL_SIZE: f32 = 13.0;
pub const HINT_SIZE: f32 = 12.0;
pub const HEADING_SIZE: f32 = 11.5;
pub const MIN_W: f32 = 200.0;
pub const MAX_W: f32 = 400.0;
/// Between the menu and its submenu.
pub const SUB_GAP: f32 = 4.0;
/// The scroll bar's width, inside the right padding.
pub const BAR_W: f32 = 3.0;
/// The shortest a level is made when its monitor is very short.
const MIN_H: f32 = 2.0 * PAD + 3.0 * ROW_H;

/// One level (the menu or a submenu) laid out in logical px, from its own top-left.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    /// What is shown: the whole level, or as much as fits (then it scrolls).
    pub size: (f32, f32),
    /// The whole level's height, padding included.
    pub content: f32,
    /// Each row's top and height, in the content (before scrolling).
    pub rows: Vec<(f32, f32)>,
    /// Whether rows keep a column for icons and ticks.
    pub icons: bool,
}

impl Level {
    /// How far it can scroll.
    pub fn max_scroll(&self) -> f32 {
        (self.content - self.size.1).max(0.0)
    }

    /// The scroll that brings row `i` into view from `scroll`.
    pub fn reveal(&self, i: usize, scroll: f32) -> f32 {
        let Some(&(top, h)) = self.rows.get(i) else { return scroll };
        let view = self.size.1 - 2.0 * PAD;
        let s = if top - PAD < scroll {
            top - PAD
        } else if top + h - PAD > scroll + view {
            top + h - PAD - view
        } else {
            scroll
        };
        s.clamp(0.0, self.max_scroll())
    }

    /// Where the label starts in a row.
    pub fn label_x(&self) -> f32 {
        if self.icons {
            SIDE + ICON_W + GAP
        } else {
            SIDE
        }
    }
}

fn row_height(r: &Row) -> f32 {
    match r.kind {
        RowKind::Separator => SEPARATOR_H,
        RowKind::Heading => HEADING_H,
        RowKind::Note => NOTE_H,
        RowKind::Picture(_, _, size) => (size.1 + 6.0).max(ROW_H),
        _ => ROW_H,
    }
}

/// Lay out `rows`, measuring text with `text_w(text, size)` (logical px), at most `max_h` tall
/// (the monitor's work area).
pub fn measure(rows: &[Row], mut text_w: impl FnMut(&str, f32) -> f32, max_h: f32) -> Level {
    let icons = rows.iter().any(Row::has_icon);
    let label_x = if icons { SIDE + ICON_W + GAP } else { SIDE };
    let mut y = PAD;
    let mut out = Vec::with_capacity(rows.len());
    let mut widest: f32 = 0.0;
    for r in rows {
        let h = row_height(r);
        out.push((y, h));
        y += h;
        let w = match &r.kind {
            RowKind::Separator => 0.0,
            RowKind::Heading => SIDE + text_w(&r.label, HEADING_SIZE) + SIDE,
            RowKind::Note => label_x + text_w(&r.label, HINT_SIZE) + SIDE,
            RowKind::Picture(_, _, size) => size.0 + 2.0 * SIDE,
            RowKind::Submenu(_) => label_x + text_w(&r.label, LABEL_SIZE) + GAP + CHEVRON_W + SIDE,
            RowKind::Item(_) => {
                let hint = if r.hint.is_empty() { 0.0 } else { GAP * 2.0 + text_w(&r.hint, HINT_SIZE) };
                label_x + text_w(&r.label, LABEL_SIZE) + hint + SIDE
            }
        };
        widest = widest.max(w);
    }
    // A little slack: text is measured glyph by glyph, without kerning.
    let width = (widest + 2.0 * PAD + 4.0).clamp(MIN_W, MAX_W).ceil();
    let content = (y + PAD).max(2.0 * PAD + ROW_H);
    let limit = if max_h.is_finite() { max_h.max(MIN_H) } else { content };
    Level { size: (width, content.min(limit).floor()), content, rows: out, icons }
}

/// Which row of `level` (its top-left at `origin`, scrolled by `scroll`) is under `p`: None when
/// `p` is outside the level, Some(None) when it is inside but on no row (padding).
pub fn row_at(level: &Level, origin: (f32, f32), scroll: f32, p: (f32, f32)) -> Option<Option<usize>> {
    let (x, y) = (p.0 - origin.0, p.1 - origin.1);
    if x < 0.0 || y < 0.0 || x >= level.size.0 || y >= level.size.1 {
        return None;
    }
    let inside_x = x >= PAD && x < level.size.0 - PAD;
    let inside_y = y >= PAD && y < level.size.1 - PAD;
    let y = y + scroll;
    Some(level.rows.iter().position(|&(top, h)| inside_x && inside_y && y >= top && y < top + h))
}

/// What a screen reader is told about a row: its role, whether it is checked, and its name. None
/// for what is not read on its own (separators). Headings and notes are labels; a submenu says
/// so after its name; a hint (a shortcut, a folder) follows the name.
pub fn spoken(r: &Row) -> Option<(Role, Option<bool>, String)> {
    let name = |extra: &str| {
        let mut s = r.label.clone();
        if s.trim().is_empty() {
            s = "Picture".to_owned();
        }
        if !r.hint.is_empty() {
            s = format!("{s}, {}", r.hint);
        }
        s + extra
    };
    match &r.kind {
        RowKind::Separator => None,
        RowKind::Heading | RowKind::Note => Some((Role::Label, None, r.label.clone())),
        RowKind::Submenu(_) => Some((Role::MenuItem, None, name(", submenu"))),
        RowKind::Item(_) | RowKind::Picture(..) => Some((Role::MenuItem, r.checked.then_some(true), name(""))),
    }
}

/// Where everything is, in physical pixels.
#[derive(Clone, PartialEq, Debug)]
pub struct Laid {
    /// The menu, then each open submenu.
    pub levels: Vec<Px>,
    /// Their bounding box: the window.
    pub window: Px,
}

/// The tallest a level may be, in logical px: its monitor's work area.
pub fn max_height(work: &Px, scale: f32) -> f32 {
    work.height() as f32 / scale.max(0.25)
}

/// Place the menu and its open submenus for the anchor, in pixels: `levels` from the menu down,
/// `tops[k]` the top (logical px, in level `k` as scrolled) of the row of level `k` that opened
/// level `k + 1`. None when a size is not fit to give a window.
pub fn lay_out(at: Anchor, work: Px, scale: f32, levels: &[&Level], tops: &[f32]) -> Option<Laid> {
    let limit = (work.width(), work.height());
    let first = levels.first()?;
    let size = place::guard(first.size.0, first.size.1, scale, limit)?;
    let mut out = vec![place::place_menu((at.x, at.y), size, at.up, at.flip, work)];
    let px = |pt: f32| (pt * scale).round() as i32;
    let mut leftward = false;
    for (k, level) in levels.iter().enumerate().skip(1) {
        let size = place::guard(level.size.0, level.size.1, scale, limit)?;
        let parent = out[k - 1];
        let row_top = parent.top + px(*tops.get(k - 1)?).clamp(0, parent.height());
        let (piece, left) = place::place_submenu(parent, row_top, px(PAD), size, px(SUB_GAP), work, leftward);
        leftward = left;
        out.push(piece);
    }
    let window = out.iter().fold(out[0], |a, b| a.union(b));
    place::sane(&window, &work).then_some(Laid { levels: out, window })
}

/// Each level of a layout as `[left, top, width, height]` in logical px of the window at
/// `scale` pixels per logical px: where it is drawn and where its glass island goes.
pub fn pieces(laid: &Laid, scale: f32) -> Vec<[f32; 4]> {
    let w = laid.window;
    let s = scale.max(0.25);
    laid.levels
        .iter()
        .map(|r| {
            [
                (r.left - w.left) as f32 / s,
                (r.top - w.top) as f32 / s,
                r.width() as f32 / s,
                r.height() as f32 / s,
            ]
        })
        .collect()
}

/// Each open level's scroll, kept for the same submenus and cleared for new ones.
pub fn sync_scroll(scroll: &mut Vec<f32>, was: &mut Vec<usize>, chain: &[usize], levels: &[Level]) {
    let same = was.iter().zip(chain).take_while(|(a, b)| a == b).count();
    scroll.truncate(same + 1);
    scroll.resize(levels.len(), 0.0);
    for (s, level) in scroll.iter_mut().zip(levels) {
        *s = s.clamp(0.0, level.max_scroll());
    }
    *was = chain.to_vec();
}

#[cfg(test)]
mod tests {
    use super::super::model::{flatten, picture};
    use super::super::Entry;
    use super::*;

    /// Every character 7 px wide.
    fn w(text: &str, _size: f32) -> f32 {
        text.chars().count() as f32 * 7.0
    }

    fn level(w: f32, h: f32) -> Level {
        Level { size: (w, h), content: h, rows: vec![(8.0, 40.0), (48.0, 40.0)], icons: true }
    }

    #[test]
    fn rows_say_what_they_are() {
        let rows = flatten(
            vec![
                Entry::item(0, "&Open").hint("Enter"),
                Entry::separator(),
                Entry::heading("Recent"),
                Entry::item(1, "Pinned").checked(true),
                Entry::submenu("Sort by", vec![Entry::item(2, "Name")]),
                Entry::picture(3, picture(), (200.0, 40.0)),
            ],
            &mut Vec::new(),
            0,
        );
        let said: Vec<_> = rows.iter().map(spoken).collect();
        assert_eq!(said[0], Some((Role::MenuItem, None, "Open, Enter".to_owned())));
        assert_eq!(said[1], None);
        assert_eq!(said[2], Some((Role::Label, None, "Recent".to_owned())));
        assert_eq!(said[3], Some((Role::MenuItem, Some(true), "Pinned".to_owned())));
        assert_eq!(said[4], Some((Role::MenuItem, None, "Sort by, submenu".to_owned())));
        assert_eq!(said[5], Some((Role::MenuItem, None, "Picture".to_owned())));
    }

    #[test]
    fn rows_stack_from_the_padding_and_the_width_has_limits() {
        let rows = flatten(
            vec![Entry::item(0, "Open"), Entry::separator(), Entry::heading("More"), Entry::item(1, "Close")],
            &mut Vec::new(),
            0,
        );
        let l = measure(&rows, w, f32::INFINITY);
        assert_eq!(l.rows[0], (PAD, ROW_H));
        assert_eq!(l.rows[1].0, PAD + ROW_H);
        assert_eq!(l.rows[3].0, PAD + ROW_H + SEPARATOR_H + HEADING_H);
        assert_eq!(l.size.1, PAD * 2.0 + ROW_H * 2.0 + SEPARATOR_H + HEADING_H);
        assert_eq!(l.size.0, MIN_W);
        assert!(!l.icons);
        assert_eq!(l.label_x(), SIDE);
        let long = flatten(vec![Entry::item(0, "x".repeat(200)).icon('a')], &mut Vec::new(), 0);
        let l = measure(&long, w, f32::INFINITY);
        assert_eq!(l.size.0, MAX_W);
        assert!(l.icons);
        assert_eq!(l.label_x(), SIDE + ICON_W + GAP);
        // Even an empty menu is a sane size.
        let l = measure(&[], w, f32::INFINITY);
        assert!(l.size.1 >= ROW_H);
    }

    #[test]
    fn hints_make_room() {
        let plain = flatten(vec![Entry::item(0, "x".repeat(30))], &mut Vec::new(), 0);
        let hinted = flatten(vec![Entry::item(0, "x".repeat(30)).hint("Ctrl Shift V")], &mut Vec::new(), 0);
        assert!(measure(&hinted, w, f32::INFINITY).size.0 > measure(&plain, w, f32::INFINITY).size.0);
    }

    #[test]
    fn hit_testing_finds_rows_and_padding() {
        let rows = flatten(vec![Entry::item(0, "a"), Entry::separator(), Entry::item(1, "b")], &mut Vec::new(), 0);
        let l = measure(&rows, w, f32::INFINITY);
        let o = (100.0, 50.0);
        assert_eq!(row_at(&l, o, 0.0, (150.0, 50.0 + PAD + 5.0)), Some(Some(0)));
        assert_eq!(row_at(&l, o, 0.0, (150.0, 50.0 + PAD + ROW_H + 3.0)), Some(Some(1)));
        assert_eq!(row_at(&l, o, 0.0, (150.0, 50.0 + 2.0)), Some(None));
        assert_eq!(row_at(&l, o, 0.0, (99.0, 60.0)), None);
    }

    #[test]
    fn a_level_taller_than_the_monitor_scrolls() {
        let entries: Vec<Entry<usize>> = (0..60).map(|i| Entry::item(i, format!("App {i}"))).collect();
        let rows = flatten(entries, &mut Vec::new(), 0);
        let l = measure(&rows, w, 500.0);
        assert_eq!(l.size.1, 500.0);
        assert_eq!(l.content, 2.0 * PAD + 60.0 * ROW_H);
        assert_eq!(l.max_scroll(), l.content - 500.0);
        // Scrolled by two rows, the first row under the top is row 2.
        let o = (0.0, 0.0);
        assert_eq!(row_at(&l, o, 2.0 * ROW_H, (50.0, PAD + 1.0)), Some(Some(2)));
        // Revealing the last row scrolls to the end; the first, back to the top.
        assert_eq!(l.reveal(59, 0.0), l.max_scroll());
        assert_eq!(l.reveal(0, 300.0), 0.0);
        // A row already in view leaves the scroll alone.
        assert_eq!(l.reveal(5, 2.0 * ROW_H), 2.0 * ROW_H);
        // The padding at the bottom of a scrolled level is no row.
        assert_eq!(row_at(&l, o, 0.0, (50.0, 500.0 - 2.0)), Some(None));
    }

    #[test]
    fn notes_pictures_and_images() {
        let rows = flatten(
            vec![Entry::note("Loading…"), Entry::picture(0, picture(), (300.0, 50.0)), Entry::item(1, "Open").image(picture())],
            &mut Vec::new(),
            0,
        );
        let l = measure(&rows, w, f32::INFINITY);
        assert!(l.icons);
        assert_eq!(l.rows[0].1, NOTE_H);
        assert_eq!(l.rows[1].1, 56.0);
        assert!(l.size.0 >= 300.0 + 2.0 * SIDE);
    }

    #[test]
    fn the_window_is_the_menu_or_the_menu_and_its_submenus() {
        let work = Px { left: 3840, top: 60, right: 7680, bottom: 2020 };
        let at = Anchor::at(4000, 500);
        let main = level(300.0, 400.0);
        let laid = lay_out(at, work, 1.5, &[&main], &[]).unwrap();
        assert_eq!(laid.window, Px::new(4000, 500, 450, 600));
        let sub = level(240.0, 150.0);
        let laid = lay_out(at, work, 1.5, &[&main, &sub], &[48.0]).unwrap();
        let gap = (SUB_GAP * 1.5).round() as i32;
        assert_eq!(laid.levels[1].left, 4000 + 450 + gap);
        assert_eq!(laid.window.width(), 450 + gap + 360);
        assert_eq!(laid.window.height(), 600);
        // At 300 % on the left monitor, near its right edge: the submenu goes left, the window
        // stays the pieces' box.
        let work = Px { left: -3840, top: 0, right: 0, bottom: 2160 };
        let laid = lay_out(Anchor::at(-1000, 300), work, 3.0, &[&main, &sub], &[48.0]).unwrap();
        assert!(laid.levels[1].right <= laid.levels[0].left);
        assert!(laid.window.right <= 0 && laid.window.left >= -3840);
        assert_eq!(laid.window.height(), 1200);
        // Three levels near the right edge cascade left, each beside the one before.
        let laid = lay_out(Anchor::at(-500, 300), work, 1.5, &[&main, &sub, &sub, &sub], &[48.0, 8.0, 8.0]).unwrap();
        for k in 1..4 {
            assert!(laid.levels[k].right <= laid.levels[k - 1].left, "{laid:?}");
        }
        assert!(laid.window.left >= work.left && laid.window.right <= work.right);
    }

    #[test]
    fn a_dock_menu_opens_upward_and_a_dropdown_flips_over_its_button() {
        let work = Px { left: 0, top: 0, right: 1920, bottom: 1040 };
        let main = level(240.0, 300.0);
        // From a dock below the work area: the menu ends at the work area's bottom.
        let laid = lay_out(Anchor::above(800, 1060), work, 1.0, &[&main], &[]).unwrap();
        assert_eq!((laid.window.left, laid.window.bottom), (800, 1040));
        // A dropdown from a button at the bottom: above the button, not over it.
        let laid = lay_out(Anchor { x: 100, y: 1000, up: false, flip: Some(970) }, work, 1.0, &[&main], &[]).unwrap();
        assert_eq!(laid.window.bottom, 970);
    }

    #[test]
    fn a_submenu_follows_its_row_as_the_menu_scrolls() {
        let work = Px { left: 0, top: 0, right: 3840, bottom: 2160 };
        let main = level(300.0, 400.0);
        let sub = level(240.0, 150.0);
        let a = lay_out(Anchor::at(100, 100), work, 1.0, &[&main, &sub], &[200.0]).unwrap();
        let b = lay_out(Anchor::at(100, 100), work, 1.0, &[&main, &sub], &[120.0]).unwrap();
        assert_eq!(a.levels[1].top - b.levels[1].top, 80);
        // Scrolled out of view above: it stays level with the menu's top, not above it.
        let c = lay_out(Anchor::at(100, 100), work, 1.0, &[&main, &sub], &[-500.0]).unwrap();
        assert_eq!(c.levels[1].top, 100 - PAD as i32);
    }

    #[test]
    fn no_window_for_nonsense_sizes() {
        let work = Px { left: 0, top: 0, right: 3840, bottom: 2160 };
        assert!(lay_out(Anchor::at(10, 10), work, f32::NAN, &[&level(300.0, 400.0)], &[]).is_none());
        assert!(lay_out(Anchor::at(10, 10), work, 1.5, &[&level(0.0, 400.0)], &[]).is_none());
        assert!(lay_out(Anchor::at(10, 10), work, 1.5, &[], &[]).is_none());
        // A submenu without the row it opens from is no layout.
        assert!(lay_out(Anchor::at(10, 10), work, 1.5, &[&level(300.0, 400.0), &level(300.0, 400.0)], &[]).is_none());
        // Too large is cut to the work area, never more.
        let laid = lay_out(Anchor::at(10, 10), work, 1.5, &[&level(5000.0, 5000.0)], &[]).unwrap();
        assert_eq!((laid.window.width(), laid.window.height()), (3840, 2160));
    }

    #[test]
    fn pieces_come_back_to_the_same_pixels() {
        let laid = Laid {
            levels: vec![Px::new(-3000, 100, 900, 1200), Px::new(-2073, 208, 720, 450)],
            window: Px::new(-3000, 100, 1647, 1200),
        };
        let list = pieces(&laid, 3.0);
        for p in &list {
            let island = shellman_ui::glass::Island::at(*p, RADIUS);
            let (px, _) = shellman_ui::glass::islands::to_pixels(&island, 3.0);
            assert!(px[2] - px[0] >= place::MIN_PX && px[3] - px[1] >= place::MIN_PX);
        }
        let island = shellman_ui::glass::Island::at(list[1], RADIUS);
        assert_eq!(shellman_ui::glass::islands::to_pixels(&island, 3.0).0, [927, 108, 1647, 558]);
    }

    #[test]
    fn scrolls_are_kept_for_the_same_submenus_only() {
        let lv = |h: f32| Level { size: (300.0, 100.0), content: h, rows: vec![], icons: false };
        let levels = vec![lv(500.0), lv(500.0), lv(500.0)];
        let mut scroll = vec![50.0, 60.0, 70.0];
        let mut was = vec![1, 2];
        sync_scroll(&mut scroll, &mut was, &[1, 2], &levels);
        assert_eq!(scroll, [50.0, 60.0, 70.0]);
        // Another submenu from the first level: its own and deeper scrolls start at the top.
        sync_scroll(&mut scroll, &mut was, &[1, 3], &levels);
        assert_eq!(scroll, [50.0, 60.0, 0.0]);
        // Never past the end.
        let short = vec![lv(120.0)];
        sync_scroll(&mut scroll, &mut was, &[], &short);
        assert_eq!(scroll, [20.0]);
    }
}
