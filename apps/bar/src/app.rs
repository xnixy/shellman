//! The bar process's state and its windows.
//!
//! One window list, one icon cache, one set of pins, drawn by many windows: a top bar and a dock
//! per monitor, each dock's preview panel, the notifications and the calendar. All of it lives in
//! one GPUI entity, the [`Shell`]; each window is a [`view::SurfaceView`] whose frame asks the
//! shell to draw its part (`Shell::frame`). The shell's own work (monitors, settings, the look,
//! the window list, timers: what the old host window's frames used to do) runs in
//! [`Shell::tick`], when something wakes it (`wake`); it then repaints only the windows that show
//! what changed. At rest nothing runs.
//!
//! Windows are opened and closed outside the shell's update (GPUI draws a new window at once, and
//! its frame needs the shell), from a deferred `sync_windows`.

use crate::bars::{self, Bars, Kind};
use crate::monitors::{self, layout};
use crate::reserve::Mode;
use crate::shape::surface;
use crate::tray::view::Place;
use crate::ui::{islands, Ui};
use crate::view::{Key, SurfaceView};
use crate::workarea::HiddenMinimized;
use crate::{calpanel, dock, host, notify, place, preview, topbar, wake};
use gpui::{App, AppContext, Context, Entity, WeakEntity, WindowHandle};
use shellman_core::settings::bar::{BarSettings, TrayMonitors};
use shellman_core::winlist::fullscreen::foreground_covers_monitor_of;
use shellman_gpui::menu::{self, Anchor, Menu};
use shellman_gpui::surface::{self as gsurface, Backdrop, Layer, SurfaceOptions};
use shellman_ui::appearance::Appearance;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How the bar was started.
#[derive(Clone, Copy, Debug)]
pub struct Start {
    /// `--no-shell`: beside a bar that is already the shell.
    pub test: bool,
    /// `--gpui-preview`: the surfaces on screen with sample data and no shell-wide effects.
    pub preview: bool,
    pub mode: Mode,
}

/// Reads the look from disk and applies it, with `SHELLMAN_FORCE_LIGHT` to look at the light
/// palette without changing Windows' setting.
pub fn apply_look() -> Appearance {
    let look = shellman_gpui::init_theme();
    if std::env::var_os("SHELLMAN_FORCE_LIGHT").is_some() {
        shellman_ui::theme::set_light(true);
    }
    look
}

/// The calendar island's line, from where the calendar stands.
fn calendar_status(live: &crate::live::Live) -> calpanel::month::Status {
    use calpanel::month::Status;
    use shellman_core::calendar::feed::CalStatus;
    if !live.calendar_set_up() {
        return Status::NotConnected;
    }
    match (&live.cal.calendar, live.cal.snapshot.is_some()) {
        (CalStatus::SignInFailed, _) => Status::SignInFailed,
        (CalStatus::NotConnected, _) => Status::NotConnected,
        (_, true) => Status::Ready,
        (CalStatus::Unreachable(_), false) => Status::Unreachable,
        (_, false) => Status::Connecting,
    }
}

fn now_utc() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// One open window.
struct Win {
    handle: WindowHandle<SurfaceView>,
    view: WeakEntity<SurfaceView>,
    hwnd: isize,
}

pub struct Shell {
    me: WeakEntity<Shell>,
    start: Start,
    pub dock: dock::Dock,
    pub top: topbar::TopBar,
    pub bars: Bars,
    pub preview: preview::Preview,
    pub notify: notify::Notify,
    /// The calendar panel under the clock.
    pub calendar: calpanel::CalPanel,
    /// The bell's right-click menu, and what it picked (taken by the next top bar frame).
    bell_menu: Option<Menu<topbar::bell::Choice>>,
    bell_pick: Rc<Cell<Option<topbar::bell::Choice>>>,
    /// The calendar and what is playing, for the "now" pill and the calendar.
    pub live: crate::live::Live,
    look: Appearance,
    look_watch: shellman_core::watch::Watcher,
    settings: BarSettings,
    _minimized: Option<HiddenMinimized>,
    /// The notifications badge the top bars last showed.
    badge: notify::Badge,
    /// The live data has been told the settings once.
    live_configured: bool,
    /// While a panel (notifications or calendar) is open: a click outside it or Esc closes it.
    dismiss: Option<shellman_core::dismiss::Watch>,
    /// Set by Win+N (the switcher's hook signals a named event).
    summoned: Arc<AtomicBool>,
    /// The number of a Win+1 ... 9 not yet acted on, 0 for none (named events too).
    dock_key: Arc<AtomicU8>,
    /// Every window, by what it shows.
    windows: HashMap<Key, Win>,
    /// Windows asked of GPUI and not made yet (it makes them on its next turn).
    opening: HashSet<Key>,
    /// A `sync_windows` is on its way.
    syncing: bool,
    /// When the process started (the panels' windows are made ahead 2 s in).
    started: Instant,
    ahead: bool,
    /// When the host's timer is set to run next.
    timer: Option<Instant>,
}

impl Shell {
    pub fn new(start: Start, tray: Option<crate::tray::Tray>, minimized: Option<HiddenMinimized>, look: Appearance, cx: &mut Context<Self>) -> Self {
        // Follow the look live: Settings saves it when you change the accent or glass. The same
        // folder holds the dock's pins and the bar's settings.
        let look_watch = shellman_core::watch::Watcher::notify_quick(host::request_frame);
        if let Some(dir) = shellman_ui::appearance::file().and_then(|f| f.parent().map(|p| p.to_path_buf())) {
            look_watch.set_dirs(vec![dir]);
        }
        let (summoned, dock_key) = if start.preview {
            (Arc::default(), Arc::default())
        } else {
            (notify::summon::start(host::request_frame), dock::numkey::start(host::request_frame))
        };
        Self {
            me: cx.entity().downgrade(),
            start,
            dock: dock::Dock::new(start.preview),
            top: topbar::TopBar::new(tray, start.test || start.preview, start.preview),
            bars: Bars::new(start.mode),
            preview: preview::Preview::new(),
            notify: notify::Notify::new(dnd_was_on(), start.preview),
            calendar: calpanel::CalPanel::new(),
            bell_menu: None,
            bell_pick: Rc::default(),
            live: crate::live::Live::default(),
            look,
            look_watch,
            settings: BarSettings::load(),
            _minimized: minimized,
            badge: notify::Badge::default(),
            live_configured: false,
            dismiss: None,
            summoned,
            dock_key,
            windows: HashMap::new(),
            opening: HashSet::new(),
            syncing: false,
            started: Instant::now(),
            ahead: false,
            timer: None,
        }
    }

    /// Something woke the shell: run the host's work if asked (or due), then repaint the
    /// windows named.
    pub fn on_wake(&mut self, cx: &mut Context<Self>) {
        let mut bits = wake::take();
        let now = Instant::now();
        if let Some(due) = wake::take_due() {
            if due <= now {
                bits |= wake::HOST;
            } else {
                self.schedule(due, cx);
            }
        }
        if self.timer.is_some_and(|t| t <= now) {
            self.timer = None;
            bits |= wake::HOST;
        }
        if bits & wake::HOST != 0 {
            self.tick(cx);
            bits |= wake::take();
        }
        self.repaint(bits, cx);
        run_soon(cx);
    }

    /// Run the host's work at `at`.
    fn schedule(&mut self, at: Instant, cx: &mut Context<Self>) {
        if self.timer.is_some_and(|t| t <= at) {
            return;
        }
        self.timer = Some(at);
        let wait = at.saturating_duration_since(Instant::now());
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(wait).await;
            wake::wake(wake::HOST);
        })
        .detach();
    }

    /// Repaint the windows `bits` names.
    fn repaint(&self, bits: u32, cx: &mut App) {
        if bits & !wake::HOST == 0 {
            return;
        }
        let tray_everywhere = self.settings.tray == TrayMonitors::All;
        for (key, win) in &self.windows {
            let wanted = match key {
                Key::Top(device) => {
                    bits & wake::TOPS != 0 || (bits & wake::TRAY != 0 && (tray_everywhere || self.is_primary(device)))
                }
                Key::Dock(_) => bits & wake::DOCKS != 0,
                Key::Preview(_) => bits & wake::PREVIEW != 0,
                Key::Notify => bits & wake::NOTIFY != 0,
                Key::Calendar => bits & wake::CALENDAR != 0,
            };
            if wanted {
                if let Some(view) = win.view.upgrade() {
                    cx.notify(view.entity_id());
                }
            }
        }
    }

    fn is_primary(&self, device: &str) -> bool {
        self.bars.views().any(|(v, d, primary)| v.kind == Kind::Top && d == device && primary)
    }

    /// One frame of one window.
    pub fn frame(&mut self, key: &Key, ui: &mut Ui, cx: &mut Context<Self>) {
        match key {
            Key::Top(device) => {
                let primary = self.is_primary(device);
                self.top_frame(ui, cx, device, primary);
            }
            Key::Dock(device) => self.dock_frame(ui, cx, device),
            Key::Preview(device) => self.preview_frame(ui, device),
            Key::Notify => self.notify_frame(ui, cx),
            Key::Calendar => self.calendar_frame(ui),
        }
    }

    fn top_frame(&mut self, ui: &mut Ui, cx: &mut Context<Self>, device: &str, primary: bool) {
        self.dock.catch_up();
        let front = self.dock.front_window().cloned();
        let icon = front.as_ref().and_then(|_| self.dock.front_icon());
        let hwnd = self.bars.top_hwnd(device).unwrap_or(0);
        surface::set_style(hwnd, bars::top_style());
        let origin = (hwnd != 0).then(|| bars::client_origin(hwnd)).flatten();
        let front_hwnd = front.as_ref().map(|w| w.hwnd);
        // The notifications list and the calendar close when another app comes forward.
        self.notify.front_is(front_hwnd);
        self.calendar.front_is(front_hwnd);
        self.top.badge = self.notify.badge();
        self.top.calendar_open = self.calendar.is_open();
        if host::take_power() {
            self.top.power_changed();
        }
        // What the "now" pill shows: worked out here, cheaply, in every top bar's frame (the
        // countdown moves on with the clock's minute repaint).
        let settings = self.top.settings();
        let shown = self.now_pill(&settings);
        if self.top.pill.update(shown, Instant::now()) {
            // Another bar may have taken the change first; the rest follow.
            wake::wake(wake::TOPS);
        }
        let front = front.as_ref().map(|window| topbar::Front { window, icon });
        let place = Place { device, primary, origin };
        let isles = self.top.frame(ui, front, surface::composed(hwnd), &place);
        // The calendar hangs under the bar's clock island (the second), notifications under its
        // bell: the panels under the ones that were clicked, toasts under the bell of the display
        // they go to.
        let ppp = ui.scale();
        if let Some(o) = origin {
            let also = isles.get(3).map(|pill| notify::layout::screen_rect(o, pill.rect, ppp));
            if let Some(clock) = isles.get(1) {
                let anchor = notify::layout::clock_anchor(o, clock.rect.center().x, clock.rect.bottom(), ppp);
                let rect = notify::layout::screen_rect(o, clock.rect, ppp);
                self.calendar.set_clock(device, notify::target::Clock { anchor, rect, also });
            }
            if let (Some(bell), Some(right)) = (self.top.bell_rect, isles.get(2)) {
                let anchor = notify::layout::clock_anchor(o, bell.center().x, right.rect.bottom(), ppp);
                let rect = notify::layout::screen_rect(o, bell, ppp);
                self.notify.set_bell(device, primary, notify::target::Clock { anchor, rect, also: None });
            }
        }
        let today = shellman_core::calendar::month::local_day(now_utc(), &|t| self.live.offset(t));
        if self.top.take_clock_click() {
            self.notify.close_list();
            self.calendar.toggle(today, front_hwnd, device);
        }
        match self.top.take_bell() {
            Some(topbar::bell::Asked::Toggle) => {
                self.calendar.close();
                self.notify.toggle_list(front_hwnd, device);
            }
            Some(topbar::bell::Asked::Menu) => {
                if let Some(bell) = self.top.bell_rect {
                    let entries = topbar::bell::menu(&settings, now_utc());
                    let pick = self.bell_pick.clone();
                    let anchor = Anchor::under(ui.window(), crate::ui::bounds(bell));
                    self.bell_menu = Some(menu::open(cx, anchor, entries, move |choice, _| {
                        pick.set(Some(choice));
                        wake::wake(wake::HOST);
                    }));
                }
            }
            None => {}
        }
        match self.top.take_asked() {
            Some(topbar::now::Asked::Media(action)) => self.live.act(action),
            Some(topbar::now::Asked::Day(day)) => {
                self.notify.close_list();
                self.calendar.open_on(day, front_hwnd, device);
            }
            // The copy dialog, or the app asking for attention (coming forward answers it).
            Some(topbar::now::Asked::Window(hwnd)) => notify::window::raise(hwnd),
            None => {}
        }
        // The whole window stays the bar's: a click between the islands lands on it and does
        // nothing (the space is reserved anyway).
        surface::set_islands(hwnd, &islands::glass(&isles), ui.scale(), false, None);
    }

    /// Carry out a pick from the bell's menu: do-not-disturb is saved with the bar's settings
    /// (every bar follows the file), the settings open on the Top bar page.
    fn bell_choice(&mut self, choice: topbar::bell::Choice) {
        use topbar::bell::Choice;
        let now = now_utc();
        let mut s = BarSettings::load();
        match choice {
            Choice::Dnd => {
                s.do_not_disturb = !s.dnd_at(now);
                s.dnd_until = None;
            }
            Choice::DndHour => {
                s.do_not_disturb = true;
                s.dnd_until = Some(now + 3600);
            }
            Choice::DndTomorrow => {
                let offset = |t: i64| self.live.offset(t);
                let tomorrow = shellman_core::calendar::month::local_day(now, &offset) + 1;
                let guess = tomorrow * 86_400;
                s.do_not_disturb = true;
                s.dnd_until = Some(guess - offset(guess - offset(guess)));
            }
            Choice::Settings => {
                shellman_core::sibling::start_with("settings", &["--page", "top-bar"]);
                return;
            }
        }
        s.save();
        host::request_frame();
    }

    /// What the "now" pill should show now.
    fn now_pill(&self, settings: &BarSettings) -> Option<topbar::now::pick::Shown> {
        let live = &self.live;
        let snapshot = live.cal.snapshot.as_ref().filter(|_| live.calendar_set_up());
        let tasks = topbar::now::feed::tasks(self.dock.windows());
        let inputs = topbar::now::pick::Inputs {
            settings: settings.now,
            events: snapshot.map(|s| (s.instances.as_slice(), s.calendars.as_slice())),
            media: live.playing.as_ref(),
            paused_since: live.paused_since,
            tasks: &tasks,
            now: now_utc(),
            h24: live.h24(),
        };
        topbar::now::pick::pick(&inputs, &|t| live.offset(t))
    }

    /// Lay the open preview panel out for its app's current windows.
    fn update_preview(&mut self) {
        if let Some(app) = self.preview.app_id() {
            self.preview.update(self.dock.windows_of(&app));
        }
    }

    /// A frame of the preview panel: the hovered app's windows, drawn, and what was clicked.
    fn preview_frame(&mut self, ui: &mut Ui, device: &str) {
        self.dock.catch_up();
        self.update_preview();
        let dock = &mut self.dock;
        match self.preview.frame(ui, device, &mut |path| dock.icon(path)) {
            Some(preview::Action::Show(hwnd)) => {
                dock::Dock::show_window(hwnd);
                self.preview.dismiss();
            }
            Some(preview::Action::Close(hwnd)) => dock::close_window(hwnd),
            None => {}
        }
    }

    /// A frame of the notifications window.
    fn notify_frame(&mut self, ui: &mut Ui, cx: &mut App) {
        self.dock.catch_up();
        let dock = &mut self.dock;
        let windows = dock.front_windows();
        let running = || crate::notify::Running(windows.clone());
        self.notify.frame(ui, cx, &mut |path| dock.icon(path), &running);
    }

    /// A frame of the calendar panel: the month's events from the regular reading and any month
    /// read on demand (asked for here, once per month shown).
    fn calendar_frame(&mut self, ui: &mut Ui) {
        use shellman_core::calendar::month::{self, Grid, WeekRule};
        let rule = WeekRule::from_windows(self.live.intl.first_week);
        let first_day = self.live.intl.first_day;
        let view = &self.calendar.view;
        let grid = Grid::new(view.year, view.month, first_day, rule);
        let (from, to) = month::utc_range(&grid);
        if self.calendar.is_open() && self.live.calendar_ready() {
            self.live.want(from, to);
        }
        let weeks = self.top.settings().week_numbers.shown(self.live.intl.first_week);
        let live = &self.live;
        let snapshot = live.cal.snapshot.as_ref();
        let regular = snapshot.map_or(&[][..], |s| s.instances.as_slice());
        let instances = shellman_core::calendar::span::merged(regular, &live.cal.spans, from, to);
        let offset = |t: i64| live.offset(t);
        let data = calpanel::month::Data {
            status: calendar_status(live),
            instances,
            calendars: snapshot.map_or(&[][..], |s| s.calendars.as_slice()),
            offset: &offset,
            h24: live.h24(),
            first_day,
            rule,
            weeks,
            today: month::local_day(now_utc(), &offset),
        };
        self.calendar.frame(ui, &data);
        if std::mem::take(&mut self.calendar.asked_settings) {
            // Settings › Desktop holds the calendar account (with the widgets that use it too).
            shellman_core::sibling::start_with("settings", &["--page", "desktop"]);
        }
    }

    fn dock_frame(&mut self, ui: &mut Ui, cx: &mut Context<Self>, device: &str) {
        let Some(hwnd) = self.bars.dock_hwnd(device) else { return };
        let hover = self.dock.frame(ui, cx, hwnd, device);
        let blocked = menu::any_open();
        self.preview.hover_dock(device, hover, hwnd, ui.scale(), blocked);
    }

    /// The host's work: what the old host window's frames did. Runs when something woke the
    /// host (a watcher, a hook, a timer, Windows' messages) and never per bar frame.
    pub fn tick(&mut self, cx: &mut Context<Self>) {
        if let Some(choice) = self.bell_pick.take() {
            self.bell_choice(choice);
        }
        let mut layout_needed = host::take_layout();
        let mut wake_all = false;
        let changed_files = !self.look_watch.poll().is_empty();
        if changed_files || !self.live_configured {
            // The calendar account lives in the desktop's settings, in the same folder.
            self.live_configured = true;
            let live_wake: Arc<dyn Fn() + Send + Sync> = Arc::new(host::request_frame);
            let bar = BarSettings::load();
            if !self.start.preview {
                self.live.configure(&bar, &shellman_core::settings::desktop::DesktopSettings::load(), &live_wake);
            }
        }
        let (cal_changed, media_changed) = self.live.poll();
        if cal_changed || media_changed {
            // The pill decides in the bars' frames whether it shows anything new.
            wake::wake(wake::TOPS | wake::CALENDAR);
        }
        if changed_files || host::take_look() {
            // The same folder holds the dock's pins and the bar's settings.
            self.dock.reload_pins();
            self.top.reload_settings();
            // Other apps keep files there too (Files saves its state every half minute): only a
            // changed look or changed settings (the clock, the tray) repaint the bars, each of
            // which restyles its glass in its own frame. Pins wake the bars themselves.
            let light = shellman_ui::theme::colors().light;
            let look = apply_look();
            if look != self.look || light != shellman_ui::theme::colors().light {
                self.look = look;
                wake_all = true;
            }
            let settings = BarSettings::load();
            if settings.docks != self.settings.docks {
                layout_needed = true;
            }
            if settings != self.settings {
                self.settings = settings;
                wake_all = true;
            }
        }
        // Reads the window list again if it may have changed, and wakes the bars that show it.
        self.dock.catch_up();
        match self.dock_key.swap(0, Ordering::AcqRel) {
            0 => {}
            n => self.dock.win_key(n),
        }
        // The dock's height follows its icon size, and its reserved band with it.
        let sizes = bars::sizes(self.dock.height());
        let reassert = host::take_reassert();
        if layout_needed || reassert || sizes != self.bars.sizes() {
            let slots = layout::plan(&monitors::all(), self.settings.docks, &sizes);
            self.bars.update(slots, sizes, reassert);
            wake_all = true;
        }
        if host::take_requery() {
            self.bars.requery();
            wake_all = true;
        }
        let docks: Vec<String> = self.bars.views().filter(|(v, _, _)| v.kind == Kind::Dock).map(|(_, d, _)| d.to_owned()).collect();
        self.preview.keep_docks(&docks.iter().map(String::as_str).collect::<Vec<_>>());
        self.preview.tick(Instant::now());
        // Notifications: do-not-disturb (which may end by itself), and where toasts may go.
        let now = now_utc();
        let dnd = self.settings.dnd_at(now);
        let dnd_until = self.settings.dnd_until.filter(|_| dnd).map(|until| {
            if let Ok(left) = u64::try_from(until - now) {
                wake::host_after(Duration::from_secs(left + 1));
            }
            shellman_core::calendar::select::clock(until + self.live.offset(until), self.live.h24())
        });
        // The calendar's and notifications' windows are made 2 s after the start, hidden, so the
        // first click on the clock or the bell is as quick as the next ones.
        if !self.ahead {
            const AFTER: Duration = Duration::from_secs(2);
            let since = self.started.elapsed();
            if since >= AFTER {
                self.ahead = true;
                shellman_core::timing::mark("panels: windows made ahead");
                self.calendar.make_ahead();
                self.notify.make_ahead();
            } else {
                wake::host_after(AFTER - since);
            }
        }
        let devices: Vec<String> = self.bars.views().filter(|(v, _, _)| v.kind == Kind::Top).map(|(_, d, _)| d.to_owned()).collect();
        {
            let bars = &self.bars;
            let covered = |device: &str| bars.top_hwnd(device).is_some_and(foreground_covers_monitor_of);
            let tick = notify::Tick {
                now: Instant::now(),
                dnd,
                dnd_until,
                toasts_on: self.settings.toasts_on,
                focused: notify::focused_device(),
                covered: &covered,
            };
            self.notify.tick(&tick);
        }
        if self.summoned.swap(false, Ordering::AcqRel) {
            shellman_core::timing::mark("notifications: asked (Win+N)");
            // Win+N: the notifications under the bell of the display with the window in front.
            let focused = notify::focused_device().filter(|d| devices.contains(d));
            if let Some(device) = focused.or_else(|| devices.first().cloned()) {
                self.calendar.close();
                let front = self.dock.front_window().map(|w| w.hwnd);
                self.notify.toggle_list(front, &device);
            }
        }
        self.dismiss_panels();
        let was_cal_open = self.calendar.is_open();
        self.calendar.tick();
        let kept: Vec<&str> = devices.iter().map(String::as_str).collect();
        self.notify.keep_clocks(&kept);
        self.calendar.keep_clocks(&kept);
        if self.calendar.is_open() && !was_cal_open {
            // A month read long ago, or a read that failed, is looked at again.
            self.live.ask_again();
        }
        if host::take_clock() {
            // The clock jumped or the machine woke: the top bars, the notifications' "4 min" and
            // the calendar are drawn again, and the calendar is read again.
            self.live.refresh();
            wake::wake(wake::TOPS | wake::NOTIFY | wake::CALENDAR);
        }
        // The badge in the top bars' clock follows the notifications.
        let badge = self.notify.badge();
        if badge != self.badge {
            self.badge = badge;
            wake::wake(wake::TOPS);
        }
        self.update_preview();
        // A monitor's bars set up again (a dock taken away and given back before its window
        // was closed) take the window that is still there.
        for (kind, device, _) in self.bars.missing() {
            let key = match kind {
                Kind::Top => Key::Top(device.clone()),
                Kind::Dock => Key::Dock(device.clone()),
            };
            if let Some(win) = self.windows.get(&key) {
                self.bars.adopt(kind, &device, win.hwnd, self.dock.style());
            }
        }
        self.bars.settle();
        if wake_all {
            wake::wake(wake::ALL);
        }
        self.sync_later(cx);
    }

    /// While a panel is open, watch for a click outside it (its clock, pill or bell count as
    /// inside: they toggle it themselves) or Esc, and close it then.
    fn dismiss_panels(&mut self) {
        let open = self.notify.list_open() || self.calendar.is_open();
        // The preview (`--gpui-preview`) puts in no mouse or keyboard hook: its panels close
        // from their own openers only.
        if !open || self.start.preview {
            self.dismiss = None;
            return;
        }
        let watch = self.dismiss.get_or_insert_with(|| shellman_core::dismiss::Watch::start(host::request_frame));
        if watch.take() {
            self.notify.close_list();
            self.calendar.close();
            self.dismiss = None;
            return;
        }
        let mut inside = self.notify.list_rects();
        inside.extend(self.calendar.rect());
        inside.extend(self.calendar.openers());
        watch.set_rects(&inside);
    }

    /// The windows there should be now.
    fn wanted(&self) -> Vec<(Key, String)> {
        let mut out: Vec<(Key, String)> = self
            .bars
            .views()
            .map(|(v, d, _)| {
                let key = match v.kind {
                    Kind::Top => Key::Top(d.to_owned()),
                    Kind::Dock => Key::Dock(d.to_owned()),
                };
                (key, v.title.clone())
            })
            .collect();
        out.extend(self.preview.devices().into_iter().map(|d| (Key::Preview(d.clone()), preview::title_for(&d))));
        if self.notify.wants_window() {
            out.push((Key::Notify, notify::TITLE.to_owned()));
        }
        if self.calendar.wants_window() {
            out.push((Key::Calendar, calpanel::TITLE.to_owned()));
        }
        out
    }

    /// Open and close windows to match what is wanted, soon, outside this update.
    fn sync_later(&mut self, cx: &mut Context<Self>) {
        let wanted = self.wanted();
        let have = |k: &Key| self.windows.contains_key(k) || self.opening.contains(k);
        let differs = wanted.len() != self.windows.len() + self.opening.len() || wanted.iter().any(|(k, _)| !have(k));
        if !differs || self.syncing {
            return;
        }
        self.syncing = true;
        let me = self.me.clone();
        cx.defer(move |cx| {
            if let Some(shell) = me.upgrade() {
                sync_windows(shell, cx);
            }
        });
    }

    /// A window was just made for `key`: hand it to whatever draws in it.
    fn adopt(&mut self, key: Key, handle: WindowHandle<SurfaceView>, view: WeakEntity<SurfaceView>, hwnd: isize) {
        match &key {
            Key::Top(d) => {
                self.bars.adopt(Kind::Top, d, hwnd, self.dock.style());
            }
            Key::Dock(d) => {
                self.bars.adopt(Kind::Dock, d, hwnd, self.dock.style());
            }
            Key::Preview(d) => self.preview.adopt(d, hwnd),
            Key::Notify => self.notify.adopt(hwnd),
            Key::Calendar => self.calendar.adopt(hwnd),
        }
        self.windows.insert(key, Win { handle, view, hwnd });
    }
}

/// Run the window moves and shows queued by `place::soon`, outside every update, then draw the
/// top bars again (their tray icons report where they are on screen).
pub fn run_soon(cx: &App) {
    if place::pending() {
        gsurface::later(cx, || {
            crate::place::run_pending();
            wake::wake(wake::TOPS);
        });
    }
}

/// Whether do-not-disturb was left on.
fn dnd_was_on() -> bool {
    BarSettings::load().do_not_disturb
}

/// Open the windows that are wanted and not there, and close those no longer wanted.
fn sync_windows(shell: Entity<Shell>, cx: &mut App) {
    let (wanted, gone) = shell.update(cx, |s, _| {
        s.syncing = false;
        let wanted = s.wanted();
        let gone: Vec<Key> = s.windows.keys().filter(|k| !wanted.iter().any(|(w, _)| w == *k)).cloned().collect();
        let gone: Vec<Win> = gone.into_iter().filter_map(|k| s.windows.remove(&k)).collect();
        let missing: Vec<(Key, String)> =
            wanted.into_iter().filter(|(k, _)| !s.windows.contains_key(k) && !s.opening.contains(k)).collect();
        s.opening.extend(missing.iter().map(|(k, _)| k.clone()));
        (missing, gone)
    });
    for win in gone {
        surface::detach(win.hwnd);
        let _ = win.handle.update(cx, |_, window, _| window.remove_window());
    }
    for (key, title) in wanted {
        let name = title.clone();
        let opts = SurfaceOptions {
            title: &name,
            // Placed for real once it has its looks.
            rect: [-30000, -30000, 64, 64],
            layer: Layer::Top,
            no_activate: true,
            show: false,
            backdrop: Backdrop::Transparent,
        };
        let weak = shell.downgrade();
        let k = key.clone();
        let shell = shell.clone();
        gsurface::open_surface(
            cx,
            opts,
            move |window, cx, hwnd| SurfaceView::new(weak, k, hwnd, &title, window, cx),
            move |made, cx| {
                let wanted = shell.update(cx, |s, _| s.opening.remove(&key) && s.wanted().iter().any(|(k, _)| *k == key));
                // Not made: tried again at the next sync.
                let Ok(handle) = made else { return };
                let Ok((view, hwnd)) = handle.update(cx, |v, _, cx| (cx.entity().downgrade(), v.hwnd())) else { return };
                if !wanted {
                    // No longer wanted by the time it was made.
                    surface::detach(hwnd);
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                    return;
                }
                shell.update(cx, |s, cx| {
                    s.adopt(key, handle, view, hwnd);
                    // Placed and shown with the rest of its monitor's bars.
                    s.bars.settle();
                    wake::wake(wake::ALL | wake::HOST);
                    // Anything else that changed while it was being made.
                    s.sync_later(cx);
                });
            },
        );
    }
}

/// Start the shell: its entity, its waker, and the first look at the monitors.
pub fn run(start: Start, tray: Option<crate::tray::Tray>, minimized: Option<HiddenMinimized>, look: Appearance, cx: &mut App) -> Entity<Shell> {
    let shell = cx.new(|cx| {
        let shell = Shell::new(start, tray, minimized, look, cx);
        wake::set_waker(shellman_gpui::wake::waker(cx, Shell::on_wake));
        // Give every monitor's space back when the bar exits.
        cx.on_app_quit(|shell, _| {
            shell.bars.release();
            async {}
        })
        .detach();
        shell
    });
    wake::wake(wake::HOST);
    shell
}

impl Drop for Shell {
    fn drop(&mut self) {
        self.bars.release();
    }
}
