//! The dock: the Launcher, Files, pinned apps and running apps on a floating island of glass
//! (`shape::surface`) with large rounded corners, real blur and a soft shadow, and the Recycle
//! Bin on a small island of its own just to the right.
//!
//! One model, several views: there is one `Dock` (window list, pins, icon cache) and a dock window
//! per monitor drawing it, so every dock shows the same apps in the same order. A click on any of
//! them brings the window forward wherever it is.

mod badges;
mod bin;
mod drag;
mod draw;
mod drop;
mod drop_target;
mod items;
mod menu;
mod metrics;
pub(crate) mod numkey;
mod resolve;
mod shown;
mod status;
pub(crate) mod tasks;

pub use metrics::ABOVE;

use crate::app::Shell;
use crate::fullscreen;
use crate::geom::{vec2, Pos2, Rect, Vec2};
use crate::shape::surface;
use crate::ui::{id, islands, Isle, Ui};
use crate::wake::Wake;
use gpui::{App, Context, Image};
use items::{Item, Section};
use metrics::Metrics;
use shown::Shown;
use shellman_core::settings::dock::{DockSettings as Pins, Launch, Pin};
use shellman_core::winlist::{self, AppWindow, WindowList, WindowWatcher};
use shellman_gpui::icons::GpuiIcons;
use shellman_gpui::menu::Menu;
use shellman_ui::glass::Style;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{
    IsIconic, PostMessageW, SetForegroundWindow, ShowWindow, SW_RESTORE, WM_CLOSE,
};

/// Wheel movement, in points, that counts as one step through an app's windows. A notch is more
/// than this; a touchpad adds up to it.
const SCROLL_STEP: f32 = 30.0;

pub struct Dock {
    /// Repaints every dock and top bar.
    wake: Wake,
    list: WindowList,
    /// Hears windows come, go and change; none with `--gpui-preview` (no hooks there).
    watcher: Option<WindowWatcher>,
    /// `--gpui-preview`: the window list is read once, and nothing is saved or announced.
    preview: bool,
    /// App icons, cropped 256 px images, drawn crisp at any dock size and scale.
    icons: GpuiIcons,
    pins: Pins,
    files: Pin,
    items: Vec<Item>,
    /// Unpinned running apps in the order shown, so icons stay where they are.
    running_order: Vec<String>,
    /// The latest window list, front to back, for the top bar.
    windows: Vec<AppWindow>,
    front: Option<isize>,
    /// Wheel movement not yet enough for a step, and the icon it happened over.
    scroll: (usize, f32),
    /// The icons' right-click menu (filled once it opened, outside the frame), what it picked
    /// (taken by the next frame), and the icon it is open for.
    menu: Rc<RefCell<Option<Menu<menu::Choice>>>>,
    picked: Rc<Cell<Option<menu::Choice>>>,
    menu_for: Option<Item>,
    /// The open menu is for a Store app, and whether that can run as administrator is still
    /// being read from its package: the row is added when the answer comes.
    menu_admin_pending: bool,
    /// An icon being picked up and moved (see `drag`).
    drag: drag::Machine,
    /// Files dragged over the dock windows from other apps (see `drop`).
    drops: drop_target::Drops,
    /// The Recycle Bin's state, kept up to date off the UI thread.
    bin: bin::Bin,
}

impl Dock {
    /// With `preview` (`--gpui-preview`) the dock shows the pins and the windows open now, read
    /// once: no window hooks, no taskbar messages, and nothing saved.
    pub fn new(preview: bool) -> Self {
        let wake = Wake;
        let watcher = (!preview).then(|| {
            let watcher = WindowWatcher::start(move || {
                // The host reads the list again and wakes only the bars whose content changed.
                crate::host::request_frame();
                // A hidden window gets no repaints, so a fullscreen app ending is noticed by message.
                fullscreen::request_check();
            });
            watcher.on_front_moved(fullscreen::request_check);
            watcher
        });
        let bin = bin::Bin::new();
        if !preview {
            tasks::start();
        }
        let mut dock = Self {
            drops: drop_target::Drops::new(wake),
            wake,
            list: WindowList::default(),
            watcher,
            preview,
            // Whichever bar polls first (see `catch_up`) wakes the bars the new icons are on.
            icons: GpuiIcons::with_waker(|| {
                crate::wake::wake(crate::wake::DOCKS | crate::wake::PREVIEW | crate::wake::NOTIFY)
            }),
            pins: Pins::load(),
            files: items::files_pin(),
            items: Vec::new(),
            running_order: Vec::new(),
            windows: Vec::new(),
            front: None,
            scroll: (0, 0.0),
            menu: Rc::default(),
            picked: Rc::default(),
            menu_for: None,
            menu_admin_pending: false,
            drag: drag::Machine::default(),
            bin,
        };
        if preview {
            dock.regroup();
        } else {
            dock.rebuild();
        }
        dock
    }

    /// Save the pins (never from a preview, which must not touch the live shell's settings).
    fn save_pins(&self) {
        if !self.preview {
            self.pins.save();
        }
    }

    /// Read the dock's settings again, when something saved them: the settings app (pins, icon
    /// size), or edits by hand and other bar instances.
    pub fn reload_pins(&mut self) {
        let pins = Pins::load();
        if pins != self.pins {
            let resized = pins.icon_size != self.pins.icon_size;
            self.pins = pins;
            self.rebuild();
            self.wake.bars();
            if resized {
                // The dock's height, and so the space it reserves, follows the icons.
                crate::host::request_layout();
            }
        }
    }

    /// Ask Windows for the windows and the one in front, then lay out the icons.
    fn regroup(&mut self) {
        self.windows = self.list.refresh();
        self.windows.retain(|w| !is_bar_window(w));
        self.front = winlist::foreground();
        let hwnds: Vec<isize> = self.windows.iter().map(|w| w.hwnd).collect();
        tasks::settle(&hwnds, self.front);
        if !self.preview {
            tasks::announce(&hwnds);
        }
        self.rebuild();
    }

    /// Lay out the icons from the windows and pins already known.
    fn rebuild(&mut self) {
        self.items = items::build(&self.pins.pins, &self.files, &self.windows, &self.running_order);
        self.resolve_items();
        self.running_order = self
            .items
            .iter()
            .filter(|i| i.section == Section::Running)
            .map(|i| i.app_id.clone())
            .collect();
    }

    /// Give each app icon what the worker worked out for it (`resolve`): what a click starts,
    /// its icon and name. A pin that was missing some of it, or whose program moved, is saved
    /// with the answer, so after a restart the dock shows and starts the right thing at once,
    /// with no window of the app open. Answers not known yet are asked for; the docks are woken
    /// when they come.
    fn resolve_items(&mut self) {
        let mut changed = false;
        for item in self.items.iter_mut().filter(|i| matches!(i.section, Section::Pinned | Section::Running)) {
            let Some(answer) = resolve::get(&item.pin, item.relaunch.as_ref()) else { continue };
            if answer.pin == item.pin {
                continue;
            }
            if item.section == Section::Pinned {
                if let Some(saved) = self.pins.pins.iter_mut().find(|p| **p == item.pin) {
                    *saved = answer.pin.clone();
                    changed = true;
                }
            }
            item.pin = answer.pin;
        }
        if changed {
            self.save_pins();
        }
    }

    fn metrics(&self) -> Metrics {
        Metrics::new(self.pins.icon_size)
    }

    /// The glass's height in points, which follows the icon size.
    pub fn height(&self) -> f32 {
        self.metrics().height
    }

    /// The look of the dock's glass in the current theme.
    pub fn style(&self) -> Style {
        let mut style = Style::from_theme(self.metrics().radius);
        // A shelf near the screen's edge: a shorter, tighter shadow than a floating panel's, so
        // little of it falls on the windows above.
        style.shadow.offset_y = 4.0;
        style.shadow.blur = 18.0;
        style
    }

    /// Bring a window forward, restoring it if minimized. Done soon, outside the frame: the
    /// activation change sends messages to the bar's own windows.
    pub fn show_window(hwnd: isize) {
        crate::place::soon(move || {
            let hwnd = HWND(hwnd as *mut _);
            unsafe {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = SetForegroundWindow(hwnd);
            }
        });
    }

    /// Click: start the app if it has no window; bring it forward; if it is already in front,
    /// minimize it, or with several windows show the next one.
    fn activate(&self, item: &Item) {
        if item.section == Section::Launcher {
            crate::topbar::open_start();
            return;
        }
        if item.section == Section::Bin {
            bin::open();
            return;
        }
        // Ctrl+Shift+click, as on Windows' taskbar: a new instance, as administrator.
        // Only what the menu would offer it for; a folder or a sandboxed app gets a plain click.
        if admin_keys_held() && can_run_as_admin(item) == Some(true) {
            if let Some(target) = admin_target(item) {
                launch_as_admin(target);
            }
            return;
        }
        if item.windows.is_empty() {
            if let Some(l) = item.launch() {
                launch(l);
            }
            return;
        }
        // A minimized window can stay the foreground window (after Win+digit minimized it, with
        // nothing else activated): it is not in front, and the next press brings it back.
        let in_front =
            self.front.is_some_and(|f| item.windows.contains(&f) && !unsafe { IsIconic(HWND(f as *mut _)) }.as_bool());
        if in_front && item.windows.len() == 1 {
            let only = item.windows[0];
            // One of shellman's own apps sinks away first (`motion`); any other at once.
            crate::place::soon(move || shellman_gpui::motion::minimise(only));
        } else if let Some(w) = items::cycle_target(&item.windows, self.front, 1) {
            Self::show_window(w);
        }
    }

    /// Win+`n` (1 to 9, from the switcher's hook): what a click on the `n`th pinned app does.
    /// It starts the app, brings its front-most window forward, minimizes its only window when
    /// that is in front, or steps through its windows, as Windows' taskbar does.
    pub fn win_key(&mut self, n: u8) {
        // The window in front now, not at the last regroup: the app the key was pressed in.
        self.front = winlist::foreground();
        if let Some(i) = items::nth_pinned(&self.items, n) {
            let item = self.items[i].clone();
            self.activate(&item);
        }
    }

    /// Scroll over an icon: step through that app's windows, down for next and up for previous.
    fn scroll_step(&mut self, i: usize, delta: f32) {
        if self.scroll.0 != i {
            self.scroll = (i, 0.0);
        }
        self.scroll.1 += delta;
        while self.scroll.1.abs() >= SCROLL_STEP {
            let step = if self.scroll.1 < 0.0 { 1 } else { -1 };
            self.scroll.1 += SCROLL_STEP * step as f32;
            if let Some(w) = items::cycle_target(&self.items[i].windows, self.front, step) {
                Self::show_window(w);
                // The window takes a moment to become the front; step from where we are.
                self.front = Some(w);
            }
        }
    }

    /// Right click: open the menu for one icon. What it chooses comes back in a later frame
    /// (`menu_picked`).
    fn context_menu(&mut self, cx: &mut App, i: usize) {
        let item = self.items[i].clone();
        let kind = if item.section == Section::Launcher {
            menu::Kind::Launcher
        } else if item.section == Section::Bin {
            menu::Kind::Bin { state: self.bin.state() }
        } else {
            let admin = can_run_as_admin(&item);
            self.menu_admin_pending = admin.is_none();
            app_kind(&item, admin == Some(true))
        };
        let entries = menu::entries(&kind);
        // A menu still waiting for its only row has nothing to open with: the next right-click
        // has the answer.
        if entries.is_empty() {
            self.menu_admin_pending = false;
            return;
        }
        self.open_menu(cx, entries);
        self.menu_for = Some(item);
    }

    /// Open the menu above the pointer, soon (a menu is a window of its own, made outside the
    /// frame); its pick comes back to the next frame.
    fn open_menu(&mut self, cx: &mut App, entries: Vec<shellman_gpui::menu::Entry<menu::Choice>>) {
        let anchor = menu::anchor();
        let slot = self.menu.clone();
        let picked = self.picked.clone();
        cx.defer(move |cx| {
            let opened = shellman_gpui::menu::open(cx, anchor, entries, move |choice, _| {
                picked.set(Some(choice));
                crate::wake::wake(crate::wake::DOCKS);
            });
            *slot.borrow_mut() = Some(opened);
        });
    }

    fn menu_is_open(&self) -> bool {
        self.menu.borrow().as_ref().is_some_and(Menu::is_open)
    }

    /// The open menu's "Run as administrator" row, once a Store app's package has said whether
    /// it applies.
    fn menu_late_row(&mut self, cx: &mut App) {
        if !self.menu_admin_pending {
            return;
        }
        let Some(item) = self.menu_for.as_ref().filter(|_| self.menu_is_open()) else {
            self.menu_admin_pending = false;
            return;
        };
        if let Some(admin) = can_run_as_admin(item) {
            self.menu_admin_pending = false;
            if admin {
                if let Some(open) = self.menu.borrow().as_ref() {
                    open.update(cx, menu::entries(&app_kind(item, true)));
                }
            }
        }
    }

    /// Do what the icon's menu chose, if it chose something since the last frame.
    fn menu_picked(&mut self, cx: &mut App) {
        self.menu_late_row(cx);
        let Some(choice) = self.picked.take() else { return };
        let Some(item) = self.menu_for.take() else { return };
        match choice {
            menu::Choice::Settings => {
                std::thread::spawn(|| shellman_core::sibling::start("settings"));
            }
            menu::Choice::TogglePin => {
                if item.section == Section::Pinned {
                    self.pins.remove(&item.app_id);
                } else {
                    // As worked out from its window, if the answer is in (else it is worked out
                    // and saved later, the same way).
                    self.pins.add_pin(item.pin.clone());
                }
                self.save_pins();
                self.rebuild();
                self.wake.bars();
            }
            menu::Choice::RunAsAdmin => {
                if let Some(target) = admin_target(&item) {
                    launch_as_admin(target);
                }
            }
            menu::Choice::Close => {
                for &w in &item.windows {
                    close_window(w);
                }
            }
            menu::Choice::OpenBin => {
                bin::open();
            }
            menu::Choice::EmptyBin => {
                // The second step, in the menu itself, where the first was.
                if let Some(state) = self.bin.state().filter(|s| !s.is_empty()) {
                    self.open_menu(cx, menu::entries(&menu::Kind::ConfirmEmpty { state }));
                    self.menu_for = Some(item);
                }
            }
            menu::Choice::EmptyBinConfirmed => bin::empty(),
            menu::Choice::Cancel => {}
        }
    }

    /// The windows of an app's icon, front-most first, for its preview.
    pub fn windows_of(&self, app_id: &str) -> Vec<AppWindow> {
        let Some(item) = self.items.iter().find(|i| i.app_id == app_id) else { return Vec::new() };
        item.windows.iter().filter_map(|h| self.windows.iter().find(|w| w.hwnd == *h).cloned()).collect()
    }

    /// Each app's front-most window, by app id (the notifications bring an app forward with it).
    pub fn front_windows(&self) -> Vec<(String, Option<std::path::PathBuf>, isize)> {
        self.items.iter().filter_map(|i| Some((i.app_id.clone(), i.exe.clone(), *i.windows.first()?))).collect()
    }

    /// An app's icon, once the shell has it (shellman's own in the accent).
    pub fn icon(&mut self, source: &std::path::Path) -> Option<Arc<Image>> {
        self.icons.get_exe(source, true, draw::accent())
    }

    /// Act on what the pointer did this frame, and say what it is over for the preview panel.
    fn act(&mut self, cx: &mut App, events: &draw::Events, inside: bool, glass_top: f32) -> Hover {
        let hover = Hover {
            target: events.hovered.map(|(i, center_x)| Target {
                app_id: self.items[i].app_id.clone(),
                has_windows: !self.items[i].windows.is_empty(),
                center_x,
                top: glass_top,
            }),
            inside,
            dismiss: events.clicked.is_some() || events.middle.is_some() || events.menu.is_some(),
        };
        if let Some(i) = events.clicked {
            self.activate(&self.items[i]);
        }
        // Middle click opens another window of the app; for the Launcher, it is a click.
        if let Some(i) = events.middle {
            if self.items[i].section == Section::Launcher {
                crate::topbar::open_start();
            } else if self.items[i].section == Section::Bin {
                bin::open();
            } else if let Some(l) = self.items[i].launch() {
                launch(l);
            }
        }
        if let Some((i, delta)) = events.scrolled {
            self.scroll_step(i, delta);
        }
        if let Some(i) = events.menu {
            self.context_menu(cx, i);
        }
        hover
    }
}

/// A window of a shellman bar process (this one or another, such as a test bar). The bar has no
/// app windows; anything of its that looks like one is a fault (an older bar briefly opened blank
/// untitled windows several times a second, and every dock grew and shrank with them).
fn is_bar_window(w: &AppWindow) -> bool {
    w.exe.as_deref().and_then(|p| p.file_name()).is_some_and(|n| n.eq_ignore_ascii_case("shellman-bar.exe"))
}

/// Something the docks show changed on another thread (the bin, a badge, an app's name).
static DOCKS_CHANGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Repaint the docks, from any thread: the host's work (`catch_up`) wakes them, and the top bars
/// (progress and calls for attention show in the "now" pill too).
pub(crate) fn wake_docks_from_thread() {
    DOCKS_CHANGED.store(true, std::sync::atomic::Ordering::Release);
    crate::host::request_frame();
}

/// Start what a pin or icon opens: a pinned folder opens in Files, a program with its
/// arguments, anything else through the shell. On a thread of its own: a pin on a sleeping or
/// network drive, or a slow shell handler, would otherwise freeze every bar window.
fn launch(l: Launch) {
    std::thread::spawn(move || match l {
        Launch::Exe { path, args } if !args.is_empty() => shellman_core::fsops::open_with_args(&path, &args),
        Launch::Exe { path, .. } | Launch::Open { path } if path.is_dir() => {
            shellman_core::sibling::start_with("files", &[&path.to_string_lossy()]);
        }
        Launch::Exe { path, .. } | Launch::Open { path } => shellman_core::fsops::open(&path),
        Launch::AppsFolder { id } => shellman_core::fsops::open(&apps_folder(&id)),
        Launch::Url { url } => shellman_core::fsops::open(std::path::Path::new(&url)),
    });
}

fn apps_folder(id: &str) -> std::path::PathBuf {
    format!("shell:AppsFolder\\{id}").into()
}

/// What "Run as administrator" starts for an icon: its program (without arguments), file or
/// Apps-folder entry; never a URL.
fn admin_target(item: &Item) -> Option<std::path::PathBuf> {
    match item.launch()? {
        Launch::Exe { path, .. } | Launch::Open { path } => Some(path),
        Launch::AppsFolder { id } => Some(apps_folder(&id)),
        Launch::Url { .. } => None,
    }
}

/// Start it as administrator, behind the UAC prompt, which a thread of its own waits for.
fn launch_as_admin(target: std::path::PathBuf) {
    std::thread::spawn(move || {
        // The shell's `runas` wants COM on its thread.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        shellman_core::apps_index::admin::launch(&target.to_string_lossy());
    });
}

/// Whether an app's icon offers "Run as administrator": None while a Store app's package is
/// still being read (the docks are woken when it has been).
fn can_run_as_admin(item: &Item) -> Option<bool> {
    match admin_target(item) {
        Some(target) => shellman_core::apps_index::admin::can_elevate_soon(&target.to_string_lossy(), wake_docks_from_thread),
        None => Some(false),
    }
}

/// The menu of an app's icon.
fn app_kind(item: &Item, admin: bool) -> menu::Kind {
    let pinned = item.pinnable().then(|| item.section == Section::Pinned);
    menu::Kind::App { pinned, windows: item.windows.len(), admin }
}

/// Ctrl and Shift are both down. Asked of Windows: the dock never has the keyboard.
fn admin_keys_held() -> bool {
    let down = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0 as i32) } < 0;
    down(VK_CONTROL) && down(VK_SHIFT)
}

/// Ask a window to close, as its own close button would.
pub fn close_window(hwnd: isize) {
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// What the pointer is over in a dock window, for the preview panel.
pub struct Hover {
    /// The icon under the pointer.
    pub target: Option<Target>,
    /// The pointer is over this dock window at all (also between icons).
    pub inside: bool,
    /// An icon was clicked this frame: whatever was previewed should go.
    pub dismiss: bool,
}

pub struct Target {
    pub app_id: String,
    pub has_windows: bool,
    /// The icon's centre, in points from the dock window's left edge.
    pub center_x: f32,
    /// The top of the dock's glass, in points from the dock window's top edge.
    pub top: f32,
}

impl Dock {
    /// The app window in front, if it is one the dock knows.
    /// The app windows the dock lists.
    pub fn windows(&self) -> &[AppWindow] {
        &self.windows
    }

    pub fn front_window(&self) -> Option<&AppWindow> {
        let front = self.front?;
        self.windows.iter().find(|w| w.hwnd == front)
    }

    /// The icon of the app in front, as its dock icon shows it (for the top bar). None while the
    /// shell has not given it yet, or when no dock icon has the window.
    pub fn front_icon(&mut self) -> Option<Arc<Image>> {
        let front = self.front?;
        let item = self.items.iter().find(|i| i.windows.contains(&front))?.clone();
        draw::image(&item, &mut self.icons, 64.0)
    }

    /// Catch up with the window watcher and finished icons. The host's frame and every bar's
    /// frame call this first, so whichever runs first brings the shared model up to date, and
    /// wakes the bars whose picture changed: only those.
    pub fn catch_up(&mut self) {
        self.bin.poll();
        if DOCKS_CHANGED.swap(false, std::sync::atomic::Ordering::AcqRel) {
            self.wake.docks();
            // Progress and calls for attention show in the top bar's "now" pill too.
            self.wake.tops();
        }
        let icons = self.icons.poll();
        // Pins worked out on the worker: lay out again with their icons, names and launches.
        if resolve::take_changed() {
            self.rebuild();
            self.wake.bars();
        }
        let (renamed, dirty) = match &self.watcher {
            Some(w) => (w.take_front_renamed(), w.take_dirty()),
            None => (false, false),
        };
        if !(icons || renamed || dirty) {
            return;
        }
        let before = Shown::of(&self.items, self.front, self.front_window());
        if dirty {
            self.regroup();
        } else if renamed {
            if let Some(front) = self.front {
                let title = winlist::title_of(front);
                if let Some(w) = self.windows.iter_mut().find(|w| w.hwnd == front) {
                    w.title = title;
                }
            }
        }
        let change = before.change(&Shown::of(&self.items, self.front, self.front_window()));
        // New icons can be on any bar: a dock's, or the top bar's app in front.
        if icons || change.docks {
            self.wake.docks();
        }
        if icons || change.tops {
            self.wake.tops();
        }
        if change.docks || change.tops {
            // The preview panel lists an app's windows.
            self.wake.preview();
        }
    }

    /// One frame of one dock window: `hwnd` is that window, and `salt` (its monitor) keeps its
    /// icons' hover state apart from the other docks'.
    pub fn frame(&mut self, ui: &mut Ui, cx: &mut Context<Shell>, hwnd: isize, salt: &str) -> Hover {
        self.menu_picked(cx);
        self.catch_up();
        let m = self.metrics();
        let style = self.style();
        surface::set_style(hwnd, style);
        let scale = ui.scale();
        let window = ui.max_rect().size();
        let held = self.drag_frame(ui, salt, window, &m);
        // While an icon is in hand the others show where it would land; otherwise the real order.
        let shown_items = match &held.preview {
            Some(items) => items.clone(),
            None => self.items.clone(),
        };
        let (xs, width) = metrics::layout(&shown_items, &m);
        // The apps island eases to its new width as the icons slide (see `draw`), and the bin's
        // island follows its right edge.
        let shown = ui.animate_value(id(("dock width", salt)), width, draw::MOVE);
        let has_bin = shown_items.iter().any(|i| i.section == Section::Bin);
        let (glass, bin) = metrics::islands(window, shown, has_bin, &m);
        // Each icon's left edge where it settles (the drawing eases towards it).
        let lefts: Vec<f32> = shown_items
            .iter()
            .zip(&xs)
            .map(|(item, &x)| match bin.filter(|_| item.section == Section::Bin) {
                Some(b) => b.left() + x,
                None => glass.center().x + x - width / 2.0,
            })
            .collect();
        // What the apps told the taskbar: badges (each a small island of glass of its own over
        // the icon's corner), progress and calls for attention.
        let statuses = self.statuses(ui, &shown_items, hwnd);
        let icon_top = glass.bottom() - m.pad - m.icon;
        let badges = statuses
            .iter()
            .zip(&lefts)
            .filter(|(s, _)| s.badge.is_some())
            .map(|(_, &left)| Isle::pill(status::badge_rect(left, icon_top, m.icon)));
        let isles: Vec<Isle> = std::iter::once(glass).chain(bin).map(|r| Isle::new(r, m.radius)).chain(badges).collect();
        let composed = surface::composed(hwnd);
        // Files dragged in from other apps: where the icons are, and what is aimed at.
        self.drops.register(hwnd);
        for (pins, slot) in self.drops.take_pins() {
            self.pin_dropped(pins, slot);
        }
        let gaps = metrics::pin_gaps(&shown_items, &lefts, &m);
        self.drops.publish(hwnd, drop_map(hwnd, &shown_items, &lefts, &gaps, glass, &m, scale));
        let dropping = self.drops.hover_on(hwnd).map(|h| draw::DropMark {
            key: h.key,
            gap: match h.aim {
                drop::Aim::Gap(slot) => gaps.iter().find(|g| g.1 == slot).map(|g| g.0),
                _ => None,
            },
            ok: h.ok,
        });
        // Room under the icons for the islands' own fill, when it is painted here.
        let under = ui.placeholder();
        let tint = crate::ui::paint::rgba(style.tint);
        let scene = draw::Scene {
            items: &shown_items,
            front: self.front,
            metrics: m,
            xs: &xs,
            width,
            glass,
            bin,
            salt,
            tint,
            lifted: held.lifted,
            dropping,
            status: &statuses,
        };
        let events = draw::paint(ui, &scene, &mut self.icons);
        if !composed {
            // No composed glass: the islands are painted here, without blur or shadow.
            ui.paint_at(under, |ui| islands::paint_solid(ui, &isles, &style));
        }
        // The islands, and the label while it shows, are all of the window that is drawn and
        // clicked; the rest lets the desktop through.
        let label = events.label.map(|l| metrics::label_region(l, scale));
        surface::set_islands(hwnd, &islands::glass(&isles), scale, true, label);
        let inside = ui.pointer().is_some_and(|p| glass.contains(p) || bin.is_some_and(|b| b.contains(p)));
        if let Some((i, origin, grab)) = events.pressed {
            if shown_items[i].pinnable() && !held.busy {
                self.drag.press(salt, &shown_items[i].app_id, origin, grab);
                // A press and its release can arrive in one frame (a quick click on an idle
                // bar). Nothing would then wake the window to see the release, and the stale
                // press would swallow the next one: it is a click, which the input reports itself.
                if !ui.primary_down() {
                    self.drag.cancel();
                }
            }
        }
        if held.busy {
            // Nothing else reacts to the pointer while an icon is moved (or was, this frame).
            return Hover { target: None, inside, dismiss: true };
        }
        self.act(cx, &events, inside, glass.top())
    }

    /// Advance a drag in this dock window by one frame: the pointer and Esc, then what the other
    /// icons should show and where the icon in hand is drawn. A drop saves the new order.
    fn drag_frame(&mut self, ui: &mut Ui, salt: &str, window: Vec2, m: &Metrics) -> Held {
        let mut held = Held::default();
        if !self.drag.is_for(salt) {
            return held;
        }
        let (pos, down) = (ui.pointer(), ui.primary_down());
        // Bars never take the keyboard focus, so Esc is read from the keyboard itself.
        let esc = unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) } as u16 & 0x8000 != 0;
        let step = self.drag.update(pos, down, esc);
        let (xs, width) = metrics::layout(&self.items, m);
        let (glass, _) = metrics::islands(window, width, false, m);
        let aim = |this: &Self, id: &str, grab: f32, p: Pos2| -> Aim {
            // Along the dock only, and not past the glass's ends.
            let left = (p.x - grab).clamp(glass.left(), (glass.right() - m.icon).max(glass.left()));
            let inside = glass.expand2(vec2(0.0, 8.0)).contains(p);
            let center = left + m.icon / 2.0 - glass.center().x + width / 2.0;
            let slot = inside.then(|| items::drop_slot(&this.items, &xs, m.icon, id, center)).flatten();
            Aim { id: id.to_owned(), left, slot }
        };
        match step {
            drag::Step::Idle | drag::Step::Pending | drag::Step::Click => {}
            drag::Step::Dragging(_) => {
                held.busy = true;
                // Out of the window the icon stays where it was last seen.
                let hand = self.drag.held().map(|(id, grab)| (id.to_owned(), grab)).zip(self.drag.last());
                if let Some(a) = hand.map(|((id, grab), p)| aim(self, &id, grab, p)) {
                    if self.items.iter().any(|i| i.app_id == a.id) {
                        held.preview = a.slot.map(|k| items::preview(&self.items, &a.id, k));
                        held.lifted = Some(draw::Lifted { app_id: a.id, left: a.left });
                    } else {
                        // The app went away while in hand.
                        self.drag.cancel();
                    }
                }
                // Esc cannot wake a window by itself: look again soon.
                ui.repaint_after(std::time::Duration::from_millis(50));
            }
            drag::Step::Drop { id, grab, pos } => {
                held.busy = true;
                // Let go out of the window: nothing to drop on.
                if let Some(Aim { slot: Some(k), .. }) = pos.map(|p| aim(self, &id, grab, p)) {
                    self.drop_at(&id, k);
                }
            }
            drag::Step::Cancel => {
                held.busy = true;
            }
        }
        held
    }

    /// Put the app at pinned slot `k`, pinning it if it was only running, and save at once. The
    /// other docks follow when the bars are woken.
    fn drop_at(&mut self, app_id: &str, k: usize) {
        let Some(item) = self.items.iter().find(|i| i.app_id == app_id) else { return };
        let pin = item.pin.clone();
        if items::move_pin(&mut self.pins.pins, &self.files, pin, k) {
            self.save_pins();
            self.rebuild();
            self.wake.bars();
        }
    }
}

impl Dock {
    /// Folders, programs or shortcuts dropped between the pins: pin them there, in order, and
    /// save at once.
    fn pin_dropped(&mut self, pins: Vec<Pin>, slot: usize) {
        let mut changed = false;
        for (k, pin) in pins.into_iter().enumerate() {
            changed |= items::move_pin(&mut self.pins.pins, &self.files, pin, slot + k);
        }
        if changed {
            self.save_pins();
            self.rebuild();
            self.wake.bars();
        }
    }
}

/// The drop areas of one dock window's icons, in screen pixels: each icon's cell (half the
/// spacing to each side, the glass's height), and the boundaries a pin may be dropped on.
fn drop_map(hwnd: isize, items: &[Item], lefts: &[f32], gaps: &[(f32, usize)], glass: Rect, m: &Metrics, scale: f32) -> drop::Map {
    let (ox, oy) = crate::bars::client_origin(hwnd).unwrap_or((0, 0));
    let px = |v: f32| (v * scale).round() as i32;
    let (top, bottom) = (oy + px(glass.top()), oy + px(glass.bottom()));
    let icons = items
        .iter()
        .zip(lefts)
        .map(|(item, &left)| drop::Spot {
            rect: [ox + px(left - 4.0), top, ox + px(left + m.icon + 4.0), bottom],
            key: item.app_id.clone(),
            icon: match item.section {
                Section::Launcher => drop::Icon::Launcher,
                Section::Files => drop::Icon::Files,
                Section::Bin => drop::Icon::Bin,
                Section::Pinned | Section::Running => drop::Icon::App {
                    app_id: item.app_id.clone(),
                    exe: item.exe.clone(),
                    front: item.windows.first().copied(),
                },
            },
        })
        .collect();
    drop::Map {
        icons,
        gaps: gaps.iter().map(|&(x, slot)| (ox + px(x), slot)).collect(),
        // The outer quarter of the icons on each side of a boundary.
        zone: px(m.icon / 4.0 + 4.0),
    }
}

/// What a frame of a drag changes in a dock window.
#[derive(Default)]
struct Held {
    /// The icons in the order they would have after a drop here, while one is in hand.
    preview: Option<Vec<Item>>,
    /// The icon in hand and where it is drawn.
    lifted: Option<draw::Lifted>,
    /// A drag is on or ended this frame: the pointer belongs to it.
    busy: bool,
}

/// Where the icon in hand is, and the pinned slot a drop there would take.
struct Aim {
    id: String,
    left: f32,
    slot: Option<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn window(exe: Option<&str>) -> AppWindow {
        AppWindow { hwnd: 1, title: "Untitled".into(), app_id: String::new(), exe: exe.map(PathBuf::from), minimized: false, relaunch: None }
    }

    #[test]
    fn bar_windows_are_never_icons() {
        assert!(is_bar_window(&window(Some(r"X:\shellman\target\debug\shellman-bar.exe"))));
        assert!(is_bar_window(&window(Some(r"C:\Apps\SHELLMAN-BAR.EXE"))));
        assert!(!is_bar_window(&window(Some(r"C:\Apps\shellman-files.exe"))));
        assert!(!is_bar_window(&window(None)));
    }
}
