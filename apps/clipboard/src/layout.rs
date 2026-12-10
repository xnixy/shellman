//! Where everything in the panel goes, in logical pixels, and what a point is over. Pure.
//!
//! From the top: the header (the title, and Clear all at the right), the search field, then the
//! list of items as cards of one height, scrolled. Each card has its pin and delete buttons at
//! its top right.

/// The panel's inner margin, the header's and search field's heights and the gaps between.
pub const PAD: f32 = 12.0;
pub const HEADER_H: f32 = 32.0;
pub const SEARCH_H: f32 = 36.0;
pub const GAP: f32 = 8.0;
/// One card, the gap between cards, and a card's buttons.
pub const ROW_H: f32 = 76.0;
pub const ROW_GAP: f32 = 6.0;
pub const BUTTON: f32 = 28.0;
const BUTTON_INSET: f32 = 8.0;
/// Clear all's width.
pub const CLEAR_W: f32 = 76.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, (x, y): (f32, f32)) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn ltwh(&self) -> [f32; 4] {
        [self.x, self.y, self.w, self.h]
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// What a point is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Row(usize),
    Pin(usize),
    Delete(usize),
    ClearAll,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Layout {
    pub width: f32,
    pub header: Rect,
    pub clear: Rect,
    pub search: Rect,
    /// Where the cards show (and are clipped to).
    pub list: Rect,
    pub rows: usize,
    pub scroll: f32,
}

impl Layout {
    pub fn new(width: f32, height: f32, rows: usize, scroll: f32) -> Self {
        let inner_w = (width - 2.0 * PAD).max(0.0);
        let header = Rect { x: PAD, y: PAD, w: inner_w, h: HEADER_H };
        let clear = Rect { x: width - PAD - CLEAR_W, y: PAD + (HEADER_H - 28.0) / 2.0, w: CLEAR_W, h: 28.0 };
        let search = Rect { x: PAD, y: header.bottom() + GAP, w: inner_w, h: SEARCH_H };
        let top = search.bottom() + GAP + 4.0;
        let list = Rect { x: PAD, y: top, w: inner_w, h: (height - top - PAD).max(0.0) };
        let mut l = Self { width, header, clear, search, list, rows, scroll: 0.0 };
        l.scroll = scroll.clamp(0.0, l.max_scroll());
        l
    }

    /// The full height of the cards.
    pub fn content_h(&self) -> f32 {
        if self.rows == 0 {
            0.0
        } else {
            self.rows as f32 * (ROW_H + ROW_GAP) - ROW_GAP
        }
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_h() - self.list.h).max(0.0)
    }

    /// Card `i`, scrolled, in window coordinates.
    pub fn row(&self, i: usize) -> Rect {
        Rect { x: self.list.x, y: self.list.y + i as f32 * (ROW_H + ROW_GAP) - self.scroll, w: self.list.w, h: ROW_H }
    }

    /// Card `i`'s pin and delete buttons.
    pub fn pin(&self, i: usize) -> Rect {
        let r = self.row(i);
        Rect { x: r.x + r.w - BUTTON_INSET - 2.0 * BUTTON - 2.0, y: r.y + BUTTON_INSET, w: BUTTON, h: BUTTON }
    }

    pub fn delete(&self, i: usize) -> Rect {
        let r = self.row(i);
        Rect { x: r.x + r.w - BUTTON_INSET - BUTTON, y: r.y + BUTTON_INSET, w: BUTTON, h: BUTTON }
    }

    /// Where a card's preview goes: left of its buttons.
    pub fn preview(&self, i: usize) -> Rect {
        let r = self.row(i);
        let right = self.pin(i).x - 8.0;
        Rect { x: r.x + 12.0, y: r.y + 10.0, w: (right - r.x - 12.0).max(0.0), h: r.h - 20.0 }
    }

    /// The cards at least partly in view.
    pub fn visible(&self) -> std::ops::Range<usize> {
        let step = ROW_H + ROW_GAP;
        let first = (self.scroll / step).floor() as usize;
        let last = ((self.scroll + self.list.h) / step).ceil() as usize;
        first.min(self.rows)..last.min(self.rows)
    }

    /// What `at` is over; `clear` only when Clear all shows.
    pub fn hit(&self, at: (f32, f32), clear: bool) -> Option<Hit> {
        if clear && self.clear.contains(at) {
            return Some(Hit::ClearAll);
        }
        if !self.list.contains(at) {
            return None;
        }
        self.visible().find(|&i| self.row(i).contains(at)).map(|i| {
            if self.pin(i).contains(at) {
                Hit::Pin(i)
            } else if self.delete(i).contains(at) {
                Hit::Delete(i)
            } else {
                Hit::Row(i)
            }
        })
    }

    /// The scroll that brings card `i` into view, moving as little as will do.
    pub fn reveal(&self, i: usize) -> f32 {
        let top = i as f32 * (ROW_H + ROW_GAP);
        let s = if top < self.scroll {
            top
        } else if top + ROW_H > self.scroll + self.list.h {
            top + ROW_H - self.list.h
        } else {
            self.scroll
        };
        s.clamp(0.0, self.max_scroll())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_stack_under_the_search_field() {
        let l = Layout::new(380.0, 500.0, 10, 0.0);
        assert_eq!(l.list.y, 12.0 + 32.0 + 8.0 + 36.0 + 8.0 + 4.0);
        assert_eq!(l.row(1).y - l.row(0).y, ROW_H + ROW_GAP);
        assert!(l.pin(0).x + BUTTON <= l.delete(0).x);
        assert!(l.preview(0).x + l.preview(0).w < l.pin(0).x);
        assert_eq!(l.visible(), 0..5);
    }

    #[test]
    fn hits_buttons_before_cards_and_nothing_outside() {
        let l = Layout::new(380.0, 500.0, 3, 0.0);
        let mid = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
        assert_eq!(l.hit(mid(l.pin(1)), true), Some(Hit::Pin(1)));
        assert_eq!(l.hit(mid(l.delete(2)), true), Some(Hit::Delete(2)));
        assert_eq!(l.hit((l.row(0).x + 20.0, l.row(0).y + 50.0), true), Some(Hit::Row(0)));
        assert_eq!(l.hit(mid(l.clear), true), Some(Hit::ClearAll));
        assert_eq!(l.hit(mid(l.clear), false), None);
        assert_eq!(l.hit((l.list.x + 5.0, l.row(0).bottom() + 2.0), true), None, "the gap between cards");
        assert_eq!(l.hit((5.0, l.row(0).y + 5.0), true), None, "the margin");
    }

    #[test]
    fn scrolling_is_bounded_and_reveals_as_little_as_will_do() {
        let l = Layout::new(380.0, 500.0, 20, 10_000.0);
        assert_eq!(l.scroll, l.max_scroll());
        let top = Layout::new(380.0, 500.0, 20, 0.0);
        assert_eq!(top.reveal(1), 0.0, "already in view");
        let r = top.reveal(10);
        assert_eq!(r + top.list.h, 10.0 * (ROW_H + ROW_GAP) + ROW_H);
        let down = Layout::new(380.0, 500.0, 20, r);
        assert_eq!(down.reveal(2), 2.0 * (ROW_H + ROW_GAP));
        assert_eq!(Layout::new(380.0, 500.0, 2, 50.0).scroll, 0.0, "nothing to scroll");
    }
}
