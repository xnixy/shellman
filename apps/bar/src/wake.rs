//! Waking the bar's windows from anywhere.
//!
//! Each bar is its own window that draws only when told: a change several of them show (a window
//! opened, the app in front, a pin) must reach each of them, and a frame costs something, so each
//! change wakes only the windows that show it: the docks, the top bars, the top bars with the
//! tray, a panel. Any thread (a watcher, a hook, the tray's) sets what is to wake here and wakes
//! the shell (`shellman_gpui::wake`), whose handler on the UI thread runs the host's work
//! (`app::Shell::tick`) when asked and then repaints the windows named.

use shellman_gpui::wake::Waker;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The host's work: monitors, settings, the window list, timers.
pub const HOST: u32 = 1;
pub const TOPS: u32 = 2;
pub const DOCKS: u32 = 4;
/// The top bars that show the tray.
pub const TRAY: u32 = 8;
pub const PREVIEW: u32 = 16;
pub const NOTIFY: u32 = 32;
pub const CALENDAR: u32 = 64;
/// Every bar window and panel.
pub const ALL: u32 = TOPS | DOCKS | PREVIEW | NOTIFY | CALENDAR;

static BITS: AtomicU32 = AtomicU32::new(0);
static WAKER: OnceLock<Waker> = OnceLock::new();
/// The earliest time the host asked to run again.
static DUE: Mutex<Option<Instant>> = Mutex::new(None);

/// Set once, when the shell exists.
pub fn set_waker(w: Waker) {
    let _ = WAKER.set(w);
}

/// Wake what `bits` names. Safe from any thread, as often as needed.
pub fn wake(bits: u32) {
    BITS.fetch_or(bits, Ordering::AcqRel);
    if let Some(w) = WAKER.get() {
        w.wake();
    }
}

/// What was asked since the last look.
pub fn take() -> u32 {
    BITS.swap(0, Ordering::AcqRel)
}

/// Run the host's work again in `after` (the earliest of all such asks wins).
pub fn host_after(after: Duration) {
    let at = Instant::now() + after;
    if let Ok(mut due) = DUE.lock() {
        if due.is_none_or(|d| at < d) {
            *due = Some(at);
        }
    }
    // The shell sees the new time when it next looks, which this makes soon.
    wake(0);
}

/// The time the host asked to run at, taken.
pub fn take_due() -> Option<Instant> {
    DUE.lock().ok()?.take()
}

/// A handle to the same, for code that kept one.
#[derive(Clone, Copy, Default)]
pub struct Wake;

impl Wake {
    /// Repaint the docks. Safe from any thread.
    pub fn docks(&self) {
        wake(DOCKS);
    }

    /// Repaint the top bars. Safe from any thread.
    pub fn tops(&self) {
        wake(TOPS);
    }

    /// Repaint the preview panel, if it is open. Safe from any thread.
    pub fn preview(&self) {
        wake(PREVIEW);
    }

    /// Repaint every bar window, and the panels. Safe from any thread.
    pub fn bars(&self) {
        wake(ALL);
    }
}
