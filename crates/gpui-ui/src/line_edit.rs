//! Single-line editable text state (`LineEdit`), ported from Guesthouse's `line_edit.rs`.

use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// The text of a single-line field with caret, selection, and IME preedit range.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineEdit {
    pub text: String,
    pub selection: Range<usize>,
    pub reversed: bool,
    pub marked: Option<Range<usize>>,
}

/// What a keystroke did to the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyEditOutcome {
    Changed,
    Moved,
    Copy(String),
    Cut(String),
    Paste,
    Submit,
    Escape,
    Ignored,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditMods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl LineEdit {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let end = text.len();
        Self { text, selection: end..end, reversed: false, marked: None }
    }

    pub fn caret(&self) -> usize {
        if self.reversed { self.selection.start } else { self.selection.end }
    }

    pub fn selected(&self) -> &str {
        &self.text[self.selection.clone()]
    }

    pub fn set_text(&mut self, text: String) {
        if text == self.text {
            return;
        }
        let at = self.caret().min(text.len());
        self.text = text;
        let at = self.boundary_at_or_before(at);
        self.selection = at..at;
        self.reversed = false;
        self.marked = None;
    }

    pub fn select_all(&mut self) {
        self.selection = 0..self.text.len();
        self.reversed = false;
    }

    pub fn move_to(&mut self, to: usize, extend: bool) {
        let to = self.boundary_at_or_before(to.min(self.text.len()));
        if !extend {
            self.selection = to..to;
            self.reversed = false;
            return;
        }
        let anchor = if self.reversed { self.selection.end } else { self.selection.start };
        if to < anchor {
            self.selection = to..anchor;
            self.reversed = true;
        } else {
            self.selection = anchor..to;
            self.reversed = false;
        }
    }

    pub fn replace(&mut self, range: Option<Range<usize>>, new: &str) {
        let range = self.target(range);
        let cleaned = clean(new);
        self.text.replace_range(range.clone(), &cleaned);
        let at = range.start + cleaned.len();
        self.selection = at..at;
        self.reversed = false;
        self.marked = None;
    }

    pub fn replace_and_mark(&mut self, range: Option<Range<usize>>, new: &str, selected: Option<Range<usize>>) {
        let range = self.target(range);
        let cleaned = clean(new);
        self.text.replace_range(range.clone(), &cleaned);
        self.marked = (!cleaned.is_empty()).then(|| range.start..range.start + cleaned.len());
        let inner = selected.map(|s| s.start.min(cleaned.len())..s.end.min(cleaned.len()));
        self.selection = match inner {
            Some(s) => range.start + s.start..range.start + s.end.max(s.start),
            None => range.start + cleaned.len()..range.start + cleaned.len(),
        };
        self.reversed = false;
    }

    pub fn unmark(&mut self) {
        self.marked = None;
    }

    pub fn insert(&mut self, new: &str) {
        self.replace(None, new);
    }

    pub fn key(&mut self, key: &str, mods: EditMods) -> KeyEditOutcome {
        if mods.alt {
            return KeyEditOutcome::Ignored;
        }
        let shift = mods.shift;
        let word = mods.ctrl;
        match key {
            "enter" => return KeyEditOutcome::Submit,
            "escape" => return KeyEditOutcome::Escape,
            _ => {}
        }
        if mods.ctrl && !shift {
            match key {
                "a" => {
                    self.select_all();
                    return KeyEditOutcome::Moved;
                }
                "c" => return KeyEditOutcome::Copy(self.selected().to_owned()),
                "x" => {
                    let cut = self.selected().to_owned();
                    if cut.is_empty() {
                        return KeyEditOutcome::Moved;
                    }
                    self.replace(Some(self.selection.clone()), "");
                    return KeyEditOutcome::Cut(cut);
                }
                "v" => return KeyEditOutcome::Paste,
                _ => {}
            }
        }
        self.marked = None;
        let caret = self.caret();
        match key {
            "left" if !shift && !word && !self.selection.is_empty() => self.move_to(self.selection.start, false),
            "right" if !shift && !word && !self.selection.is_empty() => self.move_to(self.selection.end, false),
            "left" => self.move_to(if word { self.word_before(caret) } else { self.prev(caret) }, shift),
            "right" => self.move_to(if word { self.word_after(caret) } else { self.next(caret) }, shift),
            "home" => self.move_to(0, shift),
            "end" => self.move_to(self.text.len(), shift),
            "backspace" | "delete" => {
                let range = if !self.selection.is_empty() {
                    self.selection.clone()
                } else if key == "backspace" {
                    let start = if word { self.word_before(caret) } else { self.prev(caret) };
                    start..caret
                } else {
                    let end = if word { self.word_after(caret) } else { self.next(caret) };
                    caret..end
                };
                if range.is_empty() {
                    return KeyEditOutcome::Moved;
                }
                self.replace(Some(range), "");
                return KeyEditOutcome::Changed;
            }
            _ => return KeyEditOutcome::Ignored,
        }
        KeyEditOutcome::Moved
    }

    pub fn utf16_of(&self, at: usize) -> usize {
        self.text[..at.min(self.text.len())].encode_utf16().count()
    }

    pub fn byte_of_utf16(&self, at: usize) -> usize {
        let mut units = 0;
        for (byte, ch) in self.text.char_indices() {
            if units >= at {
                return byte;
            }
            units += ch.len_utf16();
        }
        self.text.len()
    }

    pub fn utf16_of_range(&self, r: &Range<usize>) -> Range<usize> {
        self.utf16_of(r.start)..self.utf16_of(r.end)
    }

    pub fn bytes_of_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.byte_of_utf16(r.start)..self.byte_of_utf16(r.end)
    }

    fn target(&self, range: Option<Range<usize>>) -> Range<usize> {
        let r = range.or_else(|| self.marked.clone()).unwrap_or_else(|| self.selection.clone());
        let end = r.end.min(self.text.len());
        let start = r.start.min(end);
        start..end
    }

    fn prev(&self, at: usize) -> usize {
        self.text[..at].grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
    }

    fn next(&self, at: usize) -> usize {
        self.text[at..].graphemes(true).next().map_or(at, |g| at + g.len())
    }

    fn boundary_at_or_before(&self, at: usize) -> usize {
        let mut last = 0;
        for (i, _) in self.text.grapheme_indices(true) {
            if i > at {
                return last;
            }
            last = i;
        }
        if at >= self.text.len() { self.text.len() } else { last }
    }

    fn word_before(&self, at: usize) -> usize {
        self.text[..at]
            .split_word_bound_indices()
            .rev()
            .find(|(_, w)| !w.trim().is_empty())
            .map_or(0, |(i, _)| i)
    }

    fn word_after(&self, at: usize) -> usize {
        self.text[at..]
            .split_word_bound_indices()
            .find(|(_, w)| !w.trim().is_empty())
            .map_or(self.text.len(), |(i, w)| at + i + w.len())
    }
}

fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: EditMods = EditMods { ctrl: false, shift: false, alt: false };
    const CTRL: EditMods = EditMods { ctrl: true, shift: false, alt: false };

    #[test]
    fn typing_and_editing_basics() {
        let mut e = LineEdit::new("win");
        e.insert("1");
        assert_eq!(e.text, "win1");
        assert_eq!(e.key("left", NONE), KeyEditOutcome::Moved);
        e.insert("-");
        assert_eq!(e.text, "win-1");
        assert_eq!(e.key("a", CTRL), KeyEditOutcome::Moved);
        e.insert("x");
        assert_eq!((e.text.as_str(), e.caret()), ("x", 1));
    }
}
