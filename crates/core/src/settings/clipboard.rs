//! The clipboard history's settings, saved in `%APPDATA%\shellman\clipboard.json` by the Settings
//! app and followed by `shellman-clipboard`, which keeps the history itself.
//!
//! Clearing is a request in the same file: Settings adds one to `clear_requests`, and the history
//! clears its unpinned items when the count differs from the one it last acted on (which it keeps
//! beside the saved history). So Clear works whether the history's process is running or not;
//! the history writes this file only when it is turned on from its own panel.

use serde::{Deserialize, Serialize};

pub const NAME: &str = "clipboard";

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardSettings {
    /// Whether what is copied is kept (Win+V). Off, nothing new is kept and unpinned items go.
    pub history: bool,
    /// Whether unpinned items are kept across restarts (written to disk). Pinned items always are.
    pub keep_unpinned: bool,
    /// How many times Clear has been asked for; see the module's notes.
    pub clear_requests: u64,
}

impl Default for ClipboardSettings {
    fn default() -> Self {
        Self { history: true, keep_unpinned: false, clear_requests: 0 }
    }
}

impl ClipboardSettings {
    pub fn load() -> Self {
        crate::config::load(NAME)
    }

    /// The saved settings, or why they could not be read (keep what you have then).
    pub fn try_load() -> Result<Self, crate::config::LoadError> {
        crate::config::try_load(NAME)
    }

    pub fn save(&self) {
        crate::config::save(NAME, self);
    }

    /// Ask the history to clear its unpinned items.
    pub fn request_clear(&mut self) {
        self.clear_requests = self.clear_requests.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_keep_history_in_memory_only() {
        let s: ClipboardSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(s, ClipboardSettings::default());
        assert!(s.history && !s.keep_unpinned);
    }

    #[test]
    fn clear_is_a_count_that_round_trips() {
        let dir = std::env::temp_dir().join(format!("shellman-clipboard-settings-{}", std::process::id()));
        let path = dir.join("clipboard.json");
        let mut s = ClipboardSettings::default();
        s.request_clear();
        s.request_clear();
        crate::config::save_to(&path, &s);
        let back: ClipboardSettings = crate::config::load_from(&path);
        assert_eq!(back.clear_requests, 2);
        let _ = std::fs::remove_dir_all(dir);
    }
}
