//! The ranked result list shown while typing: icon and name per row, the selected row (the top
//! hit at first) marked with the accent wash and an "Enter" hint. In the search, apps first, then
//! files and folders, and a "Run" row last; in run mode, the line, then what it can be completed
//! to (the history, the paths), and why it would not run when it did not.

use crate::fade::Fade;
use crate::icon::Look;
use gpui::{
    div, px, AnyElement, HighlightStyle, Image, IntoElement, ParentElement, Rgba, SharedString,
    Styled, StyledText, TextRun, Window,
};
use crate::files;
use crate::run::{Kind, Row};
use shellman_core::apps_index::App;
use shellman_gpui::access::{id_of, Access, Item as AccessItem, Role};
use shellman_gpui::icons::GpuiIcons;
use shellman_ui::theme::{glyph, shape};
use std::path::Path;
use std::sync::Arc;

/// The launcher's text font.
pub const FONT: &str = "Segoe UI";
/// A row's height; the results island is as tall as its rows.
pub const ROW_H: f32 = 58.0;
const ICON: f32 = 32.0;
const NAME_SIZE: f32 = 15.0;

/// One result row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Item {
    /// An app, by index into the list.
    App(usize),
    /// A file or folder, by index into the file results.
    File(usize),
    /// Run what was typed.
    Run,
    /// A run-mode row, by index into those rows.
    Line(usize),
}

/// The rows for a ranked list of app indices and `files` file results, then "Run" always last,
/// so it is there both when nothing matches and as a deliberate choice when something does.
pub fn items(ranked: impl Iterator<Item = usize>, files: usize, query_is_empty: bool) -> Vec<Item> {
    let mut items: Vec<Item> = ranked.map(Item::App).chain((0..files).map(Item::File)).collect();
    if !query_is_empty {
        items.push(Item::Run);
    }
    items
}

/// What the rows are made from.
pub struct Sources<'a> {
    pub apps: &'a [App],
    pub files: &'a [files::Hit],
    pub lines: &'a [Row],
    /// Why the line did not run, shown under it.
    pub error: Option<&'a str>,
    /// The user's folder, shown as `~` in a file's place.
    pub home: &'a Path,
}

/// What one frame of the list shows: where it is, how far it is scrolled, what is selected and
/// under the pointer, and whether Ctrl and Shift are held (Enter then runs as administrator).
pub struct View<'a> {
    /// The list's top-left in the window, for the screen reader.
    pub origin: (f32, f32),
    pub width: f32,
    pub height: f32,
    pub scroll: f32,
    pub query: &'a str,
    pub selected: usize,
    pub hovered: Option<usize>,
    pub admin: bool,
    pub fade: Fade,
}

/// The row at `y` (from the list's top) of a list of `len` rows.
pub fn row_at(y: f32, len: usize) -> Option<usize> {
    (y >= 0.0).then(|| (y / ROW_H) as usize).filter(|&i| i < len)
}

/// The list's full height: its rows, and a little room at the end so the last row can scroll
/// clear of the fade.
pub fn height(len: usize) -> f32 {
    ROW_H * len as f32 + 16.0
}

/// Draw the rows in view, and describe them to a screen reader.
pub fn show(
    items: &[Item],
    src: &Sources<'_>,
    view: &View<'_>,
    icons: &mut GpuiIcons,
    look: &Look,
    access: &mut Access,
) -> Vec<AnyElement> {
    let mut out = Vec::new();
    let first = (view.scroll / ROW_H).floor().max(0.0) as usize;
    let last = (((view.scroll + view.height) / ROW_H).ceil().max(0.0) as usize).min(items.len());
    let (ox, oy) = view.origin;
    for (i, &item) in items.iter().enumerate().take(last).skip(first) {
        let rect = [0.0, i as f32 * ROW_H - view.scroll, view.width, ROW_H];
        let selected = i == view.selected;
        // The search field keeps the keyboard; arrows move the selection, which a screen reader
        // sees as this row's selected state.
        access.item(
            AccessItem::new(id_of(("result", i)), [ox + rect[0], oy + rect[1], rect[2], rect[3]], Role::ListItem, spoken(item, src, view.query))
                .selected(selected),
        );
        let image = match item {
            Item::App(index) => src.apps.get(index).and_then(|a| crate::icon::image(a, icons, look)),
            Item::File(index) => src.files.get(index).and_then(|f| icons.get(&f.path, true)),
            Item::Run | Item::Line(_) => None,
        };
        let hovered = view.hovered == Some(i);
        let make = || row(item, src, image.clone(), view, selected, hovered, look);
        view.fade.place(rect, &make, &mut out);
    }
    out
}

/// One row, filling its box.
fn row(
    item: Item,
    src: &Sources<'_>,
    image: Option<Arc<Image>>,
    view: &View<'_>,
    selected: bool,
    hovered: bool,
    look: &Look,
) -> AnyElement {
    let p = &look.palette;
    let width = view.width;
    let row_h = ROW_H - 4.0;
    // The selected row: the accent wash inside an accent hairline, ordinary text on it. High
    // contrast: a highlight outline around ordinary text, and a text outline for hover.
    let ink = p.text;
    let mut back = div().absolute().left_0().top(px(2.0)).w(px(width)).h(px(row_h)).rounded(px(shape::NAV_ROW));
    if p.high_contrast && selected {
        back = back.border_2().border_color(p.accent);
    } else if p.high_contrast && hovered {
        back = back.border_1().border_color(p.text);
    } else if selected {
        back = back.bg(p.accent_bg).border_1().border_color(p.accent_border);
    } else if hovered {
        back = back.bg(p.row_hover);
    }
    let centre = ROW_H / 2.0;
    let icon_box = div().absolute().left(px(14.0)).top(px(centre - ICON / 2.0)).w(px(ICON)).h(px(ICON));
    // The hint takes room at the right of the selected row.
    let hint_w = match (selected, view.admin) {
        (false, _) => 0.0,
        (true, false) => 54.0,
        (true, true) => 150.0,
    };
    let name_x = 14.0 + ICON + 14.0;
    let name_w = (width - 14.0 - hint_w - name_x).max(1.0);
    // The line under the name, and whether it says what went wrong.
    let (icon, title, kind, wrong): (AnyElement, StyledText, String, bool) = match item {
        Item::App(index) => {
            let Some(app) = src.apps.get(index) else { return div().into_any_element() };
            (
                crate::icon::element(app, image, ICON, look),
                name(&app.name, app.alias().as_deref(), Some(view.query), ink, p.high_contrast),
                kind_of(app).to_owned(),
                false,
            )
        }
        Item::File(index) => {
            let Some(f) = src.files.get(index) else { return div().into_any_element() };
            (
                crate::icon::file_element(image, f.folder, ICON, look),
                name(&f.name, None, Some(view.query), ink, p.high_contrast),
                file_line(f, src.home),
                false,
            )
        }
        Item::Run => (
            crate::icon::glyph_plate(ICON, glyph::OPEN_EXTERNAL, p),
            name(&format!("Run \"{}\"", view.query.trim()), None, None, ink, p.high_contrast),
            "Run this command".to_owned(),
            false,
        ),
        Item::Line(index) => {
            let Some(line) = src.lines.get(index) else { return div().into_any_element() };
            let error = src.error.filter(|_| line.kind == Kind::Typed);
            (
                crate::icon::glyph_plate(ICON, if error.is_some() { WARNING } else { line_glyph(line.kind) }, p),
                name(&line.text, None, None, ink, p.high_contrast),
                error.map_or_else(|| line_kind(line.kind).to_owned(), str::to_owned),
                error.is_some(),
            )
        }
    };
    // The name sits a little above the middle, with what kind of thing it is beneath.
    let title = div()
        .absolute()
        .left(px(name_x))
        .top(px(centre - 8.0 - 11.0))
        .w(px(name_w))
        .h(px(22.0))
        .flex()
        .items_center()
        .text_size(px(NAME_SIZE))
        .line_height(px(22.0))
        .text_color(ink)
        .child(div().w_full().truncate().child(title));
    let sub = div()
        .absolute()
        .left(px(name_x))
        .top(px(centre + 9.0 - 8.0))
        .w(px(name_w))
        .h(px(16.0))
        .flex()
        .items_center()
        .text_size(px(11.5))
        .line_height(px(16.0))
        .text_color(if wrong { p.danger_text } else { p.muted })
        .child(div().truncate().child(kind));
    let mut el = div().size_full().relative().child(back).child(icon_box.child(icon)).child(title).child(sub);
    if selected {
        el = el.child(hint(width, view.admin, ink, p.high_contrast));
    }
    el.into_any_element()
}

/// A name; letters the query matched stand out against the rest.
fn name(text: &str, alias: Option<&str>, query: Option<&str>, ink: Rgba, high_contrast: bool) -> StyledText {
    let marks = query.map(|q| crate::rank::matched_with_alias(text, alias, q)).unwrap_or_default();
    // High contrast has no faded text colour: the matched letters are not set apart there.
    let any = marks.contains(&true) && !high_contrast;
    let styled = StyledText::new(text.to_owned());
    if !any {
        return styled;
    }
    let faded = Rgba { a: ink.a * 0.72, ..ink };
    let mut highlights = Vec::new();
    for (i, (at, ch)) in text.char_indices().enumerate() {
        let on = marks.get(i).copied().unwrap_or(false);
        let color = if on { ink } else { faded };
        highlights.push((at..at + ch.len_utf8(), HighlightStyle { color: Some(color.into()), ..Default::default() }));
    }
    styled.with_highlights(highlights)
}

/// What kind of thing an app is, the line under its name.
fn kind_of(app: &App) -> &'static str {
    if app.own {
        "shellman"
    } else if app.windows_twin {
        "Windows"
    } else {
        "App"
    }
}

/// The "Warning" glyph, for a line that did not run.
const WARNING: char = '\u{E7BA}';
/// The "History" glyph, for a command run before.
const HISTORY: char = '\u{E81C}';

fn line_glyph(kind: Kind) -> char {
    match kind {
        Kind::Typed => glyph::APP,
        Kind::History => HISTORY,
        Kind::Folder => glyph::FOLDER,
        Kind::File => glyph::FILE,
    }
}

fn line_kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Typed => "Run this command",
        Kind::History => "Run before",
        Kind::Folder => "Folder",
        Kind::File => "File",
    }
}

/// The line under a file's name: what it is, and where.
fn file_line(f: &files::Hit, home: &Path) -> String {
    let what = if f.folder { "Folder" } else { "File" };
    format!("{what} in {}", files::place(&f.path, home))
}

/// What a screen reader reads for a row: the name and the line under it.
pub fn spoken(item: Item, src: &Sources<'_>, query: &str) -> String {
    match item {
        Item::App(index) => src.apps.get(index).map_or_else(String::new, |a| format!("{}, {}", a.name, kind_of(a))),
        Item::File(index) => src.files.get(index).map_or_else(String::new, |f| format!("{}, {}", f.name, file_line(f, src.home))),
        Item::Run => run_name(query),
        Item::Line(index) => src.lines.get(index).map_or_else(String::new, |l| {
            let under = src.error.filter(|_| l.kind == Kind::Typed).unwrap_or(line_kind(l.kind));
            format!("{}, {under}", l.text)
        }),
    }
}

fn run_name(query: &str) -> String {
    format!("Run \"{}\", run this command", query.trim())
}

/// "Enter", at the right end of the selected row: what the key will do. With Ctrl and Shift
/// held it says what Enter does then.
fn hint(width: f32, admin: bool, ink: Rgba, high_contrast: bool) -> gpui::Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .w(px(width - 16.0))
        .h(px(ROW_H))
        .flex()
        .items_center()
        .justify_end()
        .text_size(px(12.0))
        .text_color(if high_contrast { ink } else { Rgba { a: ink.a * 0.85, ..ink } })
        .whitespace_nowrap()
        .child(if admin { "Run as administrator" } else { "Enter" })
}

/// How wide `text` is at `size` in the launcher's font.
pub fn text_width(window: &Window, text: &str, size: f32) -> f32 {
    let run = TextRun {
        len: text.len(),
        font: gpui::font(FONT),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(SharedString::from(text.to_owned()), px(size), &[run], None);
    f32::from(line.width)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none<'a>() -> Sources<'a> {
        Sources { apps: &[], files: &[], lines: &[], error: None, home: Path::new(r"C:\Users\x") }
    }

    #[test]
    fn the_run_row_says_what_it_runs() {
        assert_eq!(spoken(Item::Run, &none(), "  notepad "), "Run \"notepad\", run this command");
        // An index past the list (a stale frame) reads as nothing rather than panicking.
        assert_eq!(spoken(Item::App(3), &none(), ""), "");
        assert_eq!(spoken(Item::File(0), &none(), ""), "");
    }

    #[test]
    fn run_row_is_always_last() {
        assert_eq!(items([3, 1].into_iter(), 2, false), [Item::App(3), Item::App(1), Item::File(0), Item::File(1), Item::Run]);
        assert_eq!(items(std::iter::empty(), 0, false), [Item::Run]);
        assert!(items(std::iter::empty(), 0, true).is_empty());
    }

    #[test]
    fn files_and_lines_say_what_and_where() {
        let hit = files::Hit {
            path: r"C:\Users\x\Documents\plan.md".into(),
            name: "plan.md".into(),
            folder: false,
            score: 1000,
            recent: false,
            modified: 0,
        };
        let lines = [Row { text: "frob".into(), kind: Kind::Typed }, Row { text: "cmd".into(), kind: Kind::History }];
        let src = Sources { files: std::slice::from_ref(&hit), lines: &lines, error: Some("Nothing called frob."), ..none() };
        assert_eq!(spoken(Item::File(0), &src, ""), r"plan.md, File in ~\Documents");
        assert_eq!(spoken(Item::Line(0), &src, ""), "frob, Nothing called frob.");
        assert_eq!(spoken(Item::Line(1), &src, ""), "cmd, Run before");
    }
}
