//! What Photos keeps between runs (`%APPDATA%\shellman\photos.json`).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Folders added to the library beside Pictures, in the order they were added.
    pub folders: Vec<PathBuf>,
    /// Whether the viewer shows the info panel.
    pub info: bool,
    /// Whether the library's sidebar is folded to icons.
    pub rail_folded: bool,
}

pub fn load() -> Settings {
    shellman_core::config::load("photos")
}

pub fn save(s: &Settings) {
    shellman_core::config::save("photos", s);
}
