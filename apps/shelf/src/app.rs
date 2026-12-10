//! The shelf process's state and what it does: the primary monitor's shelf in the first window
//! and, with "All displays", one window per other monitor (`views`), all showing the same stacks.
//! One fan is open at a time, on the shelf it was opened from.
//!
//! Nothing polls: the folder watch, the thumbnail workers, the settings folder, the drop target,
//! the desktop's request for its menu and the window procedure's news (monitors, a fullscreen
//! app, sleep) all wake [`Shelf::on_wake`] through one `Waker`, which takes in what changed and
//! has the windows drawn again. At rest nothing asks for a frame, so the process sleeps; a fan
//! opening or closing asks for frames for its 160 ms and stops.

use crate::arrange::{self, bar::{self, BarView}, place as arrange_place, Item};
use crate::displays::{self, Placement};
use crate::draw::Event;
use crate::folders::Folders;
use crate::geom::Rect;
use crate::menu::{self, Action};
use crate::stacks::Stacks;
use crate::thumbs::Thumbs;
use crate::views::ShelfView;
use crate::widgets::Widgets;
use crate::{actions, drop, geometry, log, wallpaper, window};
use gpui::{AppContext, Context, Entity, WindowHandle};
use shellman_core::monitors::Monitor;
use shellman_core::outside;
use shellman_core::settings::desktop::{DesktopSettings, Edge, Pin, ShelfOn, Stack};
use shellman_core::transfer::{self, COPY, LINK, MOVE};
use shellman_core::watch::Watcher;
use shellman_core::winlist::WindowWatcher;
use shellman_gpui::menu::{self as glass_menu, Anchor, Menu};
use shellman_gpui::surface::{self, Backdrop, Layer, SurfaceOptions};
use shellman_gpui::wake::{self, Waker};
use shellman_ui::appearance::Appearance;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// How long a fan takes to open or close, in seconds.
pub const FAN_TIME: f32 = 0.16;

/// One shelf window, as the shelf keeps track of it.
pub struct Win {
    /// The monitor it is for, by Windows' name; None for the first window, which follows the
    /// primary monitor.
    pub device: Option<String>,
    pub title: String,
    pub hwnd: isize,
    pub handle: WindowHandle<ShelfView>,
    /// What its frames and its drop target share.
    pub drop: Arc<Mutex<drop::Shared>>,
    /// The monitor it shows a shelf on now; None shows none.
    pub monitor: Option<Monitor>,
    /// Where the window was put for that monitor, and for which edge, stacks and shelf place.
    pub placed: Option<Placement>,
    pub placed_for: Option<(Edge, usize, Option<Pin>)>,
    /// Shown after its first placing.
    shown: bool,
}

pub struct Shelf {
    /// Opened with `--gpui-preview`: on top, with sample folders, touching nothing of the shell's.
    pub preview: bool,
    pub waker: Waker,
    /// Every shelf window, the first window first.
    pub wins: Vec<Win>,
    /// The windows asked for and not made yet, by monitor (None: the first).
    opening: Vec<Option<String>>,
    /// The monitors have been looked at.
    laid_out: bool,
    look: Appearance,
    /// The settings folder: the look and `desktop.json`.
    config_watch: Watcher,
    pub settings: DesktopSettings,
    pub folders: Folders,
    pub stacks: Stacks,
    pub thumbs: Thumbs,
    /// The stack whose fan is open.
    pub open: Option<Stack>,
    /// The stack whose fan is drawn: the open one, or the one still closing.
    pub drawn: Option<Stack>,
    /// The window the fan is open or closing on.
    pub fan_on: Option<isize>,
    /// The window in front before a fan took the focus, to give it back.
    before: Option<isize>,
    /// The fan had the focus at some point (so losing it means closing).
    pub fan_focused: bool,
    /// A drag out of the fan is on (cleared by the drag's end, on its own thread).
    pub dragging: Arc<AtomicBool>,
    /// The desktop's right-click menu while it is open.
    menu: Option<Menu<Action>>,
    /// Today and Now playing.
    pub widgets: Entity<Widgets>,
    /// Arrange mode's bar (Reset, Cancel, Done), made the first time arrange mode starts.
    bar: Option<WindowHandle<BarView>>,
    /// Its window is being made (GPUI makes it on its next turn).
    bar_opening: bool,
    /// Where the desktop last asked for its menu (arrange mode's bar goes on that monitor).
    menu_at: Option<(i32, i32)>,
    /// Start in arrange mode once the windows are laid out (`--arrange`).
    arrange_at_start: bool,
    /// A stack to open at the start (the preview's `fan`).
    pub fan_at_start: Option<Stack>,
    _windows: Option<WindowWatcher>,
}

/// The settings: `desktop.json`, or for a preview the defaults (the shelf and both widgets on
/// the primary monitor, whatever the owner has set), unless the preview has a test config folder
/// of its own (`SHELLMAN_CONFIG_DIR`, for staged screenshots): then that folder's.
fn settings_for(preview: bool) -> DesktopSettings {
    let own_folder = std::env::var_os(shellman_core::config::DIR_OVERRIDE).is_some_and(|d| !d.is_empty());
    if preview && !own_folder {
        DesktopSettings::default()
    } else {
        DesktopSettings::load()
    }
}

/// The waker as a cloneable plain callback (`Waker::as_fn`'s type cannot be cloned).
pub fn wake_fn(waker: &Waker) -> impl Fn() + Send + Sync + Clone + 'static {
    let w = waker.clone();
    move || w.wake()
}

impl Shelf {
    pub fn new(cx: &mut Context<Self>, preview: bool, arrange_at_start: bool, folders: Folders) -> Self {
        let waker = wake::waker(cx, |shelf: &mut Shelf, cx| shelf.on_wake(cx));
        let config_watch = Watcher::notify_quick(wake_fn(&waker));
        config_watch.set_dirs(shellman_core::config::config_dir().into_iter().collect());
        // The window watcher hooks the whole session's window events: not for a preview.
        let windows = (!preview).then(|| {
            let windows = WindowWatcher::start(window::request_check);
            windows.on_front_moved(window::request_check);
            windows
        });
        log::line(format!("started; folders {folders:?}"));
        let settings = settings_for(preview);
        let shelf_waker = waker.clone();
        let widgets = cx.new(|cx| Widgets::new(cx, preview, shelf_waker));
        widgets.update(cx, |w, cx| {
            w.apply(&settings, cx);
        });
        let look = crate::look::current();
        Self {
            preview,
            stacks: Stacks::new(wake_fn(&waker)),
            thumbs: Thumbs::new(wake_fn(&waker)),
            waker,
            wins: Vec::new(),
            opening: Vec::new(),
            laid_out: false,
            look,
            config_watch,
            settings,
            folders,
            open: None,
            drawn: None,
            fan_on: None,
            before: None,
            fan_focused: false,
            dragging: Arc::new(AtomicBool::new(false)),
            menu: None,
            widgets,
            bar: None,
            bar_opening: false,
            menu_at: None,
            arrange_at_start,
            fan_at_start: None,
            _windows: windows,
        }
    }

    /// Opens the first window (which the desktop finds by its title) and lays everything out.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        let mut title = shellman_core::desktop_menu::shelf_title();
        if self.preview {
            // Not the title the desktop looks for: the running shelf keeps its menu requests.
            title.push_str(" preview");
        }
        self.open_win(None, title, cx);
    }

    /// Opens a shelf window (hidden until placed), with its manners, glass and drop target. The
    /// window is made once the shelf is out of its update (a new window draws at once, and its
    /// frame reads the shelf); the shelf is laid out again when it is there.
    fn open_win(&mut self, device: Option<String>, title: String, cx: &mut Context<Self>) {
        self.opening.push(device.clone());
        let shelf = cx.entity();
        let (first, preview, waker) = (device.is_none(), self.preview, self.waker.clone());
        cx.defer(move |cx| {
            let drop = Arc::new(Mutex::new(drop::Shared::default()));
            let opts = SurfaceOptions {
                title: &title,
                rect: [0, 0, (geometry::window_width() * 1.5) as i32, 900],
                layer: if preview { Layer::Top } else { Layer::Bottom },
                no_activate: true,
                show: false,
                backdrop: Backdrop::Transparent,
            };
            let shared = drop.clone();
            let view_shelf = shelf.clone();
            let build = move |window: &mut gpui::Window, cx: &mut Context<ShelfView>, hwnd: isize| {
                if !preview && hwnd != 0 {
                    if first {
                        window::prepare(hwnd, wake_fn(&waker));
                    } else {
                        window::prepare_other(hwnd);
                    }
                    let target = drop::Target { shared: shared.clone(), wake: Arc::new(wake_fn(&waker)) };
                    if let Err(e) = transfer::target::register(hwnd, Box::new(target)) {
                        log::line(format!("no drop target: {e}"));
                    }
                }
                ShelfView::new(view_shelf, hwnd, window, cx)
            };
            let title_made = title.clone();
            surface::open_surface(cx, opts, build, move |made, cx| {
                let title = title_made;
                let handle = match made {
                    Ok(h) => h,
                    Err(e) => {
                        log::line(format!("could not open a shelf window: {e}"));
                        shelf.update(cx, |s, _| s.opening.retain(|d| *d != device));
                        if first {
                            log::line("no shelf window: quitting");
                            cx.quit();
                        }
                        return;
                    }
                };
                let hwnd = handle.update(cx, |v, _, _| v.hwnd()).unwrap_or(0);
                log::line(format!("window for {title}"));
                shelf.update(cx, |s, cx| {
                    s.opening.retain(|d| *d != device);
                    let win = Win { device, title, hwnd, handle, drop, monitor: None, placed: None, placed_for: None, shown: false };
                    // The first window first.
                    if first {
                        s.wins.insert(0, win);
                    } else {
                        s.wins.push(win);
                    }
                    window::ask_layout();
                    s.on_wake(cx);
                });
            });
        });
    }

    /// Closes another monitor's window: its glass, drop target and manners first.
    fn close_win(&mut self, w: Win, cx: &mut Context<Self>) {
        if self.fan_on == Some(w.hwnd) {
            self.close_fan(false);
            self.fan_on = None;
            self.drawn = None;
        }
        unsafe {
            let _ = windows::Win32::System::Ole::RevokeDragDrop(HWND(w.hwnd as *mut _));
        }
        window::forget(w.hwnd);
        let _ = w.handle.update(cx, |v, window, _| {
            v.close();
            window.remove_window();
        });
        log::line(format!("closed {}", w.title));
    }

    /// Look at the monitors and bring the windows in line: which monitors have a shelf (the
    /// setting; the primary alone while the shelf is off), each window on its monitor's edge.
    fn lay_out(&mut self, cx: &mut Context<Self>) {
        let monitors = crate::test_monitor::restrict(shellman_core::monitors::all());
        let on = if self.settings.shelf_shown() { self.settings.shelf.on } else { ShelfOn::Primary };
        let (primary, others) = displays::split(displays::targets(on, &monitors));
        let names: Vec<String> = monitors
            .iter()
            .map(|m| {
                let r = m.rect;
                format!("{} {}x{} at {},{} {}%", m.device, r.right - r.left, r.bottom - r.top, r.left, r.top, (m.scale * 100.0).round())
            })
            .collect();
        log::line(format!("monitors: {}; shelves on {on:?}", names.join("; ")));
        let have: Vec<String> = self.wins.iter().filter_map(|w| w.device.clone()).chain(self.opening.iter().flatten().cloned()).collect();
        let want: Vec<String> = others.iter().map(|m| m.device.clone()).collect();
        let plan = displays::reconcile(&have, &want);
        let (gone, kept): (Vec<Win>, Vec<Win>) = std::mem::take(&mut self.wins)
            .into_iter()
            .partition(|w| w.device.as_ref().is_some_and(|d| plan.close.contains(d)));
        self.wins = kept;
        for w in gone {
            self.close_win(w, cx);
        }
        for device in &plan.open {
            // Never the first window's title, which is how the desktop finds the shelf.
            let title = format!("{} {device}", shellman_core::desktop_menu::shelf_title());
            self.open_win(Some(device.clone()), title, cx);
        }
        for w in self.wins.iter_mut() {
            w.monitor = match &w.device {
                None => primary.clone(),
                Some(d) => others.iter().find(|m| &m.device == d).cloned(),
            };
            w.placed = None;
        }
        for i in 0..self.wins.len() {
            let want = self.want(i);
            self.place_win(i, want);
        }
        self.widgets.update(cx, |w, cx| w.lay_out(&monitors, cx));
        arrange::forget_pieces();
        if let Some(bar) = self.bar {
            let _ = bar.update(cx, |b, _, cx| {
                b.follow(&monitors);
                cx.notify();
            });
        }
        self.laid_out = true;
        // Whether a fullscreen app covers each window's monitor.
        window::request_check();
    }

    /// What window `i` is placed for: the edge, the number of stacks and the shelf's place.
    pub fn want(&self, i: usize) -> (Edge, usize, Option<Pin>) {
        let pin = self.wins[i].monitor.as_ref().and_then(|m| arrange::arrangement(&self.settings, &arrange_place::key(m)).shelf);
        (self.edge(), self.settings.stacks().len(), pin)
    }

    /// Put window `i` on its monitor's edge, sized for its shelf; shown the first time.
    pub fn place_win(&mut self, i: usize, (edge, stacks, pin): (Edge, usize, Option<Pin>)) {
        let preview = self.preview;
        let w = &mut self.wins[i];
        w.placed_for = Some((edge, stacks, pin));
        let Some(placement) = w.monitor.as_ref().and_then(|m| displays::place(m, edge, stacks, pin)) else {
            w.placed = None;
            return;
        };
        window::place(w.hwnd, placement.rect);
        w.placed = Some(placement);
        if !w.shown {
            w.shown = true;
            // In from the edge it sits on.
            let from = match edge {
                Edge::Left => shellman_gpui::motion::From::Left,
                Edge::Right => shellman_gpui::motion::From::Right,
            };
            window::show(w.hwnd, preview, shellman_gpui::motion::EDGE.from(from));
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let look = Appearance::load_or(self.look);
        if look != self.look {
            self.look = crate::look::current();
        }
        let settings = settings_for(self.preview);
        if settings != self.settings {
            let moved = settings.shelf.edge != self.settings.shelf.edge;
            // Which monitors have widgets, and how tall each window is.
            if self.widgets.update(cx, |w, cx| w.apply(&settings, cx)) {
                window::ask_layout();
            }
            let relaid = settings.shelf.on != self.settings.shelf.on
                || settings.shelf_shown() != self.settings.shelf_shown()
                || settings.stacks().len() != self.settings.stacks().len();
            self.settings = settings;
            if moved {
                self.close_fan(false);
            }
            if moved || relaid {
                window::ask_layout();
            }
        }
    }

    /// Everything that wakes the shelf ends up here: take in what changed, then draw again.
    pub fn on_wake(&mut self, cx: &mut Context<Self>) {
        if !self.config_watch.poll().is_empty() {
            self.reload(cx);
        }
        if window::take_look() {
            self.look = crate::look::current();
        }
        if window::take_layout() || !self.laid_out {
            self.lay_out(cx);
        }
        if std::mem::take(&mut self.arrange_at_start) {
            self.begin_arrange(cx);
        }
        if let (Some(stack), Some(first)) = (self.fan_at_start, self.wins.first().map(|w| w.hwnd)) {
            if self.wins[0].placed.is_some() {
                self.fan_at_start = None;
                self.open_fan(stack, first);
            }
        }
        self.stacks.set_active(self.settings.shelf_shown(), &self.folders);
        self.stacks.poll();
        self.thumbs.poll();
        // The desktop asked for its menu: an open fan closes first.
        if let Some(at) = window::take_menu() {
            self.close_fan(false);
            self.menu_at = Some(at);
            let can_paste = transfer::clip::state().can_paste();
            log::line(format!("menu at {at:?}"));
            let shelf = cx.weak_entity();
            let entries = menu::menu_entries(&menu::entries(can_paste));
            self.menu = Some(glass_menu::open(cx, Anchor::at(at.0, at.1), entries, move |action, cx| {
                log::line(format!("menu: {action:?}"));
                let _ = shelf.update(cx, |s, cx| s.run(action, cx));
            }));
        }
        if self.menu.as_ref().is_some_and(|m| !m.is_open()) {
            self.menu = None;
        }
        let dropped: Vec<_> = self
            .wins
            .iter()
            .flat_map(|w| w.drop.lock().map(|mut d| std::mem::take(&mut d.dropped)).unwrap_or_default())
            .collect();
        if !dropped.is_empty() {
            if let Some(dir) = self.folders.drop_target(&self.settings.shelf.drop_to) {
                std::thread::spawn(move || {
                    for (payload, effect) in dropped {
                        actions::dropped(payload, &dir, effect);
                    }
                });
            }
        }
        if window::take_resumed() {
            log::line("resumed: reading the widgets' data again");
            self.widgets.update(cx, |w, _| w.refresh());
        }
        self.refresh_all(cx);
    }

    /// Have every window drawn again: the shelves, the widgets and the bar.
    pub fn refresh_all(&mut self, cx: &mut Context<Self>) {
        self.widgets.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    /// Open `stack`'s fan on the window `hwnd` (whose shelf was clicked).
    pub fn open_fan(&mut self, stack: Stack, hwnd: isize) {
        // One fan at a time: one open on another monitor's shelf closes there.
        let switching = self.open.is_some();
        if let Some(other) = self.fan_on {
            if other != hwnd && !self.preview {
                window::set_raised(other, false);
            }
        }
        self.fan_on = Some(hwnd);
        // The click that opened this fan is no click outside it.
        let _ = outside::take_click();
        self.open = Some(stack);
        self.drawn = Some(stack);
        self.fan_focused = false;
        if self.preview {
            return;
        }
        window::set_raised(hwnd, true);
        let waker = self.waker.clone();
        outside::start(move || waker.wake());
        // The focus, for Esc (the click on the shelf lets this process take it).
        unsafe {
            let front = GetForegroundWindow();
            if front.0 as isize != hwnd && !switching {
                self.before = (!front.is_invalid()).then_some(front.0 as isize);
            }
        }
        window::focus(hwnd);
    }

    /// Close the open fan. With `give_back`, the window that had the focus before gets it back,
    /// if the shelf still has it (a click on another window has already moved it there).
    pub fn close_fan(&mut self, give_back: bool) {
        if self.open.take().is_none() {
            return;
        }
        if self.preview {
            return;
        }
        outside::stop();
        let before = self.before.take();
        let fan = self.fan_on.unwrap_or(0);
        if give_back && unsafe { GetForegroundWindow() }.0 as isize == fan {
            if let Some(b) = before {
                window::focus(b);
            }
        }
    }

    /// What the pointer (or the keyboard) asked for on the window `hwnd`, at `scale` pixels per
    /// point.
    pub fn act(&mut self, event: Event, hwnd: isize, scale: f32) {
        match event {
            Event::Toggle(s) if self.open == Some(s) => self.close_fan(true),
            Event::Toggle(s) => self.open_fan(s, hwnd),
            Event::Open(path) => {
                self.close_fan(false);
                actions::open(&path);
            }
            Event::OpenFolder(s) => {
                self.close_fan(false);
                if let Some(dir) = self.stacks.folder(s) {
                    actions::open_in_files(&dir);
                }
            }
            Event::DragOut(path) => {
                if !self.dragging.swap(true, Ordering::AcqRel) {
                    let image = crate::drag_image::render(&path, scale);
                    log::line(format!("drag out {} (picture {})", path.display(), image.is_some()));
                    let (dragging, waker) = (self.dragging.clone(), self.waker.clone());
                    transfer::drag::start(hwnd, vec![path], image, COPY | MOVE | LINK, move |e| {
                        log::line(format!("drag ended: effect {} cancelled {}", e.effect, e.cancelled));
                        dragging.store(false, Ordering::Release);
                        waker.wake();
                    });
                }
            }
        }
    }

    fn run(&mut self, action: Action, cx: &mut Context<Self>) {
        let Some(dir) = self.folders.desktop.clone() else {
            log::line("no Desktop folder");
            return;
        };
        match action {
            Action::NewFolder | Action::NewText | Action::NewNote => {
                let what = match action {
                    Action::NewFolder => actions::New::Folder,
                    Action::NewText => actions::New::Text,
                    _ => actions::New::Note,
                };
                match actions::create(&dir, what) {
                    Ok(p) => log::line(format!("new {}", p.display())),
                    Err(e) => log::line(format!("new {what:?} in {}: {e}", dir.display())),
                }
                self.stacks.refresh(Stack::Desktop);
            }
            Action::Paste => {
                std::thread::spawn(move || actions::paste(&dir));
            }
            Action::OpenInFiles => actions::open_in_files(&dir),
            Action::Terminal => {
                std::thread::spawn(move || match shellman_core::terminal::open_at(&dir) {
                    Ok(how) => log::line(format!("terminal: {how} in {}", dir.display())),
                    Err(e) => log::line(format!("terminal: {e}")),
                });
            }
            Action::Wallpaper => {
                std::thread::spawn(wallpaper::change);
            }
            Action::EditDesktop => self.begin_arrange(cx),
            Action::DesktopSettings => actions::settings("desktop"),
            Action::DisplaySettings => actions::settings("display"),
        }
        self.refresh_all(cx);
    }

    /// The shelf's edge now: arrange mode's while arranging.
    pub fn edge(&self) -> Edge {
        arrange::edge(&self.settings)
    }

    /// Start arrange mode, its bar on the monitor the menu was opened on (or the primary).
    pub fn begin_arrange(&mut self, cx: &mut Context<Self>) {
        if arrange::active() {
            return;
        }
        self.close_fan(false);
        let monitors = crate::test_monitor::restrict(shellman_core::monitors::all());
        let at = self.menu_at;
        let on: Option<Monitor> = at
            .and_then(|(x, y)| monitors.iter().find(|m| m.rect.left <= x && x < m.rect.right && m.rect.top <= y && y < m.rect.bottom))
            .or_else(|| monitors.iter().find(|m| m.primary))
            .or(monitors.first())
            .cloned();
        let Some(on) = on else {
            log::line("arrange: no monitor");
            return;
        };
        log::line(format!("arrange: started, bar on {}", on.device));
        arrange::begin(&self.settings);
        if self.bar.is_none() {
            // Shown once made, if arrange mode is still on.
            if !self.bar_opening {
                self.bar_opening = true;
                let shelf = cx.entity().downgrade();
                bar::open(cx.entity(), self.preview, cx, move |made, cx| {
                    let Some(shelf) = shelf.upgrade() else { return };
                    shelf.update(cx, |s, cx| {
                        s.bar_opening = false;
                        s.bar = made;
                        if arrange::active() {
                            s.show_bar(on, cx);
                            s.refresh_all(cx);
                        }
                    });
                });
            }
        } else {
            self.show_bar(on, cx);
        }
        self.refresh_all(cx);
    }

    /// Shows arrange mode's bar on `on`.
    fn show_bar(&mut self, on: Monitor, cx: &mut Context<Self>) {
        let shown = self.bar.and_then(|b| b.update(cx, |b, window, cx| b.show(on, window, cx)).ok()).unwrap_or(false);
        if !shown {
            // Without the bar there are no controls and no keyboard: arrange mode does not go on.
            arrange::cancel();
        }
    }

    /// What the bar asked for.
    pub fn arrange_action(&mut self, action: bar::Action, cx: &mut Context<Self>) {
        match action {
            bar::Action::Reset => {
                log::line("arrange: reset");
                arrange::reset();
            }
            bar::Action::Cancel => {
                log::line("arrange: cancelled");
                arrange::cancel();
                self.hide_bar(cx);
            }
            bar::Action::Done => {
                self.hide_bar(cx);
                let Some((arranged, edge)) = arrange::end() else { return };
                // Saved over what is in the file now (Settings may have changed something since).
                let mut s = if self.preview { self.settings.clone() } else { DesktopSettings::try_load().unwrap_or_else(|_| self.settings.clone()) };
                s.arrange = arranged;
                s.shelf.edge = edge;
                if self.preview {
                    log::line("arrange: preview, not saved");
                } else {
                    s.save();
                    log::line(format!("arrange: saved {} monitor(s), shelf on the {edge:?} edge", s.arrange.len()));
                }
                // What the file watcher will read back, so it changes nothing.
                self.widgets.update(cx, |w, cx| w.apply(&s, cx));
                self.settings = s;
            }
        }
        self.refresh_all(cx);
    }

    fn hide_bar(&mut self, cx: &mut Context<Self>) {
        if let Some(b) = self.bar {
            let _ = b.update(cx, |b, _, cx| {
                b.hide();
                cx.notify();
            });
        }
    }

    /// The local offset from UTC now, in seconds.
    pub fn offset() -> i64 {
        use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
        let mut tz = TIME_ZONE_INFORMATION::default();
        let id = unsafe { GetTimeZoneInformation(&mut tz) };
        // 2: daylight saving time is in effect.
        let bias = tz.Bias + if id == 2 { tz.DaylightBias } else { tz.StandardBias };
        -(bias as i64) * 60
    }

    /// The window `hwnd`'s place in `wins`.
    pub fn index_of(&self, hwnd: isize) -> Option<usize> {
        self.wins.iter().position(|w| w.hwnd == hwnd)
    }

    /// In arrange mode, follow a drag of window `i`'s shelf: the pin and the edge it is dragged to.
    pub fn follow_drag(&mut self, i: usize) {
        let Some(m) = self.wins[i].monitor.clone() else { return };
        let key = arrange_place::key(&m);
        if let Some(moved) = arrange::dragged(&key, Item::Shelf) {
            let work = arrange_place::work(&m);
            let h = geometry::shelf_height(self.settings.stacks().len());
            let top = arrange_place::snap_shelf(moved.top(), h, work, &arrange::others(&key, Item::Shelf));
            arrange::edit(&key, |a| a.shelf = Some(arrange_place::pin_for(top, work.top(), work.bottom(), h)));
            arrange::set_edge(arrange_place::edge_at(arrange::cursor_on(&m).x, work));
        }
    }

    /// In arrange mode, the shelf of window `i` as a piece: say where it is, and give its
    /// rectangle on the monitor (monitor points).
    pub fn report_shelf(&self, i: usize) -> Option<Rect> {
        let m = self.wins[i].monitor.clone()?;
        let key = arrange_place::key(&m);
        let a = arrange::arrangement(&self.settings, &key);
        let rect = arrange_place::shelf_rect(arrange_place::work(&m), self.edge(), self.settings.stacks().len(), a.shelf);
        arrange::report(arrange::Piece { key, item: Item::Shelf, display: arrange_place::display_name(&m), rect, work: arrange_place::work(&m) });
        Some(rect)
    }

    /// The window `hwnd` asks for its shelf to be dragged (arrange mode): it starts now.
    pub fn start_shelf_drag(&mut self, hwnd: isize, cx: &mut Context<Self>) {
        let Some(i) = self.index_of(hwnd) else { return };
        let Some(m) = self.wins[i].monitor.clone() else { return };
        if let Some(rect) = self.report_shelf(i) {
            arrange::start_drag(&arrange_place::key(&m), Item::Shelf, rect, m.scale);
        }
        self.refresh_all(cx);
    }

    /// Have the window move from the arrange drag on: placed again while its pin changes.
    pub fn replace_if_moved(&mut self, i: usize) {
        let want = self.want(i);
        if self.wins[i].placed.is_none() || self.wins[i].placed_for != Some(want) {
            self.place_win(i, want);
        }
    }

    /// Whether the open fan (on `hwnd`) should close this frame, and close it then.
    pub fn check_fan(&mut self, hwnd: isize, focused: bool, shown: bool) {
        if self.open.is_none() || self.fan_on != Some(hwnd) {
            return;
        }
        self.fan_focused |= focused;
        let dragging = self.dragging.load(Ordering::Acquire);
        if (!self.preview && outside::take_click()) || (self.fan_focused && !focused && !dragging) || !shown {
            self.close_fan(false);
        }
    }

    /// Up or down for the window `hwnd`: above the apps while arranging or while its fan is
    /// open; at desktop level otherwise.
    pub fn keep_level(&self, hwnd: isize) {
        if self.preview {
            return;
        }
        if arrange::active() {
            window::set_raised(hwnd, true);
        } else if self.fan_on != Some(hwnd) {
            window::set_raised(hwnd, false);
        }
    }

    /// The fan on `hwnd` has finished closing: back to desktop level.
    pub fn fan_closed(&mut self, hwnd: isize) {
        if self.fan_on == Some(hwnd) && self.open.is_none() && self.drawn.take().is_some() {
            if !self.preview {
                window::set_raised(hwnd, false);
            }
            self.fan_on = None;
        }
    }
}
