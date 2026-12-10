//! How a line is laid out on screen, in cells of the monospaced font: a tab reaches the next tab
//! stop, a wide (East Asian) character takes two cells, a combining mark none, and any other
//! control character shows as a space. With word wrap on, a line breaks into rows at the last
//! space that fits (or anywhere, for a word longer than a row); spaces may hang past the edge.
//!
//! Everything here works on cells, not pixels, so it needs no font and the view can work out
//! rows for lines it has not drawn (scrolling, Page Down).

use std::ops::Range;
use unicode_width::UnicodeWidthChar;

/// Cells from one tab stop to the next.
pub const TAB: usize = 4;

/// The cells `c` takes when it starts at cell `at` of its row.
pub fn width(c: char, at: usize) -> usize {
    match c {
        '\t' => TAB - at % TAB,
        c if c.is_control() => 1,
        c => c.width().unwrap_or(0),
    }
}

/// The cells `text` takes, starting at the start of a row.
pub fn cells(text: &str) -> usize {
    text.chars().fold(0, |at, c| at + width(c, at))
}

/// The byte offsets where each row of `line` starts: just `[0]` without wrapping (`cols` None),
/// or when it fits.
pub fn rows(line: &str, cols: Option<usize>) -> Vec<usize> {
    let mut starts = vec![0];
    let Some(cols) = cols.filter(|&c| c > 0) else { return starts };
    if line.len() <= cols && line.is_ascii() && !line.contains('\t') {
        return starts;
    }
    let mut row_start = 0;
    let mut cell = 0;
    // Where a row may start after the last run of spaces.
    let mut after_space: Option<usize> = None;
    for (i, c) in line.char_indices() {
        let w = width(c, cell);
        let space = c == ' ' || c == '\t';
        if cell + w > cols && i > row_start && !space {
            let at = match after_space {
                Some(b) if b > row_start && b <= i => b,
                _ => i,
            };
            starts.push(at);
            row_start = at;
            cell = cells(&line[at..i]);
            after_space = None;
        }
        cell += width(c, cell);
        if space {
            after_space = Some(i + c.len_utf8());
        }
    }
    starts
}

/// The byte ranges of `line`'s rows, from [`rows`].
pub fn row_ranges(line: &str, starts: &[usize]) -> Vec<Range<usize>> {
    starts
        .iter()
        .enumerate()
        .map(|(k, &s)| s..starts.get(k + 1).copied().unwrap_or(line.len()))
        .collect()
}

/// A row ready to shape: the text as drawn (tabs as spaces, controls as a space) and where each
/// byte of the line's piece landed in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub text: String,
    /// For each byte offset 0..=len of the piece, the byte offset in `text` it is drawn at.
    map: Vec<usize>,
    /// For each byte of `text`, the offset in the piece it came from (the start of its character).
    back: Vec<usize>,
}

impl Shown {
    /// `piece` laid out from cell `start_cell` of its row (tab stops count from the row's start).
    pub fn new(piece: &str, start_cell: usize) -> Self {
        let mut text = String::with_capacity(piece.len());
        let mut map = Vec::with_capacity(piece.len() + 1);
        let mut back = Vec::with_capacity(piece.len());
        let mut cell = start_cell;
        for (i, c) in piece.char_indices() {
            let at = text.len();
            for _ in 0..c.len_utf8() {
                map.push(at);
            }
            let w = width(c, cell);
            match c {
                '\t' => text.extend(std::iter::repeat_n(' ', w)),
                c if c.is_control() => text.push(' '),
                c => text.push(c),
            }
            back.extend(std::iter::repeat_n(i, text.len() - at));
            cell += w;
        }
        map.push(text.len());
        Self { text, map, back }
    }

    /// Where byte `i` of the piece is drawn.
    pub fn shown_of(&self, i: usize) -> usize {
        self.map[i.min(self.map.len() - 1)]
    }

    /// The piece's byte for a drawn byte offset (from a click): a click in the middle of a tab
    /// goes to its nearer side.
    pub fn piece_of(&self, shown: usize) -> usize {
        if shown >= self.text.len() {
            return self.map.len() - 1;
        }
        let i = self.back[shown];
        let (from, to) = (self.shown_of(i), self.shown_of(i + 1).max(self.shown_of(i)));
        if shown > from && to - shown < shown - from {
            // Past the middle of a multi-cell tab: after it.
            self.map.iter().position(|&m| m >= to).unwrap_or(self.map.len() - 1)
        } else {
            i
        }
    }
}

/// The byte in `row` of `line` closest to cell `goal` (moving up and down keeps the column).
pub fn byte_at_cell(line: &str, row: Range<usize>, goal: usize) -> usize {
    let mut cell = 0;
    for (i, c) in line[row.clone()].char_indices() {
        let w = width(c, cell);
        if cell + w > goal {
            return row.start + if goal - cell > w / 2 && w > 1 { i + c.len_utf8() } else { i };
        }
        cell += w;
    }
    // A wrapped row's end is the next row's start: stay before it.
    let end = row.end;
    if end < line.len() {
        line[..end].char_indices().next_back().map_or(row.start, |(i, _)| i.max(row.start))
    } else {
        end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_count_tabs_wide_and_combining_characters() {
        assert_eq!(cells("ab\tc"), 5);
        assert_eq!(cells("\t\t"), 8);
        assert_eq!(cells("世界"), 4);
        assert_eq!(cells("e\u{301}"), 1);
        assert_eq!(cells("\u{1}"), 1);
    }

    #[test]
    fn rows_break_at_spaces_and_inside_long_words() {
        let line = "the quick brown fox";
        assert_eq!(rows(line, None), [0]);
        assert_eq!(rows(line, Some(80)), [0]);
        let r = rows(line, Some(10));
        assert_eq!(r, [0, 10]);
        let pieces: Vec<&str> = row_ranges(line, &r).into_iter().map(|x| &line[x]).collect();
        assert_eq!(pieces, ["the quick ", "brown fox"]);
        let r = rows("abcdefghij", Some(4));
        assert_eq!(r, [0, 4, 8]);
        // Wide characters never straddle the edge.
        assert_eq!(rows("世界世界", Some(5)), [0, 6]);
        // Spaces hang past the edge rather than start a row.
        assert_eq!(rows("abcd      efgh", Some(4)), [0, 10]);
    }

    #[test]
    fn shown_text_maps_both_ways() {
        let s = Shown::new("a\tb\u{7}é", 0);
        assert_eq!(s.text, "a   b é");
        assert_eq!(s.shown_of(1), 1);
        assert_eq!(s.shown_of(2), 4);
        assert_eq!(s.shown_of(4), 6);
        assert_eq!(s.shown_of(6), 8);
        assert_eq!(s.piece_of(1), 1, "start of the tab");
        assert_eq!(s.piece_of(3), 2, "near its end: after it");
        assert_eq!(s.piece_of(6), 4);
        assert_eq!(s.piece_of(99), 6);
        // Tab stops count from the row's start.
        assert_eq!(Shown::new("\tx", 2).text, "  x");
    }

    #[test]
    fn up_and_down_keep_the_column() {
        let line = "a\tbc";
        assert_eq!(byte_at_cell(line, 0..4, 0), 0);
        assert_eq!(byte_at_cell(line, 0..4, 4), 2);
        assert_eq!(byte_at_cell(line, 0..4, 2), 1, "inside a tab: before it");
        assert_eq!(byte_at_cell(line, 0..4, 3), 2, "past its middle: after it");
        assert_eq!(byte_at_cell(line, 0..4, 50), 4);
        // A wrapped row ends before the next row starts.
        assert_eq!(byte_at_cell("abcdefgh", 0..4, 50), 3);
    }
}
