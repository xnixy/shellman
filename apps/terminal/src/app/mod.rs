//! The terminal window in GPUI: header tab strip (`strip.rs`), body panes (`splits.rs`), native
//! GPUI grid painter (`render/gpui_paint.rs`), floating Find popover (`find.rs`), keyboard &
//! Win32 input (`input.rs`, `win32_input.rs`), and pointer protocols (`pointer.rs`).

mod find;
mod input;
mod menu;
mod pointer;
mod script;
mod strip;
mod view;
pub mod win32_input;

use crate::cli::Launch;
use crate::config::Config;
use crate::defterm::server::Arrived;
use crate::geom::{pos2, vec2, Rect};
use crate::instance;
use crate::profiles::{self, Profile};
use crate::pty::Pty;
use crate::render::gpui_paint::{self, PaintCache};
use crate::render::{Frame, Renderer};
use crate::session::{Session, Size, Start};
use crate::splits::{self, Axis, Dir, Panes};
use crate::stats::Stats;
use crate::tabs::Tabs;
use gpui::{
    canvas, deferred, div, px, App, AppContext, Bounds, Context, DispatchPhase, Entity, FocusHandle,
    Focusable, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Render, ScrollEvent, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use shellman_gpui::{init_theme, Appearance, Palette, TextField};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The header tab strip height in logical pixels.
pub const TABS_H: f32 = shellman_gpui::titlebar::TITLEBAR_H;
/// Space between the header's left edge and tabs.
pub const TABS_GAP: f32 = 8.0;
/// Space between the body's edge and a box around a pane, once there are several panes.
const MARGIN: f32 = 8.0;
/// How far find sits in from the body's top and right edges.
const FIND_GAP: f32 = 12.0;
/// A pane's box radius when there are several panes.
const PANE_RADIUS: f32 = 10.0;
/// Space between a pane's edge and the grid.
const PADDING: f32 = 14.0;

/// One shell in a tab.
pub struct Pane {
    id: u64,
    session: Session,
    /// Stays open after its program exits (`--hold`); `held` once that was said in it.
    hold: bool,
    held: bool,
    /// The WSL distribution it runs (a profile's).
    distro: Option<String>,
}

/// A tab: its panes, split as the user split them. Its title is its focused pane's.
pub struct Tab {
    id: u64,
    panes: Panes<Pane>,
}

impl Tab {
    /// The focused pane: where typing goes, what the title and find are about.
    pub fn pane(&self) -> &Pane {
        self.panes.focused()
    }
}

/// A renderer and the snapshot it last drew; slot `i` draws the shown tab's pane `i`.
struct Slot {
    renderer: Renderer,
    frame: Rc<RefCell<Frame>>,
    cache: Rc<RefCell<PaintCache>>,
    /// What its last snapshot was taken with (pane and look); None draws afresh.
    drawn: Option<view::Drawn>,
}

impl Slot {
    fn new(renderer: Renderer) -> Self {
        Self {
            renderer,
            frame: Rc::new(RefCell::new(Frame {
                cols: 0,
                rows: 0,
                cells: Vec::new(),
                cursor: None,
                blinking: false,
                clusters: Default::default(),
            })),
            cache: Rc::new(RefCell::new(PaintCache::default())),
            drawn: None,
        }
    }
}

/// Where a shown pane was laid out last frame.
#[derive(Clone, Copy)]
struct Placed {
    /// The pane's whole rectangle: where the pointer is the terminal's.
    pane: Rect,
    grid: Rect,
}

pub struct TerminalApp {
    tabs: Tabs<Tab>,
    next_id: u64,
    profiles: Vec<Profile>,
    config: Config,
    /// The grid font's size in points, as zoomed.
    font_pt: f32,
    /// Renderers for the shown panes (at least one).
    slots: Vec<Slot>,
    look: Appearance,
    /// Shared dirty signal set by PTY threads and inbox watcher.
    dirty: Arc<AtomicBool>,
    /// Wakes the tick loop; every tab's PTY thread holds one.
    wake: Arc<dyn Fn() + Send + Sync>,
    view: view::View,
    pointer: pointer::Pointer,
    strip: strip::StripState,
    /// Where the focused pane's grid was drawn last frame, in logical points.
    grid: Rect,
    /// Latest body rectangle in logical points.
    body_rect: Rect,
    /// Find popover rectangle when open, in logical points.
    find_rect: Option<Rect>,
    /// The shown tab's panes as laid out last frame, and the dividers between them.
    placed: Vec<Placed>,
    pane_layout: splits::Layout,
    /// The divider being dragged (its split's path).
    dragging: Option<Vec<bool>>,
    /// Whether the window had focus last frame.
    focused: bool,
    /// Whether Chrome/Tabs hold focus (toggled by Ctrl+F6).
    chrome_focus: bool,
    /// The window's title as last set (the shown tab's).
    window_title: String,
    /// Wakes when Settings saves appearance or terminal config.
    look_watch: shellman_core::watch::Watcher,
    /// Launches another start of the terminal handed to this window (`instance`).
    inbox: instance::Inbox,
    stats: Stats,
    /// Keys read from the window procedure for a console in win32-input-mode.
    win32_keys: Option<Arc<win32_input::Gate>>,
    /// Find in the scrollback.
    find: find::Find,
    /// Steps of `SHELLMAN_TERMINAL_SCRIPT` not yet run.
    script: std::collections::VecDeque<script::Step>,
    /// Start minimized (`Arrived::minimized`).
    start_minimized: bool,
    /// Activated window request (e.g. a second launch opened a tab).
    bring_to_front: bool,
    /// Request to close the window (last tab exited or closed).
    pub(super) should_close: bool,
    /// Next script step timer.
    next_script_at: Option<Instant>,
}

impl TerminalApp {
    /// `launch`: what the first tab runs, and where; or `handoff`, a console Windows handed over.
    pub fn new(
        ppp: f32,
        look: Appearance,
        hwnd: Option<isize>,
        launch: Launch,
        handoff: Option<Arrived>,
    ) -> Result<Self, String> {
        let config = if handoff.is_some() {
            Config::read()
        } else {
            Config::load()
        };
        let detecting = shellman_core::timing::span("terminal: profiles detect");
        let profiles = profiles::build(&profiles::detect());
        drop(detecting);
        let font_pt = config.font_size;
        let rendering = shellman_core::timing::span("terminal: renderer (font metrics)");
        let renderer = Renderer::new(view::font_px(font_pt, ppp), &config.font_family)?;
        drop(rendering);

        let dirty = Arc::new(AtomicBool::new(true));
        let wake_dirty = dirty.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            wake_dirty.store(true, Ordering::Release);
        });

        let look_watch = shellman_core::watch::Watcher::headless_quick();
        if let Some(dir) =
            shellman_ui::appearance::file().and_then(|f| f.parent().map(|p| p.to_path_buf()))
        {
            look_watch.set_dirs(vec![dir]);
        }

        let start_minimized = handoff.as_ref().is_some_and(Arrived::minimized);
        let cell = cell_size(&renderer);
        let starting = shellman_core::timing::span("terminal: shell started");
        let (first, distro) = match handoff {
            Some(arrived) => (
                attach(arrived, cell, &config, wake.clone())
                    .map_err(|e| format!("could not show the console: {e}"))?,
                None,
            ),
            None => {
                let (command, dir, distro) = plan(&profiles, &config, &launch, None);
                (
                    spawn(&command, Some(dir), cell, &config, wake.clone())
                        .map_err(|e| format!("could not start {command}: {e}"))?,
                    distro,
                )
            }
        };
        drop(starting);
        let inbox = instance::listen(wake.clone());
        let has_script = std::env::var("SHELLMAN_TERMINAL_SCRIPT").is_ok();
        Ok(Self {
            tabs: Tabs::new(Tab {
                id: 0,
                panes: Panes::new(Pane {
                    id: 1,
                    session: first,
                    hold: launch.hold && launch.command.is_some(),
                    held: false,
                    distro,
                }),
            }),
            next_id: 2,
            profiles,
            font_pt,
            slots: vec![Slot::new(renderer)],
            look,
            dirty,
            wake,
            view: view::View::new(),
            pointer: pointer::Pointer::default(),
            strip: strip::StripState::default(),
            grid: Rect::NOTHING,
            body_rect: Rect::NOTHING,
            find_rect: None,
            placed: Vec::new(),
            pane_layout: splits::Layout::default(),
            dragging: None,
            focused: true,
            chrome_focus: false,
            window_title: String::new(),
            look_watch,
            inbox,
            stats: Stats::from_env(),
            config,
            win32_keys: hwnd.map(win32_input::install),
            find: find::Find::default(),
            script: std::env::var("SHELLMAN_TERMINAL_SCRIPT")
                .map(|s| script::parse(&s).into())
                .unwrap_or_default(),
            start_minimized,
            bring_to_front: false,
            should_close: false,
            next_script_at: has_script.then(Instant::now),
        })
    }

    fn new_tab(&mut self, profile: Option<usize>) {
        let (command, dir, distro) = self.launch_for(profile);
        self.open_tab(&command, dir, false, distro);
    }

    fn launch_for(&self, profile: Option<usize>) -> (String, PathBuf, Option<String>) {
        let p = match profile.and_then(|i| self.profiles.get(i)) {
            Some(p) => p,
            None => profiles::pick(&self.profiles, &self.config.default_profile),
        };
        let shown = self.tabs.current().pane();
        let cwd = shown.session.cwd();
        let dir = match &cwd {
            Some(path) => profiles::Dir::Reported {
                path,
                distro: shown.distro.as_deref(),
            },
            None => profiles::Dir::None,
        };
        let (command, dir) = p.launch(dir, &home());
        (command, dir, p.distro().map(str::to_owned))
    }

    fn start_pane(
        &mut self,
        command: &str,
        dir: PathBuf,
        hold: bool,
        distro: Option<String>,
    ) -> Option<Pane> {
        match spawn(
            command,
            Some(dir),
            cell_size(&self.slots[0].renderer),
            &self.config,
            self.wake.clone(),
        ) {
            Ok(session) => {
                let id = self.next_id;
                self.next_id += 1;
                Some(Pane {
                    id,
                    session,
                    hold,
                    held: false,
                    distro,
                })
            }
            Err(e) => {
                eprintln!("terminal: could not start {command}: {e}");
                None
            }
        }
    }

    fn open_tab(&mut self, command: &str, dir: PathBuf, hold: bool, distro: Option<String>) {
        if let Some(pane) = self.start_pane(command, dir, hold, distro) {
            let id = self.next_id;
            self.next_id += 1;
            self.leave_tab();
            self.tabs.open(Tab {
                id,
                panes: Panes::new(pane),
            });
            self.enter_tab();
        }
    }

    fn split(&mut self, axis: Option<Axis>) {
        let focus = self.tabs.current().panes.focus();
        let Some(&rect) = self.pane_layout.panes.get(focus) else {
            return;
        };
        let axis = axis.unwrap_or_else(|| Panes::<Pane>::auto_axis(rect));
        if !Panes::<Pane>::can_split(rect, axis) {
            return;
        }
        let (command, dir, distro) = self.launch_for(None);
        let Some(pane) = self.start_pane(&command, dir, false, distro) else {
            return;
        };
        pane.session.set_shown(true);
        self.focus_report(false);
        self.tabs.current_mut().panes.split(axis, pane);
        self.focus_changed();
    }

    fn close_pane(&mut self) {
        if self.tabs.current().panes.len() == 1 {
            self.close_tab(self.tabs.active());
            return;
        }
        let tab = self.tabs.current_mut();
        let focus = tab.panes.focus();
        drop(tab.panes.close(focus));
        self.focus_changed();
    }

    fn focus_pane(&mut self, i: usize) {
        if i != self.tabs.current().panes.focus() && i < self.tabs.current().panes.len() {
            self.focus_report(false);
            self.tabs.current_mut().panes.set_focus(i);
            self.focus_changed();
        }
    }

    fn focus_towards(&mut self, d: Dir) {
        if let Some(i) =
            splits::neighbour(&self.pane_layout.panes, self.tabs.current().panes.focus(), d)
        {
            self.focus_pane(i);
        }
    }

    fn nudge_pane(&mut self, d: Dir) {
        let layout = self.pane_layout.clone();
        self.tabs.current_mut().panes.nudge(&layout, d, 24.0);
    }

    fn toggle_chrome_focus(&mut self) {
        self.chrome_focus = !self.chrome_focus;
    }

    fn focus_report(&self, gained: bool) {
        let s = &self.tabs.current().pane().session;
        if self.focused && s.mode().contains(alacritty_terminal::term::TermMode::FOCUS_IN_OUT) {
            s.report(crate::mouse::focus(gained));
        }
    }

    fn focus_changed(&mut self) {
        self.focus_report(true);
        self.pointer.reset();
        self.view.hover = crate::snapshot::Hover::None;
        self.view.restart_blink();
    }

    fn take_handed_over(&mut self) -> bool {
        let launches: Vec<Launch> = std::mem::take(&mut *self.inbox.lock().unwrap());
        if launches.is_empty() {
            return false;
        }
        for launch in launches {
            let shown = self.tabs.current().pane();
            let cwd = shown.session.cwd().map(|c| (c, shown.distro.clone()));
            let (command, dir, distro) = plan(&self.profiles, &self.config, &launch, cwd);
            self.open_tab(&command, dir, launch.hold && launch.command.is_some(), distro);
        }
        self.bring_to_front = true;
        true
    }

    pub(super) fn close_tab(&mut self, i: usize) {
        if self.tabs.len() == 1 {
            self.should_close = true;
            return;
        }
        let shown = i == self.tabs.active();
        if shown {
            self.leave_tab();
        }
        drop(self.tabs.close(i));
        if shown {
            self.enter_tab();
        }
    }

    pub(super) fn select_tab(&mut self, i: usize) {
        if i != self.tabs.active() && i < self.tabs.len() {
            self.leave_tab();
            self.tabs.select(i);
            self.enter_tab();
        }
    }

    fn leave_tab(&mut self) {
        for p in self.tabs.current().panes.iter() {
            p.session.set_shown(false);
        }
        self.focus_report(false);
        self.pointer.reset();
    }

    fn enter_tab(&mut self) {
        for p in self.tabs.current().panes.iter() {
            p.session.set_shown(true);
        }
        self.focus_report(true);
        self.view.restart_blink();
    }

    fn track_system(&mut self, palette: &mut Palette) -> bool {
        if self.look_watch.poll().is_empty() {
            // Windows' light or dark mode or accent, when the look follows them.
            if !shellman_gpui::follow_system(&self.look) {
                return false;
            }
        } else {
            self.look = init_theme();
        }
        *palette = Palette::current();
        self.reload_config();
        self.slots.iter_mut().for_each(|s| {
            s.drawn = None;
            s.cache.borrow_mut().invalidate();
        });
        self.mark_shown_dirty();
        true
    }

    fn gate_keys(&self, find_focused: bool) {
        if let Some(gate) = &self.win32_keys {
            let s = &self.tabs.current().pane().session;
            let active = s.win32_input()
                && !self.strip.menu_open
                && !find_focused
                && !self.chrome_focus;
            gate.set(
                active,
                active && s.with_term(crate::select::has),
                self.tabs.current().panes.len() > 1,
            );
        }
    }

    fn reload_config(&mut self) {
        let Some(new) = Config::try_read() else {
            return;
        };
        if new == self.config {
            return;
        }
        let old = std::mem::replace(&mut self.config, new);
        if old.font_family != self.config.font_family {
            for slot in &mut self.slots {
                if let Err(e) = slot.renderer.set_family(&self.config.font_family) {
                    eprintln!("terminal: {e}");
                }
                slot.cache.borrow_mut().invalidate();
            }
            self.mark_shown_dirty();
        }
        if old.font_size != self.config.font_size {
            self.font_pt = self.config.font_size;
            self.mark_shown_dirty();
        }
        if old.color_scheme != self.config.color_scheme {
            self.slots.iter_mut().for_each(|s| s.drawn = None);
            self.mark_shown_dirty();
        }
        if old.scrollback != self.config.scrollback {
            for p in self.tabs.iter().flat_map(|t| t.panes.iter()) {
                p.session.set_scrollback(self.config.scrollback);
            }
        }
    }

    fn mark_shown_dirty(&self) {
        for p in self.tabs.current().panes.iter() {
            p.session.mark_dirty();
        }
    }

    fn reap(&mut self) -> bool {
        let gone = |p: &Pane| p.session.exited() && !p.hold;
        if !self
            .tabs
            .iter()
            .flat_map(|t| t.panes.iter())
            .any(|p| p.session.exited() && !p.held)
        {
            return true;
        }
        for t in self.tabs.iter_mut() {
            for p in t
                .panes
                .iter_mut()
                .filter(|p| p.hold && !p.held && p.session.exited())
            {
                p.held = true;
                let code = p
                    .session
                    .exit_code()
                    .map_or_else(|| "?".to_owned(), |c| c.to_string());
                p.session.print(&format!(
                    "\r\n\x1b[0m[process exited with code {code}; Ctrl+Shift+W closes it]"
                ));
            }
        }
        let shown = self.tabs.current().pane().id;
        for t in self.tabs.iter_mut() {
            t.panes.retain(|p| !gone(p));
        }
        let left = self
            .tabs
            .retain(|t| !(t.panes.len() == 1 && gone(t.pane())));
        if !left {
            self.should_close = true;
            return false;
        }
        if self.tabs.current().pane().id != shown {
            self.enter_tab();
        }
        true
    }

    fn track_focus(&mut self, focused: bool) -> bool {
        if focused == self.focused {
            return false;
        }
        self.focused = focused;
        let s = &self.tabs.current().pane().session;
        if s.mode()
            .contains(alacritty_terminal::term::TermMode::FOCUS_IN_OUT)
        {
            s.report(crate::mouse::focus(focused));
        }
        self.view.restart_blink();
        true
    }

    fn track_tabs(&mut self, cx: &mut Context<TerminalView>) -> (Option<String>, bool) {
        for p in self.tabs.iter().flat_map(|t| t.panes.iter()) {
            if let Some(text) = p.session.take_copy() {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            }
        }
        let s = &self.tabs.current().pane().session;
        let _bell = s.take_bell() && !self.focused;
        let title = s.title();
        let new_title = if title != self.window_title {
            self.window_title = title.clone();
            Some(format!("{title} - Terminal"))
        } else {
            None
        };
        (new_title, false)
    }

    fn ensure_slots(&mut self, n: usize) {
        while self.slots.len() < n {
            match Renderer::new(self.slots[0].renderer.px(), &self.config.font_family) {
                Ok(r) => self.slots.push(Slot::new(r)),
                Err(e) => {
                    eprintln!("terminal: {e}");
                    return;
                }
            }
        }
    }

    fn layout_panes(&mut self, viewport: (f32, f32), ppp: f32) {
        let px_size = view::font_px(self.font_pt, ppp);
        for slot in &mut self.slots {
            if let Err(e) = slot.renderer.set_px(px_size) {
                eprintln!("terminal: {e}");
            }
        }
        let body = Rect::from_min_max(pos2(0.0, TABS_H), pos2(viewport.0, viewport.1));
        self.body_rect = body;
        let several = self.tabs.current().panes.len() > 1;
        let room = if several { body.shrink(MARGIN) } else { body };
        self.pane_layout = self.tabs.current().panes.layout(room);
        let n = self.pane_layout.panes.len();
        self.ensure_slots(n);
        self.placed.clear();
        for i in 0..n {
            let pane = self.pane_layout.panes[i];
            let grid = self.fit(i, pane.shrink(PADDING), ppp);
            self.placed.push(Placed { pane, grid });
        }
        let focus = self.tabs.current().panes.focus();
        if let Some(p) = self.placed.get(focus) {
            self.grid = p.grid;
        }
        // The last paint's time and shaping, which only the paint knew.
        let painted = self.slots.iter().fold((Duration::ZERO, 0), |(d, n), s| {
            let c = s.cache.borrow();
            (d + c.painted, n + c.shaped)
        });
        let started = Instant::now();
        let mut rows = 0;
        for i in 0..n.min(self.slots.len()) {
            rows += self.redraw_if_changed(i);
        }
        self.stats.frame(Some(painted), started.elapsed(), rows);
    }

    fn step_find(&mut self, changed: bool, go: Option<bool>) -> bool {
        let pane = self.tabs.current().pane();
        let (id, seq) = (pane.id, pane.session.output_seq());
        let generation = self.find.generation;
        let find = &mut self.find;
        let more = pane.session.with_term_quiet(|t| {
            let more = find.step(t, id, seq, changed);
            if let Some(up) = go {
                find.go(t, up);
            }
            more
        });
        more || self.find.generation != generation || self.find.recount_due(seq).is_some()
    }

    fn run_script(&mut self) -> bool {
        let Some(due) = self.next_script_at else {
            return false;
        };
        if Instant::now() < due {
            return false;
        }
        let Some(step) = self.script.pop_front() else {
            self.next_script_at = None;
            return false;
        };
        match step {
            script::Step::Key(s) => self.run(s),
            script::Step::Type(t) => self.tabs.current().pane().session.write(t.into_bytes()),
            script::Step::Find(q) => {
                self.find.show();
                self.find.query = q;
                self.find.changed_by_script();
            }
            script::Step::Select(all) => self.tabs.current().pane().session.with_term_mut(|t| {
                if all {
                    crate::select::all(t);
                } else {
                    t.selection = None;
                }
            }),
            script::Step::Menu => self.pointer.menu_at = Some(self.grid.center()),
        }
        self.next_script_at = (!self.script.is_empty()).then(|| Instant::now() + Duration::from_millis(300));
        true
    }

    /// Where the panes are laid out: the body, less a margin when there are several.
    fn room(&self) -> Rect {
        if self.tabs.current().panes.len() > 1 { self.body_rect.shrink(MARGIN) } else { self.body_rect }
    }

    /// The renderers' cell size and font metrics (all alike).
    pub(super) fn metrics(&self) -> crate::render::Metrics {
        self.slots[0].renderer.metrics()
    }

    fn fit(&mut self, i: usize, room: Rect, ppp: f32) -> Rect {
        let m = self.metrics();
        let left = (room.left() * ppp).ceil();
        let top = (room.top() * ppp).ceil();
        let cols = (((room.right() * ppp).floor() - left) as i32 / m.cell_w).max(2);
        let rows = (((room.bottom() * ppp).floor() - top) as i32 / m.cell_h).max(1);
        let size = Size {
            cols: cols as u16,
            rows: rows as u16,
            cell_w: m.cell_w as u16,
            cell_h: m.cell_h as u16,
        };
        if let Some(p) = self.tabs.current_mut().panes.iter_mut().nth(i) {
            p.session.resize(size);
        }
        Rect::from_min_size(
            pos2(left / ppp, top / ppp),
            vec2(
                (cols * m.cell_w) as f32 / ppp,
                (rows * m.cell_h) as f32 / ppp,
            ),
        )
    }
}

pub struct TerminalView {
    pub(super) app: TerminalApp,
    focus_handle: FocusHandle,
    find_input: Entity<TextField>,
    palette: Palette,
    last_find_query: String,
    find_was_open: bool,
    initial_focus_done: bool,
    last_scale: f32,
}

impl TerminalView {
    pub fn new(
        launch: Launch,
        handoff: Option<Arrived>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Self, String> {
        let palette = Palette::current();
        let scale = window.scale_factor();
        let hwnd = shellman_gpui::window::win32_hwnd(window);
        if let Some(h) = hwnd {
            shellman_gpui::window::set_frame_config(h, TABS_H, false);
        }
        let app = TerminalApp::new(scale, Appearance::load_or(Appearance::default()), hwnd, launch, handoff)?;
        let find_input = cx.new(|cx| TextField::new("", "Find", palette, cx));
        let focus_handle = cx.focus_handle();

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let res = this.update(cx, |this, cx| {
                    this.tick(cx);
                });
                if res.is_err() {
                    break;
                }
            }
        })
        .detach();

        Ok(Self {
            app,
            focus_handle,
            find_input,
            palette,
            last_find_query: String::new(),
            find_was_open: false,
            initial_focus_done: false,
            last_scale: scale,
        })
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let mut redraw = self.app.dirty.swap(false, Ordering::AcqRel);
        if self.app.drain_win32_keys() {
            redraw = true;
        }
        if !self.app.reap() {
            cx.notify();
            return;
        }
        if self.app.take_handed_over() {
            redraw = true;
        }
        if self.app.track_system(&mut self.palette) {
            self.find_input
                .update(cx, |tf, _| tf.set_palette(self.palette));
            redraw = true;
        }
        if self.app.tick_autoscroll(self.last_scale) {
            redraw = true;
        }
        if self.app.run_script() {
            redraw = true;
        }
        // The cursor's blink: a frame only when its phase changes, not every tick while it
        // blinks (which drew the whole window sixty times a second).
        let blink_due = self.app.focused && self.app.blink_due();
        let seq = self.app.tabs.current().pane().session.output_seq();
        if self.app.find.open && self.app.find.recount_due(seq).is_some_and(|d| d.is_zero()) {
            if self.app.step_find(false, None) {
                redraw = true;
            }
        }
        if self.app.tabs.current().panes.iter().any(|p| p.session.output_seq() != 0) && blink_due {
            redraw = true;
        }
        // Check any background tab mark updates or clipboard writes periodically.
        if redraw
            || self.app.tabs.iter().flat_map(|t| t.panes.iter()).any(|p| p.session.exited())
        {
            cx.notify();
        }
    }

    fn render_find_bar(&mut self, body_w: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.app.find.open {
            self.app.find_rect = None;
            return None;
        }
        let w = find::box_width(body_w);
        let parts = find::parts(w);
        self.app.find_rect = Some(Rect::from_min_size(
            pos2(body_w - FIND_GAP - w, TABS_H + FIND_GAP),
            vec2(w, find::HEIGHT),
        ));

        let p = &self.palette;
        let label = if parts.count {
            self.app.find.count_label()
        } else {
            String::new()
        };
        let case_on = self.app.find.case;
        let has_focus = self.find_input.focus_handle(cx).is_focused(window);
        let border = if has_focus { p.accent } else { p.border };

        let mut bar = div()
            .id("term-find-bar")
            .absolute()
            .top(px(FIND_GAP))
            .right(px(FIND_GAP))
            .w(px(w))
            .h(px(find::HEIGHT))
            .px(px(10.))
            .rounded(px(12.))
            .bg(gpui::Rgba { a: 0.98, ..p.crust })
            .border_1()
            .border_color(border)
            .shadow_md()
            .flex()
            .items_center()
            .gap(px(4.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family("Segoe MDL2 Assets")
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child("\u{E721}"),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(64.))
                    .child(self.find_input.clone()),
            );

        if parts.count && !label.is_empty() {
            bar = bar.child(
                div()
                    .px(px(4.))
                    .text_size(px(11.5))
                    .text_color(p.muted)
                    .whitespace_nowrap()
                    .child(SharedString::from(label)),
            );
        }

        if parts.case {
            bar = bar.child(
                div()
                    .id("term-find-case")
                    .w(px(28.))
                    .h(px(28.))
                    .rounded(px(999.))
                    .bg(if case_on { p.accent } else { p.card })
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(if case_on { p.on_accent } else { p.subtext })
                    .hover(|s| if case_on { s } else { s.bg(p.row_hover) })
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.app.find.toggle_case();
                        this.app.step_find(true, None);
                        cx.notify();
                    }))
                    .child("Aa"),
            );
        }

        bar = bar
            .child(
                div()
                    .id("term-find-up")
                    .w(px(28.))
                    .h(px(28.))
                    .rounded(px(999.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .font_family("Segoe MDL2 Assets")
                    .text_size(px(11.))
                    .text_color(p.subtext)
                    .hover(|s| s.bg(p.row_hover).text_color(p.text))
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.app.step_find(false, Some(true));
                        cx.notify();
                    }))
                    .child("\u{E70E}"),
            )
            .child(
                div()
                    .id("term-find-down")
                    .w(px(28.))
                    .h(px(28.))
                    .rounded(px(999.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .font_family("Segoe MDL2 Assets")
                    .text_size(px(11.))
                    .text_color(p.subtext)
                    .hover(|s| s.bg(p.row_hover).text_color(p.text))
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.app.step_find(false, Some(false));
                        cx.notify();
                    }))
                    .child("\u{E70D}"),
            )
            .child(
                div()
                    .id("term-find-close")
                    .w(px(28.))
                    .h(px(28.))
                    .rounded(px(999.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .font_family("Segoe MDL2 Assets")
                    .text_size(px(10.))
                    .text_color(p.subtext)
                    .hover(|s| s.bg(p.row_hover).text_color(p.text))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.app.find.close();
                        this.app.tabs.current().pane().session.mark_dirty();
                        this.focus_handle.focus(window, cx);
                        cx.notify();
                    }))
                    .child("\u{E8BB}"),
            );

        Some(deferred(bar))
    }
}

impl Focusable for TerminalView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.app.should_close {
            window.remove_window();
        }
        if std::mem::take(&mut self.app.start_minimized) {
            window.minimize_window();
        }
        if std::mem::take(&mut self.app.bring_to_front) {
            window.activate_window();
        }
        if !self.initial_focus_done {
            self.initial_focus_done = true;
            self.focus_handle.focus(window, cx);
        }

        let ppp = window.scale_factor().max(1.0);
        self.last_scale = ppp;
        let vp = window.viewport_size();
        let viewport = (f32::from(vp.width).max(1.0), f32::from(vp.height).max(1.0));
        let win_active = window.is_window_active();
        let is_maximized = window.is_maximized();
        let find_focused = self.find_input.focus_handle(cx).is_focused(window);

        self.app.track_focus(win_active);
        let (title_opt, _) = self.app.track_tabs(cx);
        if let Some(title) = title_opt {
            window.set_window_title(&title);
        }

        // Sync Find query bidirectionally between `Find` (script) and `TextField` (user typing).
        if self.app.find.open {
            if self.app.find.query != self.last_find_query {
                let q = self.app.find.query.clone();
                self.find_input.update(cx, |tf, cx| tf.set_text(q, cx));
                self.last_find_query = self.app.find.query.clone();
                self.app.step_find(true, None);
            } else {
                let current_tf = self.find_input.read(cx).text().to_owned();
                if current_tf != self.last_find_query {
                    self.last_find_query = current_tf.clone();
                    if self.app.find.set_query(current_tf) {
                        self.app.step_find(true, None);
                    }
                }
            }
            if self.app.find.take_focus_request() {
                self.find_input.focus_handle(cx).focus(window, cx);
                self.find_input.update(cx, |tf, cx| tf.select_all(cx));
            }
            self.find_was_open = true;
        } else if self.find_was_open {
            self.find_was_open = false;
            self.last_find_query.clear();
            self.find_input.update(cx, |tf, cx| tf.set_text("", cx));
            self.focus_handle.focus(window, cx);
        }

        self.app.gate_keys(find_focused);
        self.app.layout_panes(viewport, ppp);
        // A right-click (or the preview script) asked for the context menu: it opens once this
        // frame is done, since it makes or updates the menu's own window.
        if let Some(at) = self.app.pointer.menu_at.take() {
            cx.defer_in(window, move |this, window, cx| this.open_context_menu(at, window, cx));
        }

        let p = self.palette;
        let several = self.app.placed.len() > 1;
        let focus_idx = self.app.tabs.current().panes.focus();
        let mut body = div()
            .id("terminal-body")
            .relative()
            .flex_1()
            .w_full()
            .cursor(self.app.cursor_style(false, false))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.focus_handle.focus(window, cx);
                    this.app.chrome_focus = false;
                    let scale = window.scale_factor().max(1.0);
                    if this.app.on_mouse_down(event, scale) {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    let scale = window.scale_factor().max(1.0);
                    if this.app.on_mouse_down(event, scale) {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                let scale = window.scale_factor().max(1.0);
                let room = this.app.room();
                if this.app.on_mouse_move(event, scale, room) {
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    let scale = window.scale_factor().max(1.0);
                    this.app.strip.dragging = None;
                    if this.app.on_mouse_up(event, scale, cx) {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    let scale = window.scale_factor().max(1.0);
                    if this.app.on_mouse_up(event, scale, cx) {
                        cx.notify();
                    }
                }),
            )
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                let scale = window.scale_factor().max(1.0);
                if this.app.on_scroll_wheel(event, scale) {
                    cx.notify();
                }
            }));

        let n = self.app.placed.len().min(self.app.slots.len());
        for i in 0..n {
            let placed = self.app.placed[i];
            let pane_r = placed.pane;
            let grid_r = placed.grid;
            let slot = &self.app.slots[i];
            let frame_rc = slot.frame.clone();
            let cache_rc = slot.cache.clone();
            let metrics = slot.renderer.metrics();
            let render_px = slot.renderer.px();
            let family = slot.renderer.family().to_owned();
            let is_focus = i == focus_idx;
            let blink_on = if is_focus {
                let blinking = frame_rc.borrow().blinking;
                self.app.view.blink_phase(blinking).0
            } else {
                true
            };

            let grid_canvas = canvas(
                |_bounds, _window, _cx| (),
                move |bounds: Bounds<gpui::Pixels>, _, window, cx| {
                    let frame = frame_rc.borrow();
                    let mut cache = cache_rc.borrow_mut();
                    gpui_paint::paint_frame(
                        &frame,
                        metrics,
                        render_px,
                        &family,
                        blink_on,
                        bounds,
                        &mut cache,
                        window,
                        cx,
                    );
                },
            )
            .size_full();

            let mut pane_box = div()
                .id(("term-pane", i))
                .absolute()
                .left(px(pane_r.left()))
                .top(px(pane_r.top() - TABS_H))
                .w(px(pane_r.width()))
                .h(px(pane_r.height()));

            if several {
                pane_box = pane_box
                    .rounded(px(PANE_RADIUS))
                    .bg(p.card)
                    .border(if is_focus { px(2.) } else { px(1.) })
                    .border_color(if is_focus { p.accent } else { p.border });
            }

            pane_box = pane_box.child(
                div()
                    .absolute()
                    .left(px(grid_r.left() - pane_r.left()))
                    .top(px(grid_r.top() - pane_r.top()))
                    .w(px(grid_r.width()))
                    .h(px(grid_r.height()))
                    .child(grid_canvas),
            );

            body = body.child(pane_box);
        }

        if let Some(find_el) = self.render_find_bar(viewport.0, window, cx) {
            body = body.child(find_el);
        }

        if let Some((tip, pos)) = &self.app.pointer.link_tip {
            body = body.child(deferred(
                div()
                    .absolute()
                    .left(px(pos.x.clamp(8.0, (viewport.0 - 320.0).max(8.0))))
                    .top(px((pos.y - TABS_H - 28.0).max(4.0)))
                    .max_w(px(360.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .bg(gpui::Rgba { a: 0.98, ..p.crust })
                    .border_1()
                    .border_color(p.border)
                    .shadow_sm()
                    .text_size(px(11.))
                    .text_color(p.text)
                    .whitespace_nowrap()
                    .overflow_x_hidden()
                    .child(SharedString::from(tip.clone())),
            ));
        }

        let header = strip::render_strip(self, is_maximized, &p, cx);
        let profile_menu = strip::render_profile_menu(self, window, &p, cx);

        let mut root = div()
            .id("terminal-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(p.bg)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let find_focused = this.find_input.focus_handle(cx).is_focused(window);
                if this.app.handle_key_down(event, find_focused, cx) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(header)
            .child(body);

        if let Some(menu) = profile_menu {
            root = root.child(menu);
        }
        // While a button is held on the grid (a selection, a divider), the moves and the release
        // away from it are the grid's too: past its top or bottom is how a selection reaches the
        // scrollback. GPUI hands an element's own listeners only what happens over it.
        if self.app.pointer.pressed() || self.app.dragging.is_some() {
            let held = cx.entity().downgrade();
            root = root.child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        let view = held.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                let _ = view.update(cx, |this, cx| this.held_move(event, cx));
                            }
                        });
                        let view = held.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                let _ = view.update(cx, |this, cx| this.held_up(event, cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_0(),
            );
        }
        root
    }
}

impl TerminalView {
    /// A move away from the panes while a button is held on them (over them, the body's own
    /// listener has it).
    fn held_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let at = pos2(f32::from(event.position.x), f32::from(event.position.y));
        if self.app.body_rect.contains(at) {
            return;
        }
        let room = self.app.room();
        if self.app.on_mouse_move(event, self.last_scale, room) {
            cx.notify();
        }
    }

    /// A release away from the panes, ending a press made on them.
    fn held_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let at = pos2(f32::from(event.position.x), f32::from(event.position.y));
        if self.app.body_rect.contains(at) {
            return;
        }
        if self.app.on_mouse_up(event, self.last_scale, cx) {
            cx.notify();
        }
    }
}

fn typing_pane(tabs: &Tabs<Tab>, id: u64) -> Option<&Pane> {
    tabs.iter().flat_map(|t| t.panes.iter()).find(|p| p.id == id)
}

fn cell_size(renderer: &Renderer) -> (u16, u16) {
    let m = renderer.metrics();
    (m.cell_w as u16, m.cell_h as u16)
}

fn spawn(
    command: &str,
    dir: Option<PathBuf>,
    cell: (u16, u16),
    config: &Config,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> std::io::Result<Session> {
    let size = Size {
        cols: 80,
        rows: 24,
        cell_w: cell.0,
        cell_h: cell.1,
    };
    let fallback = dir
        .as_ref()
        .map(|_| home())
        .filter(|h| Some(h) != dir.as_ref());
    match Session::start(
        Start {
            command,
            dir,
            size,
            scrollback: config.scrollback,
        },
        wake.clone(),
    ) {
        Err(e) if fallback.is_some() => {
            eprintln!("terminal: {e}; starting in the home folder");
            Session::start(
                Start {
                    command,
                    dir: fallback,
                    size,
                    scrollback: config.scrollback,
                },
                wake,
            )
        }
        started => started,
    }
}

fn plan(
    profiles: &[Profile],
    config: &Config,
    launch: &Launch,
    cwd: Option<(String, Option<String>)>,
) -> (String, PathBuf, Option<String>) {
    let started = start_dir();
    let dir = match (&launch.dir, &cwd, &started) {
        (Some(d), _, _) => profiles::Dir::Given(d),
        (None, Some((path, distro)), _) => profiles::Dir::Reported {
            path,
            distro: distro.as_deref(),
        },
        (None, None, Some(d)) => profiles::Dir::Given(d),
        (None, None, None) => profiles::Dir::None,
    };
    match &launch.command {
        Some(command) => {
            let p = profiles::pick(profiles, "Command Prompt");
            let (_, dir) = p.launch(dir, &home());
            (command.clone(), dir, None)
        }
        None => {
            let p = profiles::pick(
                profiles,
                launch.profile.as_deref().unwrap_or(&config.default_profile),
            );
            let (command, dir) = p.launch(dir, &home());
            (command, dir, p.distro().map(str::to_owned))
        }
    }
}

fn attach(
    arrived: Arrived,
    cell: (u16, u16),
    config: &Config,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> std::io::Result<Session> {
    let size = Size {
        cols: 80,
        rows: 24,
        cell_w: cell.0,
        cell_h: cell.1,
    };
    let name = arrived
        .title
        .map(|t| crate::session::short_title(&t))
        .unwrap_or(arrived.program);
    let pty = Pty::handoff(arrived.handles, size.into())?;
    Session::attach(pty, name, size, config.scrollback, wake)
}

/// A console started hidden: no window. Its output is read and dropped until its program ends.
pub fn run_hidden(arrived: Arrived) {
    use alacritty_terminal::event::WindowSize;
    use alacritty_terminal::tty::{EventedPty, EventedReadWrite};
    use std::io::Read;
    let size = WindowSize {
        num_lines: 24,
        num_cols: 80,
        cell_width: 1,
        cell_height: 1,
    };
    let Ok(mut pty) = Pty::handoff(arrived.handles, size) else {
        return;
    };
    let mut sink = [0u8; 64 * 1024];
    loop {
        while pty.reader().read(&mut sink).unwrap_or(0) > 0 {}
        if pty.next_child_event().is_some() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\"))
}

/// The directory the first tab starts in: the one this was started in, unless that is only
/// where Windows starts programs (the system folder, or the exe's own).
pub fn start_dir() -> Option<PathBuf> {
    let here = std::env::current_dir().ok()?;
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()));
    let system = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("System32"));
    let same = |a: &PathBuf, b: &Option<PathBuf>| {
        b.as_ref()
            .is_some_and(|b| a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
    };
    (!same(&here, &exe_dir) && !same(&here, &system)).then_some(here)
}
