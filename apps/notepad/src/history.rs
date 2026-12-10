//! Undo and redo. Every change to a document is one or more [`Edit`]s (text taken out and put in
//! at a place); a [`Step`] is what one Ctrl+Z takes back: a word typed, a paste, a Replace All.
//! The history also says whether the text is as it was when it was last saved.

use crate::text::{end_of, Buffer, Pos};
use std::time::{Duration, Instant};

/// Text `removed` from `at` and `inserted` there instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub at: Pos,
    pub removed: String,
    pub inserted: String,
}

impl Edit {
    /// Makes the change in `buf`.
    pub fn apply(&self, buf: &mut Buffer) {
        if !self.removed.is_empty() {
            buf.remove(self.at..end_of(self.at, &self.removed));
        }
        if !self.inserted.is_empty() {
            buf.insert(self.at, &self.inserted);
        }
    }

    /// Takes the change back in `buf`.
    pub fn revert(&self, buf: &mut Buffer) {
        if !self.inserted.is_empty() {
            buf.remove(self.at..end_of(self.at, &self.inserted));
        }
        if !self.removed.is_empty() {
            buf.insert(self.at, &self.removed);
        }
    }
}

/// A selection: where it was started (`anchor`) and where the caret is (`head`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Sel {
    pub anchor: Pos,
    pub head: Pos,
}

impl Sel {
    pub fn caret(at: Pos) -> Self {
        Self { anchor: at, head: at }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn range(&self) -> std::ops::Range<Pos> {
        if self.anchor <= self.head {
            self.anchor..self.head
        } else {
            self.head..self.anchor
        }
    }
}

/// What made a step, so that typing a word is one step and a paste is another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Typing,
    Deleting,
    Other,
}

#[derive(Clone, Debug)]
pub struct Step {
    id: u64,
    edits: Vec<Edit>,
    before: Sel,
    after: Sel,
    kind: Kind,
    at: Instant,
}

/// A pause this long ends a run of typing: the next key starts a step of its own.
const PAUSE: Duration = Duration::from_secs(2);
/// The most steps kept; the oldest go first.
const MAX_STEPS: usize = 2000;
/// The most text kept across all steps, in bytes; past it the oldest steps go (the newest is kept
/// whatever its size).
const MAX_BYTES: usize = 256 << 20;

#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    next_id: u64,
    /// The id of the step on top of the undo list when the text was saved (0: none, the text as
    /// opened); None when that state can no longer be reached.
    saved: Option<u64>,
    bytes: usize,
}

impl History {
    pub fn new() -> Self {
        Self { next_id: 1, saved: Some(0), ..Default::default() }
    }

    fn top(&self) -> u64 {
        self.undo.last().map_or(0, |s| s.id)
    }

    /// Whether the text differs from what was last saved (or opened).
    pub fn is_dirty(&self) -> bool {
        self.saved != Some(self.top())
    }

    /// The text as it is now was just saved.
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.top());
    }

    /// The text no longer matches any saved state (it came from a backup, or the file went away).
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Records edits already made. A key typed right after the last one, at the place the last
    /// ended, joins its step; a word break (a space after a letter) or a pause starts a new one.
    pub fn record(&mut self, edits: Vec<Edit>, before: Sel, after: Sel, kind: Kind) {
        if edits.is_empty() {
            return;
        }
        self.redo.clear();
        if self.saved.is_some_and(|s| s > self.top()) {
            self.saved = None;
        }
        let now = Instant::now();
        let added: usize = edits.iter().map(|e| e.removed.len() + e.inserted.len()).sum();
        if kind != Kind::Other && edits.len() == 1 && self.saved != Some(self.top()) {
            if let Some(last) = self.undo.last_mut() {
                if last.kind == kind && last.after == before && now - last.at < PAUSE && last.edits.len() == 1 {
                    let prev = &mut last.edits[0];
                    let new = &edits[0];
                    let joined = match kind {
                        Kind::Typing => {
                            let breaks_word = prev.inserted.ends_with(char::is_whitespace)
                                && !new.inserted.starts_with(char::is_whitespace);
                            if !breaks_word && new.removed.is_empty() && end_of(prev.at, &prev.inserted) == new.at {
                                prev.inserted.push_str(&new.inserted);
                                true
                            } else {
                                false
                            }
                        }
                        Kind::Deleting if new.inserted.is_empty() && prev.inserted.is_empty() => {
                            if end_of(new.at, &new.removed) == prev.at {
                                // Backspace: the new text came before what was taken.
                                prev.removed.insert_str(0, &new.removed);
                                prev.at = new.at;
                                true
                            } else if new.at == prev.at {
                                // Delete: the new text came after it.
                                prev.removed.push_str(&new.removed);
                                true
                            } else {
                                false
                            }
                        }
                        _ => false,
                    };
                    if joined {
                        last.after = after;
                        last.at = now;
                        self.bytes += added;
                        return;
                    }
                }
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        self.undo.push(Step { id, edits, before, after, kind, at: now });
        self.bytes += added;
        self.trim();
    }

    /// Ends the run of typing: the next key starts a step of its own (the caret was moved).
    pub fn seal(&mut self) {
        if let Some(last) = self.undo.last_mut() {
            last.kind = Kind::Other;
        }
    }

    fn trim(&mut self) {
        while self.undo.len() > MAX_STEPS || (self.bytes > MAX_BYTES && self.undo.len() > 1) {
            let old = self.undo.remove(0);
            self.bytes -= old.edits.iter().map(|e| e.removed.len() + e.inserted.len()).sum::<usize>();
            // With the oldest step gone, an empty undo list is the text after it: a save made
            // then is that; a save made before it can no longer be reached.
            match self.saved {
                Some(s) if s == old.id => self.saved = Some(0),
                Some(s) if s < old.id => self.saved = None,
                _ => {}
            }
        }
    }

    /// Takes back the last step in `buf`; returns the selection to restore.
    pub fn undo(&mut self, buf: &mut Buffer) -> Option<Sel> {
        let step = self.undo.pop()?;
        for e in step.edits.iter().rev() {
            e.revert(buf);
        }
        let sel = step.before;
        self.redo.push(step);
        Some(sel)
    }

    /// Makes the last step taken back again; returns the selection to restore.
    pub fn redo(&mut self, buf: &mut Buffer) -> Option<Sel> {
        let mut step = self.redo.pop()?;
        for e in &step.edits {
            e.apply(buf);
        }
        let sel = step.after;
        step.kind = Kind::Other;
        self.undo.push(step);
        Some(sel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Types `s` one character at a time at the end of line 0, as the keyboard would.
    fn type_text(buf: &mut Buffer, h: &mut History, s: &str) {
        for ch in s.chars() {
            let at = buf.end();
            let e = Edit { at, removed: String::new(), inserted: ch.to_string() };
            e.apply(buf);
            h.record(vec![e], Sel::caret(at), Sel::caret(buf.end()), Kind::Typing);
        }
    }

    #[test]
    fn typing_undoes_a_word_at_a_time() {
        let mut buf = Buffer::default();
        let mut h = History::new();
        assert!(!h.is_dirty());
        type_text(&mut buf, &mut h, "hello big world");
        assert!(h.is_dirty());
        assert_eq!(buf.joined("\n"), "hello big world");
        h.undo(&mut buf);
        assert_eq!(buf.joined("\n"), "hello big ");
        h.undo(&mut buf);
        assert_eq!(buf.joined("\n"), "hello ");
        h.redo(&mut buf);
        assert_eq!(buf.joined("\n"), "hello big ");
        h.undo(&mut buf);
        h.undo(&mut buf);
        assert_eq!(buf.joined("\n"), "");
        assert!(!h.is_dirty(), "back to the text as opened");
        assert!(h.undo(&mut buf).is_none());
    }

    #[test]
    fn backspaces_join_and_restore_the_selection() {
        let mut buf = Buffer::from_text("abcdef");
        let mut h = History::new();
        for col in (3..6).rev() {
            let at = Pos::new(0, col);
            let e = Edit { at, removed: buf.slice(at..Pos::new(0, col + 1)), inserted: String::new() };
            e.apply(&mut buf);
            h.record(vec![e], Sel::caret(Pos::new(0, col + 1)), Sel::caret(at), Kind::Deleting);
        }
        assert_eq!(buf.joined("\n"), "abc");
        let sel = h.undo(&mut buf).unwrap();
        assert_eq!(buf.joined("\n"), "abcdef");
        assert_eq!(sel, Sel::caret(Pos::new(0, 6)));
    }

    #[test]
    fn several_edits_are_one_step_and_saving_tracks_dirtiness() {
        let mut buf = Buffer::from_text("a-b-c");
        let mut h = History::new();
        // A Replace All, made from the last match back, as `find::replace_all` does.
        let mut edits = Vec::new();
        for col in [3, 1] {
            let e = Edit { at: Pos::new(0, col), removed: "-".into(), inserted: "+\n".into() };
            e.apply(&mut buf);
            edits.push(e);
        }
        h.record(edits, Sel::default(), Sel::default(), Kind::Other);
        assert_eq!(buf.joined("\n"), "a+\nb+\nc");
        h.mark_saved();
        assert!(!h.is_dirty());
        h.undo(&mut buf);
        assert_eq!(buf.joined("\n"), "a-b-c");
        assert!(h.is_dirty());
        h.redo(&mut buf);
        assert!(!h.is_dirty());
        // An edit after undoing past the save point means the saved text cannot come back.
        h.undo(&mut buf);
        let e = Edit { at: Pos::new(0, 0), removed: String::new(), inserted: "x".into() };
        e.apply(&mut buf);
        h.record(vec![e], Sel::default(), Sel::default(), Kind::Other);
        assert!(!h.can_redo());
        h.undo(&mut buf);
        assert!(h.is_dirty());
        h.mark_unsaved();
        assert!(h.is_dirty());
    }

    #[test]
    fn a_selection_range_is_in_order() {
        let s = Sel { anchor: Pos::new(2, 0), head: Pos::new(1, 4) };
        assert_eq!(s.range(), Pos::new(1, 4)..Pos::new(2, 0));
        assert!(!s.is_empty());
    }
}
