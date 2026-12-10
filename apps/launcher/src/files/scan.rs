//! Reading the user's folders into the index: which folders, and what is in them. Disk work: the
//! index's worker only.

use super::{Entry, Root};
use std::collections::HashSet;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use windows::core::GUID;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Recent, FOLDERID_Videos, SHGetKnownFolderPath, KF_FLAG_DEFAULT,
};

/// Entries one root keeps at most, and how deep it is read: a folder of a million build files
/// must not take the launcher's memory with it.
pub const MAX_ENTRIES: usize = 100_000;
const MAX_DEPTH: usize = 16;

/// Folders that are never read into: tools' caches and the system's own.
const SKIP: [&str; 6] = ["node_modules", "__pycache__", "$recycle.bin", "system volume information", ".git", "obj"];

const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
const DIRECTORY: u32 = 0x10;

/// The standard folders searched: Desktop, Documents, Downloads, Pictures, Music, Videos.
pub fn standard_folders() -> Vec<PathBuf> {
    [FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures, FOLDERID_Music, FOLDERID_Videos]
        .iter()
        .filter_map(known_folder)
        .collect()
}

/// The recent items folder (shortcuts to what was opened lately).
pub fn recent_folder() -> Option<PathBuf> {
    known_folder(&FOLDERID_Recent)
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = raw.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(raw.0 as *const _));
        path.map(PathBuf::from)
    }
}

/// The folders to read, each once: a folder inside another one in the list is already read
/// with it, and a duplicate (in any case) is dropped. Order is kept.
pub fn merge_roots(dirs: Vec<PathBuf>) -> Vec<PathBuf> {
    let key = |p: &Path| {
        let mut s = p.to_string_lossy().to_lowercase().replace('/', "\\");
        while s.ends_with('\\') && s.len() > 3 {
            s.pop();
        }
        s
    };
    let keys: Vec<String> = dirs.iter().map(|d| key(d)).collect();
    let inside = |a: &str, b: &str| a != b && a.starts_with(b) && (b.ends_with('\\') || a[b.len()..].starts_with('\\'));
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (d, k) in dirs.iter().zip(&keys) {
        if keys.iter().any(|other| inside(k, other)) || !seen.insert(k.clone()) {
            continue;
        }
        out.push(d.clone());
    }
    out
}

/// Whether a folder is not to be read into.
fn skipped(name: &str, attrs: u32) -> bool {
    name.starts_with('.') || attrs & (HIDDEN | SYSTEM) != 0 || SKIP.iter().any(|s| s.eq_ignore_ascii_case(name))
}

/// Everything below `dir`: hidden and system items, dotted names and the `SKIP` folders left
/// out; links to elsewhere (junctions, symbolic links) listed but not followed, so nothing is
/// read twice or forever. A cloud folder's placeholders (OneDrive, iCloud) are reparse points too,
/// but not links: those are read, from what the sync client keeps on disk, without downloading.
pub fn scan(dir: &Path) -> Root {
    let mut root = Root { dirs: vec![dir.to_path_buf()], entries: Vec::new() };
    let mut stack: Vec<(u32, usize)> = vec![(0, 0)];
    while let Some((at, depth)) = stack.pop() {
        let Ok(list) = std::fs::read_dir(&root.dirs[at as usize]) else { continue };
        for item in list.flatten() {
            if root.entries.len() >= MAX_ENTRIES {
                return root;
            }
            let Ok(meta) = item.metadata() else { continue };
            let name = item.file_name().to_string_lossy().into_owned();
            let attrs = meta.file_attributes();
            if name.starts_with('.') || attrs & (HIDDEN | SYSTEM) != 0 {
                continue;
            }
            let folder = attrs & DIRECTORY != 0;
            // A link's own reparse tag says so (a name surrogate); a cloud placeholder's does not.
            let link = item.file_type().is_ok_and(|t| t.is_symlink());
            let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            root.entries.push(Entry::new(&name, at, folder, modified));
            if folder && depth + 1 < MAX_DEPTH && !link && !skipped(&name, attrs) {
                root.dirs.push(item.path());
                stack.push(((root.dirs.len() - 1) as u32, depth + 1));
            }
        }
    }
    root
}

/// The recent items: what each shortcut in the recent folder points to, when it is still there.
/// Returns their lower-case paths, and a root of those outside `roots` (the rest are found in
/// their own root). Resolving a shortcut asks COM: the worker has it.
pub fn recent(dir: &Path, roots: &[PathBuf]) -> (HashSet<String>, Root) {
    let mut set = HashSet::new();
    let mut root = Root { dirs: Vec::new(), entries: Vec::new() };
    let lower_roots: Vec<String> = roots.iter().map(|r| format!("{}\\", r.to_string_lossy().to_lowercase().trim_end_matches('\\'))).collect();
    let Ok(list) = std::fs::read_dir(dir) else { return (set, root) };
    for item in list.flatten() {
        let link = item.path();
        if !link.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
            continue;
        }
        let Some(target) = shellman_core::fsops::link_target(&link) else { continue };
        let Ok(meta) = std::fs::metadata(&target) else { continue };
        let lower = target.to_string_lossy().to_lowercase();
        if !set.insert(lower.clone()) || lower_roots.iter().any(|r| lower.starts_with(r.as_str())) {
            continue;
        }
        let (Some(parent), Some(name)) = (target.parent(), target.file_name()) else { continue };
        let at = match root.dirs.iter().position(|d| d == parent) {
            Some(i) => i,
            None => {
                root.dirs.push(parent.to_path_buf());
                root.dirs.len() - 1
            }
        };
        let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        root.entries.push(Entry::new(&name.to_string_lossy(), at as u32, meta.is_dir(), modified));
    }
    (set, root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roots_inside_others_and_duplicates_are_read_once() {
        let dirs = [r"C:\Users\x\Documents", r"C:\Users\x", r"c:\users\x\", r"D:\Work", r"C:\Users\xy", r"D:\Work\Sub"].map(PathBuf::from);
        assert_eq!(merge_roots(dirs.into()), [r"C:\Users\x", r"D:\Work", r"C:\Users\xy"].map(PathBuf::from));
        assert_eq!(merge_roots(vec![PathBuf::from(r"C:\"), PathBuf::from(r"C:\a")]), [PathBuf::from(r"C:\")]);
    }

    #[test]
    fn a_scan_lists_everything_but_what_is_hidden_or_skipped() {
        let dir = std::env::temp_dir().join(format!("shellman-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Projects").join("node_modules").join("left")).unwrap();
        std::fs::create_dir_all(dir.join(".cache")).unwrap();
        std::fs::write(dir.join("Projects").join("plan.md"), b"").unwrap();
        std::fs::write(dir.join("Projects").join("node_modules").join("left").join("x.js"), b"").unwrap();
        std::fs::write(dir.join(".cache").join("y"), b"").unwrap();
        let root = scan(&dir);
        let mut names: Vec<String> = root.entries.iter().map(|e| e.name.to_string()).collect();
        names.sort();
        // node_modules itself is listed; nothing in it is read.
        assert_eq!(names, ["Projects", "node_modules", "plan.md"]);
        let plan = root.entries.iter().find(|e| &*e.name == "plan.md").unwrap();
        assert_eq!(root.path(plan), dir.join("Projects").join("plan.md"));
        assert!(plan.modified > 0 && !plan.folder);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "reads this machine's folders"]
    fn this_machine() {
        let roots = merge_roots(standard_folders());
        let t = std::time::Instant::now();
        let mut all: Vec<std::sync::Arc<Root>> = roots.iter().map(|r| std::sync::Arc::new(scan(r))).collect();
        let (set, outside) = recent_folder().map(|d| recent(&d, &roots)).unwrap_or_default();
        all.push(std::sync::Arc::new(outside));
        let index = super::super::Snapshot { roots: all, recent: std::sync::Arc::new(set), ..Default::default() };
        println!("{} roots, {} entries in {:?}", roots.len(), index.len(), t.elapsed());
        for q in ["re", "rep", "report", "png", "img 2024", "screenshot"] {
            let t = std::time::Instant::now();
            let hits = super::super::search(&index, q, 12);
            println!("{q:>12}: {} hits in {:?}", hits.len(), t.elapsed());
        }
    }
}
