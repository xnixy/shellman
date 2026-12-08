//! Pieces of a file row: its icon. (Its right-click menu is in `menu`.)

use gpui::{div, img, px, AnyElement, Image, IntoElement, ParentElement, Rgba, Styled};
use shellman_core::fsops::Entry;
use shellman_gpui::Palette;
use shellman_ui::theme::glyph;
use std::path::Path;
use std::sync::Arc;

fn mix_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// A glyph and color for a file, by its type.
pub(super) fn file_icon(e: &Entry, p: &Palette) -> (char, Rgba) {
    if e.is_dir {
        return (glyph::FOLDER_FILL, p.accent_text);
    }
    let ext = Path::new(&e.name)
        .extension()
        .map(|x| x.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let (g, rgb): (char, [u8; 3]) = match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "heic" | "ico" | "tif"
        | "tiff" | "avif" => (glyph::IMAGE, [214, 92, 168]),
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" => (glyph::VIDEO, [226, 96, 72]),
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" => (glyph::AUDIO, [222, 160, 40]),
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" | "zst" | "cab" | "iso" => {
            (glyph::ARCHIVE, [184, 132, 76])
        }
        "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "c" | "h" | "cpp" | "hpp" | "cs" | "go"
        | "java" | "kt" | "swift" | "rb" | "php" | "sh" | "ps1" | "bat" | "cmd" | "json"
        | "toml" | "yaml" | "yml" | "xml" | "html" | "css" | "scss" | "lua" | "sql" | "lock" => {
            (glyph::CODE, [56, 170, 160])
        }
        "pdf" => (glyph::DOC, [220, 72, 72]),
        "doc" | "docx" | "txt" | "md" | "rtf" | "odt" | "log" | "ini" | "cfg" => {
            (glyph::DOC, [72, 132, 220])
        }
        "xls" | "xlsx" | "csv" | "ods" => (glyph::DOC, [40, 160, 96]),
        "ppt" | "pptx" | "odp" => (glyph::DOC, [222, 112, 48]),
        "exe" | "msi" | "appx" | "msix" | "dll" => (glyph::APP, [120, 128, 220]),
        _ => return (glyph::FILE, p.muted),
    };
    let col = Rgba {
        r: rgb[0] as f32 / 255.0,
        g: rgb[1] as f32 / 255.0,
        b: rgb[2] as f32 / 255.0,
        a: 1.0,
    };
    let col = if p.is_light {
        mix_rgba(col, Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }, 0.12)
    } else {
        mix_rgba(col, Rgba { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, 0.15)
    };
    (g, col)
}

/// The icon of a list row in a 20px slot: folder glyph, cropped photo, fitted program icon, or
/// coloured file glyph.
pub(super) fn list_icon(
    e: &Entry,
    thumb: Option<Arc<Image>>,
    p: &Palette,
    cut: bool,
) -> AnyElement {
    let opacity = if cut { 0.45 } else { 1.0 };
    if e.is_dir {
        return div()
            .w(px(20.0))
            .h(px(20.0))
            .flex()
            .items_center()
            .justify_center()
            .opacity(opacity)
            .font_family("Segoe Fluent Icons")
            .text_size(px(16.0))
            .text_color(p.accent_text)
            .child(glyph::FOLDER_FILL.to_string())
            .into_any_element();
    }
    if let Some(image) = thumb {
        return div()
            .w(px(20.0))
            .h(px(20.0))
            .rounded(px(4.0))
            .overflow_hidden()
            .opacity(opacity)
            .flex()
            .items_center()
            .justify_center()
            .child(img(image).w(px(20.0)).h(px(20.0)))
            .into_any_element();
    }
    let (g, gcol) = file_icon(e, p);
    div()
        .w(px(20.0))
        .h(px(20.0))
        .flex()
        .items_center()
        .justify_center()
        .opacity(opacity)
        .font_family("Segoe Fluent Icons")
        .text_size(px(15.0))
        .text_color(gcol)
        .child(g.to_string())
        .into_any_element()
}
