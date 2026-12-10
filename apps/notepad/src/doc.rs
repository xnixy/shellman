//! One open document (a tab): its text, undo history, selection, and the file it belongs to, with
//! the encoding and line breaks it is written in. Every change goes through [`Document::edit`], so
//! it can be undone and the document knows it differs from the file.

use crate::encoding::{self, Encoding, LineEnding};
use crate::history::{Edit, History, Kind, Sel};
use crate::text::{end_of, normalize, Buffer, Pos};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// A file as it was when read or written: a change to either means someone else wrote it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub modified: Option<SystemTime>,
    pub len: u64,
}

impl Stamp {
    pub fn of(path: &Path) -> Option<Self> {
        let m = std::fs::metadata(path).ok()?;
        Some(Self { modified: m.modified().ok(), len: m.len() })
    }
}

/// How the file on disk compares with what was read or written last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disk {
    Same,
    Changed,
    Gone,
}

/// Where the view is in a document: kept per tab, so a tab comes back where it was.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Scroll {
    /// The first line shown, and which of its rows (when wrapped) is at the top.
    pub line: usize,
    pub row: usize,
    /// How far the text is scrolled sideways, in cells (without word wrap).
    pub x: f32,
}

pub struct Document {
    pub id: u64,
    pub buf: Buffer,
    pub history: History,
    pub sel: Sel,
    pub path: Option<PathBuf>,
    pub encoding: Encoding,
    pub eol: LineEnding,
    /// The file had more than one kind of line break when read.
    pub mixed_eol: bool,
    pub stamp: Option<Stamp>,
    pub disk: Disk,
    /// Counts every change to the text (for caches and the session's backups).
    pub revision: u64,
    /// The encoding or line breaks were changed since the last save (a change the text's history
    /// does not see).
    pub format_dirty: bool,
    /// The IME's text being composed, in the text.
    pub marked: Option<Range<Pos>>,
    /// The cell the caret keeps to when it moves up and down.
    pub goal: Option<usize>,
    pub scroll: Scroll,
    /// Being read from disk: nothing to show or edit yet.
    pub loading: bool,
}

impl Document {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            buf: Buffer::default(),
            history: History::new(),
            sel: Sel::default(),
            path: None,
            encoding: Encoding::Utf8,
            eol: LineEnding::Crlf,
            mixed_eol: false,
            stamp: None,
            disk: Disk::Same,
            revision: 0,
            format_dirty: false,
            marked: None,
            goal: None,
            scroll: Scroll::default(),
            loading: false,
        }
    }

    /// The tab's name: the file's, or "Untitled".
    pub fn name(&self) -> String {
        self.path
            .as_deref()
            .and_then(Path::file_name)
            .map_or_else(|| "Untitled".to_owned(), |n| n.to_string_lossy().into_owned())
    }

    pub fn is_dirty(&self) -> bool {
        self.history.is_dirty() || self.format_dirty
    }

    /// An untitled document nobody has typed in: replaced when a file is opened.
    pub fn is_blank(&self) -> bool {
        self.path.is_none() && !self.is_dirty() && self.buf.is_empty() && !self.loading
    }

    /// Takes in what was read from a file (or a backup).
    pub fn load(&mut self, loaded: Loaded) {
        self.buf = loaded.buf;
        self.encoding = loaded.encoding;
        self.eol = loaded.eol;
        self.mixed_eol = loaded.mixed;
        self.stamp = loaded.stamp;
        self.disk = Disk::Same;
        self.history = History::new();
        self.format_dirty = false;
        self.marked = None;
        self.sel = Sel::caret(self.buf.clamp(self.sel.head));
        self.loading = false;
        self.revision += 1;
    }

    /// Reads the file again after someone else changed it, keeping the caret where it was.
    pub fn reload(&mut self, loaded: Loaded) {
        let sel = self.sel;
        let scroll = self.scroll;
        self.load(loaded);
        self.sel = Sel { anchor: self.buf.clamp(sel.anchor), head: self.buf.clamp(sel.head) };
        self.scroll = Scroll { line: scroll.line.min(self.buf.line_count() - 1), ..scroll };
    }

    // --- Editing --------------------------------------------------------------------------------

    /// Replaces `range` with `text` (any line breaks), as an undoable step; the caret goes after
    /// what went in. Returns where it ends.
    pub fn edit(&mut self, range: Range<Pos>, text: &str, kind: Kind) -> Pos {
        let (start, end) = (self.buf.clamp(range.start), self.buf.clamp(range.end));
        let (start, end) = if end < start { (end, start) } else { (start, end) };
        let inserted = normalize(text).into_owned();
        if start == end && inserted.is_empty() {
            return start;
        }
        let before = self.sel;
        let e = Edit { at: start, removed: self.buf.slice(start..end), inserted };
        e.apply(&mut self.buf);
        let caret = end_of(start, &e.inserted);
        self.sel = Sel::caret(caret);
        self.history.record(vec![e], before, self.sel, kind);
        self.changed();
        caret
    }

    /// Several edits as one step, made in the order given (from the end of the text back, so each
    /// is at the place it was found): a Replace All.
    pub fn record_edits(&mut self, edits: Vec<Edit>, after: Sel) {
        if edits.is_empty() {
            return;
        }
        let before = self.sel;
        self.sel = Sel { anchor: self.buf.clamp(after.anchor), head: self.buf.clamp(after.head) };
        self.history.record(edits, before, self.sel, Kind::Other);
        self.changed();
    }

    fn changed(&mut self) {
        self.revision += 1;
        self.goal = None;
        self.marked = None;
    }

    /// Types `text` over the selection (or over the IME's composition).
    pub fn type_text(&mut self, text: &str) {
        let range = self.marked.clone().unwrap_or_else(|| self.sel.range());
        let kind = if text.chars().count() == 1 && self.sel.is_empty() && self.marked.is_none() {
            Kind::Typing
        } else {
            Kind::Other
        };
        self.edit(range, text, kind);
    }

    /// Backspace, or Ctrl+Backspace for a word.
    pub fn delete_back(&mut self, word: bool) {
        if !self.sel.is_empty() {
            self.edit(self.sel.range(), "", Kind::Other);
            return;
        }
        let at = self.sel.head;
        let from = if word { self.buf.word_left(at) } else { self.prev_char(at) };
        self.edit(from..at, "", Kind::Deleting);
    }

    /// Delete, or Ctrl+Delete for a word.
    pub fn delete_forward(&mut self, word: bool) {
        if !self.sel.is_empty() {
            self.edit(self.sel.range(), "", Kind::Other);
            return;
        }
        let at = self.sel.head;
        let to = if word { self.buf.word_right(at) } else { self.buf.next(at) };
        self.edit(at..to, "", Kind::Deleting);
    }

    /// The character before `at` for Backspace: one code point of a combined character, as
    /// Notepad does, so an accent can be taken off a letter.
    fn prev_char(&self, at: Pos) -> Pos {
        if at.col == 0 {
            return self.buf.prev(at);
        }
        let line = self.buf.line(at.line);
        let col = line[..at.col].char_indices().next_back().map_or(0, |(i, _)| i);
        Pos::new(at.line, col)
    }

    pub fn undo(&mut self) -> bool {
        match self.history.undo(&mut self.buf) {
            Some(sel) => {
                self.sel = Sel { anchor: self.buf.clamp(sel.anchor), head: self.buf.clamp(sel.head) };
                self.changed();
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        match self.history.redo(&mut self.buf) {
            Some(sel) => {
                self.sel = Sel { anchor: self.buf.clamp(sel.anchor), head: self.buf.clamp(sel.head) };
                self.changed();
                true
            }
            None => false,
        }
    }

    // --- Selection ------------------------------------------------------------------------------

    /// Moves the caret to `to`, keeping the selection's other end with `extend`.
    pub fn move_to(&mut self, to: Pos, extend: bool) {
        let to = self.buf.clamp(to);
        self.sel = if extend { Sel { anchor: self.sel.anchor, head: to } } else { Sel::caret(to) };
        self.marked = None;
        self.history.seal();
    }

    pub fn select(&mut self, range: Range<Pos>) {
        self.sel = Sel { anchor: self.buf.clamp(range.start), head: self.buf.clamp(range.end) };
        self.goal = None;
        self.history.seal();
    }

    pub fn select_all(&mut self) {
        self.select(Pos::default()..self.buf.end());
    }

    pub fn selected_text(&self) -> String {
        self.buf.slice(self.sel.range())
    }

    // --- Saving ---------------------------------------------------------------------------------

    /// The file's bytes: the text with its line breaks, in its encoding. `Err` when some characters
    /// cannot be written in it (the bytes with `?` in their place are in the error).
    pub fn bytes(&self) -> Result<Vec<u8>, encoding::Lossy> {
        encoding::encode(&self.buf.joined(self.eol.as_str()), self.encoding)
    }

    /// The text was written to `path` (as `bytes`).
    pub fn saved_as(&mut self, path: PathBuf) {
        self.stamp = Stamp::of(&path);
        self.path = Some(path);
        self.disk = Disk::Same;
        self.history.mark_saved();
        self.format_dirty = false;
        self.mixed_eol = false;
        self.revision += 1;
    }

    pub fn set_encoding(&mut self, encoding: Encoding) {
        if encoding != self.encoding {
            self.encoding = encoding;
            self.format_dirty = true;
            self.revision += 1;
        }
    }

    pub fn set_eol(&mut self, eol: LineEnding) {
        if eol != self.eol || self.mixed_eol {
            self.eol = eol;
            self.mixed_eol = false;
            self.format_dirty = true;
            self.revision += 1;
        }
    }

    /// Compares the file on disk with what was read or written last.
    pub fn check_disk(&mut self) -> Disk {
        let Some(path) = &self.path else { return Disk::Same };
        if self.loading {
            return Disk::Same;
        }
        let now = match (Stamp::of(path), self.stamp) {
            // Gone, and that was already seen (or it never was on disk): nothing new.
            (None, None) => Disk::Same,
            (None, Some(_)) => Disk::Gone,
            (Some(s), seen) if Some(s) != seen => Disk::Changed,
            (Some(_), _) => Disk::Same,
        };
        if now != self.disk {
            self.disk = now;
            if now == Disk::Gone {
                // The text is no longer anywhere but here.
                self.history.mark_unsaved();
            }
        }
        now
    }
}

/// A file read and taken apart, ready for a document (made off the UI thread).
pub struct Loaded {
    pub buf: Buffer,
    pub encoding: Encoding,
    pub eol: LineEnding,
    pub mixed: bool,
    pub stamp: Option<Stamp>,
}

/// The largest file opened: past this, a text editor is the wrong tool.
pub const MAX_FILE: u64 = 1 << 30;

/// Reads and decodes `path`.
pub fn read(path: &Path) -> Result<Loaded, String> {
    let stamp = Stamp::of(path);
    if stamp.is_some_and(|s| s.len > MAX_FILE) {
        return Err("This file is larger than 1 GB, too large to open in Notepad.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| describe(&e))?;
    let d = encoding::decode(&bytes);
    drop(bytes);
    Ok(Loaded { buf: Buffer::from_text(&d.text), encoding: d.encoding, eol: d.eol, mixed: d.mixed, stamp })
}

/// Reads `path` as text in `encoding`, whatever it looks like ("Reopen with").
pub fn read_as(path: &Path, encoding: Encoding) -> Result<Loaded, String> {
    let stamp = Stamp::of(path);
    let bytes = std::fs::read(path).map_err(|e| describe(&e))?;
    let d = encoding::decode_as(&bytes, encoding);
    Ok(Loaded { buf: Buffer::from_text(&d.text), encoding: d.encoding, eol: d.eol, mixed: d.mixed, stamp })
}

/// Writes `bytes` to `path` so that a failure part-way leaves the old file whole: into a new file
/// beside it, which then takes its place (keeping the old file's attributes and permissions).
/// Where no file can be made beside it, the file is written in place.
pub fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACEFILE_IGNORE_MERGE_ERRORS};
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.notepad~", std::process::id()));
    let staged = std::fs::File::create(&tmp).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    if staged.is_ok() {
        if !path.exists() {
            if std::fs::rename(&tmp, path).is_ok() {
                return Ok(());
            }
        } else {
            let replaced = unsafe {
                ReplaceFileW(&HSTRING::from(path.as_os_str()), &HSTRING::from(tmp.as_os_str()), None, REPLACEFILE_IGNORE_MERGE_ERRORS, None, None)
            };
            if replaced.is_ok() {
                return Ok(());
            }
        }
    }
    let _ = std::fs::remove_file(&tmp);
    std::fs::write(path, bytes).map_err(|e| describe(&e))
}

fn describe(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "The file or its folder does not exist.".into(),
        std::io::ErrorKind::PermissionDenied => "Access is denied: the file may be read-only or open in another program.".into(),
        _ => e.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("shellman-notepad-test-{}-{name}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir.join(name)
    }

    #[test]
    fn typing_editing_and_undo() {
        let mut d = Document::new(1);
        assert!(d.is_blank());
        for c in "hi there".chars() {
            d.type_text(&c.to_string());
        }
        assert_eq!(d.buf.joined("\n"), "hi there");
        assert!(d.is_dirty() && !d.is_blank());
        d.delete_back(true);
        assert_eq!(d.buf.joined("\n"), "hi ");
        d.move_to(Pos::new(0, 0), false);
        d.delete_forward(false);
        assert_eq!(d.buf.joined("\n"), "i ");
        d.select_all();
        d.type_text("one\r\ntwo");
        assert_eq!(d.buf.line_count(), 2);
        assert_eq!(d.sel, Sel::caret(Pos::new(1, 3)));
        assert!(d.undo());
        assert_eq!(d.buf.joined("\n"), "i ");
        assert!(d.redo());
        assert_eq!(d.selected_text(), "");
        d.select(Pos::new(0, 1)..Pos::new(1, 1));
        assert_eq!(d.selected_text(), "ne\nt");
    }

    #[test]
    fn backspace_takes_an_accent_off_its_letter() {
        let mut d = Document::new(1);
        d.type_text("e\u{301}");
        d.delete_back(false);
        assert_eq!(d.buf.joined("\n"), "e");
    }

    #[test]
    fn files_keep_their_encoding_and_line_breaks() {
        let path = temp("keep.txt");
        let original: Vec<u8> = [&[0xFF, 0xFE][..], &"a\nb\n".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>()].concat();
        std::fs::write(&path, &original).unwrap();
        let mut d = Document::new(1);
        d.path = Some(path.clone());
        d.load(read(&path).unwrap());
        assert_eq!((d.encoding, d.eol), (Encoding::Utf16Le, LineEnding::Lf));
        write(&path, &d.bytes().unwrap()).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), original, "saved unchanged, the same bytes");

        d.set_eol(LineEnding::Crlf);
        d.set_encoding(Encoding::Utf8Bom);
        assert!(d.is_dirty());
        write(&path, &d.bytes().unwrap()).unwrap();
        d.saved_as(path.clone());
        assert!(!d.is_dirty());
        assert_eq!(std::fs::read(&path).unwrap(), b"\xEF\xBB\xBFa\r\nb\r\n");
        assert_eq!(d.check_disk(), Disk::Same);

        std::fs::write(&path, b"changed elsewhere, longer").unwrap();
        assert_eq!(d.check_disk(), Disk::Changed);
        d.reload(read(&path).unwrap());
        assert_eq!(d.buf.joined("\n"), "changed elsewhere, longer");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(d.check_disk(), Disk::Gone);
        assert!(d.is_dirty(), "the text is only here now");
    }

    #[test]
    fn writing_over_a_file_leaves_nothing_beside_it() {
        let path = temp("over.txt");
        std::fs::write(&path, "old").unwrap();
        write(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        let dir = path.parent().unwrap();
        let left: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with("notepad~")).collect();
        assert!(left.is_empty());
    }
}
