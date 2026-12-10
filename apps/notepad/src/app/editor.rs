//! The text area: lays out and draws only the rows on screen (a large file costs no more to show
//! than a small one), with the selection, find's matches, the IME's composition and the caret;
//! places the caret from clicks and drags; scrolls; and talks to the IME through GPUI's
//! `EntityInputHandler`, as `shellman_gpui::TextField` does.
//!
//! The input handler counts in UTF-16 units from the start of the line the selection starts on
//! (the "base" line), not from the start of the text: an IME only ever looks around the caret,
//! and counting from the top of a large file at every key would be slow.

use super::NotepadView;
use crate::history::{Kind, Sel};
use crate::text::Pos;
use crate::wrap::{self, Shown};
use gpui::{
    fill, point, px, relative, size, App, Bounds, ContentMask, Context, DispatchPhase, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, GlobalElementId, Hsla, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollEvent, ShapedLine, SharedString, Style, TextAlign,
    TextRun, UTF16Selection, UnderlineStyle, Window,
};
use std::ops::Range;
use std::rc::Rc;

/// Space between the text area's left edge and the text.
pub const PAD_X: f32 = 14.0;
pub const PAD_Y: f32 = 8.0;
/// The scroll bar's width.
pub const BAR_W: f32 = 10.0;
/// The text's size at 100% zoom: 11 pt.
const FONT_PX: f32 = 11.0 * 96.0 / 72.0;
/// Lines longer than this are shaped only around what is on screen (without word wrap).
const LONG_LINE: usize = 4096;

/// How a mouse selection extends: by character, word or line (one, two or three clicks).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Char,
    Word,
    Line,
}

#[derive(Clone, Debug)]
pub struct Drag {
    pub unit: Unit,
    /// What the first click took: the selection keeps it whichever way the drag goes.
    pub origin: Range<Pos>,
}

/// One row on screen.
#[derive(Clone)]
pub struct Row {
    pub line: usize,
    /// The bytes of the line in this row.
    pub range: Range<usize>,
    /// The bytes shaped and drawn (all of `range`, or the part on screen of a long line).
    piece: Range<usize>,
    shown: Rc<Shown>,
    shaped: ShapedLine,
    /// Where the piece starts.
    x0: Pixels,
    pub y: Pixels,
}

impl Row {
    fn x_of(&self, col: usize) -> Pixels {
        let col = col.clamp(self.piece.start, self.piece.end);
        self.x0 + self.shaped.x_for_index(self.shown.shown_of(col - self.piece.start))
    }

    fn col_at(&self, x: Pixels, line_len: usize) -> usize {
        let i = self.shaped.closest_index_for_x(x - self.x0);
        let mut col = self.piece.start + self.shown.piece_of(i);
        // A wrapped row's end is the next row's start: a click past it stays on this row.
        if col >= self.range.end && self.range.end < line_len && col > self.range.start {
            col = self.range.end;
        }
        col
    }
}

/// The editor as laid out for the last frame.
#[derive(Clone)]
pub struct Layout {
    /// The whole text area, with its padding and scroll bar.
    pub bounds: Bounds<Pixels>,
    pub text_left: Pixels,
    pub line_h: Pixels,
    pub cell_w: Pixels,
    pub rows: Vec<Row>,
    /// Rows that fit on screen.
    pub page: usize,
    pub cols: Option<usize>,
    /// The scroll bar's thumb, when there is one.
    pub thumb: Option<Bounds<Pixels>>,
    /// The furthest line the top row can be on (the last page is full).
    pub max_top: usize,
}

impl NotepadView {
    pub(crate) fn font_px(&self) -> f32 {
        (FONT_PX * self.settings.zoom).round().max(4.0)
    }

    /// The rows of `line` in the active document (byte offsets where each starts).
    pub(crate) fn line_rows(&mut self, line: usize) -> Rc<Vec<usize>> {
        let cols = self.layout.as_ref().and_then(|l| l.cols).filter(|_| self.settings.word_wrap);
        let d = &self.docs[self.active];
        let key = (d.id, d.revision, cols);
        if self.wrap.key != key {
            self.wrap.key = key;
            self.wrap.rows.clear();
        }
        if self.wrap.rows.len() > 50_000 {
            self.wrap.rows.clear();
        }
        let text = d.buf.line(line);
        self.wrap.rows.entry(line).or_insert_with(|| Rc::new(wrap::rows(text, cols))).clone()
    }

    /// Which row of its line `at` is on.
    pub(crate) fn row_of(&mut self, at: Pos) -> usize {
        let rows = self.line_rows(at.line);
        rows.iter().rposition(|&s| s <= at.col).unwrap_or(0)
    }

    fn row_range(&mut self, line: usize, row: usize) -> Range<usize> {
        let rows = self.line_rows(line);
        let len = self.docs[self.active].buf.line(line).len();
        rows[row.min(rows.len() - 1)]..rows.get(row + 1).copied().unwrap_or(len)
    }

    /// `(line, row)` moved by `delta` rows, stopping at the first and last.
    pub(crate) fn step_rows(&mut self, (mut line, mut row): (usize, usize), mut delta: isize) -> (usize, usize) {
        let last = self.docs[self.active].buf.line_count() - 1;
        while delta > 0 {
            let n = self.line_rows(line).len();
            if row + 1 < n {
                row += 1;
            } else if line < last {
                line += 1;
                row = 0;
            } else {
                break;
            }
            delta -= 1;
        }
        while delta < 0 {
            if row > 0 {
                row -= 1;
            } else if line > 0 {
                line -= 1;
                row = self.line_rows(line).len() - 1;
            } else {
                break;
            }
            delta += 1;
        }
        (line, row)
    }

    /// Moves the caret `delta` rows up or down, keeping its column (Up, Down, Page Up, Page Down).
    pub(crate) fn move_rows(&mut self, delta: isize, extend: bool) {
        let head = self.doc().sel.head;
        let row = self.row_of(head);
        let range = self.row_range(head.line, row);
        let goal = match self.doc().goal {
            Some(g) => g,
            None => wrap::cells(&self.doc().buf.line(head.line)[range.start..head.col]),
        };
        let (line, row2) = self.step_rows((head.line, row), delta);
        let to = if (line, row2) == (head.line, row) {
            // Already on the first or last row: to its start or end.
            if delta < 0 { Pos::new(line, 0) } else { Pos::new(line, self.doc().buf.line(line).len()) }
        } else {
            let range = self.row_range(line, row2);
            Pos::new(line, wrap::byte_at_cell(self.doc().buf.line(line), range, goal))
        };
        self.doc_mut().move_to(to, extend);
        self.doc_mut().goal = Some(goal);
        self.reveal = true;
        self.wake_caret();
    }

    /// Scrolls by `delta` rows without moving the caret.
    pub(crate) fn scroll_rows(&mut self, delta: isize) {
        let s = self.doc().scroll;
        let (line, row) = self.step_rows((s.line, s.row), delta);
        let d = self.doc_mut();
        d.scroll.line = line;
        d.scroll.row = row;
    }

    /// Brings the caret into view (before laying out): the top row moves just enough.
    fn reveal_caret(&mut self, page: usize, visible_cols: f32) {
        let head = self.doc().sel.head;
        let row = self.row_of(head);
        let s = self.doc().scroll;
        let caret = (head.line, row);
        if caret < (s.line, s.row) {
            let d = self.doc_mut();
            (d.scroll.line, d.scroll.row) = caret;
        } else {
            let page = page.max(1);
            // Far below: no need to count the rows between.
            let below = if head.line > s.line + page {
                None
            } else {
                let mut at = (s.line, s.row);
                let mut n = 0;
                while at < caret && n < page {
                    at = self.step_rows(at, 1);
                    n += 1;
                }
                (at == caret && n < page).then_some(n)
            };
            if below.is_none() {
                let top = self.step_rows(caret, -(page as isize - 1));
                let d = self.doc_mut();
                (d.scroll.line, d.scroll.row) = top;
            }
        }
        if !self.settings.word_wrap {
            let line = self.doc().buf.line(head.line);
            let cell = wrap::cells(&line[..head.col]) as f32;
            let d = self.doc_mut();
            let margin = 4.0f32.min(visible_cols / 4.0);
            if cell < d.scroll.x + margin {
                d.scroll.x = (cell - visible_cols / 3.0).max(0.0);
            } else if cell > d.scroll.x + visible_cols - margin {
                d.scroll.x = cell - visible_cols + visible_cols / 3.0;
            }
        } else {
            self.doc_mut().scroll.x = 0.0;
        }
    }

    /// Lays out the rows that fit in `bounds`.
    fn lay_out(&mut self, bounds: Bounds<Pixels>, window: &mut Window) -> Layout {
        let font_size = px(self.font_px());
        let font = gpui::font("Consolas");
        let ts = window.text_system().clone();
        let font_id = ts.resolve_font(&font);
        let cell_w = ts.advance(font_id, font_size, 'm').map(|s| s.width).unwrap_or(font_size * 0.55);
        let line_h = (font_size * 1.4).round();
        let text_left = bounds.left() + px(PAD_X);
        let text_w = (bounds.size.width - px(PAD_X * 2.0 + BAR_W)).max(cell_w * 4.0);
        let visible_cols = (text_w / cell_w).floor();
        let cols = self.settings.word_wrap.then_some(visible_cols.max(4.0) as usize);
        let page = ((bounds.size.height - px(PAD_Y * 2.0)) / line_h).floor().max(1.0) as usize;
        // The width rows are wrapped to is known now: the cache follows it.
        if let Some(l) = &mut self.layout {
            l.cols = cols;
        } else {
            self.layout = Some(Layout {
                bounds,
                text_left,
                line_h,
                cell_w,
                rows: Vec::new(),
                page,
                cols,
                thumb: None,
                max_top: 0,
            });
        }
        let d = &self.docs[self.active];
        let last = d.buf.line_count() - 1;
        if d.scroll.line > last {
            self.doc_mut().scroll.line = last;
        }
        let rows_now = self.line_rows(self.doc().scroll.line).len();
        if self.doc().scroll.row >= rows_now {
            self.doc_mut().scroll.row = rows_now - 1;
        }
        if std::mem::take(&mut self.reveal) && !self.doc().loading {
            self.reveal_caret(page, visible_cols);
        }
        // The last page stays full: the top row goes no further than a page above the end.
        let last_rows = self.line_rows(last).len();
        let max_top = self.step_rows((last, last_rows - 1), -(page as isize - 1));
        if (self.doc().scroll.line, self.doc().scroll.row) > max_top {
            let d = self.doc_mut();
            (d.scroll.line, d.scroll.row) = max_top;
        }

        let p = self.palette;
        let text_color: Hsla = p.text.into();
        let marked = self.doc().marked.clone();
        let scroll = self.doc().scroll;
        let mut rows = Vec::with_capacity(page + 2);
        let (mut line, mut row) = (scroll.line, scroll.row);
        let mut y = bounds.top() + px(PAD_Y);
        while rows.len() < page + 1 && line <= last {
            let starts = self.line_rows(line);
            let text = self.docs[self.active].buf.line(line);
            let range = starts[row]..starts.get(row + 1).copied().unwrap_or(text.len());
            let (piece, start_cell, x0) = if cols.is_some() {
                (range.clone(), 0, text_left)
            } else if text.len() <= LONG_LINE {
                (range.clone(), 0, text_left - cell_w * scroll.x)
            } else {
                window_of(text, scroll.x, visible_cols, text_left, cell_w)
            };
            let shown = Rc::new(Shown::new(&text[piece.clone()], start_cell));
            let run = TextRun { len: shown.text.len(), font: font.clone(), color: text_color, background_color: None, underline: None, strikethrough: None };
            let runs = match marked.as_ref().filter(|m| m.start.line == line) {
                Some(m) if m.start.col >= piece.start && m.end.col <= piece.end && !shown.text.is_empty() => {
                    let (a, b) = (shown.shown_of(m.start.col - piece.start), shown.shown_of(m.end.col - piece.start));
                    let underline = UnderlineStyle { color: Some(text_color), thickness: px(1.), wavy: false };
                    [TextRun { len: a, ..run.clone() }, TextRun { len: b - a, underline: Some(underline), ..run.clone() }, TextRun { len: shown.text.len() - b, ..run }]
                        .into_iter()
                        .filter(|r| r.len > 0)
                        .collect()
                }
                _ => vec![run],
            };
            let shaped = ts.shape_line(SharedString::from(shown.text.clone()), font_size, &runs, None);
            rows.push(Row { line, range, piece, shown, shaped, x0, y });
            y += line_h;
            if row + 1 < starts.len() {
                row += 1;
            } else {
                line += 1;
                row = 0;
            }
        }

        // The scroll bar: by lines, which is close enough with word wrap and exact without.
        let total = self.doc().buf.line_count();
        let thumb = (total > page || scroll.line > 0).then(|| {
            let track = bounds.size.height - px(8.0);
            let shown_lines = rows.last().map_or(1, |r| r.line + 1 - scroll.line).max(1);
            let h = (track * (shown_lines as f32 / total as f32)).max(px(28.0)).min(track);
            let top = (track - h) * (scroll.line as f32 / max_top.0.max(1) as f32).min(1.0);
            Bounds::new(point(bounds.right() - px(BAR_W), bounds.top() + px(4.0) + top), size(px(BAR_W - 3.0), h))
        });
        Layout { bounds, text_left, line_h, cell_w, rows, page, cols, thumb, max_top: max_top.0 }
    }

    /// The text position under a point in the window.
    pub(crate) fn pos_at(&self, at: Point<Pixels>) -> Option<Pos> {
        let l = self.layout.as_ref()?;
        let d = self.doc();
        let first = l.rows.first()?;
        if at.y < first.y {
            // Above the top row: the row before it (a drag scrolls up a row at a time).
            let line = first.line;
            return Some(if first.range.start == 0 && line == 0 { Pos::new(0, 0) } else { Pos::new(line, first.range.start) });
        }
        let k = (((at.y - first.y) / l.line_h).floor() as usize).min(l.rows.len() - 1);
        let row = &l.rows[k];
        if at.y >= row.y + l.line_h && k + 1 == l.rows.len() && row.line + 1 >= d.buf.line_count() {
            return Some(d.buf.end());
        }
        Some(Pos::new(row.line, row.col_at(at.x, d.buf.line(row.line).len())))
    }

    /// Where `at` is drawn, if it is on screen: its row's top left and height.
    fn caret_rect(&self, at: Pos) -> Option<Bounds<Pixels>> {
        let l = self.layout.as_ref()?;
        let line_len = self.doc().buf.line(at.line).len();
        let row = l.rows.iter().rev().find(|r| r.line == at.line && r.range.start <= at.col && (at.col < r.range.end || r.range.end == line_len || at.col == r.range.start))?;
        Some(Bounds::new(point(row.x_of(at.col), row.y), size(px(1.0), l.line_h)))
    }

    // --- Mouse --------------------------------------------------------------------------------------

    pub(crate) fn mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(l) = &self.layout else { return };
        if !l.bounds.contains(&e.position) || self.doc().loading {
            return;
        }
        window.focus(&self.focus, cx);
        if e.position.x >= l.bounds.right() - px(BAR_W) {
            self.bar_down(e.position);
            cx.notify();
            return;
        }
        let Some(at) = self.pos_at(e.position) else { return };
        if e.button == MouseButton::Right {
            if self.doc().sel.is_empty() || !(self.doc().sel.range().start <= at && at <= self.doc().sel.range().end) {
                self.doc_mut().move_to(at, false);
            }
            let menu = super::chrome::edit_entries(self, cx, true);
            let anchor = shellman_gpui::menu::Anchor::in_window(window, f32::from(e.position.x), f32::from(e.position.y));
            self.open_menu(menu, anchor, false, cx);
            cx.notify();
            return;
        }
        if e.button != MouseButton::Left {
            return;
        }
        let unit = match e.click_count {
            2 => Unit::Word,
            n if n >= 3 => Unit::Line,
            _ => Unit::Char,
        };
        let origin = self.unit_at(at, unit);
        if e.modifiers.shift && unit == Unit::Char {
            self.doc_mut().move_to(at, true);
            let anchor = self.doc().sel.anchor;
            self.drag = Some(Drag { unit, origin: anchor..anchor });
        } else {
            self.doc_mut().select(origin.clone());
            self.drag = Some(Drag { unit, origin });
        }
        self.doc_mut().goal = None;
        self.wake_caret();
        cx.notify();
    }

    fn unit_at(&self, at: Pos, unit: Unit) -> Range<Pos> {
        let buf = &self.doc().buf;
        match unit {
            Unit::Char => at..at,
            Unit::Word => buf.word_at(at),
            Unit::Line => {
                let end = if at.line + 1 < buf.line_count() { Pos::new(at.line + 1, 0) } else { Pos::new(at.line, buf.line(at.line).len()) };
                Pos::new(at.line, 0)..end
            }
        }
    }

    pub(crate) fn mouse_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if e.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            self.thumb_drag = None;
            return;
        }
        if self.thumb_drag.is_some() {
            self.bar_drag(e.position);
            cx.notify();
            return;
        }
        let Some(drag) = self.drag.clone() else { return };
        let Some(l) = &self.layout else { return };
        // Past the top or bottom: the text scrolls along.
        if e.position.y < l.bounds.top() {
            self.scroll_rows(-1);
        } else if e.position.y > l.bounds.bottom() {
            self.scroll_rows(1);
        }
        let Some(at) = self.pos_at(e.position) else { return };
        let here = self.unit_at(at, drag.unit);
        let sel = if here.start < drag.origin.start {
            Sel { anchor: drag.origin.end, head: here.start }
        } else {
            Sel { anchor: drag.origin.start, head: here.end.max(drag.origin.end) }
        };
        if sel != self.doc().sel {
            self.doc_mut().select(sel.anchor..sel.head);
            self.wake_caret();
            cx.notify();
        }
    }

    pub(crate) fn mouse_up(&mut self, _e: &MouseUpEvent, _cx: &mut Context<Self>) {
        self.drag = None;
        self.thumb_drag = None;
    }

    fn bar_down(&mut self, at: Point<Pixels>) {
        let Some(l) = &self.layout else { return };
        match l.thumb {
            Some(t) if t.contains(&at) || (at.y >= t.top() && at.y <= t.bottom()) => {
                self.thumb_drag = Some(f32::from(at.y - t.top()));
            }
            Some(t) => {
                let page = l.page as isize;
                self.scroll_rows(if at.y < t.top() { -page } else { page });
            }
            None => {}
        }
    }

    fn bar_drag(&mut self, at: Point<Pixels>) {
        let (Some(l), Some(grip)) = (&self.layout, self.thumb_drag) else { return };
        let Some(t) = l.thumb else { return };
        let track = l.bounds.size.height - px(8.0) - t.size.height;
        let y = at.y - px(grip) - l.bounds.top() - px(4.0);
        let f = (y / track.max(px(1.0))).clamp(0.0, 1.0);
        let max_top = l.max_top;
        let d = self.doc_mut();
        d.scroll.line = (max_top as f32 * f).round() as usize;
        d.scroll.row = 0;
    }

    pub(crate) fn wheel(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(l) = &self.layout else { return };
        let line_h = l.line_h;
        let cell_w = l.cell_w;
        let delta = e.delta.pixel_delta(line_h);
        if e.modifiers.control {
            let up = f32::from(delta.y) > 0.0;
            self.zoom(Some(if up { 0.1 } else { -0.1 }));
            cx.notify();
            return;
        }
        let (dx, dy) = if e.modifiers.shift { (delta.y, px(0.0)) } else { (delta.x, delta.y) };
        if dy != px(0.0) {
            // Three rows a notch, as Windows asks by default; a touchpad's pixels add up.
            let rows = -(dy / line_h);
            let rows = if rows.abs() < 1.0 { rows.signum() } else { rows.round() };
            self.scroll_rows(rows as isize);
        }
        if dx != px(0.0) && !self.settings.word_wrap {
            let d = self.doc_mut();
            d.scroll.x = (d.scroll.x - dx / cell_w).max(0.0);
        }
        cx.notify();
    }

    // --- The IME's count ----------------------------------------------------------------------------

    /// The line UTF-16 offsets count from.
    fn base_line(&self) -> usize {
        let d = self.doc();
        d.marked.as_ref().map_or(d.sel.range().start.line, |m| m.start.line)
    }

    fn utf16_of(&self, at: Pos) -> usize {
        let d = self.doc();
        let base = self.base_line();
        if at.line < base {
            return 0;
        }
        let mut n = 0;
        for l in base..at.line {
            n += d.buf.line(l).encode_utf16().count() + 1;
        }
        let line = d.buf.line(at.line);
        n + line[..at.col.min(line.len())].encode_utf16().count()
    }

    fn pos_of_utf16(&self, mut units: usize) -> Pos {
        let d = self.doc();
        let mut line = self.base_line();
        loop {
            let text = d.buf.line(line);
            let len = text.encode_utf16().count();
            if units <= len || line + 1 >= d.buf.line_count() {
                let mut col = 0;
                for (i, c) in text.char_indices() {
                    if units == 0 {
                        return Pos::new(line, i);
                    }
                    units = units.saturating_sub(c.len_utf16());
                    col = i + c.len_utf8();
                }
                return Pos::new(line, if units == 0 { col } else { text.len() });
            }
            units -= len + 1;
            line += 1;
        }
    }

    fn range_of_utf16(&self, r: &Range<usize>) -> Range<Pos> {
        self.pos_of_utf16(r.start)..self.pos_of_utf16(r.end)
    }
}

/// The part of a long line on screen (without word wrap), a little either side: its bytes, the
/// cell it starts at, and where it is drawn.
fn window_of(text: &str, scroll_x: f32, visible: f32, left: Pixels, cell_w: Pixels) -> (Range<usize>, usize, Pixels) {
    let from = (scroll_x - 16.0).max(0.0) as usize;
    let to = (scroll_x + visible + 16.0) as usize;
    let (mut start, mut start_cell, mut end) = (None, 0, text.len());
    let mut cell = 0;
    for (i, c) in text.char_indices() {
        if start.is_none() && cell >= from {
            start = Some(i);
            start_cell = cell;
        }
        if cell >= to {
            end = i;
            break;
        }
        cell += wrap::width(c, cell);
    }
    let start = start.unwrap_or(text.len());
    // Tab stops count from the line's start; the piece starts on a stop or the tab is drawn short.
    let x0 = left + cell_w * (start_cell as f32 - scroll_x);
    (start..end.max(start), start_cell % wrap::TAB, x0)
}

impl EntityInputHandler for NotepadView {
    fn text_for_range(&mut self, range: Range<usize>, actual: &mut Option<Range<usize>>, _w: &mut Window, _cx: &mut Context<Self>) -> Option<String> {
        let r = self.range_of_utf16(&range);
        actual.replace(self.utf16_of(r.start)..self.utf16_of(r.end));
        Some(self.doc().buf.slice(r))
    }

    fn selected_text_range(&mut self, _ignore_disabled: bool, _w: &mut Window, _cx: &mut Context<Self>) -> Option<UTF16Selection> {
        let sel = self.doc().sel;
        let r = sel.range();
        Some(UTF16Selection { range: self.utf16_of(r.start)..self.utf16_of(r.end), reversed: sel.head < sel.anchor })
    }

    fn marked_text_range(&self, _w: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        self.doc().marked.as_ref().map(|m| self.utf16_of(m.start)..self.utf16_of(m.end))
    }

    fn unmark_text(&mut self, _w: &mut Window, cx: &mut Context<Self>) {
        if self.doc_mut().marked.take().is_some() {
            cx.notify();
        }
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, _w: &mut Window, cx: &mut Context<Self>) {
        if self.doc().loading || self.dialog.is_some() {
            return;
        }
        match range {
            Some(r) => {
                let r = self.range_of_utf16(&r);
                let d = self.doc_mut();
                d.marked = None;
                d.edit(r, text, Kind::Other);
            }
            None => self.doc_mut().type_text(text),
        }
        self.edited();
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.doc().loading || self.dialog.is_some() {
            return;
        }
        let r = match range {
            Some(r) => self.range_of_utf16(&r),
            None => self.doc().marked.clone().unwrap_or_else(|| self.doc().sel.range()),
        };
        let d = self.doc_mut();
        let end = d.edit(r.clone(), text, Kind::Other);
        let start = r.start.min(r.end);
        d.marked = (!text.is_empty()).then(|| start..end);
        if let Some(s) = selected {
            // The IME's own caret inside the composition, in UTF-16 units of `text`.
            let byte = |u: usize| {
                let mut n = 0;
                for (i, c) in text.char_indices() {
                    if n >= u {
                        return i;
                    }
                    n += c.len_utf16();
                }
                text.len()
            };
            if !text.contains('\n') {
                d.sel = Sel { anchor: Pos::new(start.line, start.col + byte(s.start)), head: Pos::new(start.line, start.col + byte(s.end)) };
            }
        }
        self.edited();
        cx.notify();
    }

    fn bounds_for_range(&mut self, range: Range<usize>, _element: Bounds<Pixels>, _w: &mut Window, _cx: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let r = self.range_of_utf16(&range);
        let a = self.caret_rect(r.start)?;
        let b = self.caret_rect(r.end).filter(|b| b.top() == a.top()).unwrap_or(a);
        Some(Bounds::from_corners(a.origin, point(b.right().max(a.right()), a.bottom())))
    }

    fn character_index_for_point(&mut self, at: Point<Pixels>, _w: &mut Window, _cx: &mut Context<Self>) -> Option<usize> {
        let pos = self.pos_at(at)?;
        (pos.line >= self.base_line()).then(|| self.utf16_of(pos))
    }
}

/// The element that draws the text area.
pub struct EditorElement {
    pub view: Entity<NotepadView>,
}

pub struct Painted {
    hitbox: gpui::Hitbox,
    layout: Layout,
    quads: Vec<gpui::PaintQuad>,
    caret: Option<gpui::PaintQuad>,
    thumb: Option<gpui::PaintQuad>,
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = Painted;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _id: Option<&GlobalElementId>, _i: Option<&gpui::InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _i: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _rl: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Painted {
        let hitbox = window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal);
        self.view.update(cx, |view, cx| {
            let layout = view.lay_out(bounds, window);
            view.layout = Some(layout.clone());
            let p = view.palette;
            let accent: Hsla = p.accent.into();
            let d = view.doc();
            let sel = d.sel.range();
            let mut quads = Vec::new();
            // Find's matches on screen, then the selection over them.
            if view.find.open {
                if let Ok(Some(m)) = &view.find.matcher {
                    let mut last_line = usize::MAX;
                    let mut found = Vec::new();
                    for row in &layout.rows {
                        if row.line != last_line {
                            last_line = row.line;
                            found = m.matches_in(d.buf.line(row.line));
                        }
                        for r in &found {
                            let (a, b) = (r.start.max(row.range.start), r.end.min(row.range.end));
                            if a < b {
                                let rect = Bounds::from_corners(point(row.x_of(a), row.y), point(row.x_of(b), row.y + layout.line_h));
                                quads.push(fill(rect, Hsla { a: 0.22, ..accent }));
                            }
                        }
                    }
                }
            }
            if !sel.is_empty() {
                let focused = view.focus.is_focused(window) || view.find.open;
                let color = Hsla { a: if focused { 0.34 } else { 0.18 }, ..accent };
                for row in &layout.rows {
                    let line_len = d.buf.line(row.line).len();
                    let start = Pos::new(row.line, row.range.start);
                    let end = Pos::new(row.line, row.range.end);
                    if sel.end < start || sel.start > end || (sel.end == start && row.range.start > 0) {
                        continue;
                    }
                    let a = if sel.start > start { sel.start.col } else { row.range.start };
                    let b = if sel.end < end { sel.end.col } else { row.range.end };
                    let mut x1 = row.x_of(b);
                    // The line break is selected too: a little more, as a mark of it.
                    if sel.end > end && row.range.end == line_len {
                        x1 += layout.cell_w * 0.6;
                    }
                    let x0 = row.x_of(a);
                    if x1 > x0 {
                        quads.push(fill(Bounds::from_corners(point(x0, row.y), point(x1, row.y + layout.line_h)), color));
                    }
                }
            }
            let caret = (view.focus.is_focused(window) && view.caret_shown && view.dialog.is_none())
                .then(|| view.caret_rect(d.sel.head))
                .flatten()
                .map(|r| fill(Bounds::new(r.origin, size(px(2.0), r.size.height)), accent));
            let thumb = layout.thumb.map(|t| {
                let grabbed = view.thumb_drag.is_some();
                fill(t, Hsla { a: if grabbed { 0.55 } else { 0.32 }, ..Hsla::from(p.text) }).corner_radii(px(3.5))
            });
            let _ = cx;
            Painted { hitbox, layout, quads, caret, thumb }
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _i: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _rl: &mut (),
        painted: &mut Painted,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.view.read(cx).focus.clone();
        let text_hit = Bounds::from_corners(bounds.origin, point(bounds.right() - px(BAR_W), bounds.bottom()));
        if painted.hitbox.is_hovered(window) && text_hit.contains(&window.mouse_position()) {
            window.set_cursor_style(gpui::CursorStyle::IBeam, &painted.hitbox);
        }
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.view.clone()), cx);
        let text_area = Bounds::from_corners(
            point(bounds.left() + px(PAD_X * 0.5), bounds.top()),
            point(bounds.right() - px(BAR_W), bounds.bottom()),
        );
        window.with_content_mask(Some(ContentMask { bounds: text_area }), |window| {
            for q in painted.quads.drain(..) {
                window.paint_quad(q);
            }
            for row in &painted.layout.rows {
                let _ = row.shaped.paint(point(row.x0, row.y), painted.layout.line_h, TextAlign::Left, None, window, cx);
            }
            if let Some(c) = painted.caret.take() {
                window.paint_quad(c);
            }
        });
        if let Some(t) = painted.thumb.take() {
            window.paint_quad(t);
        }

        let view = self.view.clone();
        let hitbox = painted.hitbox.clone();
        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                view.update(cx, |v, cx| v.mouse_down(e, window, cx));
            }
        });
        let view = self.view.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _window, cx| {
            if phase == DispatchPhase::Bubble {
                view.update(cx, |v, cx| {
                    if v.drag.is_some() || v.thumb_drag.is_some() {
                        v.mouse_move(e, cx);
                    }
                });
            }
        });
        let view = self.view.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, _window, cx| {
            if phase == DispatchPhase::Bubble {
                view.update(cx, |v, cx| v.mouse_up(e, cx));
            }
        });
    }
}
