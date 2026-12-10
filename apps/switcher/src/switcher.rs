//! The switcher's life: open on Alt+Tab with the window list in most-recently-used order, move
//! the selection, and close by switching or cancelling.
//!
//! A quick Alt+Tab never shows the panel: it only appears once Alt has been held a moment, or on
//! the second Tab. While out of sight it holds no previews and no window watcher, and draws
//! nothing unless a key or the look changes: the hook, the window watcher and the look's file
//! watcher and the icon loader wake it (`shellman_gpui::wake`), and only an open switcher runs
//! timers.

use crate::keys::{self, Key};
use crate::layout::{self, Layout};
use crate::shape::{self, Screen};
use crate::{activate, panel, select};
use gpui::{div, Context, Image, IntoElement, Render, Subscription, Task, Window};
use shellman_core::live_thumb::{fit, LiveThumb, PxRect};
use shellman_core::watch::Watcher;
use shellman_core::winlist::{self, AppWindow, WindowList, WindowWatcher};
use shellman_gpui::access::Access;
use shellman_gpui::icons::GpuiIcons;
use shellman_gpui::surface::{self, glass_style, GlassPanel};
use shellman_gpui::theme::Palette;
use shellman_gpui::wake::{self, Waker};
use shellman_ui::appearance;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};

/// How long Alt+Tab is held before the panel shows. A tap is quicker, so it never flashes.
const DELAY: Duration = Duration::from_millis(120);
/// While open, how often to check that Alt is still held, in case its release was never seen
/// (the secure desktop took the keyboard, say).
const ALT_CHECK: Duration = Duration::from_millis(500);
/// The longest the panel waits for a frame drawn at its size before it shows anyway.
const REVEAL_WAIT: Duration = Duration::from_millis(100);

/// Where the keys come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The keyboard hook: the real switcher.
    Hooked,
    /// A test copy (`SHELLMAN_INSTANCE`): keys from a timer or a named event, no hook.
    Demo,
    /// `--gpui-preview`: the panel shown at once over this session's windows, with no hook and
    /// no window watcher; a click only selects.
    Preview,
}

pub struct Switcher {
    hwnd: isize,
    mode: Mode,
    keys: Receiver<Key>,
    /// The keys' way in, until `begin` hands it to the hook.
    keys_in: Option<Sender<Key>>,
    waker: Waker,
    list: WindowList,
    icons: GpuiIcons,
    glass: GlassPanel,
    access: Access,
    palette: Palette,
    look_watch: Watcher,
    _appearance: Subscription,
    open: Option<Open>,
    /// The panel just closed, still drawn while it fades away (`motion`).
    leaving: Option<Open>,
}

struct Open {
    /// Counts openings, so a timer or a frame callback left from an earlier one does nothing.
    generation: u64,
    windows: Vec<AppWindow>,
    sel: usize,
    screen: Screen,
    layout: Layout,
    shown: Option<Shown>,
    /// The last frame drawn was at the panel's size: showing it now shows a complete frame.
    drawn: bool,
    /// Shows the panel once Alt has been held for `DELAY`.
    _delay: Option<Task<()>>,
}

/// What exists only while the panel is on screen.
struct Shown {
    /// One per window, in the same order; None where the window has no preview (minimized, or
    /// one the compositor won't preview), which then shows its icon.
    previews: Vec<Option<LiveThumb>>,
    watcher: Option<WindowWatcher>,
    /// When the window was placed for this showing (it is still cloaked until `visible`).
    placed: Option<Instant>,
    visible: bool,
    _alt_check: Task<()>,
}

impl Switcher {
    /// The switcher in the window `hwnd`, out of sight. Nothing happens until [`Switcher::begin`].
    pub fn new(window: &mut Window, cx: &mut Context<Self>, hwnd: isize, mode: Mode) -> Self {
        let waker = wake::waker(cx, |this: &mut Self, cx| this.on_wake(cx));
        // Out of sight from the start: cloaked before its glass is made, which follows it.
        shape::conceal(hwnd);
        shape::never_activate(hwnd);
        let glass = GlassPanel::attach(hwnd, glass_style(panel::RADIUS));
        let access = Access::attach(hwnd, "shellman switcher", waker.clone());
        let look_watch = Watcher::notify(waker.as_fn());
        if let Some(dir) = appearance::file().and_then(|f| f.parent().map(|p| p.to_path_buf())) {
            look_watch.set_dirs(vec![dir]);
        }
        // Windows' light or dark mode, high contrast or accent changed.
        let appearance = cx.observe_window_appearance(window, |this, _, cx| {
            this.reload_look();
            cx.notify();
        });
        let (tx, rx) = std::sync::mpsc::channel();
        if mode != Mode::Hooked {
            DEMO.store(true, Ordering::Relaxed);
        }
        Self {
            hwnd,
            mode,
            keys: rx,
            keys_in: Some(tx),
            // An icon that finished loading wakes the view, which draws it.
            icons: GpuiIcons::with_waker(waker.as_fn()),
            waker,
            list: WindowList::default(),
            glass,
            access,
            palette: Palette::current(),
            look_watch,
            _appearance: appearance,
            open: None,
            leaving: None,
        }
    }

    /// Start, once the window is framed and placed (`shellman_gpui::surface` does that just after
    /// the window opens, so this runs after it). `start_keys` is handed the sink for the keys
    /// (the hook's or the demo's); false if it could not start.
    pub fn begin(&mut self, cx: &mut Context<Self>, start_keys: impl FnOnce(Arc<dyn Fn(Key) + Send + Sync>) -> bool) -> bool {
        let Some(tx) = self.keys_in.take() else { return true };
        if self.mode == Mode::Preview {
            self.start(false, cx);
            self.show(cx);
        } else {
            // Hidden, cloaked and one pixel in size until the first Alt+Tab.
            let hwnd = self.hwnd;
            surface::later(cx, move || shape::hide(hwnd));
        }
        let wake = self.waker.clone();
        start_keys(Arc::new(move |key| {
            let _ = tx.send(key);
            wake.wake();
        }))
    }

    /// The hook, a watcher or a screen reader woke the view.
    fn on_wake(&mut self, cx: &mut Context<Self>) {
        if !self.look_watch.poll().is_empty() {
            self.reload_look();
        }
        while let Ok(key) = self.keys.try_recv() {
            self.on_key(key, cx);
        }
        self.check_shown(cx);
        self.icons.poll();
        cx.notify();
    }

    /// The look's file or Windows' settings changed.
    fn reload_look(&mut self) {
        shellman_ui::theme::env::refresh();
        let _ = shellman_gpui::init_theme();
        self.palette = Palette::current();
    }

    /// While shown: Alt still held, and the window list unchanged.
    fn check_shown(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = self.open.as_ref().and_then(|o| o.shown.as_ref()) else { return };
        if !alt_held() {
            // The hook hands over Alt's release before Windows records it, so a release it saw
            // is in the queue by now.
            while let Ok(key) = self.keys.try_recv() {
                self.on_key(key, cx);
            }
            if self.open.is_some() {
                keys::close();
                self.close(cx);
            }
        } else if shown.watcher.as_ref().is_some_and(|w| w.take_dirty()) {
            self.refresh(cx);
        }
    }

    fn on_key(&mut self, key: Key, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else {
            if matches!(key, Key::Next | Key::Prev) {
                self.start(key == Key::Prev, cx);
            }
            return;
        };
        let n = open.windows.len();
        match key {
            Key::Next | Key::Prev => open.sel = select::step(open.sel, n, key == Key::Prev),
            Key::Arrow(dir) => open.sel = select::arrow(open.sel, n, open.layout.cols, dir),
            Key::Commit => {
                let target = open.windows.get(open.sel).map(|w| w.hwnd);
                self.close(cx);
                if let Some(hwnd) = target {
                    self.switch_to(hwnd, cx);
                }
                return;
            }
            Key::Cancel => return self.close(cx),
        }
        // A second key means the user is choosing: show the panel now.
        if self.open.as_ref().is_some_and(|o| o.shown.is_none()) {
            self.show(cx);
        }
    }

    /// Alt+Tab: list the windows, in front first, and select the one to switch to.
    fn start(&mut self, back: bool, cx: &mut Context<Self>) {
        shellman_core::timing::mark("open started (UI thread)");
        let front = winlist::foreground();
        // A preview always shows on the primary monitor.
        let screen = Screen::of(if self.mode == Mode::Preview { 0 } else { front.unwrap_or(0) });
        let mut windows = self.list.refresh();
        windows.truncate(layout::capacity(screen.size_points()));
        if windows.is_empty() {
            // The hook marked the switcher open with Alt+Tab; nothing will show, so give Esc,
            // Enter and the arrows back to the apps now rather than when Alt is released.
            keys::close();
            return;
        }
        // A panel still fading away goes now, previews and all: this one takes its place.
        self.leaving = None;
        let generation = OPENED.fetch_add(1, Ordering::Relaxed) + 1;
        let front_is_first = front == Some(windows[0].hwnd);
        let delay = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DELAY).await;
            let _ = this.update(cx, |this, cx| {
                if this.open.as_ref().is_some_and(|o| o.generation == generation && o.shown.is_none()) {
                    this.show(cx);
                }
            });
        });
        let open = Open {
            generation,
            sel: select::first(windows.len(), front_is_first, back),
            layout: layout::arrange(windows.len(), screen.size_points()),
            windows,
            screen,
            shown: None,
            drawn: false,
            _delay: Some(delay),
        };
        // Out of sight it was one pixel (`shape::hide`): the frames drawn before it shows need
        // its full size.
        let (hwnd, rect) = (self.hwnd, panel_rect(&open));
        self.open = Some(open);
        surface::later(cx, move || shape::presize(hwnd, rect));
        cx.notify();
    }

    fn show(&mut self, cx: &mut Context<Self>) {
        let hwnd = self.hwnd;
        let preview = self.mode == Mode::Preview;
        let waker = self.waker.clone();
        let Some(open) = &mut self.open else { return };
        open._delay = None;
        let previews = open.windows.iter().map(|w| LiveThumb::register(hwnd, w.hwnd)).collect();
        // The watcher's first report is the list just read.
        let watcher = (!preview).then(|| WindowWatcher::start(waker.as_fn()));
        if let Some(w) = &watcher {
            w.take_dirty();
        }
        let alt_check = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(ALT_CHECK).await;
            if this.update(cx, |this, cx| this.check_shown(cx)).is_err() {
                break;
            }
        });
        open.shown = Some(Shown { previews, watcher, placed: None, visible: false, _alt_check: alt_check });
        self.place(cx);
    }

    /// The list changed while the panel is up: a window opened, closed or was minimized.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let hwnd = self.hwnd;
        let Some(open) = &mut self.open else { return };
        let mut windows = self.list.refresh();
        windows.truncate(layout::capacity(open.screen.size_points()));
        if windows.is_empty() {
            keys::close();
            return self.close(cx);
        }
        let old: Vec<isize> = open.windows.iter().map(|w| w.hwnd).collect();
        let new: Vec<isize> = windows.iter().map(|w| w.hwnd).collect();
        open.sel = select::keep(&old, open.sel, &new);
        open.layout = layout::arrange(windows.len(), open.screen.size_points());
        if let Some(shown) = &mut open.shown {
            // Keep the previews of windows still listed; register the new ones.
            let mut kept: Vec<LiveThumb> = shown.previews.drain(..).flatten().collect();
            shown.previews = new
                .iter()
                .map(|&h| match kept.iter().position(|p| p.source() == h) {
                    Some(i) => Some(kept.swap_remove(i)),
                    None => LiveThumb::register(hwnd, h),
                })
                .collect();
        }
        open.drawn = false;
        open.windows = windows;
        self.place(cx);
    }

    /// Size and centre the panel on its monitor, put each preview over its tile, and place it
    /// over every window (still cloaked: the frame drawn at this size shows it, see `render`).
    fn place(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &self.open else { return };
        let Some(shown) = &open.shown else { return };
        let s = open.screen.scale;
        for ((preview, tile), window) in shown.previews.iter().zip(&open.layout.tiles).zip(&open.windows) {
            let Some(preview) = preview else { continue };
            let area = PxRect { x: tile.preview.x * s, y: tile.preview.y * s, w: tile.preview.w * s, h: tile.preview.h * s };
            match preview.source_size() {
                Some(size) if !window.minimized => preview.show(fit(size, area)),
                _ => preview.hide(),
            }
        }
        let (hwnd, rect, generation) = (self.hwnd, panel_rect(open), open.generation);
        cx.spawn(async move |this, cx| {
            shape::place(hwnd, rect);
            let _ = this.update(cx, |this, cx| {
                if let Some(shown) = this.open.as_mut().filter(|o| o.generation == generation).and_then(|o| o.shown.as_mut()) {
                    shown.placed = Some(Instant::now());
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Hide the panel and let go of its previews.
    fn close(&mut self, cx: &mut Context<Self>) {
        if self.mode == Mode::Preview {
            return;
        }
        // Faded away (`motion`), then hidden; its buffers go once the window may be sized again.
        let hwnd = self.hwnd;
        surface::later(cx, move || shellman_gpui::motion::conceal(hwnd, shellman_gpui::motion::SWITCHER, move || shape::hide(hwnd)));
        // Drawn as it was while it fades; its previews go once it has faded away (unless it
        // opened again meanwhile), then one frame with nothing drawn, so the next showing never
        // starts from this panel's image.
        self.leaving = self.open.take();
        let Some(generation) = self.leaving.as_ref().map(|o| o.generation) else { return };
        shellman_gpui::motion::after_leave(cx, shellman_gpui::motion::SWITCHER, move |this, cx| {
            if this.leaving.as_ref().is_some_and(|o| o.generation == generation) {
                this.leaving = None;
                cx.notify();
            }
        });
    }

    /// A tile was clicked (or a screen reader clicked it).
    pub fn clicked(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.mode == Mode::Preview {
            if let Some(open) = &mut self.open {
                open.sel = i.min(open.windows.len().saturating_sub(1));
                cx.notify();
            }
            return;
        }
        let Some(hwnd) = self.open.as_ref().and_then(|o| o.windows.get(i)).map(|w| w.hwnd) else { return };
        keys::close();
        self.close(cx);
        self.switch_to(hwnd, cx);
    }

    /// Bring the chosen window to front, once this update is over.
    fn switch_to(&self, hwnd: isize, cx: &mut Context<Self>) {
        surface::later(cx, move || activate::bring_to_front(hwnd));
    }

    /// Show the placed panel, unless it closed or opened again since.
    fn reveal(&mut self, generation: u64) {
        let hwnd = self.hwnd;
        let Some(shown) = self.open.as_mut().filter(|o| o.generation == generation).and_then(|o| o.shown.as_mut()) else {
            return;
        };
        if shown.placed.is_none() || shown.visible {
            return;
        }
        shown.visible = true;
        shape::reveal(hwnd);
        shellman_core::timing::mark("window shown");
    }
}

impl Render for Switcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let scale = window.scale_factor();
        self.glass.set_style(glass_style(panel::RADIUS));
        // Out of sight whenever closed (and faded away).
        if self.open.is_none() && self.leaving.is_none() && shape::is_on(self.hwnd) {
            shape::conceal(self.hwnd);
        }
        let p = self.palette;
        let Some(open) = self.open.as_mut().or(self.leaving.as_mut()) else {
            self.access.publish((viewport.width.into(), viewport.height.into()), scale);
            return div().into_any_element();
        };
        // The layout is in the monitor's points; until the window library has caught up with a
        // move to a monitor of another scale, its points differ.
        let k = open.screen.scale / scale;
        let accent = shellman_ui::theme::colors().accent;
        let accent = [accent.r(), accent.g(), accent.b()];
        let icons: Vec<Option<Arc<Image>>> = open
            .windows
            .iter()
            .map(|w| w.icon_source().and_then(|path| self.icons.get_exe(&path, true, accent)))
            .collect();
        // Drawn while still out of sight too, so icons are loaded and the first frame on screen
        // is already complete.
        let live: Vec<bool> = match &open.shown {
            Some(s) => s.previews.iter().zip(&open.windows).map(|(p, w)| p.is_some() && !w.minimized).collect(),
            None => vec![false; open.windows.len()],
        };
        let view = panel::View {
            windows: &open.windows,
            layout: &open.layout,
            sel: open.sel,
            live: &live,
            icons: &icons,
            composed: self.glass.composed(),
            style: self.glass.style(),
            k,
        };
        let content = panel::draw(&view, &p, &mut self.access, cx);
        self.access.publish((viewport.width.into(), viewport.height.into()), scale);
        let generation = open.generation;
        let fits = (f32::from(viewport.width) - open.layout.w * k).abs() < 1.5
            && (f32::from(viewport.height) - open.layout.h * k).abs() < 1.5;
        let drawn = std::mem::replace(&mut open.drawn, fits);
        let Some(shown) = &open.shown else { return content };
        let waiting = shown.placed.filter(|_| !shown.visible);
        // Shown once a frame at the panel's size is on its way: at once if the last one was
        // already (this one only adds the previews' places), else after this one.
        if waiting.is_some() && fits {
            timing_content(generation);
        }
        match waiting {
            Some(_) if fits && drawn => self.reveal(generation),
            Some(placed) if fits || placed.elapsed() > REVEAL_WAIT => {
                cx.on_next_frame(window, move |this, _, _| this.reveal(generation));
            }
            // The new size has not reached the window yet.
            Some(_) => window.request_animation_frame(),
            None => {}
        }
        content
    }
}

/// Logs the opening's first full frame once (`SHELLMAN_TIMING=1`).
fn timing_content(generation: u64) {
    static LOGGED: AtomicU64 = AtomicU64::new(0);
    if shellman_core::timing::enabled() && LOGGED.swap(generation, Ordering::Relaxed) != generation {
        shellman_core::timing::mark_with("content frame built", || "switcher".to_owned());
    }
}

/// The panel's rectangle in pixels: its layout's size, centred on its monitor.
fn panel_rect(open: &Open) -> windows::Win32::Foundation::RECT {
    let s = open.screen.scale;
    let size = ((open.layout.w * s).round() as i32, (open.layout.h * s).round() as i32);
    open.screen.centred(size)
}

/// Counts openings, for the opening-speed milestones (`SHELLMAN_TIMING=1`) and to tell one
/// opening's timers from another's.
static OPENED: AtomicU64 = AtomicU64::new(0);

/// Set in a test copy or a preview, which have no keyboard: Alt counts as held until Esc.
pub static DEMO: AtomicBool = AtomicBool::new(false);

fn alt_held() -> bool {
    DEMO.load(Ordering::Relaxed) || (unsafe { GetAsyncKeyState(VK_MENU.0 as i32) }) < 0
}
