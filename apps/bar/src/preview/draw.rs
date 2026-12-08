//! Painting the preview panel: on the dock's glass, one tile per window with its title under the
//! picture, and a close button on the tile the pointer is over. The live pictures are drawn by the
//! compositor on top of the window, so the close button sits in the title row, beside them.

use super::layout::Layout;
use crate::geom::{pos2, Pos2, Rect, Vec2};
use crate::ui::paint::{image_px, mix, opaque, rgba, theme, with_alpha};
use crate::ui::widgets::contrast_outline;
use crate::ui::{islands, Isle, Sense, Ui};
use gpui::Image;
use shellman_core::winlist::AppWindow;
use shellman_gpui::access::Role;
use shellman_ui::theme::{glyph, shape};
use std::path::Path;
use std::sync::Arc;

/// Glasshouse's grid tile, for the hover wash.
const TILE_RADIUS: f32 = shape::TILE;
/// The icon plate in the picture's place: concentric with the tile, `layout::PAD` outside it.
const PLATE_RADIUS: f32 = TILE_RADIUS - super::layout::PAD;
const BIG_ICON: f32 = 48.0;
const SMALL_ICON: f32 = 18.0;

/// Loads an app's icon: None until it has arrived.
pub type Icons<'a> = &'a mut dyn FnMut(&Path) -> Option<Arc<Image>>;

pub struct View<'a> {
    pub windows: &'a [AppWindow],
    pub layout: &'a Layout,
    /// Which tiles have a live picture over them; the others show the app's icon on a plate.
    pub live: &'a [bool],
    /// Glass is composed under the window; if not, the panel paints its own surface.
    pub composed: bool,
    /// The layout's points to this window's points: the monitor's scale over the scale the window
    /// is drawn at, which differ for a frame or two after a move to a monitor of another scale.
    pub k: f32,
}

/// What was clicked.
pub enum Action {
    /// Bring this window forward.
    Show(isize),
    Close(isize),
}

/// What a screen reader calls a window's tile: its title, or "Untitled window" for one without
/// (never an unnamed item).
fn window_name(title: &str) -> String {
    let title = title.trim();
    if title.is_empty() { "Untitled window".to_owned() } else { title.to_owned() }
}

pub fn draw(ui: &mut Ui, view: &View, icons: Icons) -> Option<Action> {
    let at = |r: Rect| Rect::from_min_max(pos2(r.min.x * view.k, r.min.y * view.k), pos2(r.max.x * view.k, r.max.y * view.k));
    let mut action = None;
    let c = theme();
    let full = ui.max_rect();
    let style = super::style();
    // As the other bar windows paint theirs: high contrast, solid and Remote Desktop each get
    // their own fill and outline. Over composed glass the panel paints nothing under its tiles.
    if !view.composed {
        islands::paint_solid(ui, &[Isle::new(full, style.radius)], &style);
    }
    // Nearly opaque shades of the glass's own tint: Windows blends the window over its glass in
    // linear light, where a faint translucent white comes out far brighter than drawn.
    let base = opaque(rgba(style.tint));
    let shade = |t: f32, a: u8| with_alpha(mix(base, c.text, t), a);
    let (hover, plate, pressable) = (shade(0.10, 200), shade(0.07, 220), shade(0.2, 230));
    // High contrast: the icon plate is the window colour (outlined where it is painted).
    let plate = if c.high_contrast { c.bg } else { plate };
    let pointer = ui.pointer();
    for (i, (window, tile)) in view.windows.iter().zip(&view.layout.tiles).enumerate() {
        let outer = at(tile.outer);
        let over = pointer.is_some_and(|p| outer.contains(p));
        let resp = ui.interact(outer, ("preview tile", window.hwnd), Sense::Click);
        ui.speak(&resp, Role::Button, || window_name(&window.title));
        if over && !c.high_contrast {
            ui.fill(outer, TILE_RADIUS, hover);
        }
        contrast_outline(ui, outer, TILE_RADIUS, over);
        let icon = window.icon_source().and_then(|p| icons(&p));
        let picture = at(tile.preview);
        if !view.live.get(i).copied().unwrap_or(false) {
            // Minimized, or one the compositor won't show: the app's icon on a plate.
            ui.fill(picture, PLATE_RADIUS, plate);
            if c.high_contrast {
                ui.stroke(picture, PLATE_RADIUS, 1.0, c.muted);
            }
            paint_icon(ui, icon.clone(), picture.center(), BIG_ICON.min(picture.height() * 0.6));
        }
        let label = at(tile.label);
        paint_icon(ui, icon, pos2(label.left() + SMALL_ICON / 2.0, label.center().y), SMALL_ICON);
        let close = at(tile.close);
        let text = Rect::from_min_max(pos2(label.left() + SMALL_ICON + 6.0, label.top()), pos2(close.left() - 4.0, label.bottom()));
        ui.text_in(text, &window.title, crate::ui::Font::new(12.5), c.text, false);
        // Added after the tile, so it takes the clicks over its own area.
        let mut close_clicked = false;
        if over {
            let button = ui.interact(close, ("preview close", window.hwnd), Sense::Click);
            ui.speak(&button, Role::Button, || format!("Close {}", window_name(&window.title)));
            if button.hovered() {
                if c.high_contrast {
                    ui.circle_stroke(close.center(), close.width() / 2.0 - 0.5, 1.0, c.text);
                } else {
                    ui.circle(close.center(), close.width() / 2.0, pressable);
                }
            }
            ui.glyph(close.center(), glyph::CLOSE, 10.0, if button.hovered() { c.text } else { c.muted });
            close_clicked = button.clicked();
        }
        if close_clicked || resp.middle_clicked() {
            action = Some(Action::Close(window.hwnd));
        } else if resp.clicked() {
            action = Some(Action::Show(window.hwnd));
        }
    }
    action
}

/// An app icon of `size` points centred on `center`, or a generic glyph while it loads.
fn paint_icon(ui: &mut Ui, icon: Option<Arc<Image>>, center: Pos2, size: f32) {
    match icon {
        Some(image) => {
            let (w, h) = image_px(&image).map_or((1.0, 1.0), |(w, h)| (w.max(1) as f32, h.max(1) as f32));
            let scale = (size / w).min(size / h);
            ui.image(Rect::from_center_size(center, Vec2::new(w * scale, h * scale)), image, 0.0);
        }
        None => ui.glyph(center, glyph::APP, size * 0.6, theme().muted),
    }
}
