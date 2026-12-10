//! Pieces of a file row: its icon. (Its right-click menu is in `menu`.)
//!
//! An item with no picture of its own (a photo's thumbnail, a program's icon) shows the tile of
//! its kind from Neon, the icon pack built into shellman, so files look like the rest of the
//! shell: a folder is the file manager's tile, a song the audio player's, a spreadsheet the
//! spreadsheet's.

use gpui::{div, img, px, AnyElement, Image, IntoElement, ParentElement, Styled};
use shellman_core::fsops::Entry;
use shellman_core::icon_pack::{builtin, raster};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// What an item is, for its icon.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum FileKind {
    Folder,
    /// Anything without a kind of its own.
    File,
    /// Plain text, notes, logs and settings.
    Text,
    /// Word-processor documents.
    Document,
    /// PDF and other documents for reading.
    Pdf,
    Spreadsheet,
    Presentation,
    Image,
    Video,
    Audio,
    Archive,
    Code,
    /// Programs, installers and libraries (a program usually shows its own icon instead).
    Program,
    /// A computer on the network (`\\server`).
    Computer,
}

impl FileKind {
    #[cfg(test)]
    const ALL: [FileKind; 14] = [
        FileKind::Folder,
        FileKind::File,
        FileKind::Text,
        FileKind::Document,
        FileKind::Pdf,
        FileKind::Spreadsheet,
        FileKind::Presentation,
        FileKind::Image,
        FileKind::Video,
        FileKind::Audio,
        FileKind::Archive,
        FileKind::Code,
        FileKind::Program,
        FileKind::Computer,
    ];

    /// The kind of an item by its name (its extension, without regard to case).
    pub(super) fn of(name: &str, is_dir: bool) -> FileKind {
        if is_dir {
            return FileKind::Folder;
        }
        let ext = Path::new(name)
            .extension()
            .map(|x| x.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "jfif" | "gif" | "webp" | "bmp" | "svg" | "heic" | "heif" | "ico" | "tif"
            | "tiff" | "avif" | "raw" | "cr2" | "nef" | "dng" | "psd" | "xcf" => FileKind::Image,
            "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" | "mpg" | "mpeg" | "flv" | "3gp" => {
                FileKind::Video
            }
            "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "opus" | "wma" | "aiff" | "mid" | "midi" => {
                FileKind::Audio
            }
            "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "zst" | "cab" | "iso" | "img" | "vhd"
            | "vhdx" | "wim" | "crate" => FileKind::Archive,
            "rs" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "py" | "c" | "h" | "cpp" | "cc" | "hpp" | "cs"
            | "go" | "java" | "kt" | "swift" | "rb" | "php" | "sh" | "ps1" | "psm1" | "bat" | "cmd" | "json"
            | "toml" | "yaml" | "yml" | "xml" | "html" | "htm" | "css" | "scss" | "lua" | "sql" | "lock"
            | "vue" | "svelte" | "zig" | "dart" | "wgsl" | "hlsl" | "glsl" => FileKind::Code,
            "pdf" | "xps" | "epub" => FileKind::Pdf,
            "doc" | "docx" | "rtf" | "odt" | "pages" | "wpd" => FileKind::Document,
            "txt" | "md" | "markdown" | "log" | "ini" | "cfg" | "conf" | "nfo" | "srt" | "tex" => FileKind::Text,
            "xls" | "xlsx" | "xlsm" | "csv" | "tsv" | "ods" | "numbers" => FileKind::Spreadsheet,
            "ppt" | "pptx" | "odp" | "key" => FileKind::Presentation,
            "exe" | "msi" | "msix" | "msixbundle" | "appx" | "appxbundle" | "dll" | "com" | "scr" | "sys" => {
                FileKind::Program
            }
            _ => FileKind::File,
        }
    }

    /// The Neon tile the kind is drawn with, by its freedesktop name, and whether its colour is
    /// taken out: a plain file is the document tile in graphite, so it reads as a file and
    /// claims no kind.
    fn tile(self) -> (&'static str, bool) {
        match self {
            FileKind::Folder => ("system-file-manager", false),
            FileKind::File => ("x-office-document", true),
            FileKind::Text => ("accessories-text-editor", false),
            FileKind::Document => ("x-office-document", false),
            FileKind::Pdf => ("document-viewer", false),
            FileKind::Spreadsheet => ("x-office-spreadsheet", false),
            FileKind::Presentation => ("x-office-presentation", false),
            FileKind::Image => ("multimedia-photo-manager", false),
            FileKind::Video => ("multimedia-video-player", false),
            FileKind::Audio => ("multimedia-audio-player", false),
            FileKind::Archive => ("archive-manager", false),
            FileKind::Code => ("code-editor", false),
            FileKind::Program => ("virtual-machine", false),
            FileKind::Computer => ("preferences-desktop-remote-desktop", false),
        }
    }
}

/// The kind of an item, for its icon.
pub(super) fn kind_of(e: &Entry) -> FileKind {
    if e.is_dir && crate::net::server_root(&e.path).is_some() {
        return FileKind::Computer;
    }
    FileKind::of(&e.name, e.is_dir)
}

/// The Neon tile of `kind`, `size` pixels square, as straight RGBA.
pub(super) fn tile_rgba(kind: FileKind, size: u32) -> Option<Vec<u8>> {
    let (name, grey) = kind.tile();
    let (w, h, mut rgba) = raster::svg_file(&builtin::path(name), size)?.into_unmultiplied();
    if (w, h) != (size, size) {
        return None;
    }
    if grey {
        for px in rgba.as_chunks_mut::<4>().0 {
            let [r, g, b, _] = *px;
            let y = 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32;
            // A trace of the tile's own hue stays, as on Neon's near-neutral system tiles.
            for (v, c) in px[..3].iter_mut().zip([r, g, b]) {
                *v = (y + (c as f32 - y) * 0.12).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Some(rgba)
}

/// The kinds' tiles as GPUI images, drawn once per kind and size.
#[derive(Default)]
pub(super) struct FileIcons {
    cache: HashMap<(FileKind, u32), Option<Arc<Image>>>,
}

impl FileIcons {
    /// The tile of `kind` for a box `pt` points across at `scale` pixels to the point.
    pub(super) fn get(&mut self, kind: FileKind, pt: f32, scale: f32) -> Option<Arc<Image>> {
        let size = icon_px(pt, scale);
        self.cache
            .entry((kind, size))
            .or_insert_with(|| {
                let rgba = tile_rgba(kind, size)?;
                shellman_gpui::icons::image_from_rgba(size, size, &rgba)
            })
            .clone()
    }
}

/// The pixels an icon `pt` points across is drawn at: whole pixels, so it is never resampled.
pub(super) fn icon_px(pt: f32, scale: f32) -> u32 {
    (pt * scale.clamp(0.5, 8.0)).round().clamp(8.0, 512.0) as u32
}

/// The icon of a list row in a 20px slot: cropped photo, fitted program icon, or the Neon tile
/// of its kind.
pub(super) fn list_icon(
    e: &Entry,
    thumb: Option<Arc<Image>>,
    icons: &mut FileIcons,
    scale: f32,
    cut: bool,
) -> AnyElement {
    let opacity = if cut { 0.45 } else { 1.0 };
    let slot = div()
        .w(px(20.0))
        .h(px(20.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .opacity(opacity);
    if let Some(image) = thumb.filter(|_| !e.is_dir) {
        return slot
            .rounded(px(4.0))
            .overflow_hidden()
            .child(img(image).w(px(20.0)).h(px(20.0)))
            .into_any_element();
    }
    match icons.get(kind_of(e), 20.0, scale) {
        Some(image) => slot.child(img(image).w(px(20.0)).h(px(20.0))).into_any_element(),
        None => slot.into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_follow_the_extension() {
        assert_eq!(FileKind::of("Photo.JPG", false), FileKind::Image);
        assert_eq!(FileKind::of("photos", true), FileKind::Folder);
        assert_eq!(FileKind::of("photos.zip", true), FileKind::Folder);
        assert_eq!(FileKind::of("song.flac", false), FileKind::Audio);
        assert_eq!(FileKind::of("main.rs", false), FileKind::Code);
        assert_eq!(FileKind::of("Report.docx", false), FileKind::Document);
        assert_eq!(FileKind::of("notes.md", false), FileKind::Text);
        assert_eq!(FileKind::of("budget.xlsx", false), FileKind::Spreadsheet);
        assert_eq!(FileKind::of("deck.pptx", false), FileKind::Presentation);
        assert_eq!(FileKind::of("paper.pdf", false), FileKind::Pdf);
        assert_eq!(FileKind::of("setup.exe", false), FileKind::Program);
        assert_eq!(FileKind::of("backup.tar.gz", false), FileKind::Archive);
        assert_eq!(FileKind::of("clip.mkv", false), FileKind::Video);
        assert_eq!(FileKind::of("Makefile", false), FileKind::File);
        assert_eq!(FileKind::of(".gitignore", false), FileKind::File);
    }

    #[test]
    fn every_kind_has_a_neon_tile_at_list_and_card_sizes() {
        for kind in FileKind::ALL {
            for size in [20, 30, 48, 96, 144] {
                let rgba = tile_rgba(kind, size).unwrap_or_else(|| panic!("{kind:?} {size}"));
                assert_eq!(rgba.len(), (size * size * 4) as usize);
                // A tile: clear corners, a solid middle.
                assert_eq!(rgba[3], 0, "{kind:?} {size}");
                let mid = ((size / 2 * size + size / 2) * 4) as usize;
                assert_eq!(rgba[mid + 3], 255, "{kind:?} {size}");
            }
        }
    }

    #[test]
    fn a_plain_file_is_the_document_tile_without_its_colour() {
        let chroma = |rgba: &[u8]| {
            rgba.as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] == 255)
                .map(|p| (*p[..3].iter().max().unwrap() - *p[..3].iter().min().unwrap()) as u32)
                .max()
                .unwrap()
        };
        let plain = tile_rgba(FileKind::File, 48).unwrap();
        let doc = tile_rgba(FileKind::Document, 48).unwrap();
        assert!(chroma(&plain) < 40, "{}", chroma(&plain));
        assert!(chroma(&doc) > 100, "{}", chroma(&doc));
    }

    #[test]
    fn icons_are_drawn_on_whole_pixels() {
        assert_eq!(icon_px(20.0, 1.0), 20);
        assert_eq!(icon_px(20.0, 1.25), 25);
        assert_eq!(icon_px(20.0, 1.5), 30);
        assert_eq!(icon_px(0.0, 1.0), 8);
    }

    #[test]
    fn a_tile_is_drawn_once_per_kind_and_size() {
        let mut icons = FileIcons::default();
        let a = icons.get(FileKind::Image, 20.0, 1.5).unwrap();
        let b = icons.get(FileKind::Image, 20.0, 1.5).unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        icons.get(FileKind::Image, 40.0, 1.5).unwrap();
        icons.get(FileKind::Folder, 20.0, 1.5).unwrap();
        assert_eq!(icons.cache.len(), 3);
    }
}
