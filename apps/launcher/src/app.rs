//! The launcher window: a search box on top, the app grid below while it is empty, ranked
//! results (apps, then files and folders) while it is not. In run mode (Win+R) the box takes a
//! command, and the rows under it are what it can be completed to.

use crate::fade::Fade;
use crate::files::{self, worker::FileIndex};
use crate::grid::{self, Dir, Grid, Pos};
use crate::icon::Look;
use crate::menu::{self, Facts, Pick};
use crate::rank;
use crate::results::{self, Item, FONT};
use crate::run::{self, Completer, Kind};
use crate::summon::{self, Ask, Instance, Mode, Shared};
use crate::usage::{Saver, Usage};
use gpui::{
    div, px, AnyElement, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, KeyDownEvent,
    ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Point, Render, ScrollEvent, StatefulInteractiveElement, Styled,
    Subscription, Window,
};
use shellman_core::apps_index::{self, App, AppIndex};
use shellman_core::settings::launcher::{RunHistory, SearchSettings};
use shellman_core::watch::Watcher;
use shellman_gpui::access::{id_of, Access, Item as AccessItem, Role};
use shellman_gpui::icons::GpuiIcons;
use shellman_gpui::menu::{self as popup, Anchor, Menu};
use shellman_gpui::motion;
use shellman_gpui::surface::{self, glass_style, GlassPanel};
use shellman_gpui::wake::{self, Waker};
use shellman_gpui::{Palette, TextField};
use shellman_ui::appearance::{self, Appearance};
use shellman_ui::glass::Island;
use shellman_ui::theme::{glyph, shape};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How many ranked results are kept: more than fit on screen, fewer than a scroll is worth.
const MAX_RESULTS: usize = 60;
/// The app list is read again on summoning when it is older than this.
const REFRESH_AFTER: Duration = Duration::from_secs(30);
/// The islands: the window's margin to them, the search pill's height and inner padding, the gap
/// under it, the list island's corner radius and the padding of what it holds.
const ISLAND_MARGIN: f32 = 20.0;
const PILL_H: f32 = 58.0;
const PILL_PAD: f32 = 24.0;
const GAP: f32 = 12.0;
const ISLAND_RADIUS: f32 = shape::ISLAND;
const LIST_PAD: f32 = 10.0;
/// Room above the rows (and the last row's room below), and above the grid's first label.
const RESULTS_PAD_TOP: f32 = 16.0;
const RESULTS_END: f32 = 16.0;
const GRID_PAD_TOP: f32 = 6.0;
/// The search text's size.
const QUERY_SIZE: f32 = 20.0;
const PLACEHOLDER: &str = "Search apps, files, settings";
const RUN_PLACEHOLDER: &str = "Run a program, folder, document or website";
/// File results shown at most, after the apps.
const MAX_FILES: usize = 12;
/// If the window has no keyboard focus this long after appearing, ask for it again.
const FOCUS_RETRY: Duration = Duration::from_millis(250);
/// Losing focus this soon after appearing is the window settling, not the user clicking away.
const FOCUS_GRACE: Duration = Duration::from_millis(400);

/// A rectangle in logical pixels of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn contains(&self, at: Point<Pixels>) -> bool {
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    fn ltwh(&self) -> [f32; 4] {
        [self.x, self.y, self.w, self.h]
    }
}

/// Where the pieces of one frame go.
#[derive(Clone, Copy, Debug, Default)]
struct Layout {
    pill: Rect,
    /// The island under the pill, when there is anything to list.
    list: Option<Rect>,
    /// How far the list's content starts below the island's top.
    pad_top: f32,
    /// Whether the content is taller than the island, so it scrolls and fades at the edge.
    overflows: bool,
}

impl Layout {
    /// The part of the list island its content shows in (and is clipped to).
    fn inner(&self) -> Option<Rect> {
        self.list.map(|l| Rect {
            x: l.x + LIST_PAD,
            y: l.y + self.pad_top,
            w: (l.w - 2.0 * LIST_PAD).max(0.0),
            h: (l.h - self.pad_top).max(0.0),
        })
    }

    /// Whether a point is on glass (the pill or the list).
    fn on_island(&self, at: Point<Pixels>) -> bool {
        self.pill.contains(at) || self.list.is_some_and(|l| l.contains(at))
    }
}

/// What the pointer is over in the list.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    /// A cell of the grid, and its app.
    Cell(Pos, usize),
    /// A row of the results.
    Row(usize),
}

pub struct Launcher {
    hwnd: isize,
    /// Opened with `--gpui-preview`: shows itself, never hides on losing focus, starts nothing.
    preview: bool,
    /// The islands' glass (None only without a window handle), and whether it is composed;
    /// without it the islands are painted solid.
    panel: Option<GlassPanel>,
    glass: bool,
    palette: Palette,
    look: Appearance,
    look_watch: Watcher,
    access: Access,
    waker: Waker,
    shared: Arc<Shared>,
    index: AppIndex,
    apps: Arc<Vec<App>>,
    usage: Usage,
    icons: GpuiIcons,
    field: Entity<TextField>,
    query: String,
    grid: Grid,
    grid_sel: Pos,
    grid_scroll: f32,
    labels: grid::Labels,
    /// Result rows for the query, and which is selected.
    items: Vec<Item>,
    result_sel: usize,
    results_scroll: f32,
    /// Scroll the selection into view on the next frame (after arrow keys).
    reveal: bool,
    /// Last frame's layout, which the pointer is matched against.
    layout: Layout,
    /// Where the pointer is, and what a button went down on.
    pointer: Option<Point<Pixels>>,
    pressed: Option<Hit>,
    pressed_right: Option<Hit>,
    /// The showing this window last saw, whether it has had focus since, and when it appeared.
    seen_shown: u32,
    had_focus: bool,
    shown_at: Instant,
    /// Emptied after it faded away: parked once that frame is drawn (see `summon::park`).
    park_after_frame: bool,
    /// Hidden, and not yet emptied (that waits until it has faded away).
    unclean: bool,
    /// The right-click menu, what it is for, and that row's facts: on their way, then here.
    menu: Option<Menu<Pick>>,
    menu_for: Option<Item>,
    facts_rx: Option<Receiver<Facts>>,
    facts: Option<Facts>,
    /// The menu was open on the last frame; and, once it has closed, until when a missing
    /// focus is the focus on its way back from the menu rather than a click elsewhere.
    menu_seen: bool,
    quiet_until: Option<Instant>,
    /// What the panel is for, and the last mode request it took in.
    mode: Mode,
    seen_mode: u32,
    /// The run mode: its rows, the history they come from (and its writer), the path
    /// completions' worker, why the line did not run (for that line), and a run under way.
    lines: Vec<run::Row>,
    history: RunHistory,
    history_saver: Saver<RunHistory>,
    completer: Completer,
    run_error: Option<(String, String)>,
    running: Option<Receiver<(String, Result<(), String>)>>,
    /// Files and folders by name: the index (None when switched off in Settings), the options
    /// it was started with, this query's hits, and the user's folder their places are shown from.
    file_index: Option<FileIndex>,
    file_options: SearchSettings,
    file_hits: Vec<files::Hit>,
    /// The file index's state the results were ranked from (`Snapshot::generation`).
    file_seen: u64,
    home: PathBuf,
    /// What the menu is for when it is a file or a run-mode line (rows change under it).
    menu_file: Option<files::Hit>,
    menu_line: Option<String>,
    /// What started this process asked for (`--run`, `--search`).
    start_ask: Ask,
    /// Holds the single-instance mutex for as long as the process runs.
    instance: Instance,
    _subscriptions: Vec<Subscription>,
}

impl Launcher {
    /// The launcher in the window `hwnd`. Unless `background`, it shows at once.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        hwnd: isize,
        look: Appearance,
        instance: Instance,
        background: bool,
        preview: bool,
        query: Option<String>,
        start_ask: Ask,
    ) -> Self {
        let palette = Palette::current();
        // Rounded glass under the islands; without it, the islands paint their own surface.
        let panel = (hwnd != 0).then(|| GlassPanel::attach(hwnd, glass_style(summon::RADIUS)));
        let glass = panel.as_ref().is_some_and(GlassPanel::composed);
        let waker = wake::waker(cx, Self::woken);
        let shared = Arc::new(Shared::default());
        // The window is placed just after it is built; only then can it be set up out of sight,
        // and shown.
        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |me, cx| me.start(background, cx));
        })
        .detach();
        let look_watch = Watcher::notify(waker.as_fn());
        if let Some(dir) = appearance::file().and_then(|f| f.parent().map(|p| p.to_path_buf())) {
            look_watch.set_dirs(vec![dir]);
        }
        let index = AppIndex::default();
        index.refresh(waker.as_fn());
        let query = query.unwrap_or_default();
        let initial = query.clone();
        let field = cx.new(|cx| {
            let mut f = TextField::new(initial, PLACEHOLDER, palette, cx);
            f.set_bare(true);
            f.set_text_size(QUERY_SIZE);
            f
        });
        let subscriptions = vec![
            cx.observe(&field, |this: &mut Self, field, cx| {
                let text = field.read(cx).text().to_owned();
                if text != this.query {
                    this.query = text;
                    if this.mode == Mode::Run {
                        this.completer.ask(&this.query);
                    }
                    this.rank();
                    cx.notify();
                }
            }),
            cx.observe_window_activation(window, |_, _, cx| cx.notify()),
            // Windows' light or dark mode changed.
            cx.observe_window_appearance(window, |this, _, cx| {
                this.apply_look(cx);
                cx.notify();
            }),
        ];
        let access = Access::attach(hwnd, "shellman launcher", waker.clone());
        // The icon cache wakes the window when an icon it was asked for is ready.
        let icons = GpuiIcons::with_waker(waker.as_fn());
        let usage = Usage::load();
        let file_options = usage.search().clone();
        let file_index = file_options.files.then(|| FileIndex::start(file_options.folders.clone(), waker.as_fn()));
        let completer = Completer::new(waker.clone());
        let mut me = Self {
            hwnd,
            preview,
            panel,
            glass,
            palette,
            look,
            look_watch,
            access,
            waker,
            shared,
            index,
            apps: Arc::default(),
            usage,
            icons,
            field,
            query,
            grid: Grid::new(&[], &[]),
            grid_sel: Pos::default(),
            grid_scroll: 0.0,
            labels: grid::Labels::default(),
            items: Vec::new(),
            result_sel: 0,
            results_scroll: 0.0,
            reveal: false,
            layout: Layout::default(),
            pointer: None,
            pressed: None,
            pressed_right: None,
            seen_shown: 0,
            had_focus: false,
            shown_at: Instant::now(),
            park_after_frame: false,
            unclean: false,
            menu: None,
            menu_for: None,
            facts_rx: None,
            facts: None,
            menu_seen: false,
            quiet_until: None,
            mode: Mode::Apps,
            seen_mode: 0,
            lines: Vec::new(),
            history: RunHistory::load(),
            history_saver: Saver::new(|h: &RunHistory| h.save()),
            completer,
            run_error: None,
            running: None,
            file_index,
            file_options,
            file_hits: Vec::new(),
            file_seen: 0,
            home: run::launch::home(),
            menu_file: None,
            menu_line: None,
            start_ask,
            instance,
            _subscriptions: subscriptions,
        };
        me.rebuild_grid();
        me
    }

    /// Set the built window up as resident and out of sight, and serve summons; show it unless
    /// started in the background. The preview shows itself.
    fn start(&mut self, background: bool, cx: &mut Context<Self>) {
        let (hwnd, preview) = (self.hwnd, self.preview);
        if preview {
            // Taken in here, not as a summon would be, so `--query` text stays in the box.
            let mode = if self.start_ask == Ask::Run { Mode::Run } else { Mode::Apps };
            self.shared.set_mode(mode);
            self.seen_mode = self.shared.mode_set_count();
            self.mode = mode;
            if mode == Mode::Run {
                self.field.update(cx, |f, _| f.set_placeholder(RUN_PLACEHOLDER));
                self.completer.ask(&self.query);
            }
            if self.listing() {
                self.rank();
            }
            self.shared.mark_preview_shown();
        }
        // Window calls wait until GPUI is out of this update (`surface::later`), and run after
        // the surface's own placing, which was queued before this.
        surface::later(cx, move || {
            if hwnd != 0 {
                summon::prepare(hwnd);
            }
            if preview {
                summon::show_preview(hwnd);
            }
        });
        // The summon thread places and shows the window from its own thread.
        self.instance.serve(hwnd, self.waker.clone(), self.shared.clone());
        if !preview && !background {
            self.instance.summon(self.start_ask);
        }
    }

    /// Something another thread was waiting for happened: a summon, the app list, an icon, a
    /// menu's facts, a settings file, a screen reader.
    fn woken(&mut self, cx: &mut Context<Self>) {
        if !self.look_watch.poll().is_empty() {
            // The same folder holds the launcher's own file: the settings app can clear its history.
            self.reload_usage();
            let look = Appearance::load_or(self.look);
            if look != self.look {
                self.apply_look(cx);
            }
        }
        if let Some(facts) = self.facts_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.facts_rx = None;
            if let Some(menu) = self.menu.as_ref().filter(|m| m.is_open()) {
                menu.update(cx, menu::app_entries(Some(&facts)));
            }
            self.facts = Some(facts);
        }
        if self.completer.poll() && self.mode == Mode::Run {
            self.rank_lines(false);
        }
        self.take_run_result(cx);
        // The file index published a new state: the results may differ. Only then, as the
        // window is woken for much else too (each icon that arrives).
        let published = self.file_index.as_ref().is_some_and(|i| i.snapshot().generation != self.file_seen);
        if self.mode == Mode::Apps && self.typing() && published {
            self.rank_keeping_selection();
        }
        if self.shared.take_hide_request() {
            self.hide(cx);
        }
        cx.notify();
    }

    /// A run that was under way finished: remember the command, and go; or say what went wrong.
    fn take_run_result(&mut self, cx: &mut Context<Self>) {
        let Some((text, result)) = self.running.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        self.running = None;
        shellman_core::timing::mark_with("run result", || format!("{:?}", result.as_ref().map_err(|e| e.as_str())));
        match result {
            Ok(()) => {
                self.history.record(&text);
                self.history_saver.save(self.history.clone());
                if self.shared.is_showing() {
                    self.hide(cx);
                }
            }
            // Gone already (the UAC prompt took the focus): nothing to show it in.
            Err(_) if !self.shared.is_showing() => {}
            Err(why) => {
                // Said in run mode, under the line that did not run (also for the search's
                // "Run" row).
                if self.mode != Mode::Run {
                    self.set_mode(Mode::Run, cx);
                    self.query = text.clone();
                    self.field.update(cx, |f, cx| f.set_text_caret_end(text.clone(), cx));
                    self.completer.ask(&text);
                }
                self.run_error = Some((text, why));
                self.rank_lines(true);
            }
        }
    }

    /// Change what the panel is for: the box starts empty, with the mode's placeholder.
    fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.mode = mode;
        self.query.clear();
        self.run_error = None;
        self.field.update(cx, |f, cx| {
            f.set_placeholder(if mode == Mode::Run { RUN_PLACEHOLDER } else { PLACEHOLDER });
            f.set_text("", cx);
        });
        if mode == Mode::Run {
            self.completer.ask("");
        }
        self.rank();
        self.results_scroll = 0.0;
    }

    /// Take in a mode a summon asked for.
    fn follow_mode(&mut self, cx: &mut Context<Self>) {
        let asked = self.shared.mode_set_count();
        if asked != self.seen_mode {
            self.seen_mode = asked;
            self.set_mode(self.shared.mode(), cx);
        }
    }

    /// Take in the shared look (theme, accent, glass) and Windows' light or dark mode.
    fn apply_look(&mut self, cx: &mut Context<Self>) {
        self.look = shellman_gpui::init_theme();
        // SHELLMAN_FORCE_LIGHT: look at the light palette without changing Windows' setting.
        if std::env::var_os("SHELLMAN_FORCE_LIGHT").is_some() {
            shellman_ui::theme::set_light(true);
        }
        self.palette = Palette::current();
        let p = self.palette;
        self.field.update(cx, |f, cx| {
            f.set_palette(p);
            cx.notify();
        });
    }

    fn rebuild_grid(&mut self) {
        let top = self.usage.top(&self.apps);
        let listed: Vec<usize> = (0..self.apps.len()).filter(|&i| self.apps[i].is_listed()).collect();
        self.grid = Grid::new(&listed, &top);
        self.grid_sel = self.grid.first();
    }

    /// The settings folder changed: take in a cleared history (or one edited by hand).
    fn reload_usage(&mut self) {
        if self.usage.reload() {
            self.rebuild_grid();
            self.apply_file_options();
            if self.typing() {
                self.rank();
            }
        }
        // Settings can clear the run history too.
        if !self.history_saver.busy() {
            let history = RunHistory::load();
            if history != self.history {
                self.history = history;
                if self.mode == Mode::Run {
                    self.rank_lines(false);
                }
            }
        }
    }

    /// Settings switched file results on or off, or chose other folders.
    fn apply_file_options(&mut self) {
        let options = self.usage.search().clone();
        if options == self.file_options {
            return;
        }
        match (&self.file_index, options.files) {
            (_, false) => {
                self.file_index = None;
                self.file_hits.clear();
            }
            (None, true) => self.file_index = Some(FileIndex::start(options.folders.clone(), self.waker.as_fn())),
            (Some(index), true) => {
                if options.folders != self.file_options.folders {
                    index.set_folders(options.folders.clone());
                }
            }
        }
        self.file_options = options;
    }

    fn rank(&mut self) {
        if self.mode == Mode::Run {
            self.rank_lines(true);
            return;
        }
        let started = std::time::Instant::now();
        let names: Vec<&str> = self.apps.iter().map(|a| a.name.as_str()).collect();
        let aliases: Vec<String> = self.apps.iter().map(|a| a.alias().unwrap_or_default()).collect();
        let uses = |i: usize| self.usage.count(&self.apps[i].id);
        let own = |i: usize| self.apps[i].own;
        let hits = rank::rank_apps(&names, &aliases, &own, &uses, &self.query, MAX_RESULTS);
        // Files after the apps, in what room is left.
        let room = MAX_FILES.min(MAX_RESULTS.saturating_sub(hits.len() + 1));
        self.file_hits = match &self.file_index {
            Some(index) => {
                let snapshot = index.snapshot();
                self.file_seen = snapshot.generation;
                files::search(&snapshot, &self.query, room)
            }
            None => Vec::new(),
        };
        self.items = results::items(hits.into_iter().map(|h| h.index), self.file_hits.len(), self.query.trim().is_empty());
        self.result_sel = 0;
        self.reveal = true;
        let (apps, files) = (self.items.len(), self.file_hits.len());
        shellman_core::timing::mark_with("search ranked", || {
            format!("{} rows ({files} files) in {} us", apps, started.elapsed().as_micros())
        });
    }

    /// `rank` when the file index changed under the same query: the selection stays on the
    /// same row if it is still there.
    fn rank_keeping_selection(&mut self) {
        let was = self.items.get(self.result_sel).copied();
        let was_file = match was {
            Some(Item::File(i)) => self.file_hits.get(i).map(|h| h.path.clone()),
            _ => None,
        };
        self.rank();
        let again = self.items.iter().position(|&it| match (it, was, &was_file) {
            (Item::File(i), _, Some(path)) => self.file_hits.get(i).is_some_and(|h| &h.path == path),
            (it, Some(was), None) => it == was,
            _ => false,
        });
        self.result_sel = again.unwrap_or(0);
    }

    /// The run mode's rows for the line. `reset`: the selection goes back to the line (it was
    /// typed in); otherwise it stays where it was, as far as there are rows (completions came).
    fn rank_lines(&mut self, reset: bool) {
        let (asked, paths) = &self.completer.last;
        // Completions found for an earlier line still apply while they start with this one.
        let paths = if run::parse::path_split(&self.query).is_some() || asked == &self.query { paths.as_slice() } else { &[] };
        self.lines = run::rows(&self.query, &self.history.commands, paths);
        self.items = (0..self.lines.len()).map(Item::Line).collect();
        if reset {
            self.result_sel = 0;
            self.reveal = true;
        } else {
            self.result_sel = self.result_sel.min(self.items.len().saturating_sub(1));
        }
        if self.run_error.as_ref().is_some_and(|(text, _)| text.trim() != self.query.trim()) {
            self.run_error = None;
        }
    }

    fn typing(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// Whether rows are listed rather than the app grid: while typing, and always in run mode.
    fn listing(&self) -> bool {
        self.mode == Mode::Run || self.typing()
    }

    /// Back to a clean state and out of sight. The preview just ends.
    fn hide(&mut self, cx: &mut Context<Self>) {
        if self.preview {
            cx.quit();
            return;
        }
        if let Some(menu) = self.menu.take() {
            menu.close(cx);
        }
        self.menu_for = None;
        self.menu_file = None;
        self.menu_line = None;
        self.facts_rx = None;
        self.shared.mark_hidden();
        shellman_core::timing::mark("hidden");
        let hwnd = self.hwnd;
        surface::later(cx, move || summon::hide(hwnd));
        self.pointer = None;
        self.pressed = None;
        self.pressed_right = None;
        self.icons.cancel_pending();
        self.unclean = true;
        // The rest once it has faded away, unless it was summoned again meanwhile; parked once
        // that is drawn.
        motion::after_leave(cx, motion::PANEL, |this, cx| {
            if !this.shared.is_showing() {
                this.clear(cx);
                this.park_after_frame = true;
            }
        });
    }

    /// The search and the scroll back to their start.
    fn clear(&mut self, cx: &mut Context<Self>) {
        self.unclean = false;
        self.query.clear();
        self.field.update(cx, |f, cx| f.set_text("", cx));
        self.items.clear();
        self.lines.clear();
        self.file_hits.clear();
        self.run_error = None;
        self.result_sel = 0;
        self.results_scroll = 0.0;
        self.rebuild_grid();
        self.grid_scroll = 0.0;
        cx.notify();
    }

    /// Start what was chosen, and go away. `admin` (Ctrl+Shift, as in Windows' Start) starts it
    /// as administrator, behind the UAC prompt, which the worker waits for.
    fn activate(&mut self, item: Item, admin: bool, cx: &mut Context<Self>) {
        if self.preview {
            // The preview starts nothing and counts nothing.
            return;
        }
        match item {
            Item::App(i) => {
                let Some(app) = self.apps.get(i).cloned() else { return };
                self.usage.record(&app.id);
                std::thread::spawn(move || {
                    com_init();
                    if admin {
                        apps_index::launch_as_admin(&app);
                    } else {
                        apps_index::launch(&app);
                    }
                });
            }
            Item::File(i) => {
                let Some(hit) = self.file_hits.get(i).cloned() else { return };
                open_file(&hit, admin);
            }
            // The panel stays until the run says how it went: an error is shown in it.
            Item::Run => {
                let text = self.query.clone();
                self.start_run(text, admin);
                return;
            }
            Item::Line(i) => {
                let Some(line) = self.lines.get(i) else { return };
                let text = line.text.clone();
                self.start_run(text, admin);
                return;
            }
        }
        self.hide(cx);
    }

    /// Run a command on a worker; `take_run_result` hears how it went.
    fn start_run(&mut self, text: String, admin: bool) {
        if text.trim().is_empty() || self.running.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let wake = self.waker.clone();
        std::thread::spawn(move || {
            com_init();
            let result = run::launch::run(&text, admin);
            let _ = tx.send((text, result));
            wake.wake();
        });
        self.running = Some(rx);
    }

    /// Tab in run mode: the selected completion (or the first, from the line) goes into the box,
    /// so a path can be typed on from it.
    fn complete(&mut self, cx: &mut Context<Self>) {
        let pick = match self.lines.get(self.result_sel) {
            Some(line) if line.kind != Kind::Typed => Some(line.text.clone()),
            _ => self.lines.iter().find(|l| l.kind != Kind::Typed).map(|l| l.text.clone()),
        };
        if let Some(text) = pick {
            self.field.update(cx, |f, cx| f.set_text_caret_end(text, cx));
        }
    }

    /// Keyboard: arrows, Enter, Esc. Taken before the search box sees them, so the box does not
    /// move its caret on Up and Down. Other keys (and these with Ctrl) go on to the box.
    fn key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let m = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        let plain = !m.control && !m.platform;
        let typing = self.listing();
        if key == "escape" && plain {
            cx.stop_propagation();
            self.hide(cx);
            return;
        }
        if key == "tab" && plain && !m.shift && self.mode == Mode::Run {
            cx.stop_propagation();
            self.complete(cx);
            return;
        }
        // Ctrl+Shift+Enter starts as administrator; a plain Enter (Shift allowed) normally.
        let admin = key == "enter" && m.control && m.shift;
        let enter = admin || (key == "enter" && plain);
        let dir = match key {
            "up" if plain => Some(Dir::Up),
            "down" if plain => Some(Dir::Down),
            // While typing, left and right stay with the search box, to move its caret.
            "left" if plain && !typing => Some(Dir::Left),
            "right" if plain && !typing => Some(Dir::Right),
            _ => None,
        };
        if !enter && dir.is_none() {
            return;
        }
        cx.stop_propagation();
        if typing {
            if let Some(dir) = dir {
                let last = self.items.len().saturating_sub(1);
                self.result_sel = match dir {
                    Dir::Up => self.result_sel.saturating_sub(1),
                    _ => (self.result_sel + 1).min(last),
                };
                self.reveal = true;
            }
            if enter {
                if let Some(&item) = self.items.get(self.result_sel) {
                    self.activate(item, admin, cx);
                }
            }
        } else {
            if let Some(dir) = dir {
                self.grid_sel = self.grid.step(self.grid_sel, dir);
                self.reveal = true;
            }
            if enter {
                if let Some(i) = self.grid.app_at(self.grid_sel) {
                    self.activate(Item::App(i), admin, cx);
                }
            }
        }
        cx.notify();
    }

    /// Asks for a frame after `after` (a check that needs time to pass, never a repeating timer).
    fn wake_after(&self, after: Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// Notice a new showing, and hide when focus is lost after having had it.
    fn follow_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Summoned again while still fading away: it starts empty all the same, before it takes
        // in the mode it was summoned for.
        if self.unclean && self.shared.shown_count() != self.seen_shown {
            self.clear(cx);
        }
        self.follow_mode(cx);
        let shown = self.shared.shown_count();
        if shown != self.seen_shown {
            self.seen_shown = shown;
            self.had_focus = false;
            self.shown_at = Instant::now();
            // One wake-up to check that focus arrived.
            self.wake_after(FOCUS_RETRY + Duration::from_millis(10), cx);
            self.index.refresh_if_older(REFRESH_AFTER, self.waker.as_fn());
            // The look may have changed while out of sight (a high contrast theme, say).
            self.apply_look(cx);
        }
        if self.shared.take_hide_request() {
            self.hide(cx);
            return;
        }
        // Out of sight, but somehow shown: put it back out of sight (not while it fades away).
        if !self.shared.is_showing() && summon::is_visible(self.hwnd) && !motion::moving(self.hwnd) {
            let hwnd = self.hwnd;
            surface::later(cx, move || summon::park(hwnd));
        }
        // Out of sight, or on its way: nothing to follow.
        if !self.shared.is_showing() {
            return;
        }
        if self.preview {
            return;
        }
        // The menu is a window of its own and holds the focus while open: that is not the user
        // leaving. When it closes by a pick or Esc the focus comes back, a moment later.
        if self.menu.as_ref().is_some_and(Menu::is_open) {
            self.menu_seen = true;
            return;
        }
        if std::mem::take(&mut self.menu_seen) {
            self.quiet_until = Some(Instant::now() + FOCUS_GRACE);
            self.wake_after(FOCUS_GRACE + Duration::from_millis(10), cx);
        }
        let focused = window.is_window_active();
        if focused {
            self.had_focus = true;
            self.quiet_until = None;
        } else if self.quiet_until.is_some_and(|t| Instant::now() < t) {
            // Still on its way back.
        } else if self.had_focus && self.shown_at.elapsed() > FOCUS_GRACE {
            shellman_core::timing::mark("focus lost: hiding");
            self.hide(cx);
        } else if self.had_focus {
            // Focus flickered while the window was settling in: not a click elsewhere.
            self.had_focus = false;
            let hwnd = self.hwnd;
            surface::later(cx, move || summon::focus(hwnd));
        } else if self.shown_at.elapsed() > FOCUS_RETRY && self.shown_at.elapsed() < FOCUS_RETRY * 2 {
            let hwnd = self.hwnd;
            surface::later(cx, move || summon::focus(hwnd));
        }
    }

    /// The search pill and, under it, the island of results (or the app grid); a pill alone when
    /// there is nothing to list. The window stays one size, so what changes with the content is
    /// only these rectangles, and the glass and the content are laid out in the same frame.
    fn layout_for(&self, width: f32, height: f32) -> Layout {
        let left = ISLAND_MARGIN;
        let right = width - ISLAND_MARGIN;
        let pill = Rect { x: left, y: 0.0, w: (right - left).max(0.0), h: PILL_H };
        let top = PILL_H + GAP;
        let room = (height - top).max(0.0);
        let (pad_top, content) = if self.listing() {
            (RESULTS_PAD_TOP, results::ROW_H * self.items.len() as f32 + RESULTS_END)
        } else {
            (GRID_PAD_TOP, self.grid.height())
        };
        let want = if content > 0.0 { pad_top + content } else { 0.0 };
        let h = want.min(room);
        let list = (h > 0.0).then_some(Rect { x: left, y: top, w: pill.w, h });
        Layout { pill, list, pad_top, overflows: want > room }
    }

    /// What is at `at` in the list, by last frame's layout.
    fn hit_at(&self, at: Point<Pixels>) -> Option<Hit> {
        let inner = self.layout.inner()?;
        if !inner.contains(at) {
            return None;
        }
        let x = f32::from(at.x) - inner.x;
        if self.listing() {
            let y = f32::from(at.y) - inner.y + self.results_scroll;
            results::row_at(y, self.items.len()).map(Hit::Row)
        } else {
            let y = f32::from(at.y) - inner.y + self.grid_scroll;
            self.grid.cell_at(x, y, inner.w).map(|(pos, app)| Hit::Cell(pos, app))
        }
    }

    fn item_of(&self, hit: Hit) -> Option<Item> {
        match hit {
            Hit::Cell(_, app) => Some(Item::App(app)),
            Hit::Row(i) => self.items.get(i).copied(),
        }
    }

    /// Select what the pointer is on: what the keyboard acts on is what was last pointed at.
    fn select(&mut self, hit: Hit) {
        match hit {
            Hit::Cell(pos, _) => self.grid_sel = pos,
            Hit::Row(i) => self.result_sel = i,
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        // A press that lands on no island (the margins, the gap, the empty window below) is a
        // click away: the launcher closes, so the transparent part of the window never traps
        // clicks meant for the desktop.
        if event.button == MouseButton::Left && !self.layout.on_island(event.position) {
            self.hide(cx);
            return;
        }
        let hit = self.hit_at(event.position);
        match event.button {
            MouseButton::Left => self.pressed = hit,
            MouseButton::Right => self.pressed_right = hit,
            _ => {}
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let hit = self.hit_at(event.position);
        match event.button {
            MouseButton::Left => {
                if let Some(hit) = hit.filter(|h| self.pressed.take() == Some(*h)) {
                    if let Some(item) = self.item_of(hit) {
                        // Ctrl+Shift+click, like Ctrl+Shift+Enter.
                        let admin = event.modifiers.control && event.modifiers.shift;
                        self.activate(item, admin, cx);
                    }
                }
            }
            MouseButton::Right => {
                // A right-clicked row is selected, so the menu is seen to be its.
                if let Some(hit) = hit.filter(|h| self.pressed_right.take() == Some(*h)) {
                    if let Some(item) = self.item_of(hit) {
                        self.select(hit);
                        self.open_menu(item, event.position, window, cx);
                    }
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.pointer = Some(event.position);
        if let Some(hit) = self.hit_at(event.position) {
            self.select(hit);
        }
        cx.notify();
    }

    fn scroll_wheel(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(inner) = self.layout.inner().filter(|_| self.layout.overflows) else { return };
        if !self.layout.list.is_some_and(|l| l.contains(event.position)) {
            return;
        }
        let dy = f32::from(event.delta.pixel_delta(px(14.0)).y);
        let content = self.content_height();
        let max = (content - inner.h).max(0.0);
        let scroll = if self.listing() { &mut self.results_scroll } else { &mut self.grid_scroll };
        *scroll = (*scroll - dy).clamp(0.0, max);
        cx.stop_propagation();
        cx.notify();
    }

    /// The list's full height, as it scrolls.
    fn content_height(&self) -> f32 {
        if self.listing() {
            results::height(self.items.len())
        } else {
            self.grid.height()
        }
    }

    /// Open the menu for a right-clicked row, at the pointer (`at`, in the window's logical px).
    fn open_menu(&mut self, item: Item, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.menu_for = Some(item);
        self.menu_file = None;
        self.menu_line = None;
        self.facts = None;
        self.facts_rx = None;
        let entries = match item {
            Item::Run => menu::run_entries(),
            Item::Line(i) => {
                let Some(line) = self.lines.get(i) else { return };
                self.menu_line = Some(line.text.clone());
                menu::run_entries()
            }
            Item::File(i) => {
                let Some(hit) = self.file_hits.get(i).cloned() else { return };
                let entries = menu::file_entries(&hit.path, hit.folder);
                self.menu_file = Some(hit);
                entries
            }
            Item::App(i) => {
                let Some(app) = self.apps.get(i).cloned() else { return };
                let (tx, rx) = channel();
                let wake = self.waker.clone();
                std::thread::spawn(move || {
                    com_init();
                    let _ = tx.send(menu::facts(&app));
                    wake.wake();
                });
                self.facts_rx = Some(rx);
                menu::app_entries(None)
            }
        };
        let this = cx.entity().downgrade();
        let anchor = Anchor::in_window(window, f32::from(at.x), f32::from(at.y));
        self.menu = Some(popup::open(cx, anchor, entries, move |pick, cx| {
            let _ = this.update(cx, |launcher, cx| launcher.picked(pick, cx));
        }));
    }

    /// Do what was picked in the menu.
    fn picked(&mut self, pick: Pick, cx: &mut Context<Self>) {
        let Some(item) = self.menu_for.take() else { return };
        // A file or a run-mode line: what it was when the menu opened, whatever the rows are now.
        if let Some(hit) = self.menu_file.take() {
            self.picked_file(pick, hit, cx);
            cx.notify();
            return;
        }
        if let Some(text) = self.menu_line.take() {
            if matches!(pick, Pick::Open | Pick::Admin) && !self.preview {
                self.start_run(text, pick == Pick::Admin);
            }
            cx.notify();
            return;
        }
        let facts = self.facts.take().unwrap_or_default();
        match pick {
            Pick::Open => self.activate(item, false, cx),
            Pick::Admin => self.activate(item, true, cx),
            // The launcher stays: the dock shows what happened.
            Pick::Pin | Pick::Unpin => {
                if let Some(pin) = facts.pin.filter(|_| !self.preview) {
                    std::thread::spawn(move || menu::set_pinned(&pin, pick == Pick::Pin));
                }
            }
            Pick::Location => {
                if let Some(path) = facts.location.filter(|_| !self.preview) {
                    shellman_core::sibling::start_with("files", &["--select", &path.to_string_lossy()]);
                }
                self.hide(cx);
            }
            Pick::CopyPath => {}
        }
        cx.notify();
    }

    /// Do what was picked in a file's menu.
    fn picked_file(&mut self, pick: Pick, hit: files::Hit, cx: &mut Context<Self>) {
        match pick {
            Pick::Open | Pick::Admin => {
                if !self.preview {
                    open_file(&hit, pick == Pick::Admin);
                    self.hide(cx);
                }
            }
            Pick::Location => {
                if !self.preview {
                    shellman_core::sibling::start_with("files", &["--select", &hit.path.to_string_lossy()]);
                    self.hide(cx);
                }
            }
            // The launcher stays: the path is on the clipboard to paste somewhere else.
            Pick::CopyPath => cx.write_to_clipboard(gpui::ClipboardItem::new_string(hit.path.to_string_lossy().into_owned())),
            Pick::Pin | Pick::Unpin => {}
        }
    }

    /// The search field inside the pill: a glyph, the text at 20 px, and an "esc" chip once
    /// something is typed. No frame and no line beneath; the pill is the field.
    fn search_box(&mut self, pill: Rect, window: &mut Window) -> AnyElement {
        let p = self.palette;
        let chip_w = if self.typing() { 48.0 } else { 0.0 };
        let (icon, placeholder) = match self.mode {
            Mode::Apps => (glyph::SEARCH, PLACEHOLDER),
            Mode::Run => (glyph::APP, RUN_PLACEHOLDER),
        };
        let glyph = div()
            .absolute()
            .left(px(PILL_PAD))
            .top_0()
            .w(px(18.0))
            .h(px(PILL_H))
            .flex()
            .items_center()
            .justify_center()
            .font_family("Segoe Fluent Icons")
            .text_size(px(18.0))
            .text_color(p.muted)
            .child(icon.to_string());
        let edit = Rect {
            x: PILL_PAD + 32.0,
            y: 0.0,
            w: (pill.w - 2.0 * PILL_PAD - 32.0 - chip_w).max(1.0),
            h: PILL_H,
        };
        let field = div()
            .absolute()
            .left(px(edit.x))
            .top_0()
            .w(px(edit.w))
            .h(px(PILL_H))
            .child(self.field.clone());
        let mut text_item = AccessItem::new(
            id_of("query"),
            [pill.x + edit.x, pill.y, edit.w, PILL_H],
            Role::TextInput,
            placeholder,
        )
        .focused(window.is_window_active());
        text_item.text = Some(self.query.clone());
        self.access.item(text_item);
        let mut el = div()
            .absolute()
            .left(px(pill.x))
            .top(px(pill.y))
            .w(px(pill.w))
            .h(px(pill.h))
            .child(glyph)
            .child(field);
        if self.typing() {
            // A key cap in the field wash (as it shows over the glass); outlined in high
            // contrast, which has no faint fills.
            let mut chip = div()
                .absolute()
                .left(px(pill.w - PILL_PAD - 34.0))
                .top(px((PILL_H - 22.0) / 2.0))
                .w(px(34.0))
                .h(px(22.0))
                .rounded(px(shape::BADGE))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.0))
                .text_color(p.muted)
                .child("esc");
            chip = if p.high_contrast {
                chip.border_1().border_color(p.muted)
            } else {
                chip.bg(crate::icon::soft(&p))
            };
            el = el.child(chip);
        }
        el.into_any_element()
    }

    /// The grid or the result list, inside `inner`, scrolled and faded.
    fn content(&mut self, inner: Rect, overflows: bool, window: &mut Window) -> Vec<AnyElement> {
        let scale = window.scale_factor();
        // Rows only fade into the island's edge when there are more than fit.
        let fade = if overflows {
            Fade { edge: inner.h - 4.0, step: 1.0 / scale.max(0.5) }
        } else {
            Fade::none()
        };
        let look = Look::new(self.palette, scale, accent());
        let hovered = self.pointer.filter(|_| window.is_window_hovered()).and_then(|at| self.hit_at(at));
        let content = self.content_height();
        let max = (content - inner.h).max(0.0);
        if self.listing() {
            if std::mem::take(&mut self.reveal) {
                let top = self.result_sel as f32 * results::ROW_H;
                self.results_scroll = reveal(self.results_scroll, top, results::ROW_H, inner.h);
            }
            self.results_scroll = self.results_scroll.clamp(0.0, max);
            let view = results::View {
                origin: (inner.x, inner.y),
                width: inner.w,
                height: inner.h,
                scroll: self.results_scroll,
                query: &self.query,
                selected: self.result_sel,
                hovered: hovered.and_then(|h| if let Hit::Row(i) = h { Some(i) } else { None }),
                admin: window.modifiers().control && window.modifiers().shift,
                fade,
            };
            let src = results::Sources {
                apps: &self.apps,
                files: &self.file_hits,
                lines: &self.lines,
                error: self.run_error.as_ref().map(|(_, why)| why.as_str()),
                home: &self.home,
            };
            results::show(&self.items, &src, &view, &mut self.icons, &look, &mut self.access)
        } else {
            if std::mem::take(&mut self.reveal) {
                let [_, top, _, h] = self.grid.cell_rect(self.grid_sel, inner.w);
                self.grid_scroll = reveal(self.grid_scroll, top, h, inner.h);
            }
            self.grid_scroll = self.grid_scroll.clamp(0.0, max);
            let view = grid::View {
                origin: (inner.x, inner.y),
                width: inner.w,
                height: inner.h,
                scroll: self.grid_scroll,
                selected: self.grid_sel,
                hovered: hovered.and_then(|h| if let Hit::Cell(pos, _) = h { Some(pos) } else { None }),
                fade,
            };
            grid::show(&self.grid, &self.apps, &view, &mut self.icons, &look, &mut self.labels, &mut self.access, window)
        }
    }
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Out of sight and emptied: parked once this frame is drawn, unless summoned meanwhile.
        if std::mem::take(&mut self.park_after_frame) && !self.shared.is_showing() {
            let (hwnd, shared) = (self.hwnd, self.shared.clone());
            surface::later(cx, move || {
                if !shared.is_showing() {
                    summon::park(hwnd);
                }
            });
        }
        // Icons that arrived since the last frame are drawn in this one.
        self.icons.poll();
        let apps = self.index.apps();
        if !Arc::ptr_eq(&apps, &self.apps) {
            self.apps = apps;
            self.labels.clear();
            self.rebuild_grid();
            if self.typing() {
                self.rank();
            }
        }
        self.follow_window(window, cx);
        let scale = window.scale_factor();
        let size = window.viewport_size();
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        // Hidden: draw nothing, and no glass.
        if !self.shared.is_showing() {
            if let Some(panel) = &self.panel {
                panel.set_islands(&[], scale);
            }
            self.access.publish((width, height), scale);
            return div().id("launcher").size_full();
        }
        // The search box owns the keyboard whenever the launcher is showing.
        let focus = self.field.focus_handle(cx);
        if !focus.is_focused(window) {
            window.focus(&focus, cx);
        }
        // Opening speed (SHELLMAN_TIMING=1): a showing with the apps listed.
        if !self.apps.is_empty() {
            content_timing(self.shared.shown_count());
        }

        let p = self.palette;
        let layout = self.layout_for(width, height);
        self.layout = layout;
        let mut islands = vec![Island::pill_at(layout.pill.ltwh())];
        if let Some(list) = layout.list {
            islands.push(Island::at(list.ltwh(), ISLAND_RADIUS));
        }
        // After the theme may have changed; both are free when nothing changed.
        if let Some(panel) = &self.panel {
            panel.set_style(glass_style(summon::RADIUS));
            panel.set_islands(&islands, scale);
            self.glass = panel.composed();
        }

        let mut root = div()
            .id("launcher")
            .size_full()
            .relative()
            .font_family(FONT)
            .text_color(p.text)
            .capture_key_down(cx.listener(Self::key))
            .on_modifiers_changed(cx.listener(|_, _: &ModifiersChangedEvent, _, cx| cx.notify()))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::mouse_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_scroll(cx.listener(Self::scroll_wheel))
            .on_hover(cx.listener(|_, _: &bool, _, cx| cx.notify()));

        // Without composed glass the islands paint their own solid fills, under all this.
        if !self.glass {
            let solid = shellman_gpui::theme::to_rgba(glass_style(ISLAND_RADIUS).solid);
            for (rect, radius) in std::iter::once((layout.pill, PILL_H / 2.0))
                .chain(layout.list.map(|l| (l, ISLAND_RADIUS)))
            {
                root = root.child(
                    div()
                        .absolute()
                        .left(px(rect.x))
                        .top(px(rect.y))
                        .w(px(rect.w))
                        .h(px(rect.h))
                        .rounded(px(radius))
                        .bg(solid)
                        .border_1()
                        .border_color(p.border),
                );
            }
        }

        // The window itself fades and rises into place, glass and all (`motion`).
        let mut content = div().absolute().left_0().top_0().size_full();
        content = content.child(self.search_box(layout.pill, window));
        if let Some(inner) = layout.inner() {
            let items = self.content(inner, layout.overflows, window);
            content = content.child(
                div()
                    .absolute()
                    .left(px(inner.x))
                    .top(px(inner.y))
                    .w(px(inner.w))
                    .h(px(inner.h))
                    .overflow_hidden()
                    .children(items),
            );
        }
        self.access.publish((width, height), scale);
        root.child(content)
    }
}

/// How far to scroll so the box from `top`, `h` tall, is in a view `view` tall now at `scroll`:
/// as little as will do.
fn reveal(scroll: f32, top: f32, h: f32, view: f32) -> f32 {
    if top < scroll {
        top
    } else if top + h > scroll + view {
        (top + h - view).max(0.0)
    } else {
        scroll
    }
}

/// The accent shellman's own icons are drawn in.
fn accent() -> [u8; 3] {
    let c = shellman_ui::theme::colors().accent;
    [c.r(), c.g(), c.b()]
}

/// Logs the first frame with content of each showing, when timing is on.
fn content_timing(generation: u32) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static LOGGED: AtomicU32 = AtomicU32::new(0);
    if !shellman_core::timing::enabled() || LOGGED.swap(generation, Ordering::Relaxed) == generation {
        return;
    }
    shellman_core::timing::mark_with("content frame built", || "launcher".to_owned());
    shellman_core::timing::mark_presented("launcher");
}

/// Open a file with its default app (a folder in Files), or as administrator, behind the UAC
/// prompt, which a worker waits for.
fn open_file(hit: &files::Hit, admin: bool) {
    let path = hit.path.clone();
    if hit.folder {
        if !shellman_core::sibling::start_with("files", &[&path.to_string_lossy()]) {
            shellman_core::fsops::open(&path);
        }
    } else if admin {
        std::thread::spawn(move || {
            com_init();
            apps_index::admin::launch(&path.to_string_lossy());
        });
    } else {
        shellman_core::fsops::open(&path);
    }
}

/// Shell launches want COM on the thread that makes them.
fn com_init() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reveal_scrolls_as_little_as_will_do() {
        // Already in view: stays.
        assert_eq!(reveal(0.0, 100.0, 50.0, 400.0), 0.0);
        // Below: its bottom comes to the view's bottom.
        assert_eq!(reveal(0.0, 500.0, 50.0, 400.0), 150.0);
        // Above: its top comes to the view's top.
        assert_eq!(reveal(300.0, 100.0, 50.0, 400.0), 100.0);
    }
}
