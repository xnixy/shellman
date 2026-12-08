//! Guesthouse GPUI shapes (app windows & controls) and Glasshouse Shell shapes (floating surfaces),
//! in points: one place for the corner radii and row heights every app and shell surface uses.

// ---- App Chrome (Guesthouse GPUI 573bee7) ----

/// A card or group box on a window sheet.
pub const CARD: f32 = 12.0;
/// An action button (Primary, Secondary, Danger).
pub const BUTTON: f32 = 7.0;
/// A text field, drop-down button, or search box.
pub const FIELD: f32 = 7.0;
/// A row in a sidebar.
pub const NAV_ROW: f32 = 9.0;
/// How tall a sidebar row is.
pub const NAV_ROW_H: f32 = 36.0;
/// A tab inside a segmented tab strip.
pub const TAB: f32 = 7.0;
/// The segmented container around tabs or segmented choices.
pub const TAB_CONTAINER: f32 = 8.0;
/// An in-app modal or dialog.
pub const MODAL: f32 = 14.0;
/// A tile in a grid (an app, a file).
pub const TILE: f32 = 10.0;
/// A small chip / badge / keycap.
pub const BADGE: f32 = 5.0;
/// A check box.
pub const CHECK: f32 = 6.0;

// ---- Shell Surfaces (Glasshouse shell.css 43120c2) ----

/// A primary floating shell panel (Control Centre, Launcher).
pub const SHELL_PANEL: f32 = 28.0;
/// Alt+Tab window switcher glass panel.
pub const SHELL_SWITCHER: f32 = 34.0;
/// The floating dock island.
pub const SHELL_DOCK: f32 = 26.0;
/// A shell popover, calendar panel, or notification banner.
pub const SHELL_POPOVER: f32 = 22.0;
/// An inner card inside a shell popover or panel.
pub const SHELL_CARD: f32 = 18.0;
/// A tile inside Alt+Tab or Task View.
pub const SHELL_TILE: f32 = 22.0;
/// A row in a shell popup menu.
pub const SHELL_MENU_ROW: f32 = 12.0;
/// A shell tooltip pill.
pub const SHELL_TOOLTIP: f32 = 999.0;

// ---- Compatibility aliases used by existing egui callers ----

/// Default island radius (`SHELL_CARD` / `POPOVER` tier for floating surfaces, `CARD` for sheet boxes).
pub const ISLAND: f32 = CARD;
/// A menu, list of choices, or flyout popover.
pub const POPOVER: f32 = SHELL_POPOVER;
/// A dialog over a window.
pub const DIALOG: f32 = MODAL;
/// A row in a menu or popover.
pub const MENU_ROW: f32 = SHELL_MENU_ROW;
/// A tooltip.
pub const TOOLTIP: f32 = SHELL_TOOLTIP;

/// `r` as egui's whole-point corner radius.
pub fn corner(r: f32) -> egui::CornerRadius {
    egui::CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

/// As round as `rect` allows: a pill.
pub fn pill(rect: egui::Rect) -> egui::CornerRadius {
    corner(rect.height().min(rect.width()) / 2.0)
}
