//! What a menu shows without the caller's ids ([`Row`]): the caller's entries with each value
//! replaced by its index, which is what the one window per process keeps.

use super::Entry;
use gpui::Image;
use std::sync::Arc;

/// How many levels a menu has at most: the menu and three levels of submenus. A submenu deeper
/// than that shows as a disabled row.
pub const MAX_LEVELS: usize = 4;

/// What kind of line a [`Row`] is.
#[derive(Clone, Debug, PartialEq)]
pub enum RowKind {
    /// Picks the caller's value number `usize`.
    Item(usize),
    Submenu(Vec<Row>),
    Separator,
    Heading,
    Note,
    /// Picks the caller's value number `usize`; drawn as the picture, `size` logical px.
    Picture(usize, Arc<Image>, (f32, f32)),
}

/// A line as the menu window keeps it: the caller's value replaced by its index.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: RowKind,
    /// Without the `&`.
    pub label: String,
    /// The letter that picks it: from `&`, else none (first letters then only move).
    pub mnemonic: Option<char>,
    pub icon: Option<char>,
    pub image: Option<Arc<Image>>,
    pub hint: String,
    pub enabled: bool,
    pub checked: bool,
    pub danger: bool,
    /// A submenu's value number handed to `on_submenu` when it opens.
    pub opens: Option<usize>,
}

impl Row {
    /// Whether the keyboard and pointer can land on it.
    pub fn selectable(&self) -> bool {
        matches!(self.kind, RowKind::Item(_) | RowKind::Submenu(_) | RowKind::Picture(..))
    }

    pub fn submenu(&self) -> Option<&[Row]> {
        match &self.kind {
            RowKind::Submenu(rows) => Some(rows),
            _ => None,
        }
    }

    /// The letter typing moves to: the marked one, else the label's first.
    pub fn letter(&self) -> Option<char> {
        self.mnemonic.or_else(|| self.label.chars().next().map(lower))
    }

    /// Whether it shows something in the icon column.
    pub fn has_icon(&self) -> bool {
        self.icon.is_some() || self.image.is_some() || self.checked
    }
}

/// A letter as typing compares it.
pub fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// "&Paste" → ("Paste", Some('p')); "&&" is a literal "&".
pub fn parse_label(label: &str) -> (String, Option<char>) {
    let mut out = String::with_capacity(label.len());
    let mut mnemonic = None;
    let mut chars = label.chars();
    while let Some(c) = chars.next() {
        if c == '&' {
            match chars.next() {
                Some('&') => out.push('&'),
                Some(n) => {
                    if mnemonic.is_none() {
                        mnemonic = Some(lower(n));
                    }
                    out.push(n);
                }
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    (out, mnemonic)
}

/// Turn the caller's entries into rows, moving each value into `ids`. `depth` 0 is the menu
/// itself; submenus deeper than [`MAX_LEVELS`] allows become disabled rows.
pub fn flatten<T>(entries: Vec<Entry<T>>, ids: &mut Vec<T>, depth: usize) -> Vec<Row> {
    let mut out = Vec::with_capacity(entries.len());
    for e in entries {
        out.push(match e {
            Entry::Item(i) => {
                let (label, mnemonic) = parse_label(&i.label);
                Row {
                    kind: RowKind::Item(push(ids, i.id)),
                    label,
                    mnemonic,
                    icon: i.icon,
                    image: i.image,
                    hint: i.hint.unwrap_or_default(),
                    enabled: i.enabled,
                    checked: i.checked,
                    danger: i.danger,
                    opens: None,
                }
            }
            Entry::Submenu { label, entries, icon, opened } => {
                let (label, mnemonic) = parse_label(&label);
                let deep = depth + 1 >= MAX_LEVELS;
                let opens = if deep { None } else { opened.map(|v| push(ids, v)) };
                let rows = if deep { Vec::new() } else { flatten(entries, ids, depth + 1) };
                Row {
                    kind: RowKind::Submenu(rows),
                    label,
                    mnemonic,
                    icon,
                    image: None,
                    hint: String::new(),
                    enabled: !deep,
                    checked: false,
                    danger: false,
                    opens,
                }
            }
            Entry::Separator => plain(RowKind::Separator, String::new()),
            Entry::Heading(text) => plain(RowKind::Heading, text),
            Entry::Note(text) => plain(RowKind::Note, text),
            Entry::Picture { id, image, size } => {
                let mut r = plain(RowKind::Picture(push(ids, id), image, size), String::new());
                r.enabled = true;
                r
            }
        });
    }
    out
}

fn push<T>(ids: &mut Vec<T>, id: T) -> usize {
    ids.push(id);
    ids.len() - 1
}

fn plain(kind: RowKind, label: String) -> Row {
    Row {
        kind,
        label,
        mnemonic: None,
        icon: None,
        image: None,
        hint: String::new(),
        enabled: false,
        checked: false,
        danger: false,
        opens: None,
    }
}

#[cfg(test)]
pub(super) fn picture() -> Arc<Image> {
    Arc::new(Image::from_bytes(gpui::ImageFormat::Png, vec![1, 2, 3]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ampersands_mark_the_letter() {
        assert_eq!(parse_label("&Paste"), ("Paste".into(), Some('p')));
        assert_eq!(parse_label("Displa&y settings"), ("Display settings".into(), Some('y')));
        assert_eq!(parse_label("Tom && Jerry"), ("Tom & Jerry".into(), None));
        assert_eq!(parse_label("Plain"), ("Plain".into(), None));
        assert_eq!(parse_label("Trailing&"), ("Trailing".into(), None));
        assert_eq!(parse_label("&Über"), ("Über".into(), Some('ü')));
    }

    #[test]
    fn values_become_indices_in_order() {
        let entries = vec![
            Entry::submenu("&New", vec![Entry::item('f', "Folder"), Entry::item('t', "Text")]),
            Entry::separator(),
            Entry::item('p', "&Paste").enabled(false).hint("Ctrl+V"),
            Entry::heading("More"),
            Entry::note("Loading…"),
            Entry::picture('d', picture(), (100.0, 30.0)),
        ];
        let mut ids = Vec::new();
        let rows = flatten(entries, &mut ids, 0);
        assert_eq!(ids, ['f', 't', 'p', 'd']);
        assert_eq!(rows[0].submenu().unwrap()[1].kind, RowKind::Item(1));
        assert_eq!(rows[2].kind, RowKind::Item(2));
        assert_eq!(rows[2].hint, "Ctrl+V");
        assert!(!rows[2].enabled);
        assert!(!rows[1].selectable() && !rows[3].selectable() && !rows[4].selectable());
        assert!(rows[5].selectable() && rows[5].enabled);
        assert_eq!(rows[0].letter(), Some('n'));
    }

    #[test]
    fn a_submenu_filled_on_demand_carries_its_value() {
        let entries = vec![Entry::submenu("Send to", vec![Entry::note("Loading…")]).on_open('s'), Entry::item('x', "X")];
        let mut ids = Vec::new();
        let rows = flatten(entries, &mut ids, 0);
        assert_eq!(ids, ['s', 'x']);
        assert_eq!(rows[0].opens, Some(0));
        assert_eq!(rows[1].kind, RowKind::Item(1));
    }

    #[test]
    fn submenus_nest_to_the_limit_then_show_disabled() {
        fn nest(n: usize) -> Entry<usize> {
            if n == 0 {
                Entry::item(99, "leaf")
            } else {
                Entry::submenu(format!("level {n}"), vec![nest(n - 1)])
            }
        }
        let mut ids = Vec::new();
        let rows = flatten(vec![nest(MAX_LEVELS)], &mut ids, 0);
        let mut level: &[Row] = &rows;
        for _ in 0..MAX_LEVELS - 1 {
            assert!(level[0].enabled);
            level = level[0].submenu().unwrap();
        }
        // The last level's submenu row is there, but greyed and empty.
        assert!(!level[0].enabled);
        assert_eq!(level[0].submenu().map(<[Row]>::len), Some(0));
        assert!(ids.is_empty());
    }
}
