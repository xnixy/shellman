//! What survives a crash, a restart or a sign-out: the open tabs, written to `notepad\session.json`
//! in shellman's config folder a moment after anything changes, with the text of each tab that has
//! unsaved changes in `notepad\backups\<tab>.txt`. A window that closes normally (every change
//! saved or let go) removes them; finding them at start means the last window did not, and its
//! tabs come back as they were, unsaved changes and all.
//!
//! Also Notepad's own settings, `notepad.json` (word wrap, zoom, the status bar).

use crate::encoding::{Encoding, LineEnding};
use crate::text::Pos;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub word_wrap: bool,
    /// The text's size as a share of the usual (1.0 is 100%).
    pub zoom: f32,
    pub status_bar: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { word_wrap: true, zoom: 1.0, status_bar: true }
    }
}

const SETTINGS: &str = "notepad";

impl Settings {
    pub fn load() -> Self {
        shellman_core::config::load(SETTINGS)
    }

    pub fn save(&self) {
        shellman_core::config::save(SETTINGS, self);
    }
}

/// One tab as it is written down.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tab {
    pub path: Option<PathBuf>,
    /// The backup holding its unsaved text, a file name in the backups folder.
    pub backup: Option<String>,
    pub encoding: Encoding,
    pub eol: LineEnding,
    /// The caret, as a line and a character count in it.
    pub caret: (usize, usize),
    pub top_line: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<Tab>,
    pub active: usize,
}

/// The session's folder, `notepad` in the config folder.
pub fn dir() -> Option<PathBuf> {
    // A second shellman (`SHELLMAN_INSTANCE`, for testing) keeps its tabs apart from the first's.
    let instance = std::env::var("SHELLMAN_INSTANCE").unwrap_or_default();
    let instance: String = instance.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    shellman_core::config::config_dir().map(|d| if instance.is_empty() { d.join("notepad") } else { d.join("notepad").join(format!("instance-{instance}")) })
}

/// Where a tab's unsaved text is kept.
pub fn backup_path(dir: &Path, name: &str) -> PathBuf {
    dir.join("backups").join(name)
}

/// The backup name for a tab.
pub fn backup_name(tab_id: u64) -> String {
    format!("{tab_id}.txt")
}

/// The session left by a window that did not close normally, if any.
pub fn take_left(dir: &Path) -> Option<Session> {
    let text = std::fs::read_to_string(dir.join("session.json")).ok()?;
    serde_json::from_str::<Session>(&text).ok().filter(|s| !s.tabs.is_empty())
}

/// Writes the session and the backups it names; `texts` holds each backup's name and text. Old
/// backups that are no longer named go. Each file is written beside and then moved into place,
/// so a crash part-way leaves the last whole one.
pub fn write(dir: &Path, session: &Session, texts: &[(String, String)]) -> std::io::Result<()> {
    let backups = dir.join("backups");
    std::fs::create_dir_all(&backups)?;
    for (name, text) in texts {
        put(&backup_path(dir, name), text.as_bytes())?;
    }
    let json = serde_json::to_vec_pretty(session).map_err(std::io::Error::other)?;
    put(&dir.join("session.json"), &json)?;
    let named: Vec<&str> = session.tabs.iter().filter_map(|t| t.backup.as_deref()).collect();
    if let Ok(entries) = std::fs::read_dir(&backups) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !named.contains(&name.as_str()) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(())
}

/// Reads a backup's text.
pub fn read_backup(dir: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(backup_path(dir, name)).ok()
}

/// The window closed normally: nothing to bring back.
pub fn clear(dir: &Path) {
    let _ = std::fs::remove_file(dir.join("session.json"));
    let _ = std::fs::remove_dir_all(dir.join("backups"));
}

fn put(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

impl Tab {
    pub fn caret_pos(&self, buf: &crate::text::Buffer) -> Pos {
        let line = self.caret.0.min(buf.line_count() - 1);
        Pos::new(line, buf.col_of_char(line, self.caret.1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_and_its_backups_come_back_and_go() {
        let dir = std::env::temp_dir().join(format!("shellman-notepad-session-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(take_left(&dir).is_none());
        let session = Session {
            tabs: vec![
                Tab { path: Some(r"C:\notes\a.txt".into()), caret: (3, 2), ..Default::default() },
                Tab { backup: Some(backup_name(7)), encoding: Encoding::Utf16Le, eol: LineEnding::Lf, ..Default::default() },
            ],
            active: 1,
        };
        std::fs::create_dir_all(dir.join("backups")).unwrap();
        std::fs::write(backup_path(&dir, "old.txt"), "gone").unwrap();
        write(&dir, &session, &[(backup_name(7), "unsaved\nwork".into())]).unwrap();
        assert_eq!(take_left(&dir), Some(session));
        assert_eq!(read_backup(&dir, "7.txt").as_deref(), Some("unsaved\nwork"));
        assert!(read_backup(&dir, "old.txt").is_none(), "backups no tab names are removed");
        clear(&dir);
        assert!(take_left(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_caret_comes_back_inside_the_text() {
        let buf = crate::text::Buffer::from_text("héllo\nx");
        let tab = Tab { caret: (0, 2), ..Default::default() };
        assert_eq!(tab.caret_pos(&buf), Pos::new(0, 3));
        let far = Tab { caret: (9, 9), ..Default::default() };
        assert_eq!(far.caret_pos(&buf), Pos::new(1, 1));
    }

    #[test]
    fn settings_have_sensible_defaults() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert!(s.word_wrap && s.status_bar);
        assert_eq!(s.zoom, 1.0);
    }
}
