//! The history on disk: `clipboard\history.json` in the settings folder (`%APPDATA%\shellman`),
//! with each picture beside it as `<fingerprint>.png`.
//!
//! Pinned items are always written; unpinned ones only when the user keeps them across restarts
//! (`ClipboardSettings::keep_unpinned`). The file also records the last Clear the history acted
//! on (see `shellman_core::settings::clipboard`). Saves run on a thread of their own, the newest
//! snapshot winning, and write the file atomically (`config::save_to`).

use crate::item::{Content, Image, Item};
use crate::pixels;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;

const FILE: &str = "history.json";

/// What is on disk.
#[derive(Default, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Saved {
    /// The Clear request this history last acted on.
    pub clears_seen: u64,
    /// Newest first.
    pub items: Vec<SavedItem>,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
pub struct SavedItem {
    pub pinned: bool,
    pub copied_at: u64,
    #[serde(flatten)]
    pub content: SavedContent,
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SavedContent {
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        html: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rtf: Option<String>,
    },
    Image { file: String, width: u32, height: u32 },
    Files {
        paths: Vec<PathBuf>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effect: Option<u32>,
    },
}

/// The folder: `clipboard` in the settings folder.
pub fn dir() -> Option<PathBuf> {
    shellman_core::config::config_dir().map(|d| d.join("clipboard"))
}

fn image_file(img: &Image) -> String {
    format!("{:016x}.png", img.pixels_hash)
}

/// A snapshot of what to write: the items to keep, with their pictures' bytes.
pub struct Snapshot {
    pub clears_seen: u64,
    pub items: Vec<Item>,
}

/// The snapshot to save of `items` (newest first): pinned ones, and unpinned ones when `keep`.
pub fn snapshot(items: &[Item], keep_unpinned: bool, clears_seen: u64) -> Snapshot {
    Snapshot { clears_seen, items: items.iter().filter(|i| i.pinned || keep_unpinned).cloned().collect() }
}

/// Write a snapshot into `dir`: the pictures not there yet, the index, and then the removal of
/// pictures no item names any more.
pub fn write(dir: &Path, snap: &Snapshot) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut saved = Saved { clears_seen: snap.clears_seen, items: Vec::with_capacity(snap.items.len()) };
    let mut files = Vec::new();
    for item in &snap.items {
        let content = match &item.content {
            Content::Text { text, html, rtf } => SavedContent::Text {
                text: text.to_string(),
                // Both are UTF-8 (HTML) or 7-bit (RTF) by their specifications; anything else is
                // left out rather than changed.
                html: html.as_ref().and_then(|b| std::str::from_utf8(b).ok()).map(str::to_owned),
                rtf: rtf.as_ref().and_then(|b| std::str::from_utf8(b).ok()).map(str::to_owned),
            },
            Content::Image(img) => {
                let file = image_file(img);
                let path = dir.join(&file);
                if !path.exists() {
                    let part = dir.join(format!("{file}.part"));
                    std::fs::write(&part, &img.png)?;
                    std::fs::rename(&part, &path)?;
                }
                files.push(file.clone());
                SavedContent::Image { file, width: img.width, height: img.height }
            }
            Content::Files { paths, effect } => SavedContent::Files { paths: paths.to_vec(), effect: *effect },
        };
        saved.items.push(SavedItem { pinned: item.pinned, copied_at: item.copied_at, content });
    }
    shellman_core::config::save_to(&dir.join(FILE), &saved);
    for entry in std::fs::read_dir(dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let picture = name.ends_with(".png") || name.ends_with(".png.part");
        if picture && !files.contains(&name) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}

/// What `dir` holds: the last Clear acted on, and the items (newest first) with their pictures
/// read back. Items whose picture is missing or broken are left out.
pub fn read(dir: &Path) -> (u64, Vec<(bool, u64, Content)>) {
    let saved: Saved = shellman_core::config::load_from(&dir.join(FILE));
    let items = saved
        .items
        .into_iter()
        .filter_map(|s| {
            let content = match s.content {
                SavedContent::Text { text, html, rtf } => Content::Text {
                    text: text.into(),
                    html: html.map(|h| Arc::from(h.into_bytes())),
                    rtf: rtf.map(|r| Arc::from(r.into_bytes())),
                },
                SavedContent::Image { file, .. } => {
                    // Only a plain file name, never a path out of the folder.
                    if file.contains(['\\', '/', ':']) {
                        return None;
                    }
                    let png = std::fs::read(dir.join(&file)).ok()?;
                    let rgba = pixels::decode_png(&png)?;
                    Content::Image(Arc::new(pixels::image(&rgba, Some(png))?))
                }
                SavedContent::Files { paths, effect } => Content::Files { paths: paths.into(), effect },
            };
            Some((s.pinned, s.copied_at, content))
        })
        .collect();
    (saved.clears_seen, items)
}

/// Saves on a thread of its own; only the newest of the snapshots waiting is written.
#[derive(Clone)]
pub struct Saver {
    tx: Option<Sender<Snapshot>>,
}

impl Saver {
    /// Writing into `dir`; None writes nothing (no settings folder, or a preview).
    pub fn new(dir: Option<PathBuf>) -> Self {
        let Some(dir) = dir else { return Self { tx: None } };
        let (tx, rx) = channel::<Snapshot>();
        let started = std::thread::Builder::new().name("clipboard save".into()).spawn(move || {
            while let Ok(mut snap) = rx.recv() {
                while let Ok(newer) = rx.try_recv() {
                    snap = newer;
                }
                let _ = write(&dir, &snap);
            }
        });
        Self { tx: started.ok().map(|_| tx) }
    }

    pub fn save(&self, snap: Snapshot) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(snap);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;
    use crate::item::tests::text;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("shellman-clipboard-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn picture(seed: u8) -> Content {
        let rgba = pixels::Rgba { width: 2, height: 1, data: vec![seed, 0, 0, 255, 0, seed, 0, 255] };
        Content::Image(Arc::new(pixels::image(&rgba, None).unwrap()))
    }

    #[test]
    fn pins_are_written_and_unpinned_only_when_kept() {
        let dir = temp("pins");
        let mut h = History::default();
        let a = h.add(text("pinned"), 1);
        h.add(Content::Text { text: "styled".into(), html: Some(b"<b>styled</b>".to_vec().into()), rtf: None }, 2);
        h.add(Content::Files { paths: vec![PathBuf::from("C:\\f.txt")].into(), effect: Some(2) }, 3);
        let pic = h.add(picture(7), 4);
        h.set_pinned(a, true);
        h.set_pinned(pic, true);

        write(&dir, &snapshot(h.items(), false, 5)).unwrap();
        let (seen, items) = read(&dir);
        assert_eq!(seen, 5);
        assert_eq!(items.len(), 2, "only the pins");
        assert!(items.iter().all(|(pinned, _, _)| *pinned));
        assert_eq!(items[0].2, h.items()[0].content, "the picture comes back whole");

        write(&dir, &snapshot(h.items(), true, 5)).unwrap();
        let (_, items) = read(&dir);
        let back: Vec<_> = items.iter().map(|(_, at, c)| (*at, c.clone())).collect();
        let want: Vec<_> = h.items().iter().map(|i| (i.copied_at, i.content.clone())).collect();
        assert_eq!(back, want, "everything, formatting and drop effect included");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn pictures_no_item_names_are_removed() {
        let dir = temp("orphans");
        let mut h = History::default();
        let id = h.add(picture(1), 1);
        h.set_pinned(id, true);
        write(&dir, &snapshot(h.items(), false, 0)).unwrap();
        let pngs = || std::fs::read_dir(&dir).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "png")).count();
        assert_eq!(pngs(), 1);
        h.remove(id);
        write(&dir, &snapshot(h.items(), false, 0)).unwrap();
        assert_eq!(pngs(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_or_odd_file_reads_as_nothing() {
        let dir = temp("missing");
        assert_eq!(read(&dir), (0, Vec::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let json = r#"{"items":[{"pinned":true,"copied_at":1,"kind":"image","file":"..\\x.png","width":1,"height":1},
            {"pinned":true,"copied_at":2,"kind":"image","file":"gone.png","width":1,"height":1},
            {"pinned":false,"copied_at":3,"kind":"text","text":"ok"}]}"#;
        std::fs::write(dir.join(FILE), json).unwrap();
        let (_, items) = read(&dir);
        assert_eq!(items, vec![(false, 3, text("ok"))]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
