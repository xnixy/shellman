//! The text of a document: a list of lines without their line breaks. A line is a `String`, so an
//! edit costs the length of the line it touches, and splitting or joining lines moves only the
//! list's pointers. Tens of megabytes stay quick to load, edit and search this way, and the view
//! reads a line directly by its number.
//!
//! A position is a line number and a byte offset in that line ([`Pos`]); text going in and out
//! uses `\n` for its line breaks, whatever the file has on disk (`encoding::LineEnding`).

use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// A place in the text: a line, and a byte offset into it (always on a character boundary).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

impl Pos {
    pub const fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

/// Where `text` ends when it is put at `at`.
pub fn end_of(at: Pos, text: &str) -> Pos {
    match text.rfind('\n') {
        None => Pos::new(at.line, at.col + text.len()),
        Some(last) => Pos::new(at.line + text.matches('\n').count(), text.len() - last - 1),
    }
}

/// `text` with every `\r\n` and lone `\r` turned into `\n`.
pub fn normalize(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains('\r') {
        return text.into();
    }
    text.replace("\r\n", "\n").replace('\r', "\n").into()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Buffer {
    /// Never empty: an empty text is one empty line.
    lines: Vec<String>,
}

impl Default for Buffer {
    fn default() -> Self {
        Self { lines: vec![String::new()] }
    }
}

impl Buffer {
    /// The lines of `text`, split at `\r\n`, `\n` and lone `\r`.
    pub fn from_text(text: &str) -> Self {
        let mut lines = Vec::with_capacity(text.len() / 40 + 1);
        let bytes = text.as_bytes();
        let mut start = 0;
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\n' => {
                    lines.push(text[start..i].to_owned());
                    start = i + 1;
                }
                b'\r' => {
                    lines.push(text[start..i].to_owned());
                    if bytes.get(i + 1) == Some(&b'\n') {
                        i += 1;
                    }
                    start = i + 1;
                }
                _ => {}
            }
            i += 1;
        }
        lines.push(text[start..].to_owned());
        Self { lines }
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn line(&self, i: usize) -> &str {
        self.lines.get(i).map_or("", String::as_str)
    }

    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().map(String::as_str)
    }

    /// The whole text, its lines joined by `eol`.
    pub fn joined(&self, eol: &str) -> String {
        let len = self.lines.iter().map(|l| l.len() + eol.len()).sum::<usize>();
        let mut out = String::with_capacity(len);
        for (i, line) in self.lines.iter().enumerate() {
            if i > 0 {
                out.push_str(eol);
            }
            out.push_str(line);
        }
        out
    }

    /// The text's size in bytes, with one byte per line break.
    pub fn len_bytes(&self) -> usize {
        self.lines.iter().map(|l| l.len() + 1).sum::<usize>() - 1
    }

    pub fn is_empty(&self) -> bool {
        self.lines.len() == 1 && self.lines[0].is_empty()
    }

    pub fn end(&self) -> Pos {
        let last = self.lines.len() - 1;
        Pos::new(last, self.lines[last].len())
    }

    /// `at` moved into the text and back onto a character boundary.
    pub fn clamp(&self, at: Pos) -> Pos {
        let line = at.line.min(self.lines.len() - 1);
        let text = &self.lines[line];
        let mut col = at.col.min(text.len());
        while !text.is_char_boundary(col) {
            col -= 1;
        }
        Pos::new(line, col)
    }

    /// Puts `text` (with `\n` line breaks) at `at`; returns where it ends.
    pub fn insert(&mut self, at: Pos, text: &str) -> Pos {
        let at = self.clamp(at);
        if !text.contains('\n') {
            self.lines[at.line].insert_str(at.col, text);
            return Pos::new(at.line, at.col + text.len());
        }
        let mut parts = text.split('\n');
        let first = parts.next().unwrap_or("");
        let line = &mut self.lines[at.line];
        let tail = line.split_off(at.col);
        line.push_str(first);
        let mut new: Vec<String> = parts.map(str::to_owned).collect();
        let n = new.len();
        let last = new.last_mut().expect("text has a line break");
        let end = Pos::new(at.line + n, last.len());
        last.push_str(&tail);
        self.lines.splice(at.line + 1..at.line + 1, new);
        end
    }

    /// Takes out the text in `r`, which it returns (with `\n` line breaks).
    pub fn remove(&mut self, r: Range<Pos>) -> String {
        let (start, end) = (self.clamp(r.start), self.clamp(r.end));
        let (start, end) = if end < start { (end, start) } else { (start, end) };
        if start.line == end.line {
            return self.lines[start.line].drain(start.col..end.col).collect();
        }
        let mut out = self.lines[start.line].split_off(start.col);
        let tail = self.lines[end.line].split_off(end.col);
        for line in self.lines.drain(start.line + 1..=end.line) {
            out.push('\n');
            out.push_str(&line);
        }
        self.lines[start.line].push_str(&tail);
        out
    }

    /// A copy of the text in `r`.
    pub fn slice(&self, r: Range<Pos>) -> String {
        let (start, end) = (self.clamp(r.start), self.clamp(r.end));
        let (start, end) = if end < start { (end, start) } else { (start, end) };
        if start.line == end.line {
            return self.lines[start.line][start.col..end.col].to_owned();
        }
        let mut out = self.lines[start.line][start.col..].to_owned();
        for line in &self.lines[start.line + 1..end.line] {
            out.push('\n');
            out.push_str(line);
        }
        out.push('\n');
        out.push_str(&self.lines[end.line][..end.col]);
        out
    }

    /// How many characters `r` holds, counting a line break as one.
    pub fn char_count(&self, r: Range<Pos>) -> usize {
        let (start, end) = (self.clamp(r.start), self.clamp(r.end));
        if start.line == end.line {
            return self.lines[start.line][start.col..end.col].chars().count();
        }
        let mut n = self.lines[start.line][start.col..].chars().count();
        for line in &self.lines[start.line + 1..end.line] {
            n += 1 + line.chars().count();
        }
        n + 1 + self.lines[end.line][..end.col].chars().count()
    }

    /// The position one character (grapheme) before `at`, across line breaks.
    pub fn prev(&self, at: Pos) -> Pos {
        if at.col == 0 {
            return if at.line == 0 { at } else { Pos::new(at.line - 1, self.lines[at.line - 1].len()) };
        }
        let line = &self.lines[at.line];
        Pos::new(at.line, line[..at.col].grapheme_indices(true).next_back().map_or(0, |(i, _)| i))
    }

    /// The position one character (grapheme) after `at`, across line breaks.
    pub fn next(&self, at: Pos) -> Pos {
        let line = &self.lines[at.line];
        if at.col >= line.len() {
            return if at.line + 1 >= self.lines.len() { at } else { Pos::new(at.line + 1, 0) };
        }
        Pos::new(at.line, line[at.col..].graphemes(true).next().map_or(at.col, |g| at.col + g.len()))
    }

    /// The start of the word before `at` (Ctrl+Left), across line breaks.
    pub fn word_left(&self, at: Pos) -> Pos {
        if at.col == 0 {
            return self.prev(at);
        }
        let line = &self.lines[at.line];
        let col = line[..at.col]
            .split_word_bound_indices()
            .rev()
            .find(|(_, w)| !w.trim().is_empty())
            .map_or(0, |(i, _)| i);
        Pos::new(at.line, col)
    }

    /// The end of the word after `at` (Ctrl+Right), across line breaks.
    pub fn word_right(&self, at: Pos) -> Pos {
        let line = &self.lines[at.line];
        if at.col >= line.len() {
            return self.next(at);
        }
        let col = line[at.col..]
            .split_word_bound_indices()
            .find(|(_, w)| !w.trim().is_empty())
            .map_or(line.len(), |(i, w)| at.col + i + w.len());
        Pos::new(at.line, col)
    }

    /// The word around `at` (a double-click), or the run of spaces or the symbol there.
    pub fn word_at(&self, at: Pos) -> Range<Pos> {
        let line = &self.lines[at.line];
        for (i, w) in line.split_word_bound_indices() {
            if at.col < i + w.len() || i + w.len() == line.len() {
                return Pos::new(at.line, i)..Pos::new(at.line, i + w.len());
            }
        }
        at..at
    }

    /// Where the line's text starts after its indent: Home goes there first, then to column 0.
    pub fn indent_end(&self, line: usize) -> usize {
        let text = self.line(line);
        text.len() - text.trim_start_matches([' ', '\t']).len()
    }

    /// The column of a 0-based character count in `line` (for "Go to" and restoring a caret).
    pub fn col_of_char(&self, line: usize, chars: usize) -> usize {
        let text = self.line(line);
        text.char_indices().nth(chars).map_or(text.len(), |(i, _)| i)
    }

    /// Characters before `at` on its line, counting a tab as one.
    pub fn char_of_col(&self, at: Pos) -> usize {
        let at = self.clamp(at);
        self.lines[at.line][..at.col].chars().count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(line: usize, col: usize) -> Pos {
        Pos::new(line, col)
    }

    #[test]
    fn lines_split_at_every_kind_of_break() {
        let b = Buffer::from_text("one\r\ntwo\nthree\rfour");
        assert_eq!(b.lines().collect::<Vec<_>>(), ["one", "two", "three", "four"]);
        assert_eq!(Buffer::from_text("").line_count(), 1);
        assert_eq!(Buffer::from_text("end\n").lines().collect::<Vec<_>>(), ["end", ""]);
        assert_eq!(Buffer::from_text("a\r\n\r\nb").joined("\n"), "a\n\nb");
        assert!(Buffer::from_text("").is_empty());
    }

    #[test]
    fn insert_and_remove_are_inverse() {
        let mut b = Buffer::from_text("hello world");
        let end = b.insert(p(0, 5), ",\nbig\nwide");
        assert_eq!(end, p(2, 4));
        assert_eq!(b.joined("\n"), "hello,\nbig\nwide world");
        assert_eq!(end_of(p(0, 5), ",\nbig\nwide"), end);
        assert_eq!(b.slice(p(0, 5)..end), ",\nbig\nwide");
        assert_eq!(b.char_count(p(0, 5)..end), 10);
        assert_eq!(b.remove(p(0, 5)..end), ",\nbig\nwide");
        assert_eq!(b.joined("\n"), "hello world");
        assert_eq!(b.len_bytes(), 11);
        // Reversed ranges and ranges past the end are taken in order and clamped.
        b.insert(p(0, 11), "\n!");
        assert_eq!(b.remove(p(9, 99)..p(0, 6)), "world\n!");
        assert_eq!(b.joined("\r\n"), "hello ");
    }

    #[test]
    fn moving_by_character_and_word() {
        let b = Buffer::from_text("été cafe\u{301}\nfoo_bar  baz");
        assert_eq!(b.next(p(0, 0)), p(0, 2));
        // The combining accent goes with its letter.
        assert_eq!(b.prev(p(0, 12)), p(0, 9));
        assert_eq!(b.next(p(0, 12)), p(1, 0));
        assert_eq!(b.prev(p(1, 0)), p(0, 12));
        assert_eq!(b.word_right(p(1, 0)), p(1, 7));
        assert_eq!(b.word_right(p(1, 7)), p(1, 12));
        assert_eq!(b.word_left(p(1, 12)), p(1, 9));
        assert_eq!(b.word_left(p(1, 9)), p(1, 0));
        assert_eq!(b.word_at(p(1, 3)), p(1, 0)..p(1, 7));
        assert_eq!(b.clamp(p(0, 1)), p(0, 0));
        assert_eq!(b.clamp(p(7, 0)), p(1, 0));
        assert_eq!(b.col_of_char(0, 1), 2);
        assert_eq!(b.char_of_col(p(0, 4)), 2);
    }

    #[test]
    fn home_finds_the_indent() {
        let b = Buffer::from_text("  \tx = 1\nnone");
        assert_eq!(b.indent_end(0), 3);
        assert_eq!(b.indent_end(1), 0);
    }

    #[test]
    fn newlines_are_made_plain() {
        assert_eq!(normalize("a\r\nb\rc\nd"), "a\nb\nc\nd");
        assert!(matches!(normalize("plain"), std::borrow::Cow::Borrowed(_)));
    }
}
