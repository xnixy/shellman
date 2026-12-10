//! What the watcher and the panel share: the history, the settings it follows, and the saver.

use crate::history::History;
use crate::item::Content;
use crate::store::{self, Saver};
use shellman_core::settings::clipboard::ClipboardSettings;
use shellman_gpui::wake::Waker;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

pub struct State {
    pub history: History,
    pub settings: ClipboardSettings,
    /// The Clear request last acted on.
    pub clears_seen: u64,
    saver: Saver,
}

impl State {
    pub fn new(settings: ClipboardSettings, saver: Saver) -> Self {
        let clears_seen = settings.clear_requests;
        Self { history: History::default(), settings, clears_seen, saver }
    }

    /// Take in what was on disk: the last Clear acted on and the items. Then catch up with the
    /// settings (a Clear asked for while not running, keeping turned off).
    pub fn restore(&mut self, clears_seen: u64, items: Vec<(bool, u64, Content)>) {
        self.clears_seen = clears_seen;
        self.history.restore(items);
        let settings = self.settings.clone();
        self.settings = ClipboardSettings { clear_requests: clears_seen, ..settings.clone() };
        if !self.apply(settings) && !self.settings.keep_unpinned && self.history.has_unpinned() {
            // Unpinned items on disk while keeping is off (turned off while not running).
            self.history.clear_unpinned();
            self.save();
        }
    }

    /// Follow new settings. True when anything changed (and was saved).
    pub fn apply(&mut self, new: ClipboardSettings) -> bool {
        let old = std::mem::replace(&mut self.settings, new.clone());
        let mut changed = false;
        if new.clear_requests != self.clears_seen {
            self.clears_seen = new.clear_requests;
            self.history.clear_unpinned();
            changed = true;
        }
        // Turning the history off lets go of what it holds, as Windows does; pins stay.
        if old.history && !new.history {
            self.history.clear_unpinned();
            changed = true;
        }
        if old.keep_unpinned != new.keep_unpinned {
            changed = true;
        }
        if changed {
            self.save();
        }
        changed
    }

    /// Something was copied; saved when unpinned items are kept.
    pub fn add(&mut self, content: Content, now: u64) -> Option<u64> {
        if !self.settings.history {
            return None;
        }
        let id = self.history.add(content, now);
        if self.settings.keep_unpinned || self.history.get(id).is_some_and(|i| i.pinned) {
            self.save();
        }
        Some(id)
    }

    /// Write what should be on disk.
    pub fn save(&self) {
        self.saver.save(store::snapshot(self.history.items(), self.settings.keep_unpinned, self.clears_seen));
    }
}

/// Shared between the watcher's thread and the panel's.
pub struct Shared {
    state: Mutex<State>,
    /// The watcher's window, which owns what the panel puts on the clipboard.
    pub owner: AtomicIsize,
    /// Wakes the panel when the history changes.
    pub waker: OnceLock<Waker>,
}

impl Shared {
    pub fn new(state: State) -> Self {
        Self { state: Mutex::new(state), owner: AtomicIsize::new(0), waker: OnceLock::new() }
    }

    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn owner(&self) -> isize {
        self.owner.load(Ordering::Acquire)
    }

    pub fn wake(&self) {
        if let Some(w) = self.waker.get() {
            w.wake();
        }
    }
}

/// Now, in seconds since 1970.
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::tests::text;

    fn state(settings: ClipboardSettings) -> State {
        State::new(settings, Saver::new(None))
    }

    #[test]
    fn a_clear_request_clears_unpinned_once() {
        let mut s = state(ClipboardSettings::default());
        let pin = s.add(text("pin"), 1).unwrap();
        s.history.set_pinned(pin, true);
        s.add(text("x"), 2);
        let mut asked = s.settings.clone();
        asked.request_clear();
        assert!(s.apply(asked.clone()));
        assert_eq!(s.history.items().len(), 1);
        s.add(text("y"), 3);
        assert!(!s.apply(asked), "the same request again changes nothing");
        assert_eq!(s.history.items().len(), 2);
    }

    #[test]
    fn off_keeps_nothing_new_and_lets_go_of_unpinned() {
        let mut s = state(ClipboardSettings::default());
        s.add(text("a"), 1);
        s.apply(ClipboardSettings { history: false, ..ClipboardSettings::default() });
        assert!(s.history.items().is_empty());
        assert_eq!(s.add(text("b"), 2), None);
        assert!(s.history.items().is_empty());
    }

    #[test]
    fn restoring_catches_up_with_a_clear_asked_for_while_not_running() {
        let mut settings = ClipboardSettings { keep_unpinned: true, ..ClipboardSettings::default() };
        settings.request_clear();
        let mut s = state(settings);
        s.restore(0, vec![(true, 1, text("pinned")), (false, 2, text("kept"))]);
        assert_eq!(s.history.items().len(), 1);
        assert!(s.history.items()[0].pinned);
        assert_eq!(s.clears_seen, 1);
    }

    #[test]
    fn restoring_with_keeping_off_drops_unpinned_left_on_disk() {
        let mut s = state(ClipboardSettings::default());
        s.restore(0, vec![(true, 1, text("pinned")), (false, 2, text("stale"))]);
        assert_eq!(s.history.items().len(), 1);
        let mut kept = state(ClipboardSettings { keep_unpinned: true, ..ClipboardSettings::default() });
        kept.restore(0, vec![(false, 2, text("kept"))]);
        assert_eq!(kept.history.items().len(), 1);
    }
}
