//! The library: every picture under the Pictures folder and the folders added to it, with the
//! date each is filed under. A scan walks the folders on a thread of its own and sends what it
//! finds in batches, so the grid fills in as it goes. What it learnt is kept in an index file
//! (`%LOCALAPPDATA%\shellman\cache\photos-index.json`), so the next start shows the library at
//! once and only reads photos that are new or changed.

use crate::exif::Stamp;
use crate::folder;
use crate::meta;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Photo {
    pub path: PathBuf,
    pub date: Stamp,
}

pub enum Msg {
    /// The photos the index already knew, all at once.
    Known(Vec<Photo>),
    /// New photos found by the scan.
    Found(Vec<Photo>),
    /// The scan is done: these are all the photos there are (the index may have held ones since
    /// deleted).
    Done(Vec<Photo>),
}

/// One row of the index: the photo's path, its file's size and time, and its date.
type Row = (String, u64, u64, [u16; 6]);

fn index_path() -> Option<PathBuf> {
    shellman_core::config::cache_dir().map(|d| d.join("photos-index.json"))
}

fn to_row(path: &Path, size: u64, time: u64, s: Stamp) -> Row {
    (
        path.to_string_lossy().into_owned(),
        size,
        time,
        [s.year, s.month as u16, s.day as u16, s.hour as u16, s.minute as u16, s.second as u16],
    )
}

fn from_parts(p: [u16; 6]) -> Stamp {
    Stamp { year: p[0], month: p[1] as u8, day: p[2] as u8, hour: p[3] as u8, minute: p[4] as u8, second: p[5] as u8 }
}

/// A running scan; dropping it asks the thread to stop.
pub struct Scan {
    pub rx: Receiver<Msg>,
    stop: Arc<AtomicBool>,
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Starts scanning `roots`; `wake` is called whenever there is something to take from the scan.
pub fn scan(roots: Vec<PathBuf>, wake: impl Fn() + Send + 'static) -> Scan {
    let (tx, rx) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    std::thread::spawn(move || {
        crate::com::ensure();
        run(&roots, &tx, &wake, &stopped, index_path().as_deref());
    });
    Scan { rx, stop }
}

fn run(roots: &[PathBuf], tx: &Sender<Msg>, wake: &dyn Fn(), stop: &AtomicBool, index: Option<&Path>) {
    let old: Vec<Row> = index.map(shellman_core::config::load_from).unwrap_or_default();
    let under_roots = |p: &str| roots.iter().any(|r| Path::new(p).starts_with(r));
    // Keyed lower-cased, as Windows matches names.
    let known: HashMap<String, (String, u64, u64, [u16; 6])> =
        old.into_iter().filter(|r| under_roots(&r.0)).map(|(p, s, t, d)| (p.to_lowercase(), (p, s, t, d))).collect();
    let mut first: Vec<Photo> =
        known.values().map(|(p, _, _, d)| Photo { path: PathBuf::from(p), date: from_parts(*d) }).collect();
    first.sort_by(|a, b| a.path.cmp(&b.path));
    if !first.is_empty() && tx.send(Msg::Known(first)).is_ok() {
        wake();
    }

    let mut all = Vec::new();
    let mut rows = Vec::new();
    let mut batch = Vec::new();
    let mut sent = Instant::now();
    let mut stack: Vec<PathBuf> = roots.to_vec();
    let mut seen_dirs = std::collections::HashSet::new();
    while let Some(dir) = stack.pop() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if !seen_dirs.insert(dir.to_string_lossy().to_lowercase()) {
            continue;
        }
        for (path, is_dir, size, time) in entries(&dir) {
            if is_dir {
                stack.push(path);
                continue;
            }
            if !folder::is_picture(&path) {
                continue;
            }
            let key = path.to_string_lossy().to_lowercase();
            let date = match known.get(&key) {
                Some((_, s, t, d)) if *s == size && *t == time => from_parts(*d),
                _ => {
                    let date = meta::read(&path).date();
                    batch.push(Photo { path: path.clone(), date });
                    date
                }
            };
            rows.push(to_row(&path, size, time, date));
            all.push(Photo { path, date });
            if !batch.is_empty() && (batch.len() >= 400 || sent.elapsed() > Duration::from_millis(250)) {
                if tx.send(Msg::Found(std::mem::take(&mut batch))).is_err() {
                    return;
                }
                wake();
                sent = Instant::now();
            }
        }
    }
    if !batch.is_empty() && tx.send(Msg::Found(batch)).is_err() {
        return;
    }
    if let Some(index) = index {
        shellman_core::config::save_to(index, &rows);
    }
    if tx.send(Msg::Done(all)).is_ok() {
        wake();
    }
}

/// A folder's entries: path, whether it is a folder, size and last-write time. Hidden and system
/// items are skipped, as are links (a junction could lead round in a circle).
fn entries(dir: &Path) -> Vec<(PathBuf, bool, u64, u64)> {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    const REPARSE: u32 = 0x400;
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    read.filter_map(Result::ok)
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            let attrs = m.file_attributes();
            if attrs & (HIDDEN | SYSTEM | REPARSE) != 0 {
                return None;
            }
            Some((e.path(), m.is_dir(), m.len(), m.last_write_time()))
        })
        .collect()
}

/// Setting this environment variable to a folder makes the library show it instead of Pictures:
/// for trying Photos out, and for screenshots, without the user's own photos.
pub const LIBRARY_OVERRIDE: &str = "SHELLMAN_PHOTOS_LIBRARY";

/// The folders a library has by default: the user's Pictures folder.
pub fn default_roots() -> Vec<PathBuf> {
    match std::env::var_os(LIBRARY_OVERRIDE).filter(|o| !o.is_empty()) {
        // Made absolute, which also gives it Windows' own separators: the shell takes no others.
        Some(dir) => vec![std::path::absolute(&dir).unwrap_or_else(|_| PathBuf::from(dir))],
        None => dirs::picture_dir().into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scan_finds_pictures_in_subfolders_and_reuses_the_index() {
        let root = std::env::temp_dir().join(format!("shellman-photos-lib-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("2019").join("trip")).unwrap();
        let tiff = crate::exif::tests::tiff(true, "2019:03:02 10:11:12", 1);
        std::fs::write(root.join("2019").join("trip").join("a.jpg"), crate::exif::tests::jpeg(&tiff)).unwrap();
        std::fs::write(root.join("b.png"), b"x").unwrap();
        std::fs::write(root.join("notes.txt"), b"x").unwrap();
        let index = root.join("index.json");

        let collect = || {
            let (tx, rx) = channel();
            run(&[root.clone()], &tx, &|| {}, &AtomicBool::new(false), Some(&index));
            drop(tx);
            rx.into_iter().collect::<Vec<Msg>>()
        };
        let first = collect();
        let Some(Msg::Done(all)) = first.last() else { panic!("the scan ends with Done") };
        let mut names: Vec<String> = all.iter().map(|p| p.path.file_name().unwrap().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["a.jpg", "b.png"]);
        let a = all.iter().find(|p| p.path.ends_with("a.jpg")).unwrap();
        assert_eq!((a.date.year, a.date.month, a.date.day), (2019, 3, 2));
        assert!(first.iter().any(|m| matches!(m, Msg::Found(v) if v.len() == 2)));

        // Second time round, everything comes from the index and nothing is read again.
        let second = collect();
        assert!(matches!(second.first(), Some(Msg::Known(v)) if v.len() == 2));
        assert!(!second.iter().any(|m| matches!(m, Msg::Found(_))));
        let _ = std::fs::remove_dir_all(&root);
    }
}
