//! The Notepad window: tabs in the title bar (`chrome.rs`), a row of menus, the text
//! (`editor.rs`, which draws only the rows on screen), find and replace, the status bar, and
//! the dialogs that guard unsaved work. Keys are read in `keys.rs`; every command, from a key, a
//! menu or a button, goes through [`NotepadView::run`].

mod chrome;
mod editor;
mod keys;

use crate::doc::{self, Disk, Document, Loaded};
use crate::encoding::{Encoding, LineEnding};
use crate::find::{Matcher, Query};
use crate::history::Sel;
use crate::instance::{self, Inbox, Resident};
use crate::session::{self, Session, Settings};
use crate::text::{Buffer, Pos};
use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, ClipboardItem, Context, Entity, FocusHandle, Focusable, PathPromptOptions,
    Pixels, Window,
};
use shellman_core::watch::Watcher;
use shellman_gpui::access::Access;
use shellman_gpui::menu::{self, Anchor, Entry, Menu};
use shellman_gpui::{Appearance, Palette, TextField};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

pub use editor::Layout;

/// The smallest and largest zoom.
const ZOOM: (f32, f32) = (0.25, 5.0);
/// Matches counted for "3 of 120"; past this, "10000+".
pub(crate) const COUNT_CAP: usize = 10_000;
/// Backups of a document larger than this are written less often.
const BIG_BACKUP: usize = 8 << 20;

/// Everything Notepad does, from a key, a menu or a button.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    New,
    Open,
    Save,
    SaveAs,
    SaveAll,
    Print,
    CloseTab,
    Exit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    SelectAll,
    Find,
    FindNext,
    FindPrev,
    Replace,
    GoTo,
    TimeDate,
    WordWrap,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    StatusBar,
    SaveWith(Encoding),
    ReopenWith(Encoding),
    Eol(LineEnding),
    Reload,
    KeepMine,
    NextTab,
    PrevTab,
}

/// What happens once a save (or the choice not to save) is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    Nothing,
    CloseTab(u64),
    /// Carry on closing the window: the next tab with unsaved changes, or the window.
    CloseWindow,
}

pub enum Dialog {
    /// "Save changes to X?" before a tab or the window closes.
    Unsaved { id: u64, after: After },
    /// Some characters cannot be written in the file's encoding.
    Lossy { id: u64, bytes: Vec<u8>, after: After },
    /// Something went wrong: a title and what happened.
    Error { title: String, text: String },
    GoTo,
}

/// What the find bar holds and found.
pub struct FindBar {
    pub open: bool,
    pub replace: bool,
    pub query: Query,
    pub find_field: Entity<TextField>,
    pub replace_field: Entity<TextField>,
    /// The query ready to search with, or why it is not.
    pub matcher: Result<Option<Matcher>, String>,
    /// How many matches, and which one is selected; with what it was counted for.
    pub count: Option<(usize, Option<usize>)>,
    pub counted: Option<(u64, u64, Sel)>,
}

/// The rows of each line, for the document, its revision and the width they were made for.
#[derive(Default)]
pub struct WrapCache {
    key: (u64, u64, Option<usize>),
    rows: HashMap<usize, Rc<Vec<usize>>>,
}

pub struct NotepadView {
    pub(crate) docs: Vec<Document>,
    pub(crate) active: usize,
    next_id: u64,
    pub(crate) settings: Settings,
    pub(crate) palette: Palette,
    look: Appearance,
    look_watch: Watcher,
    pub(crate) focus: FocusHandle,
    pub(crate) find: FindBar,
    pub(crate) goto_field: Entity<TextField>,
    pub(crate) dialog: Option<Dialog>,
    /// The editor as drawn last frame: where rows are, for clicks and the IME.
    pub(crate) layout: Option<Layout>,
    pub(crate) wrap: WrapCache,
    /// The caret is to be brought into view at the next frame.
    pub(crate) reveal: bool,
    /// When the caret last moved or the text changed: it shows solid then, and blinks from there.
    pub(crate) blink_epoch: Instant,
    caret_shown: bool,
    /// A mouse selection in progress, and how it extends (by character, word or line).
    pub(crate) drag: Option<editor::Drag>,
    /// The scroll bar's thumb being dragged: where in it the pointer took hold.
    pub(crate) thumb_drag: Option<f32>,
    pub(crate) tab_drag: Option<u64>,
    /// A short note in the status bar ("Saved", "Not found") and until when.
    pub(crate) note: Option<(String, Instant)>,
    menu: Option<Menu<Cmd>>,
    /// The menu bar's buttons and the status bar's choosers as drawn, to hang menus from.
    pub(crate) anchors: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    pub(crate) access: Access,
    inbox: Inbox,
    /// Holds the instance's mutex while the window is open.
    _resident: Resident,
    window_handle: AnyWindowHandle,
    hwnd: isize,
    /// Closing the window: going through the tabs with unsaved changes.
    closing: bool,
    session_dir: Option<PathBuf>,
    /// What the session file was last written from, and when each backup was.
    session_key: Option<Vec<(u64, u64, bool)>>,
    session_due: Option<Instant>,
    backed_up: HashMap<u64, (u64, Instant)>,
    last_disk_check: Instant,
    title: String,
}

impl NotepadView {
    pub fn new(
        files: Vec<PathBuf>,
        restore: bool,
        resident: Resident,
        look: Appearance,
        palette: Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let hwnd = shellman_gpui::window::win32_hwnd(window).unwrap_or(0);
        let look_watch = Watcher::headless_quick();
        if let Some(dir) = shellman_ui::appearance::file().and_then(|f| f.parent().map(Path::to_path_buf)) {
            look_watch.set_dirs(vec![dir]);
        }
        let field = |placeholder: &str, cx: &mut Context<Self>| {
            let placeholder = placeholder.to_owned();
            cx.new(|cx| {
                let mut f = TextField::new("", placeholder, palette, cx);
                f.set_bare(true);
                f
            })
        };
        let find_field = field("Find", cx);
        let replace_field = field("Replace with", cx);
        let goto_field = cx.new(|cx| TextField::new("", "Line number", palette, cx));

        let waker = shellman_gpui::wake::waker(cx, |this: &mut Self, cx| {
            this.take_inbox(cx);
            cx.notify();
        });
        let inbox = if resident.keeps_session {
            let w = waker.clone();
            instance::listen(hwnd, move || w.wake())
        } else {
            Inbox::default()
        };
        let access = Access::attach(hwnd, "Notepad", waker);
        let session_dir = if resident.keeps_session { session::dir() } else { None };

        let mut view = Self {
            docs: Vec::new(),
            active: 0,
            next_id: 1,
            settings: Settings::load(),
            palette,
            look,
            look_watch,
            focus: cx.focus_handle(),
            find: FindBar {
                open: false,
                replace: false,
                query: Query::default(),
                find_field,
                replace_field,
                matcher: Ok(None),
                count: None,
                counted: None,
            },
            goto_field,
            dialog: None,
            layout: None,
            wrap: WrapCache::default(),
            reveal: true,
            blink_epoch: Instant::now(),
            caret_shown: true,
            drag: None,
            thumb_drag: None,
            tab_drag: None,
            note: None,
            menu: None,
            anchors: Rc::default(),
            access,
            inbox,
            _resident: resident,
            window_handle: window.window_handle(),
            hwnd,
            closing: false,
            session_dir,
            session_key: None,
            session_due: None,
            backed_up: HashMap::new(),
            last_disk_check: Instant::now(),
            title: String::new(),
        };

        if restore {
            view.restore_session(cx);
        }
        view.open_paths(files, cx);
        if view.docs.is_empty() {
            view.new_tab();
        }
        window.focus(&view.focus, cx);

        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |this, cx| this.should_close(window, cx)).unwrap_or(true)
        });
        // The tick: the caret's blink, the theme, the files on disk and the session.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                break;
            }
        })
        .detach();
        view
    }

    pub(crate) fn doc(&self) -> &Document {
        &self.docs[self.active]
    }

    pub(crate) fn doc_mut(&mut self) -> &mut Document {
        &mut self.docs[self.active]
    }

    fn index_of(&self, id: u64) -> Option<usize> {
        self.docs.iter().position(|d| d.id == id)
    }

    fn new_tab(&mut self) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.docs.push(Document::new(id));
        self.active = self.docs.len() - 1;
        self.reveal = true;
        self.active
    }

    pub(crate) fn select_tab(&mut self, i: usize) {
        if i < self.docs.len() && i != self.active {
            self.active = i;
            self.drag = None;
            self.reveal = false;
            self.find.counted = None;
            self.wake_caret();
        }
    }

    /// The caret shows at once and blinks from now.
    pub(crate) fn wake_caret(&mut self) {
        self.blink_epoch = Instant::now();
        self.caret_shown = true;
    }

    pub(crate) fn say(&mut self, note: impl Into<String>) {
        self.note = Some((note.into(), Instant::now() + Duration::from_secs(4)));
    }

    // --- Opening ----------------------------------------------------------------------------------

    /// Opens each file in a tab of its own (or goes to its tab if it is open), reading it off the
    /// UI thread. A blank Untitled tab is used for the first.
    pub(crate) fn open_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        for path in paths {
            let path = std::path::absolute(&path).unwrap_or(path);
            if let Some(i) = self.docs.iter().position(|d| d.path.as_deref().is_some_and(|p| same_file(p, &path))) {
                self.select_tab(i);
                continue;
            }
            let i = match self.docs.get(self.active) {
                Some(d) if d.is_blank() => self.active,
                _ => self.new_tab(),
            };
            self.active = i;
            let d = &mut self.docs[i];
            d.path = Some(path.clone());
            d.loading = true;
            d.sel = Sel::default();
            d.scroll = Default::default();
            let id = d.id;
            self.load_into(id, path, None, cx);
        }
        self.reveal = true;
        cx.notify();
    }

    /// Reads `path` for the tab `id` off the UI thread; `then_sel` is where the caret goes after.
    fn load_into(&mut self, id: u64, path: PathBuf, reopen_as: Option<Encoding>, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move {
            match reopen_as {
                None => doc::read(&path),
                Some(enc) => doc::read_as(&path, enc),
            }
        });
        cx.spawn(async move |this, cx| {
            let loaded = task.await;
            let _ = this.update(cx, |this, cx| {
                this.loaded(id, loaded, reopen_as.is_some());
                cx.notify();
            });
        })
        .detach();
    }

    fn loaded(&mut self, id: u64, loaded: Result<Loaded, String>, reload: bool) {
        let Some(i) = self.index_of(id) else { return };
        match loaded {
            Ok(l) => {
                let d = &mut self.docs[i];
                if reload {
                    d.reload(l);
                } else {
                    d.load(l);
                }
                if i == self.active {
                    self.reveal = true;
                }
                self.find.counted = None;
            }
            Err(e) => {
                let name = self.docs[i].name();
                if self.docs[i].loading {
                    self.docs.remove(i);
                    if self.docs.is_empty() {
                        self.new_tab();
                    }
                    self.active = self.active.min(self.docs.len() - 1);
                }
                self.dialog = Some(Dialog::Error { title: format!("Couldn't open \"{name}\""), text: e });
            }
        }
    }

    fn take_inbox(&mut self, cx: &mut Context<Self>) {
        let batches: Vec<Vec<PathBuf>> = self.inbox.lock().map(|mut i| std::mem::take(&mut *i)).unwrap_or_default();
        for files in batches {
            if files.is_empty() {
                self.new_tab();
            } else {
                self.open_paths(files, cx);
            }
        }
    }

    fn prompt_open(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |this, cx| this.open_paths(paths, cx));
            }
        })
        .detach();
    }

    // --- Saving -----------------------------------------------------------------------------------

    /// Saves the tab `id`: to its file, or (`as_new`, or a tab without one) where the user picks.
    pub(crate) fn save(&mut self, id: u64, as_new: bool, after: After, cx: &mut Context<Self>) {
        let Some(i) = self.index_of(id) else { return };
        let d = &self.docs[i];
        if d.loading {
            return;
        }
        let Some(path) = d.path.clone().filter(|_| !as_new) else {
            let dir = d
                .path
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf)
                .or_else(dirs_documents)
                .unwrap_or_else(|| PathBuf::from("."));
            let name = match &d.path {
                Some(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                None => format!("{}.txt", suggested_name(&d.buf)),
            };
            let rx = cx.prompt_for_new_path(&dir, Some(&name));
            cx.spawn(async move |this, cx| {
                let picked = rx.await;
                let _ = this.update(cx, |this, cx| match picked {
                    Ok(Ok(Some(path))) => {
                        if let Some(i) = this.index_of(id) {
                            this.docs[i].path = Some(path.clone());
                            this.write_doc(id, path, None, after, cx);
                        }
                        cx.notify();
                    }
                    _ => this.cancelled(after),
                });
            })
            .detach();
            return;
        };
        match d.bytes() {
            Ok(bytes) => self.write_doc(id, path, Some(bytes), after, cx),
            Err(lossy) => self.dialog = Some(Dialog::Lossy { id, bytes: lossy.bytes, after }),
        }
    }

    /// Writes the tab's text (`bytes`, or made now) to `path`, then does `after`.
    fn write_doc(&mut self, id: u64, path: PathBuf, bytes: Option<Vec<u8>>, after: After, cx: &mut Context<Self>) {
        let Some(i) = self.index_of(id) else { return };
        let bytes = match bytes {
            Some(b) => b,
            None => match self.docs[i].bytes() {
                Ok(b) => b,
                Err(lossy) => {
                    self.dialog = Some(Dialog::Lossy { id, bytes: lossy.bytes, after });
                    return;
                }
            },
        };
        match doc::write(&path, &bytes) {
            Ok(()) => {
                self.docs[i].saved_as(path);
                self.say("Saved");
                self.then(after, cx);
            }
            Err(e) => {
                let name = self.docs[i].name();
                self.dialog = Some(Dialog::Error { title: format!("Couldn't save \"{name}\""), text: e });
                self.cancelled(after);
            }
        }
        cx.notify();
    }

    /// A save was cancelled or failed: closing the window stops.
    fn cancelled(&mut self, after: After) {
        if after == After::CloseWindow {
            self.closing = false;
        }
    }

    fn then(&mut self, after: After, cx: &mut Context<Self>) {
        match after {
            After::Nothing => {}
            After::CloseTab(id) => self.drop_tab(id, cx),
            // That tab is saved now: carry on with the next one.
            After::CloseWindow => self.next_close_step(cx),
        }
    }

    fn index_of_first_dirty(&self) -> Option<usize> {
        self.docs.iter().position(|d| d.is_dirty() && !d.loading)
    }

    // --- Closing ----------------------------------------------------------------------------------

    /// Closes the tab `id`, asking first if it has unsaved changes.
    pub(crate) fn close_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(i) = self.index_of(id) else { return };
        if self.docs[i].is_dirty() {
            self.active = i;
            self.dialog = Some(Dialog::Unsaved { id, after: After::CloseTab(id) });
        } else {
            self.drop_tab(id, cx);
        }
        cx.notify();
    }

    /// Takes the tab away without asking. The last tab closes the window.
    fn drop_tab(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(i) = self.index_of(id) else { return };
        self.docs.remove(i);
        self.backed_up.remove(&id);
        if self.docs.is_empty() {
            self.finish(cx);
            return;
        }
        if self.active > i || self.active >= self.docs.len() {
            self.active = self.active.saturating_sub(1).min(self.docs.len() - 1);
        }
        self.reveal = false;
        self.session_due = Some(Instant::now());
        cx.notify();
    }

    /// The window's close button (or Alt+F4): asks about each tab with unsaved changes first.
    fn should_close(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.index_of_first_dirty().is_none() {
            self.finish_session();
            return true;
        }
        self.closing = true;
        self.next_close_step(cx);
        false
    }

    fn next_close_step(&mut self, cx: &mut Context<Self>) {
        if !self.closing {
            return;
        }
        // Tabs already saved or let go are closed as the window's closing goes on.
        let clean: Vec<u64> = self.docs.iter().filter(|d| !d.is_dirty()).map(|d| d.id).collect();
        if let Some(i) = self.index_of_first_dirty() {
            let id = self.docs[i].id;
            for c in clean {
                if let Some(k) = self.index_of(c) {
                    self.docs.remove(k);
                }
            }
            self.active = self.index_of(id).unwrap_or(0);
            self.dialog = Some(Dialog::Unsaved { id, after: After::CloseWindow });
            cx.notify();
        } else {
            self.finish(cx);
        }
    }

    /// The window goes: the session is done with (every change was saved or let go).
    fn finish(&mut self, cx: &mut Context<Self>) {
        self.finish_session();
        let handle = self.window_handle;
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        });
    }

    fn finish_session(&mut self) {
        if let Some(dir) = &self.session_dir {
            session::clear(dir);
        }
        self.session_dir = None;
        self.settings.save();
    }

    /// The answer to "Save changes?".
    pub(crate) fn answer_unsaved(&mut self, save: Option<bool>, cx: &mut Context<Self>) {
        let Some(Dialog::Unsaved { id, after }) = self.dialog.take() else { return };
        match save {
            Some(true) => self.save(id, false, after, cx),
            Some(false) => {
                if let Some(i) = self.index_of(id) {
                    if after == After::CloseWindow {
                        self.docs.remove(i);
                        self.active = self.active.min(self.docs.len().saturating_sub(1));
                        if self.docs.is_empty() {
                            self.finish(cx);
                            return;
                        }
                    }
                }
                self.then(after, cx);
            }
            None => self.cancelled(after),
        }
        cx.notify();
    }

    /// The answer to "Some characters can't be saved in ANSI": as UTF-8, anyway, or not at all.
    pub(crate) fn answer_lossy(&mut self, choice: Option<bool>, cx: &mut Context<Self>) {
        let Some(Dialog::Lossy { id, bytes, after }) = self.dialog.take() else { return };
        let Some(i) = self.index_of(id) else { return };
        let Some(path) = self.docs[i].path.clone() else { return };
        match choice {
            Some(true) => {
                self.docs[i].set_encoding(Encoding::Utf8);
                self.write_doc(id, path, None, after, cx);
            }
            Some(false) => self.write_doc(id, path, Some(bytes), after, cx),
            None => self.cancelled(after),
        }
        cx.notify();
    }

    // --- The session ------------------------------------------------------------------------------

    fn restore_session(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.session_dir.clone() else { return };
        let Some(left) = session::take_left(&dir) else { return };
        for tab in &left.tabs {
            let backup = tab.backup.as_deref().and_then(|b| session::read_backup(&dir, b));
            match (backup, &tab.path) {
                (Some(text), path) => {
                    let i = self.new_tab();
                    let d = &mut self.docs[i];
                    d.load(Loaded {
                        buf: Buffer::from_text(&text),
                        encoding: tab.encoding,
                        eol: tab.eol,
                        mixed: false,
                        stamp: path.as_deref().and_then(doc::Stamp::of),
                    });
                    d.path = path.clone();
                    d.history.mark_unsaved();
                    d.sel = Sel::caret(tab.caret_pos(&d.buf));
                    d.scroll.line = tab.top_line.min(d.buf.line_count() - 1);
                }
                (None, Some(path)) if path.exists() => {
                    let i = self.new_tab();
                    let d = &mut self.docs[i];
                    d.path = Some(path.clone());
                    d.loading = true;
                    let (id, caret, top) = (d.id, tab.caret, tab.top_line);
                    self.load_into(id, path.clone(), None, cx);
                    self.restore_caret_later(id, caret, top, cx);
                }
                _ => {}
            }
        }
        if !self.docs.is_empty() {
            self.active = left.active.min(self.docs.len() - 1);
            self.say("Your tabs from last time are back");
        }
    }

    /// Puts the caret back where it was once the file is read.
    fn restore_caret_later(&mut self, id: u64, caret: (usize, usize), top: usize, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            for _ in 0..200 {
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let done = this
                    .update(cx, |this, cx| {
                        let Some(i) = this.index_of(id) else { return true };
                        let d = &mut this.docs[i];
                        if d.loading {
                            return false;
                        }
                        let tab = session::Tab { caret, ..Default::default() };
                        d.sel = Sel::caret(tab.caret_pos(&d.buf));
                        d.scroll.line = top.min(d.buf.line_count() - 1);
                        cx.notify();
                        true
                    })
                    .unwrap_or(true);
                if done {
                    break;
                }
            }
        })
        .detach();
    }

    /// Writes the session when it changed (a moment after, so typing is not slowed), and each tab's
    /// unsaved text, the larger ones less often. The files are written off the UI thread.
    fn keep_session(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.session_dir.clone() else { return };
        let key: Vec<(u64, u64, bool)> = self.docs.iter().map(|d| (d.id, d.revision, d.is_dirty())).collect();
        let now = Instant::now();
        if self.session_key.as_ref() != Some(&key) && self.session_due.is_none() {
            self.session_due = Some(now + Duration::from_millis(1500));
        }
        match self.session_due {
            Some(due) if now >= due => {}
            _ => return,
        }
        self.session_due = None;
        let mut tabs = Vec::new();
        let mut texts = Vec::new();
        for d in &self.docs {
            let dirty = d.is_dirty() && !d.loading;
            if !dirty && d.path.is_none() {
                continue;
            }
            let backup = dirty.then(|| session::backup_name(d.id));
            if let Some(name) = &backup {
                let every = if d.buf.len_bytes() > BIG_BACKUP { Duration::from_secs(30) } else { Duration::from_secs(2) };
                match self.backed_up.get(&d.id).copied() {
                    Some((rev, _)) if rev == d.revision => {}
                    Some((_, at)) if now - at < every => {
                        // Written not long ago: again once its time comes.
                        let next = at + every;
                        self.session_due = Some(self.session_due.map_or(next, |d| d.min(next)));
                    }
                    _ => {
                        texts.push((name.clone(), d.buf.joined("\n")));
                        self.backed_up.insert(d.id, (d.revision, now));
                    }
                }
            }
            let caret = (d.sel.head.line, d.buf.char_of_col(d.sel.head));
            tabs.push(session::Tab { path: d.path.clone(), backup, encoding: d.encoding, eol: d.eol, caret, top_line: d.scroll.line });
        }
        let active = self.docs[..self.active.min(self.docs.len())]
            .iter()
            .filter(|d| (d.is_dirty() && !d.loading) || d.path.is_some())
            .count()
            .min(tabs.len().saturating_sub(1));
        let s = Session { tabs, active };
        self.session_key = Some(key);
        cx.background_executor()
            .spawn(async move {
                let written = if s.tabs.is_empty() { Ok(session::clear(&dir)) } else { session::write(&dir, &s, &texts) };
                if let Err(e) = written {
                    eprintln!("notepad: could not write the session: {e}");
                }
            })
            .detach();
    }

    // --- The tick ---------------------------------------------------------------------------------

    fn tick(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        if !self.look_watch.poll().is_empty() {
            let look = Appearance::load_or(self.look);
            if look != self.look {
                self.look = look;
                shellman_gpui::apply_look(&self.look);
                self.repaint_palette(cx);
                changed = true;
            }
        }
        if shellman_gpui::follow_system(&self.look) {
            self.repaint_palette(cx);
            changed = true;
        }
        // The caret blinks for a while after the last key, then stays on.
        let since = self.blink_epoch.elapsed();
        let shown = since >= Duration::from_secs(15) || (since.as_millis() / caret_blink_ms()) % 2 == 0;
        if shown != self.caret_shown {
            self.caret_shown = shown;
            changed = true;
        }
        if self.note.as_ref().is_some_and(|(_, until)| Instant::now() >= *until) {
            self.note = None;
            changed = true;
        }
        if self.last_disk_check.elapsed() >= Duration::from_millis(1500) {
            self.last_disk_check = Instant::now();
            changed |= self.check_disks(cx);
        }
        self.keep_session(cx);
        if changed {
            cx.notify();
        }
    }

    fn repaint_palette(&mut self, cx: &mut Context<Self>) {
        self.palette = Palette::current();
        let p = self.palette;
        for f in [self.find.find_field.clone(), self.find.replace_field.clone(), self.goto_field.clone()] {
            f.update(cx, |f, cx| {
                f.set_palette(p);
                cx.notify();
            });
        }
    }

    /// Notices files changed by someone else: a tab without unsaved changes reads its file again;
    /// one with them asks (a banner over the text).
    fn check_disks(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        let mut reload = Vec::new();
        for d in &mut self.docs {
            let before = d.disk;
            let now = d.check_disk();
            if now == Disk::Changed && !d.is_dirty() {
                if let Some(p) = &d.path {
                    // Taken as read, so the next check does not read it again meanwhile.
                    d.stamp = doc::Stamp::of(p);
                    d.disk = Disk::Same;
                    reload.push((d.id, p.clone()));
                }
            }
            changed |= now != before;
        }
        for (id, path) in reload {
            self.reload(id, path, cx);
        }
        changed
    }

    fn reload(&mut self, id: u64, path: PathBuf, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move { doc::read(&path) });
        cx.spawn(async move |this, cx| {
            let loaded = task.await;
            let _ = this.update(cx, |this, cx| {
                this.loaded(id, loaded, true);
                cx.notify();
            });
        })
        .detach();
    }

    // --- Commands ---------------------------------------------------------------------------------

    pub(crate) fn run(&mut self, cmd: Cmd, window: &mut Window, cx: &mut Context<Self>) {
        let busy = self.doc().loading;
        let id = self.doc().id;
        match cmd {
            Cmd::New => {
                self.new_tab();
                window.focus(&self.focus, cx);
            }
            Cmd::Open => self.prompt_open(cx),
            Cmd::Save => self.save(id, false, After::Nothing, cx),
            Cmd::SaveAs => self.save(id, true, After::Nothing, cx),
            Cmd::SaveAll => {
                let ids: Vec<u64> = self.docs.iter().filter(|d| d.is_dirty() && d.path.is_some()).map(|d| d.id).collect();
                for id in ids {
                    self.save(id, false, After::Nothing, cx);
                }
            }
            Cmd::Print => self.print(),
            Cmd::CloseTab => self.close_tab(id, cx),
            Cmd::Exit => {
                if self.should_close(window, cx) {
                    window.remove_window();
                }
            }
            _ if busy => {}
            Cmd::Undo => {
                if self.doc_mut().undo() {
                    self.edited();
                }
            }
            Cmd::Redo => {
                if self.doc_mut().redo() {
                    self.edited();
                }
            }
            Cmd::Cut => {
                if !self.doc().sel.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.doc().selected_text()));
                    let r = self.doc().sel.range();
                    self.doc_mut().edit(r, "", crate::history::Kind::Other);
                    self.edited();
                }
            }
            Cmd::Copy => {
                if !self.doc().sel.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.doc().selected_text()));
                }
            }
            Cmd::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    let r = self.doc().sel.range();
                    self.doc_mut().edit(r, &text, crate::history::Kind::Other);
                    self.edited();
                }
            }
            Cmd::Delete => {
                self.doc_mut().delete_forward(false);
                self.edited();
            }
            Cmd::SelectAll => {
                self.doc_mut().select_all();
                self.wake_caret();
            }
            Cmd::Find | Cmd::Replace => self.open_find(cmd == Cmd::Replace, window, cx),
            Cmd::FindNext | Cmd::FindPrev => {
                if self.find.query.text.is_empty() {
                    self.open_find(false, window, cx);
                } else {
                    self.find_step(cmd == Cmd::FindPrev);
                }
            }
            Cmd::GoTo => {
                let line = (self.doc().sel.head.line + 1).to_string();
                self.goto_field.update(cx, |f, cx| {
                    f.set_text(line, cx);
                    f.select_all(cx);
                });
                self.dialog = Some(Dialog::GoTo);
                let f = self.goto_field.read(cx).focus_handle(cx);
                window.focus(&f, cx);
            }
            Cmd::TimeDate => {
                let r = self.doc().sel.range();
                self.doc_mut().edit(r, &now_text(), crate::history::Kind::Other);
                self.edited();
            }
            Cmd::WordWrap => {
                self.settings.word_wrap = !self.settings.word_wrap;
                self.doc_mut().scroll.x = 0.0;
                self.settings.save();
                self.reveal = true;
            }
            Cmd::ZoomIn => self.zoom(Some(0.1)),
            Cmd::ZoomOut => self.zoom(Some(-0.1)),
            Cmd::ZoomReset => self.zoom(None),
            Cmd::StatusBar => {
                self.settings.status_bar = !self.settings.status_bar;
                self.settings.save();
            }
            Cmd::SaveWith(enc) => {
                // Saved at once when the tab has a file; an untitled tab keeps it for its first save.
                self.doc_mut().set_encoding(enc);
                if self.doc().path.is_some() && !self.doc().loading {
                    self.save(id, false, After::Nothing, cx);
                }
            }
            Cmd::ReopenWith(enc) => {
                if let Some(path) = self.doc().path.clone() {
                    self.load_into(id, path, Some(enc), cx);
                }
            }
            Cmd::Eol(eol) => self.doc_mut().set_eol(eol),
            Cmd::Reload => {
                if let Some(path) = self.doc().path.clone() {
                    self.reload(id, path, cx);
                }
            }
            Cmd::KeepMine => {
                let d = self.doc_mut();
                d.stamp = d.path.as_deref().and_then(doc::Stamp::of);
                d.disk = Disk::Same;
                d.history.mark_unsaved();
            }
            Cmd::NextTab | Cmd::PrevTab => {
                let n = self.docs.len();
                let i = if cmd == Cmd::NextTab { (self.active + 1) % n } else { (self.active + n - 1) % n };
                self.select_tab(i);
            }
        }
        cx.notify();
    }

    /// The text changed: the caret shows, comes into view, and find counts again.
    pub(crate) fn edited(&mut self) {
        self.reveal = true;
        self.find.counted = None;
        self.wake_caret();
    }

    pub(crate) fn zoom(&mut self, by: Option<f32>) {
        let z = match by {
            Some(d) => ((self.settings.zoom + d) * 10.0).round() / 10.0,
            None => 1.0,
        };
        self.settings.zoom = z.clamp(ZOOM.0, ZOOM.1);
        self.reveal = true;
        self.say(format!("Zoom {}%", (self.settings.zoom * 100.0).round()));
    }

    fn print(&mut self) {
        let d = self.doc();
        let text = d.buf.joined("\n");
        let name = d.name();
        crate::print::print(self.hwnd, name, text);
    }

    // --- Find -------------------------------------------------------------------------------------

    fn open_find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = true;
        self.find.replace |= replace;
        let d = self.doc();
        let sel = d.sel.range();
        if !sel.is_empty() && sel.start.line == sel.end.line && sel.end.col - sel.start.col < 200 {
            let text = d.buf.slice(sel);
            self.find.find_field.update(cx, |f, cx| f.set_text(text, cx));
        }
        self.find.find_field.update(cx, |f, cx| f.select_all(cx));
        let focus = if replace && !self.find.query.text.is_empty() && self.find.replace_field.read(cx).text().is_empty() {
            self.find.replace_field.read(cx).focus_handle(cx)
        } else {
            self.find.find_field.read(cx).focus_handle(cx)
        };
        window.focus(&focus, cx);
        self.sync_find(cx);
    }

    pub(crate) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Reads the find field and the options into the query, when they changed.
    pub(crate) fn sync_find(&mut self, cx: &mut Context<Self>) {
        let text = self.find.find_field.read(cx).text().to_owned();
        if text != self.find.query.text || self.find.counted.is_none() {
            let first = text != self.find.query.text;
            self.find.query.text = text;
            self.find.matcher = Matcher::new(&self.find.query);
            self.find.counted = None;
            if first && self.find.open {
                // Find as you type: from where the selection starts.
                let from = self.doc().sel.range().start;
                self.find_from(from, false);
            }
        }
    }

    pub(crate) fn set_option(&mut self, f: impl FnOnce(&mut Query), cx: &mut Context<Self>) {
        f(&mut self.find.query);
        self.find.matcher = Matcher::new(&self.find.query);
        self.find.counted = None;
        let from = self.doc().sel.range().start;
        self.find_from(from, false);
        cx.notify();
    }

    fn find_from(&mut self, from: Pos, back: bool) -> bool {
        let Ok(Some(m)) = &self.find.matcher else { return false };
        let found = m.find(&self.docs[self.active].buf, from, back);
        match found {
            Some(r) => {
                self.doc_mut().select(r);
                self.reveal = true;
                self.wake_caret();
                true
            }
            None => false,
        }
    }

    /// Find next (or previous) from the selection.
    pub(crate) fn find_step(&mut self, back: bool) {
        let sel = self.doc().sel.range();
        let from = if back { sel.start } else { sel.end };
        if !self.find_from(from, back) && !self.find.query.text.is_empty() {
            self.say(format!("Can't find \"{}\"", self.find.query.text));
        }
    }

    pub(crate) fn replace_one(&mut self, cx: &mut Context<Self>) {
        let with = self.find.replace_field.read(cx).text().to_owned();
        let Ok(Some(m)) = &self.find.matcher else { return };
        let d = &self.docs[self.active];
        let sel = d.sel.range();
        if m.is_match(&d.buf, &sel) {
            let text = m.replacement(&d.buf, &sel, &with);
            self.doc_mut().edit(sel, &text, crate::history::Kind::Other);
            self.edited();
        }
        self.find_step(false);
        cx.notify();
    }

    pub(crate) fn replace_all(&mut self, cx: &mut Context<Self>) {
        let with = self.find.replace_field.read(cx).text().to_owned();
        let Ok(Some(m)) = self.find.matcher.clone() else { return };
        let d = self.doc_mut();
        let caret = d.sel.head;
        let edits = m.replace_all(&mut d.buf, &with);
        let n = edits.len();
        d.record_edits(edits, Sel::caret(caret));
        self.edited();
        self.say(match n {
            0 => format!("Can't find \"{}\"", self.find.query.text),
            1 => "Replaced 1 match".to_owned(),
            n => format!("Replaced {n} matches"),
        });
        cx.notify();
    }

    /// "3 of 120", worked out again only when the text, the query or the selection changed.
    pub(crate) fn find_count(&mut self) -> Option<(usize, Option<usize>)> {
        let Ok(Some(m)) = &self.find.matcher else { return None };
        let d = &self.docs[self.active];
        let key = (d.id, d.revision, d.sel);
        if self.find.counted != Some(key) {
            let sel = d.sel.range();
            self.find.count = Some(m.count(&d.buf, Some(&sel), COUNT_CAP));
            self.find.counted = Some(key);
        }
        self.find.count
    }

    pub(crate) fn go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.goto_field.read(cx).text().trim().to_owned();
        let count = self.doc().buf.line_count();
        match text.parse::<usize>() {
            Ok(n) if n >= 1 && n <= count => {
                self.dialog = None;
                self.doc_mut().move_to(Pos::new(n - 1, 0), false);
                self.reveal = true;
                self.wake_caret();
                window.focus(&self.focus, cx);
            }
            _ => self.say(format!("The line number is beyond the total number of lines ({count})")),
        }
        cx.notify();
    }

    // --- Menus ------------------------------------------------------------------------------------

    /// Opens a menu of commands under the element drawn as `anchor` (or at the pointer).
    pub(crate) fn open_menu(&mut self, entries: Vec<Entry<Cmd>>, at: Anchor, keyboard: bool, cx: &mut Context<Self>) {
        if let Some(m) = self.menu.take() {
            m.close(cx);
        }
        let view = cx.entity().downgrade();
        let window = self.window_handle;
        let pick = move |cmd: Cmd, cx: &mut App| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = view.update(cx, |this, cx| this.run(cmd, window, cx));
            });
        };
        self.menu = Some(if keyboard { menu::open_from_keyboard(cx, at, entries, pick) } else { menu::open(cx, at, entries, pick) });
    }

    pub(crate) fn anchor_of(&self, key: &str, window: &Window) -> Option<Anchor> {
        let b = *self.anchors.borrow().get(key)?;
        // The status bar's choosers open upward, over the text; the menu bar's open downward.
        Some(if matches!(key, "encoding" | "eol") { Anchor::over(window, b) } else { Anchor::under(window, b) })
    }
}

impl Focusable for NotepadView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

fn dirs_documents() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Documents")).filter(|d| d.is_dir())
}

/// A file name from the text's first line, as Notepad suggests one.
fn suggested_name(buf: &Buffer) -> String {
    let first: String = buf
        .line(0)
        .chars()
        .filter(|c| !r#"\/:*?"<>|"#.contains(*c) && !c.is_control())
        .take(40)
        .collect();
    let first = first.trim().trim_end_matches('.').to_owned();
    if first.is_empty() { "Untitled".into() } else { first }
}

/// Windows' caret blink time in milliseconds (530 unless changed).
fn caret_blink_ms() -> u128 {
    let ms = unsafe { windows::Win32::UI::WindowsAndMessaging::GetCaretBlinkTime() };
    if (100..=5000).contains(&ms) { ms as u128 } else { 530 }
}

/// The time and date as Notepad's F5 writes them: the user's short time, then short date.
fn now_text() -> String {
    use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, DATE_SHORTDATE, TIME_NOSECONDS};
    let mut time = [0u16; 128];
    let mut date = [0u16; 128];
    unsafe {
        let t = GetTimeFormatEx(None, TIME_NOSECONDS, None, None, Some(&mut time));
        let d = GetDateFormatEx(None, DATE_SHORTDATE, None, None, Some(&mut date), None);
        let s = |b: &[u16], n: i32| String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize]);
        format!("{} {}", s(&time, t), s(&date, d))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_suggested_from_the_first_line() {
        assert_eq!(suggested_name(&Buffer::from_text("Shopping: milk?\nbread")), "Shopping milk");
        assert_eq!(suggested_name(&Buffer::from_text("   \nx")), "Untitled");
        assert_eq!(suggested_name(&Buffer::from_text("end.")), "end");
    }

    #[test]
    fn the_time_and_date_are_written_out() {
        let s = now_text();
        assert!(s.len() > 6 && s.contains(' '), "{s}");
    }
}
