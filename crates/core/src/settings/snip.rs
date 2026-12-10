//! The snipping tool's settings (`apps/snip`), saved in `%APPDATA%\shellman\snip.json`. The
//! switcher's hook reads `use_windows_tool` on each Win+Shift+S or Print Screen; the tool reads
//! the rest at each snip.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const NAME: &str = "snip";

/// How a snip is chosen on the overlay.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Mode {
    /// Drag out a rectangle.
    #[default]
    Rectangle,
    /// The window under the pointer.
    Window,
    /// The monitor under the pointer.
    FullScreen,
    /// Draw any shape; what lies outside it is left transparent.
    FreeForm,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Rectangle, Mode::Window, Mode::FullScreen, Mode::FreeForm];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Rectangle => "Rectangle",
            Mode::Window => "Window",
            Mode::FullScreen => "Full screen",
            Mode::FreeForm => "Free-form",
        }
    }
}

/// The file format a snip is saved in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Format {
    #[default]
    Png,
    Jpeg,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpg",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SnipSettings {
    /// Win+Shift+S and Print Screen open Windows' Snipping Tool instead of shellman's.
    pub use_windows_tool: bool,
    /// Every snip is also saved as a file, as well as copied to the clipboard.
    pub auto_save: bool,
    /// The format snips are saved in (by auto-save, and offered first by Save).
    pub format: Format,
    /// Where snips are saved; None is Windows' Screenshots folder (`Pictures\Screenshots`).
    pub folder: Option<PathBuf>,
    /// The mode the overlay opens in: the one used last.
    pub mode: Mode,
}

impl Default for SnipSettings {
    fn default() -> Self {
        Self { use_windows_tool: false, auto_save: false, format: Format::Png, folder: None, mode: Mode::Rectangle }
    }
}

impl SnipSettings {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_shellmans_tool_rectangle_and_no_auto_save() {
        let s: SnipSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(s, SnipSettings::default());
        assert!(!s.use_windows_tool && !s.auto_save);
        assert_eq!((s.mode, s.format, s.folder), (Mode::Rectangle, Format::Png, None));
    }

    #[test]
    fn round_trips() {
        let dir = std::env::temp_dir().join(format!("shellman-snip-settings-{}", std::process::id()));
        let path = dir.join("snip.json");
        let s = SnipSettings { use_windows_tool: true, auto_save: true, format: Format::Jpeg, folder: Some(r"D:\Shots".into()), mode: Mode::FreeForm };
        crate::config::save_to(&path, &s);
        assert_eq!(crate::config::load_from::<SnipSettings>(&path), s);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn extensions() {
        assert_eq!(Format::Png.extension(), "png");
        assert_eq!(Format::Jpeg.extension(), "jpg");
        assert_eq!(Mode::ALL.map(Mode::label), ["Rectangle", "Window", "Full screen", "Free-form"]);
    }
}
