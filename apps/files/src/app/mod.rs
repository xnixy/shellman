//! The Files window and application state (`FileMan` + GPUI `FilesView`).

mod actions;
mod band;
mod bin;
mod clip;
mod controls;
mod counts;
mod dest;
mod details;
mod details_ui;
mod dialogs;
mod dnd;
mod drag_image;
pub(crate) mod geom;
mod grid;
mod interact;
mod keys;
mod layout;
mod list;
mod menu;
mod pc;
mod pick_band;
mod picker;
mod pins;
mod places;
mod plan;
pub(crate) mod popup;
mod rail;
mod rows;
mod select;
mod tab;
mod tab_bar;
pub(crate) mod tag_ui;
mod text;
mod toolbar;

use actions::{Action, Dialog, Rename};
use geom::{pos2, Pos2, Rect};
use gpui::{
    div, px, AppContext, ClipboardItem, Context, Entity, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Render,
    ScrollHandle, Styled, Window,
};
use shellman_core::fsops::{self, Drive, Entry, Op};
use shellman_core::recycle_bin::{BinItem, BinState};
use shellman_core::wsl::Distro;
use shellman_gpui::icons::GpuiIcons;
use shellman_gpui::{Palette, TextField};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use tab::{Loc, Tab};

/// One row of the list (the design's 8 px above and below a line of text).
const ROW_H: f32 = 34.0;

/// A cheap fingerprint of a tab's selection: tab, listing, count, cursor and anchor.
type SelSig = (u64, u64, usize, Option<usize>, Option<usize>);

enum Msg {
    Loaded {
        tab: u64,
        gen: u64,
        result: Result<Vec<Entry>, String>,
    },
    /// The Recycle Bin's items, and the folders that change when it does.
    Bin {
        tab: u64,
        gen: u64,
        dirs: Vec<PathBuf>,
        result: Result<Vec<BinItem>, String>,
    },
    /// What `SHQueryRecycleBin` said, before asking to empty it.
    BinState(Option<BinState>),
    /// A restore, delete or empty finished: the message to show, or why it failed.
    BinDone(Result<String, String>),
    /// The drives (mapped ones named as Explorer names them, remembered ones added), WSL's Linux
    /// distributions, the mapped drives, and the network locations.
    Drives(Vec<Drive>, Vec<Distro>, Vec<crate::net::Mapped>, Vec<crate::net::Location>),
    /// A tag place's items, and what checking the tagged items found.
    Tagged {
        tab: u64,
        gen: u64,
        found: Vec<Entry>,
        results: Vec<TagResult>,
    },
    /// What a check of the tagged items found (see `tags::check`).
    TagCheck(Vec<TagResult>),
    OpDone {
        plan: OpPlan,
        result: Result<bool, String>,
        /// Where each item arrived (from, to), for tags to follow a move or a copy.
        arrived: Vec<(PathBuf, PathBuf)>,
    },
    /// A drag out of the window ended.
    DragEnded(shellman_core::transfer::drag::Ended),
    /// Files read from the clipboard for a paste into `dir`.
    PasteFiles {
        paths: Vec<PathBuf>,
        effect: u32,
        seq: u32,
        dir: PathBuf,
    },
    /// A file made from a pasted or dropped picture or text.
    Created(Result<PathBuf, String>),
    Toast(String),
    /// The folder picker for Move to… or Copy to… answered.
    Chosen {
        op: Op,
        items: Vec<PathBuf>,
        dest: PathBuf,
    },
    /// The details' reading of the selection.
    Details(details::Reading),
    /// Which of the items to delete cannot go to the Recycle Bin.
    RecycleChecked {
        paths: Vec<PathBuf>,
        doomed: Vec<PathBuf>,
        ask: bool,
    },
    /// What a path turned out to be, looked at on a worker.
    Probed {
        what: Probed,
        kind: Option<bool>,
        asked: (u64, Loc),
    },
}

/// Why a path was looked at (see `FileMan::probe`).
#[derive(Debug)]
pub(super) enum Probed {
    /// A path typed in the address bar.
    Typed(String, PathBuf),
    /// Go to the folder `path` is in and select it.
    Reveal(PathBuf),
    /// The bin's "show original": the original's folder was looked at.
    BinOriginal(PathBuf),
    /// Dropped on a picker: a folder is where to go, a file is shown in its folder.
    Dropped(PathBuf),
}

/// What to do with a delete once it is known which items cannot go to the Recycle Bin.
#[derive(Debug, PartialEq, Eq)]
enum DeleteStep {
    /// Ask "Move to the Recycle Bin?".
    AskRecycle,
    /// Recycle straight away.
    Recycle,
    /// Say that these will be deleted for good, and ask.
    AskPermanent,
}

fn delete_step(doomed: usize, ask: bool) -> DeleteStep {
    match (doomed, ask) {
        (0, true) => DeleteStep::AskRecycle,
        (0, false) => DeleteStep::Recycle,
        _ => DeleteStep::AskPermanent,
    }
}

/// Where each of a plan's items arrived, as the disk shows it afterwards.
fn arrivals(plan: &OpPlan, renamed: &[(PathBuf, PathBuf)]) -> Vec<(PathBuf, PathBuf)> {
    use shellman_core::transfer::path_key as key;
    let Some(dir) = &plan.to else { return Vec::new() };
    plan.from
        .iter()
        .filter_map(|src| {
            let plain = dir.join(src.file_name()?);
            let to = renamed
                .iter()
                .find(|(a, _)| key(a) == key(src) || key(a) == key(&plain))
                .map_or(plain, |(_, b)| b.clone());
            let arrived = match plan.op {
                Op::Move => !src.exists() && to.exists(),
                Op::Copy | Op::Duplicate => key(&to) != key(src) && to.exists(),
                Op::Recycle | Op::RecycleOrDelete => false,
            };
            arrived.then(|| (src.clone(), to))
        })
        .collect()
}

/// One item's check: its key in the tag store, its path when the check began, what was found.
type TagResult = (String, PathBuf, crate::tags::check::Verdict);

/// A shell operation to run, and what to do after it.
pub(super) struct OpPlan {
    op: Op,
    what: &'static str,
    from: Vec<PathBuf>,
    to: Option<PathBuf>,
    clear_clip: Option<u32>,
}

pub(crate) struct FileMan {
    settings: crate::settings::Settings,
    hwnd: isize,
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    drives: Vec<Drive>,
    linux: Vec<Distro>,
    /// The mapped drives, connected or only remembered.
    mapped: Vec<crate::net::Mapped>,
    /// The network locations ("Add a network location").
    net_places: Vec<crate::net::Location>,
    /// The drive letters there were when the drives were last listed, to list them again when a
    /// drive comes or goes (a USB stick, a share mapped from a terminal).
    drive_mask: u32,
    clip: clip::Clip,
    dnd: dnd::Dnd,
    tag_check: tag_ui::Checking,
    dialog: Option<Dialog>,
    rename: Option<Rename>,
    editing_path: Option<String>,
    focus_path: bool,
    focus_search: bool,
    details_alone: bool,
    narrow: bool,
    look: shellman_ui::appearance::Appearance,
    look_watch: shellman_core::watch::Watcher,
    toast: Option<(String, f64)>,
    save_pending: bool,
    title: String,
    watcher: shellman_core::watch::Watcher,
    watched: Vec<PathBuf>,
    thumbs: GpuiIcons,
    /// The colour icons of items with no picture of their own.
    file_icons: rows::FileIcons,
    grid_cols: usize,
    grid_line_h: f32,
    bin_dirs: Vec<PathBuf>,
    had_focus: bool,
    menu: menu::ContextMenu,
    apps: places::Registered,
    pin_exists: pins::Exists,
    pick: Option<picker::Picker>,
    folder_rect: Rect,
    viewport_rect: Rect,
    last_pointer: Option<Pos2>,
    scale: f32,
    row_rects: HashMap<usize, Rect>,
    pending_clipboard_text: Option<String>,
    close_requested: bool,
    started_at: Instant,
    counts: counts::Counts,
    tags: tag_ui::Tags,
    tab_seen: (usize, usize),
    details: details::Details,
    tag_edit: bool,
    details_sel: (Option<SelSig>, Vec<Entry>),
}

impl FileMan {
    pub(crate) fn new(
        settings: crate::settings::Settings,
        look: shellman_ui::appearance::Appearance,
        start: crate::args::Start,
        session: Option<crate::pick::Session>,
        hwnd: isize,
    ) -> Self {
        let (tx, rx) = channel();
        let mut select = None;
        let picking = session.is_some();
        let pick = session.map(picker::Picker::new);
        let mut locs: Vec<Loc> = settings
            .tabs
            .iter()
            .filter(|p| shellman_core::wsl::distro_of(p).is_some() || p.is_dir())
            .map(|p| Loc::Dir(p.clone()))
            .collect();
        match start {
            crate::args::Start::Saved => {}
            crate::args::Start::Folder(dir) => locs = vec![Loc::Dir(dir)],
            crate::args::Start::Select(path) => {
                if let Some(dir) = path.parent() {
                    locs = vec![Loc::Dir(dir.to_path_buf())];
                    select = Some(path);
                }
            }
            crate::args::Start::RecycleBin => locs = vec![Loc::Bin],
            crate::args::Start::Pick(_) => {}
        }
        let pick = pick.map(|(p, loc)| {
            locs = vec![loc];
            p
        });
        if locs.is_empty() {
            locs.push(dirs::home_dir().map_or(Loc::Pc, Loc::Dir));
        }
        let thumbs = GpuiIcons::new();
        let look_watch = shellman_core::watch::Watcher::headless_quick();
        if let Some(dir) =
            shellman_ui::appearance::file().and_then(|f| f.parent().map(Path::to_path_buf))
        {
            look_watch.set_dirs(vec![dir]);
        }
        let menu = menu::ContextMenu::new(hwnd);
        let mut app = Self {
            watcher: shellman_core::watch::Watcher::headless(),
            watched: Vec::new(),
            settings,
            hwnd,
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            tx,
            rx,
            drives: Vec::new(),
            linux: Vec::new(),
            mapped: Vec::new(),
            net_places: Vec::new(),
            drive_mask: crate::net::drive_mask(),
            clip: clip::Clip::new(),
            dnd: dnd::Dnd::new(hwnd, picking),
            tag_check: tag_ui::Checking::default(),
            dialog: None,
            rename: None,
            editing_path: None,
            focus_path: false,
            focus_search: false,
            details_alone: false,
            narrow: false,
            look,
            look_watch,
            toast: None,
            save_pending: false,
            title: String::new(),
            thumbs,
            file_icons: rows::FileIcons::default(),
            grid_cols: 1,
            grid_line_h: 200.0,
            bin_dirs: Vec::new(),
            had_focus: true,
            menu,
            apps: places::Registered::new(),
            pin_exists: pins::Exists::default(),
            pick,
            folder_rect: Rect::NOTHING,
            viewport_rect: Rect::from_min_size(pos2(0.0, 0.0), geom::vec2(1100.0, 700.0)),
            last_pointer: None,
            scale: 1.0,
            row_rects: HashMap::new(),
            pending_clipboard_text: None,
            close_requested: false,
            started_at: Instant::now(),
            counts: counts::Counts::new(),
            tags: tag_ui::Tags::load(),
            tab_seen: (usize::MAX, 0),
            details: details::Details::default(),
            tag_edit: false,
            details_sel: (None, Vec::new()),
        };
        for loc in locs {
            app.push_tab(loc);
        }
        app.active = 0;
        if let Some(path) = select {
            app.tabs[0].select_after_load = Some((path, false));
        }
        app.pick_apply_filter();
        app.load_drives();
        app.want_tag_check();
        app
    }

    fn now_secs(&self) -> f64 {
        self.started_at.elapsed().as_secs_f64()
    }

    fn push_tab(&mut self, loc: Loc) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(Tab::new(id, loc));
        let i = self.tabs.len() - 1;
        self.bin_sort(i);
        self.load(i);
        i
    }

    pub(super) fn load_drives(&self) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(drives_msg());
        });
    }

    fn load(&mut self, i: usize) {
        let tab = &mut self.tabs[i];
        tab.gen += 1;
        tab.loading = true;
        tab.error = None;
        if tab.loc == Loc::Bin {
            return self.load_bin(i);
        }
        if let Loc::Tag(t) = tab.loc {
            let bit = 1u8 << t;
            let items: Vec<(String, crate::tags::Item)> = self
                .tags
                .store
                .items
                .iter()
                .filter(|(_, it)| it.tags & bit != 0)
                .map(|(k, it)| (k.clone(), it.clone()))
                .collect();
            let (tx, id, gen) = (self.tx.clone(), tab.id, tab.gen);
            std::thread::spawn(move || {
                use crate::tags::check;
                let results = check::run(items, &check::RealDisk);
                let found = results
                    .iter()
                    .filter_map(|(_, path, v)| check::now_at(path, v))
                    .filter_map(|p| fsops::entry_for(&p))
                    .collect();
                let _ = tx.send(Msg::Tagged { tab: id, gen, found, results });
            });
            return;
        }
        if tab.loc == Loc::Net {
            let mut known: Vec<String> = self
                .mapped
                .iter()
                .map(|m| PathBuf::from(&m.remote))
                .chain(self.net_places.iter().map(|l| l.target.clone()))
                .filter_map(|p| crate::net::server_of(&p).map(|(server, _)| server))
                .collect();
            known.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
            let (tx, id, gen) = (self.tx.clone(), tab.id, tab.gen);
            std::thread::spawn(move || {
                let result = Ok(crate::net::computers(&known));
                let _ = tx.send(Msg::Loaded { tab: id, gen, result });
            });
            return;
        }
        if let Some(server) = tab.loc.dir().and_then(crate::net::server_root) {
            let (tx, id, gen) = (self.tx.clone(), tab.id, tab.gen);
            std::thread::spawn(move || {
                let result = crate::net::shares(&server);
                let _ = tx.send(Msg::Loaded { tab: id, gen, result });
            });
            return;
        }
        if let Some(dir) = tab.loc.dir() {
            self.counts.forget_in(dir);
        }
        let tab = &mut self.tabs[i];
        let Some(dir) = tab.loc.dir().map(Path::to_path_buf) else {
            tab.loading = false;
            tab.entries.clear();
            tab.view.clear();
            self.load_drives();
            return;
        };
        let (tx, id, gen) = (self.tx.clone(), tab.id, tab.gen);
        // A drive remembered from an earlier sign-in is connected when it is opened.
        let offline = self.mapped.iter().find(|m| !m.connected && dir.starts_with(&m.root)).cloned();
        let owner = (self.hwnd != 0).then_some(self.hwnd);
        std::thread::spawn(move || {
            if let Some(drive) = offline {
                if let Err(e) = crate::net::reconnect(&drive, owner) {
                    let result = Err(format!("Couldn't connect {}: {e}", drive.label()));
                    let _ = tx.send(Msg::Loaded { tab: id, gen, result });
                    return;
                }
                let _ = tx.send(drives_msg());
            }
            let result = fsops::list_dir(&dir).map_err(|e| e.to_string());
            let _ = tx.send(Msg::Loaded { tab: id, gen, result });
        });
    }

    fn refresh_all(&mut self) {
        for i in 0..self.tabs.len() {
            if self.tabs[i].loc != Loc::Pc {
                self.load(i);
            }
        }
    }

    fn run_op(&self, op: Op, what: &'static str, from: Vec<PathBuf>, to: Option<PathBuf>) {
        self.run_plan(OpPlan {
            op,
            what,
            from,
            to,
            clear_clip: None,
        });
    }

    pub(super) fn recycle(&self, paths: Vec<PathBuf>, ask: bool) {
        if paths.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let doomed = fsops::recycle::unrecyclable(&paths, &fsops::recycle::RealProbe);
            let _ = tx.send(Msg::RecycleChecked { paths, doomed, ask });
        });
    }

    pub(super) fn probe(&self, what: Probed) {
        let path = match &what {
            Probed::Typed(_, p) | Probed::Dropped(p) => p.clone(),
            Probed::Reveal(p) | Probed::BinOriginal(p) => match p.parent() {
                Some(parent) => parent.to_path_buf(),
                None => return,
            },
        };
        let tab = &self.tabs[self.active];
        let asked = (tab.id, tab.loc.clone());
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let kind = std::fs::metadata(&path).ok().map(|m| m.is_dir());
            let _ = tx.send(Msg::Probed { what, kind, asked });
        });
    }

    fn probed(&mut self, what: Probed, kind: Option<bool>, asked: (u64, Loc)) {
        let tab = &self.tabs[self.active];
        if (tab.id, &tab.loc) != (asked.0, &asked.1) {
            return;
        }
        match (what, kind) {
            (Probed::Typed(_, p), Some(true)) => self.apply(Action::Navigate(Loc::Dir(p))),
            (Probed::Typed(_, p), Some(false)) if self.pick.is_some() => self.pick_typed_path(&p),
            (Probed::Typed(_, p), Some(false)) => fsops::open(&p),
            (Probed::Typed(typed, _), None) => self.toast(format!("Can't find {typed}")),
            (Probed::Reveal(path), Some(true)) => {
                if let Some(parent) = path.parent() {
                    self.apply(Action::Navigate(Loc::Dir(parent.to_path_buf())));
                    self.tabs[self.active].select_after_load = Some((path, false));
                }
            }
            (Probed::Reveal(_), _) => {}
            (Probed::BinOriginal(original), Some(true)) => {
                if let Some(parent) = original.parent() {
                    self.apply(Action::Navigate(Loc::Dir(parent.to_path_buf())));
                    self.tabs[self.active].select_after_load = Some((original, false));
                }
            }
            (Probed::BinOriginal(_), _) => self.toast("That folder no longer exists"),
            (Probed::Dropped(p), Some(true)) => self.apply(Action::Navigate(Loc::Dir(p))),
            (Probed::Dropped(p), Some(false)) => self.apply(Action::Reveal(p)),
            (Probed::Dropped(_), None) => {}
        }
    }

    fn run_plan(&self, plan: OpPlan) {
        let (tx, hwnd) = (self.tx.clone(), self.hwnd);
        std::thread::spawn(move || {
            let result = fsops::shell_op_mapped(hwnd, plan.op, &plan.from, plan.to.as_deref());
            let renamed = result.as_ref().map(|(_, r)| r.clone()).unwrap_or_default();
            let arrived = arrivals(&plan, &renamed);
            if let (Ok((true, _)), Some(seq)) = (&result, plan.clear_clip) {
                shellman_core::transfer::clip::clear_if(seq);
            }
            let result = result.map(|(done, _)| done);
            let _ = tx.send(Msg::OpDone { plan, result, arrived });
        });
    }

    fn warm_shell_menu(&mut self, now: f64) {
        use std::sync::atomic::{AtomicBool, Ordering};
        static DONE: AtomicBool = AtomicBool::new(false);
        const AFTER: f64 = 1.5;
        if DONE.load(Ordering::Relaxed) || now < AFTER {
            return;
        }
        DONE.store(true, Ordering::Relaxed);
        if let Some(t) = self.menu_target(None, false) {
            shellman_core::timing::mark("shell menu: read ahead");
            self.menu.warm(&t);
        }
    }

    fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), self.now_secs()));
    }

    fn drain(&mut self) -> bool {
        let mut any = false;
        while let Ok(msg) = self.rx.try_recv() {
            any = true;
            match msg {
                Msg::Loaded { tab, gen, result } => {
                    self.want_tag_check();
                    let show_hidden = self.settings.show_hidden;
                    let now = self.now_secs();
                    let front = self.tabs[self.active].id == tab;
                    let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab && t.gen == gen) else {
                        continue;
                    };
                    t.loading = false;
                    match result {
                        Ok(entries) => {
                            t.set_entries(entries);
                            t.rebuild_view(show_hidden);
                        }
                        Err(e) => {
                            t.error = Some(e);
                            t.entries.clear();
                            t.view.clear();
                            // Nothing is listed, so nothing can be selected (F2 or the menu key
                            // would reach for an item that is not there).
                            t.selected.clear();
                            t.cursor = None;
                            t.anchor = None;
                        }
                    }
                    if let Some((before, until)) = t.expect_new.take() {
                        match t.first_new(&before) {
                            Some(made) => t.select_after_load = Some((made, true)),
                            None if now < until => t.expect_new = Some((before, until)),
                            None => {}
                        }
                    }
                    if let Some((path, rename)) = t.select_after_load.take() {
                        if let Some(r) = t.row_of(&path) {
                            t.select_only(r);
                            t.scroll_to_cursor = true;
                            // A rename box is only drawn in the tab in front.
                            if rename && front {
                                let text = t.entry(r).name.clone();
                                self.rename = Some(Rename {
                                    path,
                                    text,
                                    focus: true,
                                });
                            }
                        }
                    }
                }
                Msg::Bin { tab, gen, dirs, result } => {
                    self.bin_dirs = dirs;
                    self.bin_loaded(tab, gen, result);
                }
                Msg::BinState(state) => self.bin_state_arrived(state),
                Msg::BinDone(result) => {
                    match result {
                        Ok(done) => self.toast(done),
                        Err(e) => self.toast(format!("Recycle Bin: {e}")),
                    }
                    self.reload_bins();
                }
                Msg::Drives(d, linux, mapped, places) => {
                    self.drives = d;
                    self.linux = linux;
                    self.mapped = mapped;
                    self.net_places = places;
                }
                Msg::Tagged { tab, gen, found, results } => {
                    let show_hidden = self.settings.show_hidden;
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab && t.gen == gen) {
                        t.loading = false;
                        t.set_entries(found);
                        t.rebuild_view(show_hidden);
                    }
                    self.tag_results(&results, false);
                }
                Msg::TagCheck(results) => {
                    self.tag_check.running = false;
                    self.tag_results(&results, true);
                }
                Msg::Chosen { op, items, dest } => self.send_to(op, items, dest),
                Msg::Details(reading) => self.details.arrived(reading),
                Msg::Probed { what, kind, asked } => self.probed(what, kind, asked),
                Msg::RecycleChecked { paths, doomed, ask } => match delete_step(doomed.len(), ask) {
                    DeleteStep::AskRecycle => self.dialog = Some(Dialog::Recycle(paths)),
                    DeleteStep::Recycle => self.run_op(Op::Recycle, "Delete", paths, None),
                    DeleteStep::AskPermanent => self.dialog = Some(Dialog::Permanent { paths, doomed }),
                },
                Msg::DragEnded(ended) => {
                    self.dnd.dragging_out = false;
                    if !ended.cancelled && (ended.effect | ended.performed) & shellman_core::transfer::MOVE != 0 {
                        self.refresh_all();
                        self.want_tag_check();
                    }
                }
                Msg::PasteFiles { paths, effect, seq, dir } => self.paste_files(paths, effect, seq, dir),
                Msg::Created(Ok(path)) => self.select_new(path, true),
                Msg::Created(Err(e)) => self.toast(format!("Couldn't make the file: {e}")),
                Msg::Toast(t) => self.toast(t),
                Msg::OpDone { plan, result, arrived } => {
                    let mut retagged = false;
                    for (from, to) in &arrived {
                        retagged |= match plan.op {
                            Op::Move => self.tags.store.rekey(from, to),
                            Op::Copy | Op::Duplicate => self.tags.store.copy_tree(from, to),
                            Op::Recycle | Op::RecycleOrDelete => false,
                        };
                    }
                    if retagged {
                        self.tags_changed();
                    }
                    let what = plan.what;
                    match result {
                        Ok(true) => self.toast(format!("{what} done")),
                        Ok(false) => self.toast(format!("{what} stopped partway")),
                        Err(e) => self.toast(format!("{what} failed: {e}")),
                    }
                    self.refresh_all();
                }
            }
        }
        any
    }

    fn watch_tabs(&mut self) -> bool {
        let mut dirs: Vec<PathBuf> = Vec::new();
        for t in &self.tabs {
            if let Loc::Dir(p) = &t.loc {
                // A server is not a folder: there is nothing to watch.
                if !dirs.contains(p) && crate::net::server_root(p).is_none() {
                    dirs.push(p.clone());
                }
            }
        }
        if self.tabs.iter().any(|t| t.loc == Loc::Bin) {
            let extra: Vec<PathBuf> = self
                .bin_dirs
                .iter()
                .filter(|d| !dirs.contains(d))
                .cloned()
                .collect();
            dirs.extend(extra);
        }
        if dirs != self.watched {
            self.watcher.set_dirs(dirs.clone());
            self.watched = dirs;
        }
        let changed = self.watcher.poll();
        if changed.is_empty() {
            return false;
        }
        for dir in &changed {
            self.thumbs.invalidate_dir(dir);
        }
        for i in 0..self.tabs.len() {
            if matches!(&self.tabs[i].loc, Loc::Dir(p) if changed.contains(p)) {
                self.load(i);
            }
        }
        if changed.iter().any(|d| self.bin_dirs.contains(d)) {
            self.reload_bins();
        }
        true
    }

    fn track_system(&mut self) -> bool {
        let mut changed = false;
        if !self.look_watch.poll().is_empty() {
            let look = shellman_ui::appearance::Appearance::load_or(self.look);
            if look != self.look {
                self.look = look;
                shellman_gpui::init_theme();
                changed = true;
            }
        }
        if shellman_gpui::follow_system(&self.look) {
            changed = true;
        }
        changed
    }

    pub(crate) fn on_close(&mut self) {
        if self.pick.is_some() {
            self.pick_closing();
            return;
        }
        if let Some(rect) = crate::placement::window_rect(self.hwnd) {
            self.settings.window = Some(rect);
            crate::settings::save_settings(&self.settings);
        }
    }
}

pub(crate) struct FilesView {
    pub(super) app: FileMan,
    pub(super) focus_handle: FocusHandle,
    pub(super) search_input: Entity<TextField>,
    pub(super) path_input: Entity<TextField>,
    pub(super) rename_input: Entity<TextField>,
    pub(super) pick_name_input: Entity<TextField>,
    pub(super) tag_inputs: [Entity<TextField>; crate::tags::COUNT],
    pub(super) tab_scroll: ScrollHandle,
    pub(super) pc_scroll: ScrollHandle,
    pub(super) list_scroll: ScrollHandle,
    pub(super) tag_menu_open: bool,
    pub(super) path_was_focused: bool,
    pub(super) rename_was_focused: bool,
    pub(super) rename_focus_path: Option<PathBuf>,
    /// The item a left press landed on, where, and the keys of a click held back until the
    /// release (see `press_row`).
    press_item: Option<(usize, Pos2, Option<select::Mods>)>,
    active_layout: Option<select::Layout>,
    active_band_rect: Option<Rect>,
    pub(super) hover_drop_zone: Option<(Rect, f32)>,
    queued_actions: Vec<Action>,
    last_synced_tab: (u64, String),
}

impl FilesView {
    pub(crate) fn new(
        settings: crate::settings::Settings,
        look: shellman_ui::appearance::Appearance,
        start: crate::args::Start,
        session: Option<crate::pick::Session>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let hwnd = shellman_gpui::window::win32_hwnd(window).unwrap_or(0);
        shellman_gpui::window::set_frame_config(hwnd, shellman_ui::sheet::HEADER_H, false);
        if let Some(ref s) = session {
            crate::pick::host::set_owner(hwnd, s.req.owner);
        }
        let app = FileMan::new(settings, look, start, session, hwnd);
        let p = Palette::current();
        let focus_handle = cx.focus_handle();

        // The toolbar's pill draws their box.
        let search_input = cx.new(|cx| {
            let mut f = TextField::new("", "Search", p, cx);
            f.set_bare(true);
            f
        });
        let path_input = cx.new(|cx| {
            let mut f = TextField::new("", "Path", p, cx);
            f.set_bare(true);
            f
        });
        let rename_input = cx.new(|cx| TextField::new("", "New name", p, cx));
        let pick_name_input = cx.new(|cx| TextField::new("", "File name", p, cx));
        let tag_inputs = std::array::from_fn(|i| {
            let name = app.tags.store.name(i).to_owned();
            cx.new(|cx| TextField::new(name, "Tag name", p, cx))
        });

        cx.observe(&search_input, |this, ent, cx| {
            let text = ent.read(cx).text().to_owned();
            let tab = &mut this.app.tabs[this.app.active];
            if tab.filter != text {
                tab.filter = text;
                tab.dirty = true;
                this.last_synced_tab = (tab.id, tab.filter.clone());
                cx.notify();
            }
        })
        .detach();

        cx.observe(&rename_input, |this, ent, cx| {
            let text = ent.read(cx).text().to_owned();
            if let Some(rn) = &mut this.app.rename {
                rn.text = text;
            }
        })
        .detach();

        cx.observe(&pick_name_input, |this, ent, cx| {
            let text = ent.read(cx).text().to_owned();
            if let Some(pk) = &mut this.app.pick {
                if pk.name != text {
                    pk.name = text;
                    pk.typed_since = true;
                    cx.notify();
                }
            }
        })
        .detach();

        for (i, tf) in tag_inputs.iter().enumerate() {
            cx.observe(tf, move |this, ent, cx| {
                if !this.app.tag_edit {
                    return;
                }
                let text = ent.read(cx).text().to_owned();
                if this.app.tags.store.rename(i, &text) {
                    this.app.tags_changed();
                    cx.notify();
                }
            })
            .detach();
        }

        // Background 40ms poll loop drives async directory loads, icon arrivals, clipboard,
        // OLE drag-and-drop updates, picker verdicts, and toast expiration.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                let keep_going = this.update(cx, |this, cx| {
                    this.tick(cx);
                });
                if keep_going.is_err() {
                    break;
                }
            }
        })
        .detach();

        window.focus(&focus_handle, cx);

        Self {
            app,
            focus_handle,
            search_input,
            path_input,
            rename_input,
            pick_name_input,
            tag_inputs,
            tab_scroll: ScrollHandle::new(),
            pc_scroll: ScrollHandle::new(),
            list_scroll: ScrollHandle::new(),
            tag_menu_open: false,
            path_was_focused: false,
            rename_was_focused: false,
            rename_focus_path: None,
            press_item: None,
            active_layout: None,
            active_band_rect: None,
            hover_drop_zone: None,
            queued_actions: Vec::new(),
            last_synced_tab: (0, String::new()),
        }
    }

    pub(super) fn view_entity_id(&self) -> () {
        ()
    }

    pub(super) fn viewport_w(&self) -> f32 {
        self.app.viewport_rect.width().max(super::placement::MIN_SIZE.0)
    }

    pub(super) fn viewport_h(&self) -> f32 {
        self.app.viewport_rect.height().max(super::placement::MIN_SIZE.1)
    }

    fn queue_action(&mut self, action: Action) {
        self.queued_actions.push(action);
    }

    pub(super) fn sync_rename_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rn) = &mut self.app.rename else {
            self.rename_focus_path = None;
            return;
        };
        if std::mem::take(&mut rn.focus) {
            let text = rn.text.clone();
            let path = rn.path.clone();
            let is_dir = self.app.tabs[self.app.active]
                .row_of(&path)
                .is_some_and(|r| self.app.tabs[self.app.active].entry(r).is_dir);
            let stem = if is_dir {
                text.chars().count()
            } else {
                Path::new(&text)
                    .file_stem()
                    .map_or(0, |s| s.to_string_lossy().chars().count())
            };
            self.rename_input.update(cx, |tf, cx| {
                tf.set_palette(Palette::current());
                tf.set_text(text, cx);
                tf.select_chars(stem, cx);
            });
            let handle = self.rename_input.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
            self.rename_was_focused = true;
            self.rename_focus_path = Some(path);
        } else if self.rename_was_focused
            && !self.rename_input.read(cx).focus_handle(cx).is_focused(window)
        {
            self.rename_was_focused = false;
            self.rename_focus_path = None;
            self.app.commit_rename();
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let now = self.app.now_secs();
        self.app.warm_shell_menu(now);
        let mut dirty = false;
        dirty |= self.app.drain();
        dirty |= self.app.watch_tabs();
        self.app.clip.poll();
        self.app.run_tag_check(now);
        dirty |= self.app.track_system();
        let mask = crate::net::drive_mask();
        if mask != self.app.drive_mask {
            self.app.drive_mask = mask;
            self.app.load_drives();
        }

        let show_hidden = self.app.settings.show_hidden;
        for t in &mut self.app.tabs {
            if t.dirty {
                t.rebuild_view(show_hidden);
                dirty = true;
            }
        }
        dirty |= self.app.thumbs.poll();
        self.app.counts.poll();
        dirty |= self.app.apps.poll();

        if self.app.pick.is_some() {
            self.app.pick_follow_selection();
            self.app.pick_poll(now);
        }

        let mut actions = std::mem::take(&mut self.queued_actions);
        let pinned = self.app.settings.pins.clone();
        let tags = self.app.tag_menu_state();
        if let Some(notice) = self.app.menu.poll(now, self.app.scale, &pinned, &tags, &mut actions) {
            self.app.toast(notice);
            dirty = true;
        }
        if let Some(folder) = self.app.menu.take_made() {
            let until = now + 10.0;
            let tab = &mut self.app.tabs[self.app.active];
            if tab.loc.dir() == Some(folder.as_path()) {
                tab.expect_new = Some((tab.entries.iter().map(|e| e.path.clone()).collect(), until));
            }
        }
        for a in actions {
            self.app.apply(a);
            dirty = true;
        }

        if let Some(text) = self.app.pending_clipboard_text.take() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }

        if std::mem::take(&mut self.app.save_pending) && self.app.pick.is_none() {
            self.app.settings.tabs = self
                .app
                .tabs
                .iter()
                .filter_map(|t| t.loc.dir().map(Path::to_path_buf))
                .collect();
            crate::settings::save_settings(&self.app.settings);
        }

        if dirty || self.app.toast.is_some() || self.app.menu.is_open() {
            cx.notify();
        }
    }

    fn flush_actions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.app.close_requested {
            self.app.close_requested = false;
            // It sinks and fades away first, as its close button makes it.
            shellman_gpui::window::remove_moving(window, cx);
            return;
        }

        let tab_sig = {
            let tab = &self.app.tabs[self.app.active];
            (tab.id, tab.filter.clone())
        };
        if self.last_synced_tab != tab_sig {
            self.last_synced_tab = tab_sig.clone();
            let text_now = self.search_input.read(cx).text().to_owned();
            if text_now != tab_sig.1 {
                self.search_input.update(cx, |tf, cx| tf.set_text(tab_sig.1, cx));
            }
        }

        let title = match self.app.picker() {
            Some(pk) => crate::pick::button::title(&pk.session.req),
            None => format!("{} - Files", self.app.tabs[self.app.active].loc.title()),
        };
        if title != self.app.title {
            window.set_window_title(&title);
            self.app.title = title;
        }
    }

    fn any_field_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.search_input.read(cx).focus_handle(cx).is_focused(window)
            || self.path_input.read(cx).focus_handle(cx).is_focused(window)
            || self.rename_input.read(cx).focus_handle(cx).is_focused(window)
            || self.pick_name_input.read(cx).focus_handle(cx).is_focused(window)
            || self
                .tag_inputs
                .iter()
                .any(|tf| tf.read(cx).focus_handle(cx).is_focused(window))
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let mods = &ev.keystroke.modifiers;

        if self.app.dialog.is_some() {
            if self.app.confirm_dialog_key(key == "enter", key == "escape") {
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }

        if self.app.editing_path.is_some() && self.path_input.read(cx).focus_handle(cx).is_focused(window) {
            if key == "enter" {
                let typed = self.path_input.read(cx).text().to_owned();
                self.app.editing_path = None;
                self.path_was_focused = false;
                let mut actions = Vec::new();
                self.app.go_to_typed(typed.trim().trim_matches('"'), &mut actions);
                self.queued_actions.extend(actions);
                window.focus(&self.focus_handle, cx);
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if key == "escape" {
                self.app.editing_path = None;
                self.path_was_focused = false;
                window.focus(&self.focus_handle, cx);
                cx.stop_propagation();
                cx.notify();
                return;
            }
        }

        if self.app.rename.is_some() && self.rename_input.read(cx).focus_handle(cx).is_focused(window) {
            if key == "enter" {
                self.app.commit_rename();
                self.rename_was_focused = false;
                window.focus(&self.focus_handle, cx);
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if key == "escape" {
                self.app.rename = None;
                self.rename_was_focused = false;
                window.focus(&self.focus_handle, cx);
                cx.stop_propagation();
                cx.notify();
                return;
            }
        }

        if self.search_input.read(cx).focus_handle(cx).is_focused(window) && key == "escape" {
            self.search_input.update(cx, |tf, cx| tf.set_text("", cx));
            let tab = &mut self.app.tabs[self.app.active];
            tab.filter.clear();
            tab.dirty = true;
            window.focus(&self.focus_handle, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }

        if self.app.pick.is_some() && self.pick_name_input.read(cx).focus_handle(cx).is_focused(window) {
            if key == "enter" {
                self.app.pick_submit();
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if key == "escape" {
                self.app.pick_cancel();
                cx.stop_propagation();
                cx.notify();
                return;
            }
        }

        let typing = self.any_field_focused(window, cx);
        let mut actions = Vec::new();
        if self.app.handle_key_down(ev, typing, &mut actions) {
            self.queued_actions.extend(actions);
            cx.stop_propagation();
            cx.notify();
        }
        let _ = mods;
    }
}

impl Focusable for FilesView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for FilesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::current();
        let vs = window.viewport_size();
        self.app.viewport_rect = Rect::from_min_size(pos2(0.0, 0.0), geom::vec2(f32::from(vs.width), f32::from(vs.height)));
        self.app.scale = window.scale_factor();

        let focused = window.is_window_active();
        if focused && !self.app.had_focus {
            self.app.load_drives();
            self.app.reload_bins();
            self.app.want_tag_check();
        }
        self.app.had_focus = focused;

        if keys::menu_key_pressed(focused) {
            self.queue_action(Action::MenuKey);
        }

        let mut dnd_actions = Vec::new();
        self.app.dnd_begin(self.app.scale, self.press_item.is_some(), &mut dnd_actions);
        self.queued_actions.extend(dnd_actions);

        let pending = std::mem::take(&mut self.queued_actions);
        for a in pending {
            self.app.apply(a);
        }
        let show_hidden = self.app.settings.show_hidden;
        for t in &mut self.app.tabs {
            if t.dirty {
                t.rebuild_view(show_hidden);
            }
        }
        self.flush_actions(window, cx);

        let now = self.app.now_secs();
        let layout_el = self.render_layout(&p, now, window, cx);
        self.hover_drop_zone = self.app.dnd_end();

        let mut root = div()
            .id("files-root")
            .track_focus(&self.focus_handle)
            .key_context("Files")
            .size_full()
            .text_color(p.text)
            .font_family("Segoe UI")
            .relative()
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| {
                let pt = pos2(f32::from(ev.position.x), f32::from(ev.position.y));
                this.app.last_pointer = Some(pt);
                if ev.pressed_button == Some(MouseButton::Left) {
                    if let Some((r, from, _)) = this.press_item {
                        if dnd::past_threshold(from, pt, this.app.scale) {
                            this.press_item = None;
                            this.app.drag_out(r, this.app.scale);
                        }
                    } else if this.app.tabs[this.app.active].band.is_some() {
                        this.active_band_rect = this.active_layout.and_then(|l| {
                            interact::update_band(&mut this.app.tabs[this.app.active], l, Some(pt), 0.016)
                        });
                        cx.notify();
                    }
                } else {
                    this.press_item = None;
                    if this.app.tabs[this.app.active].band.take().is_some() {
                        this.active_band_rect = None;
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.release_row();
                    this.app.tabs[this.app.active].band = None;
                    if this.active_band_rect.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .child(layout_el);

        if let Some((r, radius)) = self.hover_drop_zone {
            let mut fill = p.accent_bg;
            fill.a = 46.0 / 255.0;
            root = root.child(
                div()
                    .absolute()
                    .left(px(r.left() + 1.0))
                    .top(px(r.top() + 1.0))
                    .w(px((r.width() - 2.0).max(1.0)))
                    .h(px((r.height() - 2.0).max(1.0)))
                    .rounded(px(radius))
                    .bg(fill)
                    .border_2()
                    .border_color(p.accent),
            );
        }

        if let Some(dialog_el) = self.render_dialog(&p, cx) {
            root = root.child(dialog_el);
        }

        let menu_entity_pick = cx.entity().clone();
        let menu_entity_sub = cx.entity().clone();
        let menu_entity_close = cx.entity().clone();
        if let Some(menu_el) = popup::render_popup(
            &self.app.menu.menu,
            &p,
            move |pick, _, cx| {
                menu_entity_pick.update(cx, |this, cx| {
                    this.app.menu.menu.pick(pick);
                    cx.notify();
                });
            },
            move |depth, idx, on_open, _, cx| {
                menu_entity_sub.update(cx, |this, cx| {
                    this.app.menu.menu.set_sub_path(depth, idx, on_open);
                    cx.notify();
                });
            },
            move |window, cx| {
                menu_entity_close.update(cx, |this, cx| {
                    this.app.menu.close();
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                });
            },
        ) {
            root = root.child(menu_el);
        }

        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(op: Op, from: Vec<PathBuf>, to: &Path) -> OpPlan {
        OpPlan {
            op,
            what: "",
            from,
            to: Some(to.to_path_buf()),
            clear_clip: None,
        }
    }

    #[test]
    fn nothing_is_deleted_for_good_without_saying_so() {
        assert_eq!(delete_step(0, true), DeleteStep::AskRecycle);
        assert_eq!(delete_step(0, false), DeleteStep::Recycle);
        assert_eq!(delete_step(1, true), DeleteStep::AskPermanent);
        assert_eq!(delete_step(3, false), DeleteStep::AskPermanent);
    }

    #[test]
    fn arrivals_are_read_off_the_disk() {
        let root = std::env::temp_dir().join(format!("files-arrivals-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (src, dst) = (root.join("src"), root.join("dst"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        let (a, b) = (src.join("a.txt"), src.join("b.txt"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        std::fs::write(dst.join("a.txt"), "a").unwrap();
        std::fs::write(dst.join("b (2).txt"), "b").unwrap();
        let renamed = vec![(dst.join("b.txt"), dst.join("b (2).txt"))];
        let both = vec![a.clone(), b.clone()];
        assert_eq!(
            arrivals(&plan(Op::Copy, both.clone(), &dst), &renamed),
            vec![(a.clone(), dst.join("a.txt")), (b.clone(), dst.join("b (2).txt"))]
        );
        std::fs::remove_file(&a).unwrap();
        assert_eq!(
            arrivals(&plan(Op::Move, both, &dst), &renamed),
            vec![(a.clone(), dst.join("a.txt"))]
        );
        std::fs::write(src.join("b - Copy.txt"), "b").unwrap();
        let dup = plan(Op::Duplicate, vec![b.clone()], &src);
        assert_eq!(
            arrivals(&dup, &[(b.clone(), src.join("b - Copy.txt"))]),
            vec![(b.clone(), src.join("b - Copy.txt"))]
        );
        assert!(arrivals(&dup, &[]).is_empty(), "no name from the shell: nothing to tag");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// The drives as the rail and This PC show them: a mapped drive named as Explorer names it
/// (`share (\\server) (Z:)`), and one remembered from an earlier sign-in listed though it is not
/// connected.
fn drives_msg() -> Msg {
    let mapped = crate::net::mapped();
    let mut drives = fsops::drives();
    for d in &mut drives {
        if let Some(m) = mapped.iter().find(|m| m.root == d.root && !m.remote.is_empty()) {
            d.label = m.label();
        }
    }
    for m in mapped.iter().filter(|m| !m.connected) {
        drives.push(Drive { root: m.root.clone(), label: m.label(), total: 0, free: 0 });
    }
    drives.sort_by(|a, b| a.root.cmp(&b.root));
    Msg::Drives(drives, shellman_core::wsl::distros(), mapped, crate::net::locations())
}
