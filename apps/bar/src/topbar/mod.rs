//! The top bar: three floating islands of glass along the top edge, the desktop showing between
//! them. On the left, the launcher mark and the app in front; in the middle, the date and time
//! (a click opens the calendar), with the "now" pill beside it; on the right, the tray, the status
//! icons and the notifications bell. Tray icons join the right island once shellman owns the
//! tray, on every monitor's bar (or the primary's only, by setting).
//!
//! Every monitor has a top bar window; they all draw this one `TopBar` (`bars.rs` owns the
//! windows and their places). The window spans the monitor and is all reserved space; between the
//! islands it is transparent, and a click there does nothing, except in the top-left corner,
//! which opens the launcher as the corner always has.
//!
//! It repaints when the app in front changes, on its own input, when a status watcher hears a
//! change (`status`), and once a minute for the clock (once a second when it shows seconds);
//! otherwise it is idle.

pub mod bell;
mod clock;
mod layout;
mod left;
pub mod now;
mod right;
mod status;

pub use layout::{HEIGHT, ISLAND_H};

use crate::geom::Rect;
use crate::tray::{demo, view::Place, Tray, TrayIcon};
use crate::ui::{islands, Isle, Ui};
use gpui::Image;
use shellman_core::settings::bar::BarSettings;
use shellman_core::system::clock as system_clock;
use shellman_core::winlist::AppWindow;
use status::StatusFeed;
use std::sync::Arc;
use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_LWIN};

pub use crate::ui::widgets::highlight;

#[derive(Default)]
pub struct TopBar {
    /// The status icons' readings, followed by watchers on their own threads.
    status: Option<StatusFeed>,
    /// The tray, when shellman owns it (Explorer's taskbar is not running).
    tray: Option<Tray>,
    /// Stand-in icons for the test bar, which hosts no tray, so the look can be judged.
    demo: Vec<TrayIcon>,
    /// Read on first use, and again whenever the settings folder changes.
    settings: Option<BarSettings>,
    /// What the bell shows, as the notifications say.
    pub badge: crate::notify::Badge,
    /// The calendar is open (the clock shows it pressed).
    pub calendar_open: bool,
    /// The clock (which opens the calendar) was clicked since the last look.
    clock_clicked: bool,
    /// What the bell was asked since the last look, and where the bell was last drawn (in the
    /// window that drew it last; read right after that window's frame).
    bell_asked: Option<bell::Asked>,
    pub bell_rect: Option<Rect>,
    /// The "now" pill, left of the clock.
    pub pill: now::Pill,
    /// What the pill was asked since the last look.
    asked: Option<now::Asked>,
}

/// The app in front, as the left island shows it.
pub struct Front<'a> {
    pub window: &'a AppWindow,
    /// Its dock icon, once the shell has given it.
    pub icon: Option<Arc<Image>>,
}

impl TopBar {
    /// `test` is the `--no-shell` bar (or the preview): it has no tray, so it shows a few
    /// stand-in icons. Status watchers wake the top bars from their own threads.
    pub fn new(tray: Option<Tray>, test: bool, preview: bool) -> Self {
        Self {
            tray,
            demo: if test { demo::icons() } else { Vec::new() },
            status: (!preview).then(|| StatusFeed::start(std::sync::Arc::new(|| crate::wake::wake(crate::wake::TOPS)))),
            ..Default::default()
        }
    }

    /// Windows said the power status changed, or the machine woke: read the battery again.
    pub fn power_changed(&mut self) {
        if let Some(s) = &mut self.status {
            s.power_changed();
        }
    }

    /// True once after the clock's island (the calendar) was clicked.
    pub fn take_clock_click(&mut self) -> bool {
        std::mem::take(&mut self.clock_clicked)
    }

    /// What the bell was asked since the last look.
    pub fn take_bell(&mut self) -> Option<bell::Asked> {
        self.bell_asked.take()
    }

    /// What the "now" pill was asked (a click or the wheel) since the last look.
    pub fn take_asked(&mut self) -> Option<now::Asked> {
        self.asked.take()
    }

    /// The bar's settings as the top bars last read them.
    pub fn settings(&mut self) -> BarSettings {
        *self.settings.get_or_insert_with(BarSettings::load)
    }

    /// Read the bar's settings again, when something saved them (the settings app).
    pub fn reload_settings(&mut self) {
        self.settings = None;
    }

    /// One frame of one top bar window, on `place`'s monitor. `composed` says whether Windows
    /// draws the glass under it; if not, the islands are painted here. Returns the islands, for
    /// the window's glass.
    pub fn frame(&mut self, ui: &mut Ui, front: Option<Front>, composed: bool, place: &Place) -> Vec<Isle> {
        let islands = self.draw(ui, front, composed, place);
        let seconds = self.settings.is_some_and(|s| s.clock.show_seconds);
        ui.repaint_after(if seconds { system_clock::until_next_second() } else { system_clock::until_next_minute() });
        islands
    }

    fn draw(&mut self, ui: &mut Ui, front: Option<Front>, composed: bool, place: &Place) -> Vec<Isle> {
        let style = crate::bars::top_style();
        let bar = ui.max_rect();
        let row = layout::row(bar);
        // Room under the content for what the islands need painted here.
        let under = ui.placeholder();
        let right = self.right_side(ui, row, bar.right() - layout::SIDE, place);
        let settings = *self.settings.get_or_insert_with(BarSettings::load);
        let (centre, clicked) = clock::draw(ui, bar, row, right.left(), &settings, self.calendar_open);
        self.clock_clicked |= clicked;
        // The pill sits just left of the clock, when there is room for it.
        let (pill, asked) = self.pill.draw(ui, row, centre.left() - layout::SPACE, bar.left() + layout::SIDE);
        self.asked = asked.or(self.asked.take());
        let left_ends = pill.map_or(centre.left(), |p| p.left()) - layout::SPACE;
        let left = left::draw(ui, bar, row, front, left_ends);
        // The clock stays second: the calendar hangs from islands[1].
        let list: Vec<Isle> = [left, centre, right].into_iter().chain(pill).map(Isle::pill).collect();
        ui.paint_at(under, |ui| islands::paint_under(ui, &list, &style, composed));
        list
    }
}

/// Summon shellman's launcher: its exe sits next to the bar's. The resident one is signalled to
/// show or hide (no process is started for it), so a click is a toggle. Without the exe, Windows'
/// Start opens, as the Win key does.
pub fn open_start() {
    let launcher = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("shellman-launcher.exe")))
        .filter(|path| path.exists());
    if launcher.is_some() && shellman_core::summon::launcher() {
        return;
    }
    unsafe {
        keybd_event(VK_LWIN.0 as u8, 0, Default::default(), 0);
        keybd_event(VK_LWIN.0 as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}
