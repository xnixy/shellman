//! The launcher's data, saved in `%APPDATA%\shellman\launcher.json`: how often each app was
//! launched from it, which feeds its "most used" row, and its search options. The commands run
//! from its run mode are kept apart, in `launcher-run.json` ([`RunHistory`]).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

pub const NAME: &str = "launcher";
/// The run mode's history of commands.
pub const RUN_NAME: &str = "launcher-run";
/// How many commands the run history keeps.
pub const RUN_KEEP: usize = 50;

#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherSettings {
    /// Launch count by app id.
    pub counts: HashMap<String, u32>,
    pub search: SearchSettings,
}

/// What the launcher's search looks through besides apps.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchSettings {
    /// Files and folders by name, from the user's folders, after the apps.
    pub files: bool,
    /// Folders searched as well as the standard ones (Desktop, Documents, Downloads, Pictures,
    /// Music, Videos and recent items).
    pub folders: Vec<PathBuf>,
}

impl Default for SearchSettings {
    fn default() -> Self {
        Self { files: true, folders: Vec::new() }
    }
}

impl SearchSettings {
    /// Add a folder to search; false when it is already there (by path, case ignored).
    pub fn add_folder(&mut self, dir: PathBuf) -> bool {
        let key = dir.to_string_lossy().to_lowercase();
        if self.folders.iter().any(|f| f.to_string_lossy().to_lowercase() == key) {
            return false;
        }
        self.folders.push(dir);
        true
    }

    pub fn remove_folder(&mut self, index: usize) {
        if index < self.folders.len() {
            self.folders.remove(index);
        }
    }
}

impl LauncherSettings {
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

    pub fn count(&self, id: &str) -> u32 {
        self.counts.get(id).copied().unwrap_or(0)
    }

    /// Forget every launch.
    pub fn clear_history(&mut self) {
        self.counts.clear();
    }

    /// How many apps have been launched at least once.
    pub fn apps_used(&self) -> usize {
        self.counts.values().filter(|&&n| n > 0).count()
    }
}

/// The commands run from the launcher's run mode, newest first, each once.
#[derive(Clone, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct RunHistory {
    pub commands: Vec<String>,
}

impl RunHistory {
    pub fn load() -> Self {
        crate::config::load(RUN_NAME)
    }

    pub fn save(&self) {
        crate::config::save(RUN_NAME, self);
    }

    /// Put a command that ran first. The same command typed in another case replaces the older
    /// spelling; only the newest `RUN_KEEP` are kept.
    pub fn record(&mut self, command: &str) {
        let command = command.trim();
        if command.is_empty() {
            return;
        }
        let key = command.to_lowercase();
        self.commands.retain(|c| c.to_lowercase() != key);
        self.commands.insert(0, command.to_owned());
        self.commands.truncate(RUN_KEEP);
    }

    pub fn clear(&mut self) {
        self.commands.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_and_round_trip() {
        let dir = std::env::temp_dir().join(format!("shellman-launcher-{}", std::process::id()));
        let path = dir.join("launcher.json");
        let mut s = LauncherSettings::default();
        s.counts.insert("a".into(), 3);
        s.counts.insert("b".into(), 0);
        assert_eq!((s.count("a"), s.count("zzz"), s.apps_used()), (3, 0, 1));
        crate::config::save_to(&path, &s);
        assert_eq!(crate::config::load_from::<LauncherSettings>(&path), s);
        s.clear_history();
        crate::config::save_to(&path, &s);
        assert_eq!(crate::config::load_from::<LauncherSettings>(&path), LauncherSettings::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_fields_default() {
        let s = serde_json::from_str::<LauncherSettings>("{}").unwrap();
        assert_eq!(s, LauncherSettings::default());
        // File results are on unless switched off, also in a file written before they existed.
        assert!(s.search.files);
        let old = serde_json::from_str::<LauncherSettings>(r#"{"counts":{"a":1},"search":{}}"#).unwrap();
        assert!(old.search.files && old.search.folders.is_empty());
    }

    #[test]
    fn folders_are_added_once() {
        let mut s = SearchSettings::default();
        assert!(s.add_folder(PathBuf::from(r"D:\Work")));
        assert!(!s.add_folder(PathBuf::from(r"d:\work")));
        s.remove_folder(5);
        assert_eq!(s.folders.len(), 1);
        s.remove_folder(0);
        assert!(s.folders.is_empty());
    }

    #[test]
    fn run_history_keeps_the_newest_once() {
        let mut h = RunHistory::default();
        h.record("notepad");
        h.record("  cmd /k ver ");
        h.record("");
        h.record("NOTEPAD");
        assert_eq!(h.commands, ["NOTEPAD", "cmd /k ver"]);
        for i in 0..RUN_KEEP + 5 {
            h.record(&format!("c{i}"));
        }
        assert_eq!(h.commands.len(), RUN_KEEP);
        assert_eq!(h.commands[0], format!("c{}", RUN_KEEP + 4));
        h.clear();
        assert!(h.commands.is_empty());
    }
}
