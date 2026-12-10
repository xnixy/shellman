//! Files and folders by name in the launcher's search, after the apps: a small index of the
//! user's folders (Desktop, Documents, Downloads, Pictures, Music, Videos, recent items, and the
//! folders chosen in Settings), held in memory and searched on every keystroke.
//!
//! Why its own index rather than Windows Search (`SystemIndex` over OLE DB): measured on 10 Dec
//! 2026 on this machine (about 19,000 entries in those folders), a `LIKE '%text%'` query on the
//! system index took 76 to 350 ms (1.8 s for the first), and a word-prefix `CONTAINS` 14 to
//! 20 ms but without matches inside a word; the index here is built in the background in a
//! fraction of a second and answers in well under a millisecond, and works when the indexer is
//! off.
//!
//! `scan` reads the disk; `worker` keeps the index on a thread of its own, current through the
//! core folder watcher; this file holds the index and the ranking, pure.

pub mod scan;
pub mod worker;

use crate::rank;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The shortest query that looks for files: one letter would match most of them.
pub const MIN_QUERY: usize = 2;

/// One file or folder.
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: Box<str>,
    /// The name in lower case, for the quick test every entry gets.
    lower: Box<str>,
    /// Its folder, by index into the root's `dirs`.
    pub parent: u32,
    pub folder: bool,
    /// Last written, in seconds since 1970 (0 when unknown).
    pub modified: u64,
}

impl Entry {
    pub fn new(name: &str, parent: u32, folder: bool, modified: u64) -> Self {
        Self { name: name.into(), lower: name.to_lowercase().into(), parent, folder, modified }
    }
}

/// What one indexed folder holds: every folder below it (by path) and every entry.
#[derive(Debug, Default)]
pub struct Root {
    pub dirs: Vec<PathBuf>,
    pub entries: Vec<Entry>,
}

impl Root {
    pub fn path(&self, e: &Entry) -> PathBuf {
        self.dirs.get(e.parent as usize).map_or_else(|| PathBuf::from(&*e.name), |d| d.join(&*e.name))
    }
}

/// The whole index as one frame searches it: the roots, and the recent items (lower-case paths;
/// those outside the roots are in a root of their own).
#[derive(Debug, Default)]
pub struct Snapshot {
    pub roots: Vec<Arc<Root>>,
    pub recent: Arc<HashSet<String>>,
    /// Counts the states published, from 1; 0 is the empty index before the first.
    pub generation: u64,
}

impl Snapshot {
    pub fn len(&self) -> usize {
        self.roots.iter().map(|r| r.entries.len()).sum()
    }
}

/// A file result.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: PathBuf,
    pub name: String,
    pub folder: bool,
    pub score: i32,
    pub recent: bool,
    pub modified: u64,
}

/// The best `limit` entries for `query`, best first. Every word of the query must be in the
/// name; then, as for apps, the whole name beats its start, a word's start and anything inside
/// (the name without its extension counts as the whole name). Ties go to recent items, then the
/// newer, then the shorter name. Letters matched only in order (the apps' fuzzy match) are left
/// out: among thousands of files they match too much.
pub fn search(index: &Snapshot, query: &str, limit: usize) -> Vec<Hit> {
    let query = query.trim();
    if query.chars().filter(|c| !c.is_whitespace()).count() < MIN_QUERY {
        return Vec::new();
    }
    let lower: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let words = rank::words(query);
    // Everything that contains every word, scored: (score, modified, root, entry).
    let mut found: Vec<(i32, u64, usize, usize)> = Vec::new();
    for (r, root) in index.roots.iter().enumerate() {
        for (i, e) in root.entries.iter().enumerate() {
            if !lower.iter().all(|w| e.lower.contains(w.as_str())) {
                continue;
            }
            let stem = if e.folder { None } else { stem(&e.name) };
            let score = rank::score(&e.name, &words).max(stem.and_then(|s| rank::score(s, &words)));
            if let Some(score) = score.filter(|&s| s >= rank::SUBSTRING - 25) {
                found.push((score, e.modified, r, i));
            }
        }
    }
    // The likely best by score and age first; whether each is recent decides among them.
    let keep = (limit * 4).max(32);
    if found.len() > keep {
        found.select_nth_unstable_by(keep, |a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
        found.truncate(keep);
    }
    let mut hits: Vec<Hit> = found
        .into_iter()
        .map(|(score, modified, r, i)| {
            let root = &index.roots[r];
            let e = &root.entries[i];
            let path = root.path(e);
            let recent = index.recent.contains(&path.to_string_lossy().to_lowercase());
            Hit { path, name: e.name.to_string(), folder: e.folder, score, recent, modified }
        })
        .collect();
    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then(b.recent.cmp(&a.recent))
            .then(b.modified.cmp(&a.modified))
            .then(a.name.len().cmp(&b.name.len()))
            .then_with(|| a.path.cmp(&b.path))
    });
    hits.truncate(limit);
    hits
}

/// A file's name without its extension, when it has one ("report" of "report.pdf").
fn stem(name: &str) -> Option<&str> {
    Path::new(name).file_stem().and_then(|s| s.to_str()).filter(|s| s.len() < name.len() && !s.is_empty())
}

/// Where a result is, as its row shows it: the folder, with the user's folder as `~`.
pub fn place(path: &Path, home: &Path) -> String {
    let dir = path.parent().unwrap_or(path);
    match dir.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~\\{}", rest.display()),
        Err(_) => dir.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(dir: &str, files: &[(&str, bool, u64)]) -> Arc<Root> {
        let dir = PathBuf::from(dir);
        Arc::new(Root {
            dirs: vec![dir],
            entries: files.iter().map(|&(n, f, m)| Entry::new(n, 0, f, m)).collect(),
        })
    }

    fn names(hits: &[Hit]) -> Vec<&str> {
        hits.iter().map(|h| h.name.as_str()).collect()
    }

    #[test]
    fn whole_names_beat_starts_beat_insides() {
        let index = Snapshot {
            roots: vec![root(
                r"C:\Users\x\Documents",
                &[
                    ("annual report draft.docx", false, 5),
                    ("Reports", true, 1),
                    ("report.pdf", false, 2),
                    ("misreported.txt", false, 9),
                    ("holiday.jpg", false, 9),
                ],
            )],
            ..Default::default()
        };
        let hits = search(&index, "report", 10);
        assert_eq!(names(&hits), ["report.pdf", "Reports", "annual report draft.docx", "misreported.txt"]);
        assert_eq!(hits[0].path, PathBuf::from(r"C:\Users\x\Documents\report.pdf"));
    }

    #[test]
    fn every_word_must_be_in_the_name() {
        let index = Snapshot {
            roots: vec![root(r"C:\d", &[("tax return 2025.pdf", false, 1), ("tax notes.txt", false, 1)])],
            ..Default::default()
        };
        assert_eq!(names(&search(&index, "tax 2025", 10)), ["tax return 2025.pdf"]);
        // Letters in order are not enough for files.
        assert!(search(&index, "txrn", 10).is_empty());
    }

    #[test]
    fn short_queries_find_no_files() {
        let index = Snapshot { roots: vec![root(r"C:\d", &[("a.txt", false, 1)])], ..Default::default() };
        assert!(search(&index, "a", 10).is_empty());
        assert!(search(&index, " a ", 10).is_empty());
        assert_eq!(names(&search(&index, "a.", 10)), ["a.txt"]);
    }

    #[test]
    fn ties_go_to_recent_then_newer_then_shorter() {
        let index = Snapshot {
            roots: vec![
                root(r"C:\a", &[("plan.txt", false, 10), ("plan.md", false, 30)]),
                root(r"C:\b", &[("plan.doc", false, 20), ("plans.txt", false, 99)]),
            ],
            recent: Arc::new([r"c:\a\plan.txt".to_owned()].into_iter().collect()),
            ..Default::default()
        };
        let hits = search(&index, "plan", 10);
        assert_eq!(names(&hits), ["plan.txt", "plan.md", "plan.doc", "plans.txt"]);
        assert!(hits[0].recent && !hits[1].recent);
        assert_eq!(search(&index, "plan", 2).len(), 2);
    }

    #[test]
    fn places_are_shown_from_home() {
        let home = Path::new(r"C:\Users\x");
        assert_eq!(place(Path::new(r"C:\Users\x\Documents\a.txt"), home), r"~\Documents");
        assert_eq!(place(Path::new(r"C:\Users\x\a.txt"), home), "~");
        assert_eq!(place(Path::new(r"D:\Work\a.txt"), home), r"D:\Work");
    }
}
