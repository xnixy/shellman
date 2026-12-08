//! Drawing the tray icons in the top bar's right island, right to left from where the status
//! icons begin.

use super::{click::anchor_of, Click, TrayIcon};
use crate::geom::{pos2, Rect, Vec2};
use crate::topbar::highlight;
use crate::ui::{Sense, Ui};
use shellman_gpui::access::Role;

/// Icons sit on this pitch; each has a round highlight of the same size on hover.
const PITCH: f32 = 30.0;
const ICON: f32 = 16.0;
const RADIUS: f32 = 15.0;

/// The top bar window drawing the tray: its monitor, and its client origin in physical pixels
/// (None before the window exists, when nothing can be reported yet).
pub struct Place<'a> {
    pub device: &'a str,
    pub primary: bool,
    pub origin: Option<(i32, i32)>,
}

/// Draw `icons` ending at `right`; returns where they begin.
pub fn draw(ui: &mut Ui, icons: &[TrayIcon], bar: Rect, right: f32, at: &Place) -> f32 {
    let mut x = right;
    for icon in icons.iter().rev() {
        x -= PITCH;
        let cell = Rect::from_center_size(pos2(x + PITCH / 2.0, bar.center().y), Vec2::splat(PITCH));
        let resp = ui.interact(cell, ("tray", icon.hwnd, icon.uid), Sense::Click);
        ui.speak(&resp, Role::Button, || spoken(&icon.tip));
        highlight(ui, cell, &resp, RADIUS);
        let rect = at.origin.map(|o| phys_rect(o, cell, ui.scale()));
        if let Some(rect) = rect {
            super::set_rect(icon.hwnd, icon.uid, at.device, at.primary, rect);
        }
        if let Some(image) = &icon.image {
            ui.image(Rect::from_center_size(cell.center(), Vec2::splat(ICON)), image.clone(), 0.0);
        }
        if !icon.tip.is_empty() {
            ui.tooltip(&resp, icon.tip.clone());
        }
        let click = if resp.double_clicked() {
            Some(Click::Double)
        } else if resp.clicked() {
            Some(Click::Left)
        } else if resp.secondary_clicked() {
            Some(Click::Right)
        } else {
            None
        };
        if resp.hovered() || click.is_some() {
            super::touch(icon.hwnd, icon.uid, at.device);
        }
        if let Some(click) = click {
            icon.click(click, rect.map(anchor_of));
        }
    }
    x
}

/// What a screen reader calls a tray icon: its tooltip's lines joined into one, or a plain
/// "Notification icon" for one that gives no tooltip (never nothing: an unnamed button).
pub fn spoken(tip: &str) -> String {
    let lines: Vec<&str> = tip.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if lines.is_empty() {
        "Notification icon".to_owned()
    } else {
        lines.join(", ")
    }
}

/// `cell` (points, in the window) as left, top, right, bottom in physical screen pixels, given
/// the window's client origin in physical pixels and its own scale. Each monitor's window has its
/// own scale (150%, 300%), so this is never done with another window's.
fn phys_rect(origin: (i32, i32), cell: Rect, ppp: f32) -> [i32; 4] {
    let px = |v: f32| (v * ppp).round() as i32;
    [origin.0 + px(cell.min.x), origin.1 + px(cell.min.y), origin.0 + px(cell.max.x), origin.1 + px(cell.max.y)]
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tray_icon_is_never_unnamed() {
        assert_eq!(spoken(""), "Notification icon");
        assert_eq!(spoken("  \n "), "Notification icon");
        assert_eq!(spoken("Volume"), "Volume");
        assert_eq!(spoken("Backup\r\n  3 files left\n"), "Backup, 3 files left");
    }

    #[test]
    fn rects_are_physical_per_window_scale() {
        let cell = |x: f32| Rect::from_min_size(pos2(x, 3.0), Vec2::splat(26.0));
        // 4K at 150%, primary: a 2560 pt wide window at 0.
        assert_eq!(phys_rect((0, 0), cell(2000.0), 1.5), [3000, 5, 3039, 44]);
        // 4K at 150%, left of the primary.
        assert_eq!(phys_rect((-3840, 0), cell(2000.0), 1.5), [-840, 5, -801, 44]);
        // 4K at 300%, below and right: 26 pt is 78 px.
        assert_eq!(phys_rect((3746, 2160), cell(1000.0), 3.0), [6746, 2169, 6824, 2247]);
    }
}
