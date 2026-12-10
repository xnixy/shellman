//! One tab: where it is, what it lists, and what is selected.

use shellman_core::fsops::{self, Entry};
use shellman_core::recycle_bin::BinItem;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, PartialEq, Debug)]
pub(super) enum Loc {
    Pc,
    Dir(PathBuf),
    /// The Recycle Bin: a place of its own, not a folder, so it has no path.
    Bin,
    /// Every item with this tag (from 0), wherever it is: a list, like search results.
    Tag(u8),
    /// The computers on the network. Each is a `Dir` of its own (`\\server`), which lists the
    /// folders it shares.
    Net,
}

impl Loc {
    pub(super) fn title(&self) -> String {
        match self {
            Loc::Pc => "This PC".into(),
            Loc::Bin => "Recycle Bin".into(),
            Loc::Tag(i) => super::tag_ui::name_of(*i as usize),
            Loc::Net => "Network".into(),
            Loc::Dir(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .or_else(|| crate::net::share_root(p).map(|(_, share)| share))
                .or_else(|| crate::net::server_root(p))
                .unwrap_or_else(|| p.display().to_string()),
        }
    }

    pub(super) fn dir(&self) -> Option<&Path> {
        match self {
            Loc::Pc | Loc::Bin | Loc::Tag(_) | Loc::Net => None,
            Loc::Dir(p) => Some(p),
        }
    }

    pub(super) fn parent(&self) -> Option<Loc> {
        match self {
            Loc::Pc | Loc::Bin | Loc::Tag(_) | Loc::Net => None,
            // On the network, a shared folder's top leads up to its server, and a server to the
            // Network.
            Loc::Dir(p) if crate::net::server_root(p).is_some() => Some(Loc::Net),
            Loc::Dir(p) => match crate::net::share_root(p) {
                Some((server, _)) => Some(Loc::Dir(crate::net::server_path(&server))),
                None => Some(p.parent().map_or(Loc::Pc, |q| Loc::Dir(q.to_path_buf()))),
            },
        }
    }
}

/// In picker mode, which items a folder shows: folders always (to get around), and files only
/// when they match the chosen file type, and not at all when folders are being picked.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Only {
    pub(super) folders: bool,
    pub(super) files: crate::pick::filter::Patterns,
}

impl Only {
    fn shows(&self, e: &Entry) -> bool {
        e.is_dir || (!self.folders && self.files.matches(&e.name))
    }
}

/// A rubber band in progress: where it began, in content coordinates (see `select::Layout`),
/// and what was selected before it, kept when Ctrl was held.
#[derive(Clone, Debug)]
pub(super) struct Band {
    pub(super) from: super::geom::Pos2,
    pub(super) before: std::collections::BTreeSet<usize>,
    pub(super) add: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum SortKey {
    Name,
    Modified,
    Kind,
    Size,
}

/// The order of two items under a sort, the way Explorer has it: folders first whichever way the
/// list runs, then the sort's own key, then the name. Names are compared naturally ("2" before
/// "10") and without regard to case, a file's stem before its extension, so "Notes.txt" comes
/// before "Notes (2).txt". Ties of the key are broken by name A to Z even when the key runs the
/// other way, so items of one size or type stay in name order. `kinds` are the two items' types,
/// lowercased, when sorting by type.
pub(super) fn compare(a: &Entry, b: &Entry, key: SortKey, ascending: bool, kinds: (&str, &str)) -> Ordering {
    let way = |ord: Ordering| if ascending { ord } else { ord.reverse() };
    let by_name = || name_cmp(a, b);
    b.is_dir.cmp(&a.is_dir).then_with(|| match key {
        SortKey::Name => way(by_name()),
        SortKey::Modified => way(a.modified.cmp(&b.modified)).then_with(by_name),
        SortKey::Kind => way(fsops::natural_cmp(kinds.0, kinds.1)).then_with(by_name),
        SortKey::Size => way(a.size.cmp(&b.size)).then_with(by_name),
    })
}

/// Names compared for sorting (see [`compare`]). The same name in two places (in a tag's list)
/// falls back to the exact name and then the path, so the order is the same every time.
fn name_cmp(a: &Entry, b: &Entry) -> Ordering {
    let (sa, ea) = split_ext(&a.key, a.is_dir);
    let (sb, eb) = split_ext(&b.key, b.is_dir);
    fsops::natural_cmp(sa, sb)
        .then_with(|| fsops::natural_cmp(ea, eb))
        .then_with(|| a.name.cmp(&b.name))
        .then_with(|| a.path.cmp(&b.path))
}

/// A file's name as (stem, extension). A folder's name, or one whose only dot is its first
/// character, is all stem.
fn split_ext(key: &str, is_dir: bool) -> (&str, &str) {
    match key.rfind('.') {
        Some(i) if i > 0 && !is_dir => (&key[..i], &key[i + 1..]),
        _ => (key, ""),
    }
}

pub(super) struct Tab {
    pub(super) id: u64,
    pub(super) loc: Loc,
    pub(super) back: Vec<Loc>,
    pub(super) fwd: Vec<Loc>,
    pub(super) entries: Vec<Entry>,
    /// Indexes into `entries`, filtered and sorted.
    pub(super) view: Vec<usize>,
    pub(super) dirty: bool,
    pub(super) loading: bool,
    pub(super) error: Option<String>,
    pub(super) gen: u64,
    pub(super) selected: HashSet<PathBuf>,
    pub(super) anchor: Option<usize>,
    pub(super) cursor: Option<usize>,
    pub(super) filter: String,
    pub(super) sort: SortKey,
    pub(super) ascending: bool,
    pub(super) scroll_to_cursor: bool,
    pub(super) list_offset: f32,
    pub(super) list_height: f32,
    /// After the next load, select this item, and maybe start renaming it.
    pub(super) select_after_load: Option<(PathBuf, bool)>,
    /// A New entry was picked here: the paths the tab listed then, and until when (in seconds
    /// since the window opened) to look for the item it makes. Each listing is checked; the first item not there
    /// before is selected and renamed.
    pub(super) expect_new: Option<(HashSet<PathBuf>, f64)>,
    /// The Recycle Bin's items by their stored path, for the original location and the handles
    /// restore and delete need. Empty in every other place.
    pub(super) bin: HashMap<PathBuf, BinItem>,
    /// The sort to go back to when the tab leaves the bin, which opens newest first.
    pub(super) sort_before_bin: Option<(SortKey, bool)>,
    /// What a picker shows of the folder; None when browsing.
    pub(super) only: Option<Only>,
    /// A rectangle being dragged out over the items to select them.
    pub(super) band: Option<Band>,
    /// Where the scrolled view showed, on screen, last frame: rubber band coordinates start here.
    pub(super) view_rect: super::geom::Rect,
    /// A scroll the rubber band asked for, applied in the next frame.
    pub(super) scroll_to: Option<f32>,
    /// Every entry index, sorted by `sorted_for`. Typing in the filter only walks this, so a
    /// keystroke never re-sorts. Hidden items stay in it and are skipped while filtering.
    order: Vec<usize>,
    /// Sort the cached `order` was built for; `None` means it must be rebuilt.
    sorted_for: Option<(SortKey, bool)>,
    /// Identity of `entries` when `order` and `index` were built, so replacing them is noticed
    /// even when the loader assigns the field directly instead of calling `set_entries`.
    entries_sig: (usize, usize),
    /// Entry index by path, for O(1) selection stats and `row_of`.
    index: HashMap<PathBuf, usize>,
    /// Row in `view` for each entry index, `u32::MAX` when filtered out.
    rows: Vec<u32>,
    /// The cursor's and the anchor's items, kept by `set_entries` for the next `rebuild_view`.
    marks: Option<(Option<PathBuf>, Option<PathBuf>)>,
}

impl Tab {
    pub(super) fn new(id: u64, loc: Loc) -> Self {
        Self {
            id,
            loc,
            back: Vec::new(),
            fwd: Vec::new(),
            entries: Vec::new(),
            view: Vec::new(),
            dirty: false,
            loading: false,
            error: None,
            gen: 0,
            selected: HashSet::new(),
            anchor: None,
            cursor: None,
            filter: String::new(),
            sort: SortKey::Name,
            ascending: true,
            scroll_to_cursor: false,
            list_offset: 0.0,
            list_height: 0.0,
            select_after_load: None,
            expect_new: None,
            bin: HashMap::new(),
            sort_before_bin: None,
            only: None,
            band: None,
            view_rect: super::geom::Rect::NOTHING,
            scroll_to: None,
            order: Vec::new(),
            sorted_for: None,
            entries_sig: (0, 0),
            index: HashMap::new(),
            rows: Vec::new(),
            marks: None,
        }
    }

    /// Replace the entries (a fresh listing). Forces one re-sort and a new path index on the
    /// next `rebuild_view`.
    pub(super) fn set_entries(&mut self, entries: Vec<Entry>) {
        if self.view_is_current() {
            self.marks = Some(self.mark_paths());
        }
        self.entries = entries;
        self.sorted_for = None;
        self.entries_sig = (usize::MAX, 0);
    }

    /// Re-sorts only when the entries or the sort changed; otherwise just re-filters the cached
    /// order, which is a linear scan with no comparisons.
    pub(super) fn rebuild_view(&mut self, show_hidden: bool) {
        // The cursor and the anchor are rows. A re-sort, a new filter or a new listing moves the
        // items under them, so they are carried across by the item's path.
        let marks = if self.view_is_current() {
            self.marks = None;
            Some(self.mark_paths())
        } else {
            self.marks.take()
        };
        let sig = (self.entries.len(), self.entries.as_ptr() as usize);
        if sig != self.entries_sig {
            self.entries_sig = sig;
            self.sorted_for = None;
            // Every time the entries change: a rename in the middle of a folder changes neither
            // the count nor the first or last path, and a stale index loses the renamed item and
            // keeps a ghost selection.
            self.index = self
                .entries
                .iter()
                .enumerate()
                .map(|(i, e)| (e.path.clone(), i))
                .collect();
        }
        let resorted = self.sorted_for != Some((self.sort, self.ascending));
        if resorted {
            self.resort();
        }
        let needle = self.filter.trim().to_lowercase();
        let entries = &self.entries;
        let only = self.only.as_ref();
        self.view.clear();
        self.view.extend(self.order.iter().copied().filter(|&i| {
            let e = &entries[i];
            (show_hidden || !e.hidden)
                && (needle.is_empty() || e.key.contains(&needle))
                && only.is_none_or(|o| o.shows(e))
        }));
        self.rows.clear();
        self.rows.resize(entries.len(), u32::MAX);
        for (r, &i) in self.view.iter().enumerate() {
            self.rows[i] = r as u32;
        }
        self.dirty = false;
        if !self.selected.is_empty() {
            let (index, rows) = (&self.index, &self.rows);
            self.selected.retain(|p| {
                index.get(p).is_some_and(|&i| {
                    entries.get(i).is_some_and(|e| e.path == *p) && rows.get(i).is_some_and(|&r| r != u32::MAX)
                })
            });
        }
        let n = self.view.len();
        let row_now = |path: Option<PathBuf>, was: Option<usize>| match (&marks, path) {
            (Some(_), Some(path)) => self
                .index
                .get(&path)
                .and_then(|&i| self.rows.get(i))
                .filter(|&&r| r != u32::MAX)
                .map(|&r| r as usize),
            (Some(_), None) => None,
            // Entries replaced without `set_entries`: the rows are all there is to go on.
            (None, _) => was.filter(|&c| c < n),
        };
        let (cursor_path, anchor_path) = marks.clone().unwrap_or_default();
        let cursor = row_now(cursor_path, self.cursor);
        let anchor = row_now(anchor_path, self.anchor);
        // A new order moves the cursor's item: keep it in sight.
        if resorted && cursor.is_some() && cursor != self.cursor {
            self.scroll_to_cursor = true;
        }
        self.cursor = cursor;
        self.anchor = anchor;
    }

    fn resort(&mut self) {
        let entries = &self.entries;
        let (key, asc) = (self.sort, self.ascending);
        // Types are compared without regard to case: lowered once here rather than in every
        // comparison.
        let kinds: Vec<String> = if key == SortKey::Kind {
            entries.iter().map(|e| e.kind.to_lowercase()).collect()
        } else {
            Vec::new()
        };
        let kind = |i: usize| kinds.get(i).map_or("", String::as_str);
        let mut order: Vec<usize> = (0..entries.len()).collect();
        order.sort_by(|&a, &b| compare(&entries[a], &entries[b], key, asc, (kind(a), kind(b))));
        self.order = order;
        self.sorted_for = Some((key, asc));
    }

    /// Whether `view` was built from the entries there are now.
    fn view_is_current(&self) -> bool {
        self.entries_sig == (self.entries.len(), self.entries.as_ptr() as usize)
    }

    /// The paths of the items under the cursor and the anchor.
    fn mark_paths(&self) -> (Option<PathBuf>, Option<PathBuf>) {
        let path_at = |row: Option<usize>| {
            row.and_then(|r| self.view.get(r))
                .and_then(|&i| self.entries.get(i))
                .map(|e| e.path.clone())
        };
        (path_at(self.cursor), path_at(self.anchor))
    }

    pub(super) fn entry(&self, row: usize) -> &Entry {
        &self.entries[self.view[row]]
    }

    pub(super) fn row_of(&self, path: &Path) -> Option<usize> {
        let fast = self
            .index
            .get(path)
            .and_then(|&i| self.rows.get(i))
            .copied();
        match fast {
            // Verify, in case the entries were swapped since the index was built.
            Some(r)
                if r != u32::MAX
                    && self
                        .view
                        .get(r as usize)
                        .is_some_and(|_| self.entry(r as usize).path == path) =>
            {
                Some(r as usize)
            }
            _ => (0..self.view.len()).find(|&r| self.entry(r).path == path),
        }
    }

    /// (count, total bytes of selected files) without cloning entries. Cost is proportional to
    /// the selection, not the folder, so it is safe to call every frame.
    pub(super) fn selection_stats(&self) -> (usize, u64) {
        let mut bytes = 0;
        for p in &self.selected {
            if let Some(e) = self.index.get(p).and_then(|&i| self.entries.get(i)) {
                if !e.is_dir {
                    bytes += e.size;
                }
            }
        }
        (self.selected.len(), bytes)
    }

    /// Selected items in list order.
    pub(super) fn selection(&self) -> Vec<Entry> {
        (0..self.view.len())
            .map(|r| self.entry(r))
            .filter(|e| self.selected.contains(&e.path))
            .cloned()
            .collect()
    }

    /// The selection as rows (see `select`). Costs as much as the selection.
    pub(super) fn sel(&self) -> super::select::Sel {
        super::select::Sel {
            rows: self.selected.iter().filter_map(|p| self.row_of(p)).collect(),
            anchor: self.anchor,
            cursor: self.cursor,
        }
    }

    /// Take a selection worked out as rows.
    pub(super) fn set_sel(&mut self, sel: super::select::Sel) {
        let n = self.view.len();
        self.selected = sel
            .rows
            .iter()
            .filter(|&&r| r < n)
            .map(|&r| self.entry(r).path.clone())
            .collect();
        self.anchor = sel.anchor.filter(|&r| r < n);
        self.cursor = sel.cursor.filter(|&r| r < n);
    }

    /// The item a New entry made, once the listing has it: the first not listed before.
    pub(super) fn first_new(&self, before: &HashSet<PathBuf>) -> Option<PathBuf> {
        self.entries.iter().map(|e| &e.path).find(|p| !before.contains(*p)).cloned()
    }

    /// Files renamed `old` to `new`: the selection keeps it under its new name, so the next
    /// listing shows it still selected. True when it is all that is selected (then the cursor
    /// should land on it too).
    pub(super) fn renamed(&mut self, old: &Path, new: &Path) -> bool {
        if self.selected.remove(old) {
            self.selected.insert(new.to_path_buf());
        }
        self.selected.is_empty() || (self.selected.len() == 1 && self.selected.contains(new))
    }

    pub(super) fn select_only(&mut self, row: usize) {
        self.selected.clear();
        self.selected.insert(self.entry(row).path.clone());
        self.cursor = Some(row);
        self.anchor = Some(row);
    }

    pub(super) fn select_range(&mut self, to: usize) {
        let from = self.anchor.unwrap_or(to);
        self.selected.clear();
        for r in from.min(to)..=from.max(to) {
            self.selected.insert(self.entry(r).path.clone());
        }
        self.cursor = Some(to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(dir: &str, name: &str, size: u64) -> Entry {
        Entry {
            name: name.into(),
            key: name.to_lowercase(),
            path: Path::new(dir).join(name),
            is_dir: false,
            size,
            modified: None,
            modified_text: String::new(),
            kind: "File".into(),
            hidden: false,
        }
    }

    fn listing(names: &[(&str, u64)]) -> Vec<Entry> {
        names.iter().map(|(n, s)| entry(r"C:\d", n, *s)).collect()
    }

    #[test]
    fn a_rename_in_the_middle_leaves_no_ghost_and_finds_the_new_name() {
        let mut t = Tab::new(1, Loc::Dir(PathBuf::from(r"C:\d")));
        t.set_entries(listing(&[("a", 1), ("b", 10), ("c", 100)]));
        t.rebuild_view(false);
        let b = PathBuf::from(r"C:\d\b");
        t.selected.insert(b.clone());
        assert_eq!(t.selection_stats(), (1, 10));
        // "b" renamed to "bb": same count, same first and last item. The listing comes back in
        // the disk's order, with the item where "b" was.
        t.set_entries(listing(&[("a", 1), ("bb", 20), ("c", 100)]));
        t.rebuild_view(false);
        assert!(t.selected.is_empty(), "the old name is gone, not a ghost: {:?}", t.selected);
        assert_eq!(t.selection_stats(), (0, 0));
        let bb = PathBuf::from(r"C:\d\bb");
        // Found through the index, not a scan.
        assert_eq!(t.index.get(&bb), Some(&1));
        assert_eq!(t.row_of(&bb), Some(1));
        t.select_only(1);
        assert_eq!(t.selection_stats(), (1, 20));
    }

    #[test]
    fn a_rename_by_files_keeps_the_selection() {
        let mut t = Tab::new(1, Loc::Dir(PathBuf::from(r"C:\d")));
        t.set_entries(listing(&[("a", 1), ("b", 10), ("c", 100)]));
        t.rebuild_view(false);
        let (a, b, bb) = (PathBuf::from(r"C:\d\a"), PathBuf::from(r"C:\d\b"), PathBuf::from(r"C:\d\bb"));
        t.selected.extend([a.clone(), b.clone()]);
        assert!(!t.renamed(&b, &bb), "two selected: the cursor is left alone");
        t.set_entries(listing(&[("a", 1), ("bb", 10), ("c", 100)]));
        t.rebuild_view(false);
        assert_eq!(t.selected, HashSet::from([a.clone(), bb.clone()]));
        assert_eq!(t.selection_stats(), (2, 11));
        t.selected = HashSet::from([bb.clone()]);
        assert!(t.renamed(&bb, Path::new(r"C:\d\z")));
    }

    #[test]
    fn a_new_item_is_found_in_the_next_listing() {
        let mut t = Tab::new(1, Loc::Dir(PathBuf::from(r"C:\d")));
        t.set_entries(listing(&[("a", 1), ("b", 1)]));
        let before: HashSet<PathBuf> = t.entries.iter().map(|e| e.path.clone()).collect();
        assert_eq!(t.first_new(&before), None, "not made yet");
        t.set_entries(listing(&[("a", 1), ("New Text Document.txt", 0), ("b", 1)]));
        assert_eq!(t.first_new(&before), Some(PathBuf::from(r"C:\d\New Text Document.txt")));
    }

    #[test]
    fn the_index_follows_entries_assigned_directly() {
        let mut t = Tab::new(1, Loc::Dir(PathBuf::from(r"C:\d")));
        t.entries = listing(&[("a", 1), ("b", 2), ("c", 3)]);
        t.rebuild_view(false);
        t.entries = listing(&[("a", 1), ("x", 2), ("c", 3)]);
        t.rebuild_view(false);
        assert_eq!(t.index.get(Path::new(r"C:\d\x")), Some(&1));
        assert!(!t.index.contains_key(Path::new(r"C:\d\b")));
    }

    /// An item for the sort tests: a folder when the name ends in a slash; `age` in seconds
    /// since an arbitrary start.
    fn item(name: &str, size: u64, age: u64) -> Entry {
        let (name, is_dir) = match name.strip_suffix('/') {
            Some(n) => (n, true),
            None => (name, false),
        };
        let kind = if is_dir {
            "Folder".to_owned()
        } else {
            match name.rsplit_once('.') {
                Some((_, ext)) => format!("{} file", ext.to_uppercase()),
                None => "File".to_owned(),
            }
        };
        Entry {
            kind,
            is_dir,
            size,
            modified: Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(age)),
            ..entry(r"C:\d", name, size)
        }
    }

    fn sorted(items: &[Entry], key: SortKey, ascending: bool) -> Vec<String> {
        let mut t = Tab::new(1, Loc::Dir(PathBuf::from(r"C:\d")));
        t.set_entries(items.to_vec());
        t.sort = key;
        t.ascending = ascending;
        t.rebuild_view(true);
        (0..t.view.len()).map(|r| t.entry(r).name.clone()).collect()
    }

    fn folder() -> Vec<Entry> {
        vec![
            item("file10.txt", 300, 5),
            item("File2.txt", 100, 9),
            item("b.png", 100, 1),
            item("Notes (2).txt", 50, 3),
            item("Zeta/", 0, 2),
            item("alpha/", 0, 8),
            item("notes.txt", 50, 4),
            item("Archive.ZIP", 900, 7),
            item("readme", 10, 6),
        ]
    }

    #[test]
    fn names_sort_naturally_without_regard_to_case_folders_first() {
        assert_eq!(
            sorted(&folder(), SortKey::Name, true),
            ["alpha", "Zeta", "Archive.ZIP", "b.png", "File2.txt", "file10.txt", "notes.txt", "Notes (2).txt", "readme"]
        );
        assert_eq!(
            sorted(&folder(), SortKey::Name, false),
            ["Zeta", "alpha", "readme", "Notes (2).txt", "notes.txt", "file10.txt", "File2.txt", "b.png", "Archive.ZIP"],
            "the whole order runs backwards, folders still first"
        );
    }

    #[test]
    fn sizes_sort_by_size_and_ties_stay_a_to_z() {
        assert_eq!(
            sorted(&folder(), SortKey::Size, true),
            ["alpha", "Zeta", "readme", "notes.txt", "Notes (2).txt", "b.png", "File2.txt", "file10.txt", "Archive.ZIP"]
        );
        assert_eq!(
            sorted(&folder(), SortKey::Size, false),
            ["alpha", "Zeta", "Archive.ZIP", "file10.txt", "b.png", "File2.txt", "notes.txt", "Notes (2).txt", "readme"]
        );
    }

    #[test]
    fn dates_sort_by_date_folders_too() {
        assert_eq!(
            sorted(&folder(), SortKey::Modified, true),
            ["Zeta", "alpha", "b.png", "Notes (2).txt", "notes.txt", "file10.txt", "readme", "Archive.ZIP", "File2.txt"]
        );
        assert_eq!(
            sorted(&folder(), SortKey::Modified, false),
            ["alpha", "Zeta", "File2.txt", "Archive.ZIP", "readme", "file10.txt", "notes.txt", "Notes (2).txt", "b.png"]
        );
    }

    #[test]
    fn types_sort_without_regard_to_case_then_by_name() {
        let mut items = folder();
        items.push(Entry {
            kind: "png File".into(),
            ..item("a.png", 1, 1)
        });
        assert_eq!(
            sorted(&items, SortKey::Kind, true),
            ["alpha", "Zeta", "readme", "a.png", "b.png", "File2.txt", "file10.txt", "notes.txt", "Notes (2).txt", "Archive.ZIP"]
        );
        assert_eq!(
            sorted(&items, SortKey::Kind, false),
            ["alpha", "Zeta", "Archive.ZIP", "File2.txt", "file10.txt", "notes.txt", "Notes (2).txt", "a.png", "b.png", "readme"],
            "within a type, names stay A to Z"
        );
    }

    #[test]
    fn numbers_in_names_compare_as_numbers() {
        let items: Vec<Entry> = ["v10", "v9", "v009b", "v1.10", "v1.9", "v1", "x 2", "x 10"]
            .iter()
            .map(|n| item(&format!("{n}/"), 0, 0))
            .collect();
        assert_eq!(
            sorted(&items, SortKey::Name, true),
            ["v1", "v1.9", "v1.10", "v9", "v009b", "v10", "x 2", "x 10"]
        );
    }

    #[test]
    fn the_same_name_in_two_places_has_one_order() {
        let a = Entry { path: PathBuf::from(r"C:\a\x.txt"), ..item("x.txt", 1, 1) };
        let b = Entry { path: PathBuf::from(r"C:\b\x.txt"), ..item("x.txt", 1, 1) };
        for key in [SortKey::Name, SortKey::Size, SortKey::Modified, SortKey::Kind] {
            assert_eq!(compare(&a, &b, key, true, ("", "")), Ordering::Less);
            assert_eq!(compare(&b, &a, key, true, ("", "")), Ordering::Greater);
        }
    }

    #[test]
    fn the_cursor_and_anchor_stay_on_their_items_through_a_sort() {
        let mut t = Tab::new(1, Loc::Dir(PathBuf::from(r"C:\d")));
        t.set_entries(folder());
        t.rebuild_view(true);
        let row = |t: &Tab, name: &str| (0..t.view.len()).find(|&r| t.entry(r).name == name);
        let readme = row(&t, "readme").unwrap();
        let b = row(&t, "b.png").unwrap();
        t.select_only(readme);
        t.anchor = Some(b);
        t.sort = SortKey::Size;
        t.dirty = true;
        t.rebuild_view(true);
        assert_eq!(t.cursor, row(&t, "readme"));
        assert_eq!(t.anchor, row(&t, "b.png"));
        assert!(t.scroll_to_cursor, "the cursor's item moved, so it is brought into view");
        // A filter that hides the cursor's item drops the cursor instead of moving it to another.
        t.filter = "png".into();
        t.rebuild_view(true);
        assert_eq!(t.cursor, None);
        assert_eq!(t.anchor, row(&t, "b.png"));
    }

    #[test]
    fn a_share_leads_up_to_its_server_and_the_server_to_the_network() {
        let dir = |s: &str| Loc::Dir(PathBuf::from(s));
        assert_eq!(dir(r"\\nas\media\films").parent(), Some(dir(r"\\nas\media")));
        assert_eq!(dir(r"\\nas\media").parent(), Some(dir(r"\\nas")));
        assert_eq!(dir(r"\\nas").parent(), Some(Loc::Net));
        assert_eq!(Loc::Net.parent(), None);
        assert_eq!(dir(r"\\nas").title(), "nas");
        assert_eq!(dir(r"\\nas\media").title(), "media");
        assert_eq!(Loc::Net.title(), "Network");
        // WSL's distributions are not on the network.
        assert_eq!(dir(r"\\wsl.localhost\Debian").parent(), Some(Loc::Pc));
    }

    #[test]
    fn the_cursor_follows_its_item_into_a_new_listing() {
        let mut t = Tab::new(1, Loc::Dir(PathBuf::from(r"C:\d")));
        t.set_entries(listing(&[("a", 1), ("b", 1), ("c", 1)]));
        t.rebuild_view(false);
        t.select_only(2);
        // A new item sorts in before the cursor's.
        t.set_entries(listing(&[("a", 1), ("aa", 1), ("b", 1), ("c", 1)]));
        t.rebuild_view(false);
        assert_eq!(t.cursor, Some(3));
        assert_eq!(t.entry(3).name, "c");
    }
}
