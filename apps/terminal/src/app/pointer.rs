//! The mouse over the grid: selecting (drag, double-click words, triple-click lines, Shift+click
//! extends, Alt+drag a block), copying and pasting with the right button, links (Ctrl+click),
//! the wheel, divider drag, and reports to programs that track the mouse (Shift takes it back).

use crate::geom::{Pos2, Rect, pos2};
use crate::keys::Mods;
use crate::mouse::{self, Action, Button, Modes};
use crate::select::{self, Kind};
use crate::snapshot::Hover;
use crate::splits::Axis;
use alacritty_terminal::index::Side;
use alacritty_terminal::term::TermMode;
use gpui::{
    ClipboardItem, Context, CursorStyle, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ScrollDelta, ScrollEvent,
};
use std::time::{Duration, Instant};

/// A button held down on the grid.
#[derive(Clone, Copy)]
struct Down {
    button: Button,
    /// The press went to the program, so moves and the release do too.
    reported: bool,
    /// The press started a selection that moves follow.
    selecting: bool,
}

#[derive(Default)]
pub struct Pointer {
    down: Option<Down>,
    /// The last left press: when, where, and how many clicks it made in a row.
    last_click: Option<(Instant, (usize, usize), u8)>,
    /// The cell of the last motion reported, so a report goes only when it changes.
    reported_cell: Option<(usize, usize)>,
    /// Wheel movement not yet a whole line, in lines.
    wheel: f32,
    /// The link under the pointer and where to open it.
    pub link: Option<String>,
    /// Floating tooltip label and top-left anchor for OSC 8 hyperlink hover.
    pub link_tip: Option<(String, Pos2)>,
    /// Latest pointer position in logical window points.
    pub last_pos: Option<Pos2>,
    /// Divider axis currently hovered/dragged.
    divider_hover: Option<Axis>,
    /// Where a drag last moved the selection's free end (cell and side), so a move within the
    /// same half cell neither takes the emulator's lock nor asks for a frame.
    dragged_to: Option<(usize, usize, Side)>,
    /// A right-click asked for the context menu here (logical window points); the view opens it.
    pub menu_at: Option<Pos2>,
}

impl Pointer {
    /// Forget a press (the tab changed under it).
    pub fn reset(&mut self) {
        self.down = None;
        self.reported_cell = None;
        self.link = None;
        self.link_tip = None;
        self.divider_hover = None;
        self.dragged_to = None;
        self.menu_at = None;
    }

    /// A button went down on the grid and has not come up yet.
    pub fn pressed(&self) -> bool {
        self.down.is_some()
    }

    pub fn is_selecting(&self) -> bool {
        matches!(self.down, Some(Down { selecting: true, .. }))
    }
}

/// Where a point falls on the grid: the cell (held inside it), which half of the cell, and how
/// far above (negative) or below (positive) the grid it is, in rows.
struct Spot {
    col: usize,
    row: usize,
    side: Side,
    beyond: i32,
}

#[inline]
fn to_pos2(p: gpui::Point<gpui::Pixels>) -> Pos2 {
    pos2(f32::from(p.x), f32::from(p.y))
}

#[inline]
fn to_mods(m: gpui::Modifiers) -> Mods {
    Mods {
        shift: m.shift,
        ctrl: m.control,
        alt: m.alt,
    }
}

impl super::TerminalApp {
    /// The cell under `pos` in the shown grid.
    fn spot(&self, ppp: f32, pos: Pos2) -> Spot {
        let m = self.metrics();
        let size = self.tabs.current().pane().session.size();
        let x = ((pos.x - self.grid.left()) * ppp).max(0.0);
        let y = (pos.y - self.grid.top()) * ppp;
        let cols = (size.cols as usize).max(1);
        let rows = (size.rows as i32).max(1);
        let col = ((x / m.cell_w as f32) as usize).min(cols - 1);
        let side = if x - (col as i32 * m.cell_w) as f32 >= m.cell_w as f32 / 2.0 {
            Side::Right
        } else {
            Side::Left
        };
        let r = (y / m.cell_h as f32).floor() as i32;
        let beyond = if r < 0 {
            r
        } else if r >= rows {
            r - rows + 1
        } else {
            0
        };
        Spot {
            col,
            row: r.clamp(0, rows - 1) as usize,
            side,
            beyond,
        }
    }

    pub(super) fn modes(&self) -> Modes {
        let s = &self.tabs.current().pane().session;
        let m = s.mode();
        Modes {
            x10: s.x10(),
            click: m.contains(TermMode::MOUSE_REPORT_CLICK),
            drag: m.contains(TermMode::MOUSE_DRAG),
            motion: m.contains(TermMode::MOUSE_MOTION),
            sgr: m.contains(TermMode::SGR_MOUSE),
            utf8: m.contains(TermMode::UTF8_MOUSE),
        }
    }

    fn send_report(&mut self, button: Button, action: Action, mods: Mods, spot: &Spot) {
        let modes = self.modes();
        if modes.wants(button, action, self.pointer.down.is_some()) {
            if let Some(bytes) = mouse::report(button, action, mods, spot.col, spot.row, &modes) {
                self.tabs.current().pane().session.report(&bytes);
            }
        }
    }

    pub(super) fn on_mouse_down(&mut self, event: &MouseDownEvent, ppp: f32) -> bool {
        if self.strip.menu_open || self.grid.width() <= 0.0 {
            return false;
        }
        let pos = to_pos2(event.position);
        self.pointer.last_pos = Some(pos);
        if self.find_rect.is_some_and(|r| r.contains(pos)) {
            return false;
        }

        // Split divider drag starts here if clicking a gap between panes.
        if event.button == MouseButton::Left {
            if let Some(d) = self
                .pane_layout
                .dividers
                .iter()
                .find(|d| d.gap.expand(2.0).contains(pos))
            {
                self.dragging = Some(d.path.clone());
                self.pointer.divider_hover = Some(d.axis);
                return true;
            }
        }

        // Click on another pane focuses it first.
        if self.placed.len() > 1 {
            if let Some(i) = self.placed.iter().position(|p| p.pane.contains(pos)) {
                if i != self.tabs.current().panes.focus() {
                    self.focus_pane(i);
                    self.grid = self.placed[i].grid;
                }
            }
        }

        let focus = self.tabs.current().panes.focus();
        let Some(placed) = self.placed.get(focus).copied() else {
            return false;
        };
        if !placed.pane.contains(pos) {
            return false;
        }

        let button = match event.button {
            MouseButton::Left => Button::Left,
            MouseButton::Right => Button::Right,
            MouseButton::Middle => Button::Middle,
            _ => return false,
        };
        let mods = to_mods(event.modifiers);
        let modes = self.modes();
        let spot = self.spot(ppp, pos);

        if modes.tracking() && !mods.shift {
            self.pointer.down = Some(Down {
                button,
                reported: true,
                selecting: false,
            });
            self.pointer.reported_cell = Some((spot.col, spot.row));
            self.send_report(button, Action::Press, mods, &spot);
            return true;
        }

        let session = &self.tabs.current().pane().session;
        match button {
            Button::Left => {
                if mods.ctrl {
                    if let Some(uri) = self.pointer.link.clone() {
                        crate::clip::open(&uri);
                        return true;
                    }
                }
                let cell = (spot.col, spot.row);
                let now = Instant::now();
                let count = match self.pointer.last_click {
                    Some((t, c, n)) if c == cell && now - t <= double_click_time() => n % 3 + 1,
                    _ => 1,
                };
                self.pointer.last_click = Some((now, cell, count));
                let extend = mods.shift && session.with_term(|t| t.selection.is_some());
                session.with_term_mut(|t| {
                    let p = select::point_at(t, spot.col, spot.row);
                    if extend {
                        select::extend(t, p, spot.side);
                    } else {
                        let kind = match count {
                            2 => Kind::Words,
                            3 => Kind::Lines,
                            _ if mods.alt => Kind::Block,
                            _ => Kind::Cells,
                        };
                        select::start(t, kind, p, spot.side);
                    }
                });
                self.pointer.down = Some(Down {
                    button,
                    reported: false,
                    selecting: true,
                });
                self.pointer.dragged_to = Some((spot.col, spot.row, spot.side));
                true
            }
            // The context menu opens when the button comes up, as Windows' own do, so the
            // release does not land on the menu and pick its first row.
            Button::Right => {
                self.pointer.down = Some(Down {
                    button,
                    reported: false,
                    selecting: false,
                });
                true
            }
            Button::Middle => false,
            _ => false,
        }
    }

    pub(super) fn on_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        ppp: f32,
        cx: &mut Context<super::TerminalView>,
    ) -> bool {
        let pos = to_pos2(event.position);
        self.pointer.last_pos = Some(pos);
        if event.button == MouseButton::Left && self.dragging.take().is_some() {
            return true;
        }
        let Some(down) = self.pointer.down else {
            return false;
        };
        let button = match event.button {
            MouseButton::Left => Button::Left,
            MouseButton::Right => Button::Right,
            MouseButton::Middle => Button::Middle,
            _ => return false,
        };
        if down.button != button {
            return false;
        }
        let mods = to_mods(event.modifiers);
        let spot = self.spot(ppp, pos);
        if down.reported {
            self.send_report(button, Action::Release, mods, &spot);
        } else if button == Button::Right {
            self.pointer.menu_at = Some(pos);
        } else if down.selecting {
            let s = &self.tabs.current().pane().session;
            if s.with_term(select::has) {
                if self.config.copy_on_select {
                    if let Some(text) = self.selected_text() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                }
            } else if s.with_term(|t| t.selection.is_some()) {
                s.with_term_mut(|t| t.selection = None);
            }
        }
        self.pointer.down = None;
        true
    }

    pub(super) fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        ppp: f32,
        room: Rect,
    ) -> bool {
        let pos = to_pos2(event.position);
        self.pointer.last_pos = Some(pos);
        if self.strip.menu_open || self.grid.width() <= 0.0 {
            return false;
        }

        if let Some(path) = self.dragging.clone() {
            if let Some(div) = self
                .pane_layout
                .dividers
                .iter()
                .find(|d| d.path == path)
                .cloned()
            {
                self.pointer.divider_hover = Some(div.axis);
                self.tabs.current_mut().panes.drag(&div, pos);
                self.pane_layout = self.tabs.current().panes.layout(room);
                return true;
            }
        }

        self.pointer.divider_hover = self
            .pane_layout
            .dividers
            .iter()
            .find(|d| d.gap.expand(2.0).contains(pos))
            .map(|d| d.axis);

        let mods = to_mods(event.modifiers);
        let modes = self.modes();
        let spot = self.spot(ppp, pos);
        // The selection moved: a frame is wanted now. Nothing else asks for one during a drag
        // (the cursor does not blink unless a program asks), so without this the selection
        // showed only when the button came up.
        let mut moved = false;

        match self.pointer.down {
            Some(Down {
                reported: true,
                button,
                ..
            }) => {
                if self.pointer.reported_cell != Some((spot.col, spot.row)) {
                    self.pointer.reported_cell = Some((spot.col, spot.row));
                    self.send_report(button, Action::Motion, mods, &spot);
                }
            }
            Some(Down { selecting: true, .. }) => {
                // Past the grid's top or bottom, the autoscroll moves the selection instead.
                let to = (spot.col, spot.row, spot.side);
                if spot.beyond == 0 && self.pointer.dragged_to != Some(to) {
                    self.pointer.dragged_to = Some(to);
                    self.tabs.current().pane().session.with_term_mut(|t| {
                        let p = select::point_at(t, spot.col, spot.row);
                        select::extend(t, p, spot.side);
                    });
                    moved = true;
                }
            }
            _ => {
                if modes.motion
                    && !mods.shift
                    && self.grid.contains(pos)
                    && self.pointer.reported_cell != Some((spot.col, spot.row))
                {
                    self.pointer.reported_cell = Some((spot.col, spot.row));
                    self.send_report(Button::None, Action::Motion, mods, &spot);
                }
            }
        }

        let hover = self.update_hover(pos, mods, ppp);
        hover || moved
    }

    pub(super) fn on_scroll_wheel(&mut self, event: &ScrollEvent, ppp: f32) -> bool {
        if self.strip.menu_open || self.grid.width() <= 0.0 {
            return false;
        }
        let pos = to_pos2(event.position);
        self.pointer.last_pos = Some(pos);
        if self.find_rect.is_some_and(|r| r.contains(pos)) {
            return false;
        }
        let focus = self.tabs.current().panes.focus();
        let Some(placed) = self.placed.get(focus) else {
            return false;
        };
        if !placed.pane.contains(pos) {
            return false;
        }

        let cell_h = (self.metrics().cell_h as f32 / ppp).max(1.0);
        let lines = match event.delta {
            ScrollDelta::Lines(delta) => delta.y * 3.0,
            ScrollDelta::Pixels(delta) => f32::from(delta.y) / cell_h,
        };
        if event.modifiers.control {
            self.pointer.wheel += lines / 3.0;
            let steps = self.pointer.wheel.trunc();
            self.pointer.wheel -= steps;
            if steps != 0.0 {
                self.zoom(Some(steps));
            }
            return true;
        }

        self.pointer.wheel += lines;
        let whole = self.pointer.wheel.trunc() as i32;
        self.pointer.wheel -= whole as f32;
        if whole == 0 {
            return false;
        }

        let modes = self.modes();
        let mods = to_mods(event.modifiers);
        let session = &self.tabs.current().pane().session;
        let mode = session.mode();
        if modes.tracking() && !mods.shift {
            let spot = self.spot(ppp, pos);
            let button = if whole > 0 {
                Button::WheelUp
            } else {
                Button::WheelDown
            };
            let notches = ((whole.unsigned_abs() as usize) + 2) / 3;
            if let Some(bytes) = mouse::report(button, Action::Press, mods, spot.col, spot.row, &modes)
            {
                session.report(&bytes.repeat(notches));
            }
        } else if mode.contains(TermMode::ALT_SCREEN)
            && mode.contains(TermMode::ALTERNATE_SCROLL)
            && !mods.shift
        {
            let key = if whole > 0 {
                crate::keys::Key::Up
            } else {
                crate::keys::Key::Down
            };
            let bytes =
                crate::keys::key_bytes(key, Mods::NONE, mode.contains(TermMode::APP_CURSOR))
                    .unwrap_or_default();
            session.report(&bytes.repeat(whole.unsigned_abs() as usize));
        } else {
            session.scroll(whole);
            self.pointer.dragged_to = None;
        }
        true
    }

    pub(super) fn tick_autoscroll(&mut self, ppp: f32) -> bool {
        if !self.pointer.is_selecting() {
            return false;
        }
        let Some(pos) = self.pointer.last_pos else {
            return false;
        };
        let spot = self.spot(ppp, pos);
        if spot.beyond == 0 {
            return false;
        }
        let lines = -spot.beyond.signum() * (spot.beyond.abs().min(10));
        // The view moved under the pointer, so its cell is another point of the text now.
        self.pointer.dragged_to = None;
        let s = &self.tabs.current().pane().session;
        s.with_term_mut(|t| {
            t.scroll_display(alacritty_terminal::grid::Scroll::Delta(lines));
            let p = select::point_at(t, spot.col, spot.row);
            select::extend(t, p, spot.side);
        });
        true
    }

    fn update_hover(&mut self, pos: Pos2, mods: Mods, ppp: f32) -> bool {
        let on_grid = self.grid.contains(pos) && !self.find_rect.is_some_and(|r| r.contains(pos));
        let mut hover = Hover::None;
        let mut link = None;
        let mut tip = None;
        if on_grid && self.pointer.down.is_none() {
            let spot = self.spot(ppp, pos);
            let session = &self.tabs.current().pane().session;
            let found = session.with_term(|t| {
                let p = select::point_at(t, spot.col, spot.row);
                if let Some((id, uri)) = select::hyperlink_at(t, p) {
                    return Some((Hover::Link(id), uri));
                }
                if mods.ctrl {
                    let (a, b, url) = select::url_at(t, p)?;
                    return Some((Hover::Span(a, b), url));
                }
                None
            });
            if let Some((h, uri)) = found {
                if matches!(h, Hover::Link(_)) {
                    let m = self.metrics();
                    let x = self.grid.left() + (spot.col as i32 * m.cell_w) as f32 / ppp;
                    let y = self.grid.top() + (spot.row as i32 * m.cell_h) as f32 / ppp;
                    tip = Some((crate::clip::describe(&uri), pos2(x, y)));
                }
                hover = h;
                link = Some(uri);
            }
        }

        let mut changed = self.pointer.link_tip != tip;
        self.pointer.link_tip = tip;
        if hover != self.view.hover {
            self.view.hover = hover;
            self.tabs.current().pane().session.mark_dirty();
            changed = true;
        }
        self.pointer.link = link;
        changed
    }

    pub(super) fn cursor_style(&self, ctrl: bool, shift: bool) -> CursorStyle {
        if let Some(axis) = self.pointer.divider_hover {
            return match axis {
                Axis::Across => CursorStyle::ResizeColumn,
                Axis::Down => CursorStyle::ResizeRow,
            };
        }
        let pos = self.pointer.last_pos;
        if ctrl && self.pointer.link.is_some() {
            CursorStyle::PointingHand
        } else if self.modes().tracking() && !shift {
            CursorStyle::Arrow
        } else if pos.is_some_and(|p| self.grid.contains(p)) {
            CursorStyle::IBeam
        } else {
            CursorStyle::Arrow
        }
    }
}

/// Windows' double-click time.
fn double_click_time() -> Duration {
    let ms = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() };
    Duration::from_millis(if (100..=5000).contains(&ms) {
        ms as u64
    } else {
        500
    })
}
