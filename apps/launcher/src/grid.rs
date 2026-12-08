//! The app grid shown while the search box is empty: an optional "most used" row, then every
//! listed app alphabetically, in rows of icons with names beneath, under small section labels.
//!
//! `Grid` is only layout, hit-testing and arrow-key movement (no drawing), so it is
//! unit-tested; `show` draws just the rows in view.

use crate::fade::Fade;
use crate::icon::Look;
use gpui::{div, px, AnyElement, Image, IntoElement, ParentElement, Styled, Window};
use shellman_core::apps_index::App;
use shellman_gpui::access::{id_of, Access, Item, Role};
use shellman_gpui::icons::GpuiIcons;
use shellman_ui::theme::shape;
use std::collections::HashMap;
use std::sync::Arc;

pub const COLS: usize = 6;
const CELL_W: f32 = 112.0;
const HEADER_H: f32 = 34.0;
const ROW_H: f32 = 116.0;
const ICON: f32 = 64.0;
/// Room after the last row, so it can scroll clear of the fade.
const END_PAD: f32 = 16.0;
const LABEL_SIZE: f32 = 12.5;

/// A cell: row and column in the grid.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Pos {
    pub row: usize,
    pub col: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

enum Row {
    Header(&'static str),
    /// Indices into the app list.
    Items(Vec<usize>),
}

pub struct Grid {
    rows: Vec<Row>,
    /// Top of each row in logical pixels, and the total height.
    tops: Vec<f32>,
    height: f32,
}

impl Grid {
    /// Lay out `all` (indices of the apps to list, in order), with `top` (indices of the most
    /// used apps) in a row of their own above, when there are any.
    pub fn new(all: &[usize], top: &[usize]) -> Self {
        let mut rows = Vec::new();
        if !top.is_empty() {
            rows.push(Row::Header("Most used"));
            rows.push(Row::Items(top.to_vec()));
        }
        rows.push(Row::Header("All apps"));
        rows.extend(all.chunks(COLS).map(|c| Row::Items(c.to_vec())));
        let mut tops = Vec::with_capacity(rows.len());
        let mut y = 0.0;
        for row in &rows {
            tops.push(y);
            y += match row {
                Row::Header(_) => HEADER_H,
                Row::Items(_) => ROW_H,
            };
        }
        Self {
            rows,
            tops,
            height: y + END_PAD,
        }
    }

    /// The grid's full height in logical pixels.
    pub fn height(&self) -> f32 {
        self.height
    }

    /// The first app's cell, where the selection starts.
    pub fn first(&self) -> Pos {
        let row = self
            .rows
            .iter()
            .position(|r| matches!(r, Row::Items(_)))
            .unwrap_or(0);
        Pos { row, col: 0 }
    }

    /// The app (index into the list) in a cell.
    pub fn app_at(&self, pos: Pos) -> Option<usize> {
        match self.rows.get(pos.row)? {
            Row::Items(items) => items.get(pos.col).copied(),
            Row::Header(_) => None,
        }
    }

    fn items(&self, row: usize) -> Option<&Vec<usize>> {
        match self.rows.get(row)? {
            Row::Items(items) => Some(items),
            Row::Header(_) => None,
        }
    }

    /// The cell one arrow key away. Left and right wrap to the neighbouring row; up and down
    /// keep the column, or stop at the last icon of a shorter row. At an end, stays put.
    pub fn step(&self, pos: Pos, dir: Dir) -> Pos {
        let len = self.items(pos.row).map_or(0, Vec::len);
        match dir {
            Dir::Left if pos.col > 0 => Pos { col: pos.col - 1, ..pos },
            Dir::Left => match self.items_row(pos.row, false) {
                Some(row) => Pos { row, col: self.items(row).map_or(0, |i| i.len() - 1) },
                None => pos,
            },
            Dir::Right if pos.col + 1 < len => Pos { col: pos.col + 1, ..pos },
            Dir::Right => match self.items_row(pos.row, true) {
                Some(row) => Pos { row, col: 0 },
                None => pos,
            },
            Dir::Up | Dir::Down => match self.items_row(pos.row, dir == Dir::Down) {
                Some(row) => Pos {
                    row,
                    col: pos.col.min(self.items(row).map_or(0, |i| i.len() - 1)),
                },
                None => pos,
            },
        }
    }

    /// The nearest row of icons above or below `row`, skipping headers.
    fn items_row(&self, row: usize, down: bool) -> Option<usize> {
        if down {
            (row + 1..self.rows.len()).find(|&r| self.items(r).is_some())
        } else {
            (0..row).rev().find(|&r| self.items(r).is_some())
        }
    }
}

impl Grid {
    /// How wide a cell is, and where the first column starts, in a grid `width` wide.
    pub fn columns(width: f32) -> (f32, f32) {
        let cell_w = CELL_W.min(width / COLS as f32);
        (cell_w, (width - cell_w * COLS as f32) / 2.0)
    }

    fn row_height(&self, row: usize) -> f32 {
        match self.rows.get(row) {
            Some(Row::Header(_)) => HEADER_H,
            _ => ROW_H,
        }
    }

    /// A cell's box (`[left, top, width, height]`) in a grid `width` wide, from the grid's top.
    pub fn cell_rect(&self, pos: Pos, width: f32) -> [f32; 4] {
        let (cell_w, left) = Self::columns(width);
        let top = self.tops.get(pos.row).copied().unwrap_or(0.0);
        [left + pos.col as f32 * cell_w, top, cell_w, ROW_H]
    }

    /// The cell at `x, y` (from the grid's top-left) and its app, if there is one there.
    pub fn cell_at(&self, x: f32, y: f32, width: f32) -> Option<(Pos, usize)> {
        let row = self.tops.iter().rposition(|&t| t <= y)?;
        if y >= self.tops[row] + self.row_height(row) {
            return None;
        }
        let (cell_w, left) = Self::columns(width);
        if x < left || cell_w <= 0.0 {
            return None;
        }
        let pos = Pos { row, col: ((x - left) / cell_w) as usize };
        self.app_at(pos).map(|app| (pos, app))
    }
}

/// What one frame of the grid shows: where it is, how far it is scrolled, what is selected and
/// under the pointer, and the fade at its bottom edge.
pub struct View {
    /// The grid's top-left in the window, for the screen reader.
    pub origin: (f32, f32),
    pub width: f32,
    pub height: f32,
    pub scroll: f32,
    pub selected: Pos,
    pub hovered: Option<Pos>,
    pub fade: Fade,
}

/// Each app's name, wrapped to fit under its icon: measured once per name and cell width.
#[derive(Default)]
pub struct Labels {
    width: f32,
    lines: HashMap<usize, Vec<String>>,
}

impl Labels {
    pub fn clear(&mut self) {
        self.lines.clear();
    }
}

/// Draw the rows in view, and describe them to a screen reader.
#[allow(clippy::too_many_arguments)]
pub fn show(
    grid: &Grid,
    apps: &[App],
    view: &View,
    icons: &mut GpuiIcons,
    look: &Look,
    labels: &mut Labels,
    access: &mut Access,
    window: &mut Window,
) -> Vec<AnyElement> {
    let mut out = Vec::new();
    let (cell_w, left) = Grid::columns(view.width);
    if (labels.width - cell_w).abs() > 0.01 {
        labels.width = cell_w;
        labels.lines.clear();
    }
    let p = look.palette;
    let (ox, oy) = view.origin;
    for (r, row) in grid.rows.iter().enumerate() {
        let top = grid.tops[r] - view.scroll;
        let h = grid.row_height(r);
        if top + h < 0.0 || top > view.height {
            continue;
        }
        match row {
            Row::Header(title) => {
                let rect = [left + 10.0, top, view.width - 2.0 * left - 20.0, HEADER_H];
                let title = *title;
                view.fade.place(rect, &|| crate::section::label(title, HEADER_H, &p), &mut out);
                access.item(Item::new(id_of(("header", r)), [ox + rect[0], oy + rect[1], rect[2], rect[3]], Role::Label, title));
            }
            Row::Items(items) => {
                for (col, &index) in items.iter().enumerate() {
                    let Some(app) = apps.get(index) else { continue };
                    let pos = Pos { row: r, col };
                    let rect = [left + col as f32 * cell_w, top, cell_w, ROW_H];
                    let selected = pos == view.selected;
                    // The search field keeps the keyboard; arrows move the selection, which a
                    // screen reader sees as this tile's selected state.
                    access.item(
                        Item::new(id_of(("cell", r, col)), [ox + rect[0], oy + rect[1], rect[2], rect[3]], Role::ListItem, app.name.clone())
                            .selected(selected),
                    );
                    let lines = labels
                        .lines
                        .entry(index)
                        .or_insert_with(|| name_lines(window, &app.grid_label(), cell_w - 12.0))
                        .clone();
                    let image = crate::icon::image(app, icons, look);
                    let hovered = view.hovered == Some(pos);
                    let make = || cell(app, image.clone(), &lines, cell_w, selected, hovered, look);
                    view.fade.place(rect, &make, &mut out);
                }
            }
        }
    }
    out
}

/// The name as up to two lines that fit `width`.
fn name_lines(window: &Window, name: &str, width: f32) -> Vec<String> {
    let fits = |s: &str| crate::results::text_width(window, s, LABEL_SIZE) <= width;
    crate::label::wrap(name, 2, &fits)
}

/// One cell, filling its box.
fn cell(app: &App, image: Option<Arc<Image>>, lines: &[String], cell_w: f32, selected: bool, hovered: bool, look: &Look) -> AnyElement {
    let p = &look.palette;
    // The selected tile: the accent wash inside an accent hairline, ordinary text on it. High
    // contrast: a highlight outline around ordinary text for the selected tile, a text outline for
    // hover, never a fill.
    let mut tile = div().absolute().left(px(2.0)).top_0().w(px(cell_w - 4.0)).h(px(ROW_H)).rounded(px(shape::TILE));
    if p.high_contrast && selected {
        tile = tile.border_2().border_color(p.accent);
    } else if p.high_contrast && hovered {
        tile = tile.border_1().border_color(p.text);
    } else if selected {
        tile = tile.bg(p.accent_bg).border_1().border_color(p.accent_border);
    } else if hovered {
        tile = tile.bg(p.row_hover);
    }
    let icon_left = (cell_w - ICON) / 2.0;
    let icon = div()
        .absolute()
        .left(px(icon_left))
        .top(px(10.0))
        .w(px(ICON))
        .h(px(ICON))
        .child(crate::icon::element(app, image, ICON, look));
    let names = lines.iter().enumerate().map(|(i, line)| {
        div()
            .absolute()
            .left_0()
            .top(px(10.0 + ICON + 7.0 + i as f32 * 16.0))
            .w(px(cell_w))
            .flex()
            .justify_center()
            .whitespace_nowrap()
            .text_size(px(LABEL_SIZE))
            .line_height(px(16.0))
            .text_color(p.text)
            .child(line.clone())
    });
    div().size_full().relative().child(tile).child(icon).children(names).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(row: usize, col: usize) -> Pos {
        Pos { row, col }
    }

    /// Apps 0..n, all listed.
    fn all(n: usize) -> Vec<usize> {
        (0..n).collect()
    }

    #[test]
    fn layout_without_most_used() {
        let g = Grid::new(&all(15), &[]);
        // "All apps" header, then 15 apps in rows of 6: 6 + 6 + 3.
        assert_eq!(g.rows.len(), 4);
        assert_eq!(g.first(), p(1, 0));
        assert_eq!(g.app_at(p(3, 2)), Some(14));
        assert_eq!(g.app_at(p(3, 3)), None);
    }

    #[test]
    fn layout_with_most_used_has_two_headers() {
        let g = Grid::new(&all(10), &[4, 2]);
        // Header, most used, header, two rows of apps (6 + 4).
        assert_eq!(g.rows.len(), 5);
        assert_eq!(g.first(), p(1, 0));
        assert_eq!(g.app_at(p(1, 0)), Some(4));
        assert_eq!(g.app_at(p(3, 0)), Some(0));
        assert_eq!(g.height, 2.0 * HEADER_H + 3.0 * ROW_H + END_PAD);
    }

    #[test]
    fn arrows_move_in_two_dimensions() {
        let g = Grid::new(&all(15), &[]);
        assert_eq!(g.step(p(1, 3), Dir::Down), p(2, 3));
        assert_eq!(g.step(p(2, 3), Dir::Up), p(1, 3));
        assert_eq!(g.step(p(1, 0), Dir::Up), p(1, 0));
        assert_eq!(g.step(p(1, 3), Dir::Right), p(1, 4));
        assert_eq!(g.step(p(1, 3), Dir::Left), p(1, 2));
    }

    #[test]
    fn down_into_a_short_row_stops_at_its_last_icon() {
        let g = Grid::new(&all(15), &[]);
        assert_eq!(g.step(p(2, 5), Dir::Down), p(3, 2));
        assert_eq!(g.step(p(3, 2), Dir::Down), p(3, 2));
    }

    #[test]
    fn left_and_right_wrap_to_the_next_row() {
        let g = Grid::new(&all(15), &[]);
        assert_eq!(g.step(p(1, 5), Dir::Right), p(2, 0));
        assert_eq!(g.step(p(2, 0), Dir::Left), p(1, 5));
        assert_eq!(g.step(p(1, 0), Dir::Left), p(1, 0));
        assert_eq!(g.step(p(3, 2), Dir::Right), p(3, 2));
    }

    #[test]
    fn arrows_skip_headers() {
        let g = Grid::new(&all(10), &[4, 2]);
        // From the most-used row down lands on the first app row, past the "All apps" header.
        assert_eq!(g.step(p(1, 1), Dir::Down), p(3, 1));
        assert_eq!(g.step(p(3, 1), Dir::Up), p(1, 1));
        // Right at the end of the most-used row goes on to the first app row.
        assert_eq!(g.step(p(1, 1), Dir::Right), p(3, 0));
        assert_eq!(g.step(p(3, 0), Dir::Left), p(1, 1));
        assert_eq!(g.step(p(1, 1), Dir::Left), p(1, 0));
    }

    #[test]
    fn the_pointer_finds_its_cell() {
        let g = Grid::new(&all(15), &[]);
        let width = COLS as f32 * CELL_W + 40.0;
        let [x, y, w, h] = g.cell_rect(p(2, 3), width);
        assert_eq!(g.cell_at(x + w / 2.0, y + h / 2.0, width), Some((p(2, 3), 9)));
        // The header, the margin left of the first column, and past the last icon of a row.
        assert_eq!(g.cell_at(x, HEADER_H / 2.0, width), None);
        assert_eq!(g.cell_at(10.0, y + 1.0, width), None);
        let [x, y, ..] = g.cell_rect(p(3, 4), width);
        assert_eq!(g.cell_at(x + 1.0, y + 1.0, width), None);
        assert_eq!(g.cell_at(x, g.height() + 50.0, width), None);
    }

    #[test]
    fn six_columns_a_row() {
        assert_eq!(COLS, 6);
        let g = Grid::new(&all(7), &[]);
        assert_eq!(g.step(p(1, 5), Dir::Right), p(2, 0));
    }
}
