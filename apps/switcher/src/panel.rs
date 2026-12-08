//! Drawing the panel: shellman's glass, one tile per window with its title and icon under the
//! preview, and the selection as Glasshouse marks a chosen item (the accent wash inside the
//! accent hairline). Live previews are drawn by the compositor on top; under them nothing is
//! painted.

use crate::layout::{Layout, Rect};
use crate::switcher::Switcher;
use gpui::{
    div, img, px, AnyElement, Context, Image, InteractiveElement, IntoElement, ObjectFit, ParentElement, Rgba,
    SharedString, StatefulInteractiveElement, Styled, StyledImage,
};
use shellman_core::winlist::AppWindow;
use shellman_gpui::access::{self, Access, Item, Role};
use shellman_gpui::theme::{to_rgba, Palette};
use shellman_ui::glass::Style;
use shellman_ui::theme::glyph;
use std::sync::Arc;

/// The panel's corners, as every Glasshouse panel's.
pub const RADIUS: f32 = 12.0;
/// A tile's corners: a selectable item, as a row's.
const TILE_RADIUS: f32 = 9.0;
/// The icon plate in the preview's place, inside the tile.
const PLATE_RADIUS: f32 = 5.0;
const BIG_ICON: f32 = 48.0;
const SMALL_ICON: f32 = 18.0;
const TITLE_SIZE: f32 = 12.5;

pub struct View<'a> {
    pub windows: &'a [AppWindow],
    pub layout: &'a Layout,
    pub sel: usize,
    /// Which tiles have a live preview over them.
    pub live: &'a [bool],
    /// Each window's app icon, once loaded.
    pub icons: &'a [Option<Arc<Image>>],
    /// The glass is composed under the window; if not, the panel paints its own surface.
    pub composed: bool,
    pub style: Style,
    /// Logical pixels of the window per point of the layout: 1 unless the window library has
    /// not yet caught up with a move to a monitor of another scale.
    pub k: f32,
}

/// What a screen reader calls a window: its title, or a plain stand-in for an untitled one.
pub fn window_name(title: &str) -> String {
    let title = title.trim();
    if title.is_empty() { "Untitled window".to_owned() } else { title.to_owned() }
}

/// The panel's content; clicking a tile calls `Switcher::clicked`. Each tile is described to a
/// screen reader through `access`: the switcher never takes the keyboard (Alt+Tab is read by
/// its hook), so the selection is the tile's selected state.
pub fn draw(view: &View, p: &Palette, access: &mut Access, cx: &mut Context<Switcher>) -> AnyElement {
    let k = view.k;
    let mut panel = div().size_full().relative().font_family("Segoe UI").text_color(p.text);
    if !view.composed {
        // No glass under the window (high contrast, Remote Desktop): the surface itself, nearly
        // solid, with its rim.
        let (fill, rim) = shellman_ui::glass::content_fill(&view.style);
        panel = panel
            .bg(to_rgba(fill))
            .rounded(px(RADIUS * k))
            .border_1()
            .border_color(if p.high_contrast { p.border } else { to_rgba(rim) });
    }
    let tiles = view.windows.iter().zip(&view.layout.tiles).enumerate().map(|(i, (window, tile))| {
        let selected = i == view.sel;
        let outer = scaled(tile.outer, k);
        access.item(
            Item::new(access::id_of(("tile", window.hwnd)), ltwh(outer), Role::ListItem, window_name(&window.title))
                .selected(selected)
                .focused(selected),
        );
        let icon = view.icons.get(i).cloned().flatten();
        let live = view.live.get(i).copied().unwrap_or(false);
        let group: SharedString = format!("switcher-tile-{i}").into();
        // Content is placed from the tile's corner.
        let inner = |r: Rect| Rect { x: r.x * k - outer.x, y: r.y * k - outer.y, w: r.w * k, h: r.h * k };
        let mut el = div()
            .id(("tile", i))
            .group(group.clone())
            .absolute()
            .left(px(outer.x))
            .top(px(outer.y))
            .w(px(outer.w))
            .h(px(outer.h))
            .rounded(px(TILE_RADIUS))
            .on_click(cx.listener(move |this, _, _, cx| this.clicked(i, cx)));
        // The tile's outline: the accent hairline when chosen. High contrast has no fills: the
        // window colour, outlined 2 px in highlight, and a hovered tile 1 px in text colour.
        let mut ring = div().absolute().top_0().left_0().size_full().rounded(px(TILE_RADIUS));
        if selected {
            el = el.bg(p.accent_bg);
            ring = if p.high_contrast { ring.border_2() } else { ring.border_1() }.border_color(p.accent_border);
        } else {
            el = el.hover(|s| s.bg(p.row_hover));
            if p.high_contrast {
                let text = p.text;
                ring = ring.border_1().border_color(gpui::transparent_black()).group_hover(group, move |s| s.border_color(text));
            }
        }
        el = el.child(ring);
        if !live {
            // Minimized, or not previewable: the app's icon on a plate.
            let r = inner(tile.preview);
            let size = BIG_ICON.min(r.h * 0.6);
            let mut plate = div()
                .absolute()
                .left(px(r.x))
                .top(px(r.y))
                .w(px(r.w))
                .h(px(r.h))
                .rounded(px(PLATE_RADIUS))
                .bg(p.surface0)
                .flex()
                .items_center()
                .justify_center()
                .child(icon_el(icon.clone(), size, p.muted));
            if p.high_contrast {
                plate = plate.border_1().border_color(p.muted);
            }
            el = el.child(plate);
        }
        let label = inner(tile.label);
        el = el.child(
            div()
                .absolute()
                .left(px(label.x))
                .top(px(label.y))
                .w(px(label.w))
                .h(px(label.h))
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().flex_none().size(px(SMALL_ICON)).flex().items_center().justify_center().child(icon_el(icon, SMALL_ICON, p.muted)))
                .child(div().flex_1().min_w_0().text_size(px(TITLE_SIZE)).truncate().child(window.title.clone())),
        );
        el.into_any_element()
    });
    panel.children(tiles).into_any_element()
}

/// An app icon of `size` points, or a generic glyph while it loads.
fn icon_el(icon: Option<Arc<Image>>, size: f32, muted: Rgba) -> AnyElement {
    match icon {
        Some(image) => img(image).size(px(size)).object_fit(ObjectFit::Contain).into_any_element(),
        None => div()
            .font_family("Segoe Fluent Icons")
            .text_size(px(size * 0.6))
            .text_color(muted)
            .child(glyph::APP.to_string())
            .into_any_element(),
    }
}

fn scaled(r: Rect, k: f32) -> Rect {
    Rect { x: r.x * k, y: r.y * k, w: r.w * k, h: r.h * k }
}

fn ltwh(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.w, r.h]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_untitled_window_still_has_a_name() {
        assert_eq!(window_name("  "), "Untitled window");
        assert_eq!(window_name(" Notes "), "Notes");
    }
}
