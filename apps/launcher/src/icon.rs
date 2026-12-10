//! An app's icon from the shell, or a lettered plate until the shell's image arrives.
//!
//! The shell is asked for a 256 px image (see `GpuiIcons`), already cropped to what is drawn. A
//! real big icon is fitted into the box. A small old icon (the shell pads those to the size asked
//! for) is drawn at its own pixel size, centred on a soft plate, rather than blown up.

use gpui::{div, img, px, AnyElement, Image, IntoElement, ParentElement, Rgba, Styled};
use shellman_core::apps_index::App;
use shellman_gpui::icons::GpuiIcons;
use shellman_gpui::Palette;
use std::path::Path;
use std::sync::Arc;

/// Icons whose longest side is under this many pixels count as small ones.
const SMALL_PX: f32 = 48.0;

/// What one icon needs from the window: its colours, its scale and the accent shellman's own
/// icons are drawn in.
pub struct Look {
    pub palette: Palette,
    pub scale: f32,
    pub accent: [u8; 3],
}

impl Look {
    pub fn new(palette: Palette, scale: f32, accent: [u8; 3]) -> Self {
        Self { palette, scale, accent }
    }
}

/// The faint fill of a plate or a key cap: Glasshouse's field wash as it shows over the glass, so
/// it suits light and dark and shows glass through (the window colour in high contrast).
pub fn soft(p: &Palette) -> Rgba {
    if p.high_contrast {
        p.bg
    } else {
        p.row_hover
    }
}

/// A faint rounded plate `size` across, filling its box.
fn plate(size: f32, p: &Palette) -> gpui::Div {
    div()
        .size_full()
        .rounded(px(size * 0.22))
        .bg(soft(p))
        .flex()
        .items_center()
        .justify_center()
}

/// The plate with a glyph on it (the "Run" row's icon).
pub fn glyph_plate(size: f32, glyph: char, p: &Palette) -> AnyElement {
    plate(size, p)
        .font_family("Segoe Fluent Icons")
        .text_size(px(16.0))
        .text_color(p.accent_text)
        .child(glyph.to_string())
        .into_any_element()
}

/// The app's image, asked for (and kept) in `icons`. None while it is on its way (the cache wakes
/// the window when it arrives), or when there is none.
pub fn image(app: &App, icons: &mut GpuiIcons, look: &Look) -> Option<Arc<Image>> {
    if app.own {
        // shellman's own apps: the icon pack's tile, else the app's icon in the accent.
        icons.get_exe(Path::new(&app.id), true, look.accent)
    } else {
        let path = app.shell_path();
        icons.get_app(Some(Path::new(&path)), &app.id, &app.name, true, look.accent)
    }
}

/// The app's icon, `size` across, filling its box; `image` from [`image`].
pub fn element(app: &App, image: Option<Arc<Image>>, size: f32, look: &Look) -> AnyElement {
    let p = &look.palette;
    let Some(image) = image else {
        return placeholder(app, size, p);
    };
    let Some((w, h)) = png_size(image.bytes()) else {
        return img(image).size_full().into_any_element();
    };
    let (w, h) = (w as f32, h as f32);
    let longest = w.max(h).max(1.0);
    let scale = look.scale.max(0.5);
    let small = longest < SMALL_PX;
    let k = if small {
        // Whole-number scale up to a little over half the plate, so it stays sharp.
        (size * 0.62 * scale / longest).floor().max(1.0) / scale
    } else {
        size / longest
    };
    let picture = img(image).w(px(w * k)).h(px(h * k));
    if small {
        plate(size, p).child(picture).into_any_element()
    } else {
        div().size_full().flex().items_center().justify_center().child(picture).into_any_element()
    }
}

/// A file's or folder's icon from the shell (`image`), fitted into a box `size` across; a plate
/// with the file or folder glyph until it comes.
pub fn file_element(image: Option<Arc<Image>>, folder: bool, size: f32, look: &Look) -> AnyElement {
    let Some(image) = image else {
        let g = if folder { shellman_ui::theme::glyph::FOLDER } else { shellman_ui::theme::glyph::FILE };
        return glyph_plate(size, g, &look.palette);
    };
    let (w, h) = png_size(image.bytes()).map_or((size, size), |(w, h)| (w as f32, h as f32));
    let k = size / w.max(h).max(1.0);
    div().size_full().flex().items_center().justify_center().child(img(image).w(px(w * k)).h(px(h * k))).into_any_element()
}

/// The plate with the app's first letter, while the shell's image is on its way.
fn placeholder(app: &App, size: f32, p: &Palette) -> AnyElement {
    let letter = app.name.chars().next().unwrap_or('?').to_uppercase().to_string();
    plate(size, p).text_size(px(size * 0.42)).text_color(p.muted).child(letter).into_any_element()
}

/// A PNG's width and height, from its header.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let word = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    Some((word(16), word(20)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_png_header() {
        let rgba = vec![0u8; 32 * 20 * 4];
        let image = shellman_gpui::icons::image_from_rgba(32, 20, &rgba).unwrap();
        assert_eq!(png_size(image.bytes()), Some((32, 20)));
        assert_eq!(png_size(b"not a png at all, not at all"), None);
    }
}
