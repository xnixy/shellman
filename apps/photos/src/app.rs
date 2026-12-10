//! The Photos window: the library (a grid of every photo by month) and the viewer (one picture,
//! zoomed and panned, with the others in its folder or the library either side).
//!
//! Workers do the slow parts (scanning, thumbnails, decoding, file actions) and wake the view
//! through a [`Waker`]; it takes in what they finished in [`PhotosView::woken`].

use crate::actions::{self, Done};
use crate::folder::{self, Siblings};
use crate::group::{self, Group};
use crate::library::{self, Msg, Photo, Scan};
use crate::loader::{Key, Loader};
use crate::meta::Meta;
use crate::settings::{self, Settings};
use crate::thumbs::Thumbs;
use crate::ui::Gathered;
use crate::zoom::Zoom;
use gpui::{
    div, px, App, Bounds, Context, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ListAlignment,
    ListState, ParentElement, Pixels, Render, Styled, Window,
};
use shellman_core::watch::Watcher;
use shellman_gpui::access::{Access, Item};
use shellman_gpui::theme::Palette;
use shellman_gpui::wake::{self, Waker};
use shellman_ui::appearance::Appearance;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

/// What the toolbar and the keys do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    Back,
    Prev,
    Next,
    ZoomOut,
    ZoomIn,
    Fit,
    Rotate,
    Delete,
    Copy,
    ShowInFiles,
    Wallpaper,
    Info,
    FullScreen,
}

impl Cmd {
    /// The toolbar, in order.
    pub const BAR: [Cmd; 10] =
        [Cmd::ZoomOut, Cmd::ZoomIn, Cmd::Fit, Cmd::Rotate, Cmd::Delete, Cmd::Copy, Cmd::ShowInFiles, Cmd::Wallpaper, Cmd::Info, Cmd::FullScreen];

    pub fn glyph(self, full_screen: bool) -> &'static str {
        match self {
            Cmd::Back => "\u{E72B}",
            Cmd::Prev => "\u{E76B}",
            Cmd::Next => "\u{E76C}",
            Cmd::ZoomOut => "\u{E71F}",
            Cmd::ZoomIn => "\u{E8A3}",
            Cmd::Fit => "\u{E9A6}",
            Cmd::Rotate => "\u{E7AD}",
            Cmd::Delete => "\u{E74D}",
            Cmd::Copy => "\u{E8C8}",
            Cmd::ShowInFiles => "\u{E838}",
            Cmd::Wallpaper => "\u{E771}",
            Cmd::Info => "\u{E946}",
            Cmd::FullScreen if full_screen => "\u{E73F}",
            Cmd::FullScreen => "\u{E740}",
        }
    }

    /// The name a tooltip and a screen reader give, with its key.
    pub fn name(self) -> &'static str {
        match self {
            Cmd::Back => "Back to the library (Esc)",
            Cmd::Prev => "Previous picture (Left)",
            Cmd::Next => "Next picture (Right)",
            Cmd::ZoomOut => "Zoom out (Ctrl+Minus)",
            Cmd::ZoomIn => "Zoom in (Ctrl+Plus)",
            Cmd::Fit => "Fit to window (Ctrl+0)",
            Cmd::Rotate => "Rotate (Ctrl+R)",
            Cmd::Delete => "Delete (Del)",
            Cmd::Copy => "Copy (Ctrl+C)",
            Cmd::ShowInFiles => "Show in Files",
            Cmd::Wallpaper => "Set as wallpaper",
            Cmd::Info => "Info (I)",
            Cmd::FullScreen => "Full screen (F11)",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Library,
    Viewer,
}

/// One line of the library grid: a month's heading, or a row of tiles (positions in `order`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Line {
    Heading { group: usize },
    Row { start: usize, end: usize },
}

/// The library as shown: every photo, grouped and laid out in rows.
pub struct Lib {
    /// The folders scanned: Pictures, then the ones added.
    pub roots: Vec<PathBuf>,
    /// Which folder the grid shows; None for all.
    pub filter: Option<usize>,
    pub photos: Vec<Photo>,
    pub groups: Vec<Group>,
    /// The photos shown, in order (indexes into `photos`).
    pub order: Vec<usize>,
    pub lines: Vec<Line>,
    /// For each position in `order`, its line.
    pub line_of: Vec<usize>,
    pub cols: usize,
    pub rows: ListState,
    /// The position in `order` the keyboard is on.
    pub selected: Option<usize>,
    pub scanning: bool,
    pub scan: Option<Scan>,
    pub thumbs: Thumbs,
    /// Counts frames, so the thumbnails wanted are those of the last frame laid out.
    pub frame: u64,
}

pub struct PhotosView {
    pub p: Palette,
    look: Appearance,
    look_watch: Watcher,
    pub settings: Settings,
    pub focus: FocusHandle,
    pub hwnd: isize,
    waker: Waker,
    pub mode: Mode,
    pub lib: Lib,
    /// The pictures either side in the viewer, and which is shown.
    pub siblings: Siblings,
    /// Whether the viewer was opened from the library (so Back returns there).
    pub from_library: bool,
    /// Quarter turns asked for, by picture.
    pub turns: HashMap<PathBuf, u8>,
    pub loader: Loader,
    /// The zoom of the picture shown, for its key.
    pub zoom: Option<(Key, Zoom)>,
    /// The key last drawn, shown while its replacement (a new turn) decodes.
    pub last_drawn: Option<Key>,
    /// The picture shown changed outside a frame (it was deleted): ask for the new one next frame.
    pending_refresh: bool,
    /// Where the pointer last was while dragging the picture.
    pub drag: Option<(f32, f32)>,
    /// The stage's bounds when it was last laid out.
    pub stage: Rc<Cell<Bounds<Pixels>>>,
    pub meta: Option<(PathBuf, Meta)>,
    meta_rx: Option<Receiver<(PathBuf, Meta)>>,
    done_tx: Sender<Done>,
    done_rx: Receiver<Done>,
    /// A short message at the bottom, until the time given.
    pub toast: Option<(String, Instant)>,
    /// The toolbar button the keyboard is on (Tab moves it).
    pub kb: Option<usize>,
    access: Access,
    pub gathered: Gathered,
    published: Vec<Item>,
}

impl PhotosView {
    pub fn new(start: crate::args::Start, look: Appearance, hwnd: isize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let waker = wake::waker(cx, Self::woken);
        let look_watch = Watcher::notify(waker.as_fn());
        if let Some(dir) = shellman_ui::appearance::file().and_then(|f| f.parent().map(|p| p.to_path_buf())) {
            look_watch.set_dirs(vec![dir]);
        }
        let settings = settings::load();
        let (done_tx, done_rx) = channel();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut roots = library::default_roots();
        for f in &settings.folders {
            if !roots.iter().any(|r| r == f) {
                roots.push(f.clone());
            }
        }
        let lib = Lib {
            roots,
            filter: None,
            photos: Vec::new(),
            groups: Vec::new(),
            order: Vec::new(),
            lines: Vec::new(),
            line_of: Vec::new(),
            cols: 0,
            rows: ListState::new(0, ListAlignment::Top, px(600.)),
            selected: None,
            scanning: false,
            scan: None,
            thumbs: Thumbs::new(waker.as_fn()),
            frame: 0,
        };
        let mut view = Self {
            p: Palette::current(),
            look,
            look_watch,
            settings,
            focus,
            hwnd,
            loader: Loader::new(waker.as_fn()),
            access: Access::attach(hwnd, "Photos", waker.clone()),
            waker,
            mode: Mode::Library,
            lib,
            siblings: Siblings::default(),
            from_library: false,
            turns: HashMap::new(),
            zoom: None,
            last_drawn: None,
            pending_refresh: false,
            drag: None,
            stage: Rc::new(Cell::new(Bounds::default())),
            meta: None,
            meta_rx: None,
            done_tx,
            done_rx,
            toast: None,
            kb: None,
            gathered: Rc::new(RefCell::new(Vec::new())),
            published: Vec::new(),
        };
        match start {
            crate::args::Start::Library => view.start_scan(),
            crate::args::Start::Picture(path) => {
                let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
                view.open_picture(Siblings::new(folder::pictures_in(&dir), &path), false, window, cx);
            }
            crate::args::Start::Folder(dir) => {
                let items = folder::pictures_in(&dir);
                match items.first().cloned() {
                    Some(first) => view.open_picture(Siblings::new(items, &first), false, window, cx),
                    None => view.start_scan(),
                }
            }
        }
        // Windows' light or dark mode and accent are not files to watch: look every two seconds.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let Ok(()) = this.update(cx, |me, cx| {
                if shellman_gpui::follow_system(&me.look) {
                    me.p = Palette::current();
                    cx.notify();
                }
                if me.toast.as_ref().is_some_and(|(_, until)| Instant::now() >= *until) {
                    me.toast = None;
                    cx.notify();
                }
            }) else {
                break;
            };
        })
        .detach();
        view
    }

    fn woken(&mut self, cx: &mut Context<Self>) {
        if !self.look_watch.poll().is_empty() {
            let look = Appearance::load_or(self.look);
            if look != self.look {
                self.look = shellman_gpui::init_theme();
                self.p = Palette::current();
            }
        }
        self.lib.thumbs.poll();
        self.loader.poll();
        self.take_scan();
        if let Some((path, meta)) = self.meta_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.meta = Some((path, meta));
            self.meta_rx = None;
        }
        while let Ok(done) = self.done_rx.try_recv() {
            self.finished(done, cx);
        }
        cx.notify();
    }

    // ---- the library ----

    pub fn start_scan(&mut self) {
        self.lib.scanning = true;
        self.lib.scan = Some(library::scan(self.lib.roots.clone(), self.waker.as_fn()));
    }

    fn take_scan(&mut self) {
        let Some(scan) = &self.lib.scan else { return };
        let mut changed = false;
        while let Ok(msg) = scan.rx.try_recv() {
            changed = true;
            match msg {
                Msg::Known(v) => self.lib.photos = v,
                Msg::Found(v) => {
                    for p in v {
                        match self.lib.photos.iter_mut().find(|q| q.path == p.path) {
                            Some(q) => q.date = p.date,
                            None => self.lib.photos.push(p),
                        }
                    }
                }
                Msg::Done(all) => {
                    self.lib.photos = all;
                    self.lib.scanning = false;
                }
            }
        }
        if !self.lib.scanning {
            self.lib.scan = None;
        }
        if changed {
            self.regroup();
        }
    }

    /// Sorts the photos into months again, for the folder shown.
    pub fn regroup(&mut self) {
        let keep = self.lib.selected.and_then(|s| self.lib.order.get(s)).map(|&i| self.lib.photos[i].path.clone());
        let root = self.lib.filter.and_then(|f| self.lib.roots.get(f)).cloned();
        let shown: Vec<usize> = (0..self.lib.photos.len())
            .filter(|&i| root.as_ref().is_none_or(|r| self.lib.photos[i].path.starts_with(r)))
            .collect();
        let stamps: Vec<_> = shown.iter().map(|&i| self.lib.photos[i].date).collect();
        let mut groups = group::by_month(&stamps);
        for g in &mut groups {
            for i in &mut g.items {
                *i = shown[*i];
            }
        }
        self.lib.order = groups.iter().flat_map(|g| g.items.iter().copied()).collect();
        self.lib.groups = groups;
        self.lib.selected = keep.and_then(|k| self.lib.order.iter().position(|&i| self.lib.photos[i].path == k));
        self.lib.cols = 0;
    }

    /// Lays the groups out `cols` to a row; keeps the scroll on the same photo.
    pub fn relayout(&mut self, cols: usize) {
        let cols = cols.max(1);
        let top = self.lib.rows.logical_scroll_top();
        let first = self.lib.lines.get(top.item_ix).map(|l| match *l {
            Line::Row { start, .. } => start,
            Line::Heading { group } => self.lib.groups[..group].iter().map(|g| g.items.len()).sum(),
        });
        let mut lines = Vec::new();
        let mut line_of = vec![0; self.lib.order.len()];
        let mut at = 0;
        for (g, group) in self.lib.groups.iter().enumerate() {
            lines.push(Line::Heading { group: g });
            for chunk in group.items.chunks(cols) {
                let end = at + chunk.len();
                for slot in &mut line_of[at..end] {
                    *slot = lines.len();
                }
                lines.push(Line::Row { start: at, end });
                at = end;
            }
        }
        let count = lines.len();
        let changed = lines != self.lib.lines;
        self.lib.lines = lines;
        self.lib.line_of = line_of;
        self.lib.cols = cols;
        if changed {
            self.lib.rows.reset(count);
            if let Some(first) = first.filter(|&f| f > 0) {
                if let Some(&line) = self.lib.line_of.get(first) {
                    self.lib.rows.scroll_to(gpui::ListOffset { item_ix: line, offset_in_item: px(0.) });
                }
            }
        }
    }

    pub fn set_filter(&mut self, filter: Option<usize>) {
        self.lib.filter = filter;
        self.lib.selected = None;
        self.regroup();
        self.lib.rows.scroll_to(gpui::ListOffset::default());
    }

    pub fn add_folder(&mut self) {
        actions::pick_folder(self.hwnd, self.done_tx.clone(), self.waker.as_fn());
    }

    pub fn remove_folder(&mut self, root: usize) {
        let Some(path) = self.lib.roots.get(root).cloned() else { return };
        self.settings.folders.retain(|f| *f != path);
        settings::save(&self.settings);
        self.lib.roots.remove(root);
        self.lib.photos.retain(|p| !p.path.starts_with(&path) || self.lib.roots.iter().any(|r| p.path.starts_with(r)));
        self.lib.filter = None;
        self.regroup();
    }

    /// Opens the photo at `pos` in the library's order in the viewer, the library's order either
    /// side.
    pub fn open_from_library(&mut self, pos: usize, window: &mut Window, cx: &mut Context<Self>) {
        let items: Vec<PathBuf> = self.lib.order.iter().map(|&i| self.lib.photos[i].path.clone()).collect();
        if pos >= items.len() {
            return;
        }
        self.lib.selected = Some(pos);
        self.open_picture(Siblings { items, at: pos }, true, window, cx);
    }

    // ---- the viewer ----

    pub fn open_picture(&mut self, siblings: Siblings, from_library: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.siblings = siblings;
        self.from_library = from_library;
        self.mode = Mode::Viewer;
        self.kb = None;
        self.shown_changed(window, cx);
    }

    pub fn key_of(&self, path: &Path) -> Key {
        (path.to_path_buf(), self.turns.get(path).copied().unwrap_or(0))
    }

    pub fn current_key(&self) -> Option<Key> {
        self.siblings.current().map(|p| self.key_of(p))
    }

    /// The picture shown changed (or its turn): ask for it and its neighbours, and its info.
    pub fn shown_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.current_key() else {
            self.loader.want(Vec::new());
            return;
        };
        let mut want = vec![key.clone()];
        if let Some(last) = self.last_drawn.clone().filter(|l| l.0 == key.0 && *l != key) {
            want.push(last);
        }
        let n = self.siblings.items.len();
        if n > 1 {
            for by in [1isize, -1] {
                let i = (self.siblings.at as isize + by).rem_euclid(n as isize) as usize;
                let k = self.key_of(&self.siblings.items[i]);
                if !want.contains(&k) {
                    want.push(k);
                }
            }
        }
        self.loader.want(want);
        let title = key.0.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        window.set_window_title(&format!("{title} - Photos"));
        if self.meta.as_ref().is_none_or(|(p, _)| *p != key.0) {
            self.meta = None;
            let (tx, rx) = channel();
            self.meta_rx = Some(rx);
            let path = key.0.clone();
            let wake = self.waker.as_fn();
            std::thread::spawn(move || {
                let meta = crate::meta::read(&path);
                let _ = tx.send((path, meta));
                wake();
            });
        }
        cx.notify();
    }

    pub fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.siblings.step(by) {
            self.drag = None;
            self.shown_changed(window, cx);
        }
    }

    pub fn back_to_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        self.mode = Mode::Library;
        self.loader.want(Vec::new());
        self.kb = None;
        window.set_window_title("Photos");
        if self.lib.scan.is_none() && self.lib.photos.is_empty() {
            self.start_scan();
        }
        if let Some(path) = self.siblings.current() {
            if let Some(pos) = self.lib.order.iter().position(|&i| self.lib.photos[i].path == path) {
                self.lib.selected = Some(pos);
                if let Some(&line) = self.lib.line_of.get(pos) {
                    self.lib.rows.scroll_to_reveal_item(line);
                }
            }
        }
        cx.notify();
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now() + Duration::from_millis(2600)));
    }

    pub fn run(&mut self, cmd: Cmd, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.siblings.current().map(Path::to_path_buf);
        let middle = {
            let b = self.stage.get();
            (f32::from(b.size.width) / 2.0, f32::from(b.size.height) / 2.0)
        };
        match cmd {
            Cmd::Back => {
                if self.from_library || self.mode == Mode::Viewer {
                    self.back_to_library(window, cx);
                }
            }
            Cmd::Prev => self.step(-1, window, cx),
            Cmd::Next => self.step(1, window, cx),
            Cmd::ZoomIn | Cmd::ZoomOut => {
                if let Some((_, z)) = &mut self.zoom {
                    z.step(cmd == Cmd::ZoomIn);
                }
            }
            Cmd::Fit => {
                if let Some((_, z)) = &mut self.zoom {
                    if z.fitted {
                        z.toggle(middle);
                    } else {
                        z.fit();
                    }
                }
            }
            Cmd::Rotate => {
                if let Some(path) = current {
                    if let Some(k) = self.current_key().filter(|k| self.loader.get(k).is_some()) {
                        self.last_drawn = Some(k);
                    }
                    let t = self.turns.entry(path).or_insert(0);
                    *t = (*t + 1) % 4;
                    self.shown_changed(window, cx);
                }
            }
            Cmd::Delete => {
                if let Some(path) = current {
                    actions::delete(self.hwnd, path, self.done_tx.clone(), self.waker.as_fn());
                }
            }
            Cmd::Copy => {
                if let Some(path) = current {
                    actions::copy(path, self.done_tx.clone(), self.waker.as_fn());
                }
            }
            Cmd::ShowInFiles => {
                if let Some(path) = current {
                    if !actions::show_in_files(&path) {
                        self.toast("Files isn't installed beside Photos.");
                    }
                }
            }
            Cmd::Wallpaper => {
                if let Some(path) = current {
                    actions::set_wallpaper(path, self.done_tx.clone(), self.waker.as_fn());
                }
            }
            Cmd::Info => {
                self.settings.info = !self.settings.info;
                settings::save(&self.settings);
            }
            Cmd::FullScreen => window.toggle_fullscreen(),
        }
        cx.notify();
    }

    fn finished(&mut self, done: Done, cx: &mut Context<Self>) {
        match done {
            Done::Deleted { path, ok } => match ok {
                Ok(true) => {
                    self.loader.forget(&path);
                    self.lib.thumbs.forget(&path);
                    self.lib.photos.retain(|p| p.path != path);
                    self.regroup();
                    if self.siblings.current() == Some(path.as_path()) {
                        if self.siblings.remove_current() {
                            self.pending_refresh = true;
                        } else {
                            self.zoom = None;
                        }
                    }
                    self.toast("Moved to the Recycle Bin");
                }
                Ok(false) => {}
                Err(e) => self.toast(format!("Couldn't delete it: {e}")),
            },
            Done::Copied(Ok(())) => self.toast("Copied"),
            Done::Copied(Err(e)) => self.toast(format!("Couldn't copy it: {e}")),
            Done::Wallpaper(Ok(())) => self.toast("Set as wallpaper"),
            Done::Wallpaper(Err(e)) => self.toast(format!("Couldn't set the wallpaper: {e}")),
            Done::FolderPicked(Some(dir)) => {
                if !self.lib.roots.iter().any(|r| *r == dir || dir.starts_with(r)) {
                    self.settings.folders.push(dir.clone());
                    settings::save(&self.settings);
                    self.lib.roots.push(dir);
                    self.start_scan();
                }
            }
            Done::FolderPicked(None) => {}
        }
        cx.notify();
    }

    fn on_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let key = k.key.as_str();
        let ctrl = k.modifiers.control;
        if key == "f11" {
            window.toggle_fullscreen();
            cx.notify();
            return;
        }
        match self.mode {
            Mode::Viewer => self.viewer_key(key, ctrl, k.modifiers.shift, window, cx),
            Mode::Library => self.library_key(key, window, cx),
        }
    }

    fn viewer_key(&mut self, key: &str, ctrl: bool, shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        let cmds = self.bar_cmds();
        let cmd = match key {
            "tab" => {
                let n = cmds.len() as isize;
                let at = self.kb.map_or(if shift { n } else { -1 }, |i| i as isize);
                self.kb = Some((at + if shift { -1 } else { 1 }).rem_euclid(n) as usize);
                cx.notify();
                return;
            }
            "enter" | "space" if self.kb.is_some() => self.kb.and_then(|i| cmds.get(i).copied()),
            "escape" if window.is_fullscreen() => Some(Cmd::FullScreen),
            "escape" if self.kb.is_some() => {
                self.kb = None;
                cx.notify();
                return;
            }
            "escape" | "backspace" if self.from_library => Some(Cmd::Back),
            "left" | "pageup" => Some(Cmd::Prev),
            "right" | "pagedown" => Some(Cmd::Next),
            "home" | "end" => {
                if self.siblings.jump(key == "end") {
                    self.shown_changed(window, cx);
                }
                return;
            }
            "=" | "+" if ctrl => Some(Cmd::ZoomIn),
            "-" | "_" if ctrl => Some(Cmd::ZoomOut),
            "0" if ctrl => Some(Cmd::Fit),
            "1" if ctrl => {
                let b = self.stage.get();
                if let Some((_, z)) = &mut self.zoom {
                    let s = z.actual_scale();
                    z.zoom_to(s, (f32::from(b.size.width) / 2.0, f32::from(b.size.height) / 2.0));
                }
                cx.notify();
                return;
            }
            "r" if ctrl => Some(Cmd::Rotate),
            "c" if ctrl => Some(Cmd::Copy),
            "delete" => Some(Cmd::Delete),
            "i" if !ctrl => Some(Cmd::Info),
            "up" | "down" => {
                if let Some((_, z)) = &mut self.zoom {
                    z.pan((0.0, if key == "up" { 80.0 } else { -80.0 }));
                    cx.notify();
                }
                return;
            }
            _ => None,
        };
        if let Some(cmd) = cmd {
            self.run(cmd, window, cx);
        }
    }

    fn library_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.lib.order.len();
        if n == 0 {
            return;
        }
        let cols = self.lib.cols.max(1);
        let at = self.lib.selected;
        let page = cols * 3;
        let to = match key {
            "right" => at.map_or(0, |i| (i + 1).min(n - 1)),
            "left" => at.map_or(0, |i| i.saturating_sub(1)),
            "down" => at.map_or(0, |i| self.vertical(i, true)),
            "up" => at.map_or(0, |i| self.vertical(i, false)),
            "pagedown" => at.map_or(0, |i| (i + page).min(n - 1)),
            "pageup" => at.map_or(0, |i| i.saturating_sub(page)),
            "home" => 0,
            "end" => n - 1,
            "enter" | "space" => {
                if let Some(i) = at {
                    self.open_from_library(i, window, cx);
                }
                return;
            }
            _ => return,
        };
        self.lib.selected = Some(to);
        if let Some(&line) = self.lib.line_of.get(to) {
            self.lib.rows.scroll_to_reveal_item(line);
        }
        cx.notify();
    }

    /// The position a row up or down from `i`, keeping the column where the next row has it.
    fn vertical(&self, i: usize, down: bool) -> usize {
        let Some(&line) = self.lib.line_of.get(i) else { return i };
        let Line::Row { start, .. } = self.lib.lines[line] else { return i };
        let col = i - start;
        let rows = self.lib.lines.iter().enumerate().filter(|(_, l)| matches!(l, Line::Row { .. }));
        let target = if down {
            rows.filter(|(ix, _)| *ix > line).map(|(_, l)| *l).next()
        } else {
            rows.filter(|(ix, _)| *ix < line).map(|(_, l)| *l).last()
        };
        match target {
            Some(Line::Row { start, end }) => (start + col).min(end - 1),
            _ => i,
        }
    }

    /// The toolbar's commands, with Back first when there is a library to go back to.
    pub fn bar_cmds(&self) -> Vec<Cmd> {
        let mut v = Vec::with_capacity(Cmd::BAR.len() + 1);
        if self.from_library {
            v.push(Cmd::Back);
        }
        v.extend(Cmd::BAR);
        v
    }

    /// The screen reader's items: the ones gathered while the last frame was laid out. When they
    /// changed, another frame gathers them again, so the tree settles a frame later.
    fn publish_access(&mut self, window: &mut Window) {
        let gathered = std::mem::take(&mut *self.gathered.borrow_mut());
        if !self.access.listening() {
            return;
        }
        for item in &gathered {
            self.access.item(item.clone());
        }
        let size = window.viewport_size();
        self.access.publish((f32::from(size.width), f32::from(size.height)), window.scale_factor());
        if gathered != self.published {
            self.published = gathered;
            window.request_animation_frame();
        }
    }

    /// Frees the pictures the workers let go of from the window's textures.
    fn release_images(&mut self, window: &mut Window) {
        for image in self.lib.thumbs.take_released().into_iter().chain(self.loader.take_released()) {
            let _ = window.drop_image(image);
        }
    }

    pub fn listening(&self) -> Option<&Gathered> {
        self.access.listening().then_some(&self.gathered)
    }
}

impl Focusable for PhotosView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PhotosView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.release_images(window);
        self.publish_access(window);
        if std::mem::take(&mut self.pending_refresh) {
            self.shown_changed(window, cx);
        }
        let p = self.p;
        let page = match self.mode {
            Mode::Library => crate::grid::render(self, window, cx).into_any_element(),
            Mode::Viewer => crate::viewer::render(self, window, cx).into_any_element(),
        };
        let mut root = div()
            .id("photos-root")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .relative()
            .flex()
            .font_family("Segoe UI")
            .text_color(p.text)
            .child(page);
        if let Some((text, _)) = &self.toast {
            root = root.child(
                div().absolute().bottom(px(24.)).left_0().right_0().flex().justify_center().child(
                    div()
                        .px(px(14.))
                        .py(px(8.))
                        .rounded(px(10.))
                        .bg(p.popup)
                        .border_1()
                        .border_color(p.border)
                        .text_size(px(13.))
                        .child(text.clone()),
                ),
            );
        }
        root
    }
}
