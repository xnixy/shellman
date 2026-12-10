//! One entry of the clipboard history: what was copied, in the forms worth keeping.

use std::path::PathBuf;
use std::sync::Arc;

/// What was copied.
#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    /// Text, with the formatted forms the source also offered (kept as they came, to be put back
    /// as they were). The plain text is always there, so a plain-text paste always has something.
    Text { text: Arc<str>, html: Option<Arc<[u8]>>, rtf: Option<Arc<[u8]>> },
    Image(Arc<Image>),
    /// Files and folders copied (or cut) in a file manager, and whether they were cut
    /// (Windows' `Preferred DropEffect`).
    Files { paths: Arc<[PathBuf]>, effect: Option<u32> },
}

/// A picture: kept compressed (PNG), with a small preview for the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub png: Arc<[u8]>,
    pub thumb: Thumb,
    /// The pixels' fingerprint, for telling the same picture copied twice.
    pub pixels_hash: u64,
}

/// A preview's pixels: straight BGRA, top row first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thumb {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Unique in the history, and never reused while the process runs.
    pub id: u64,
    pub pinned: bool,
    /// When it was copied (seconds since 1970).
    pub copied_at: u64,
    pub content: Content,
    /// `content.key()`, worked out once.
    pub key: u64,
}

impl Content {
    /// Same content, as the history tells duplicates apart: the plain text (a copy of the same
    /// text with other formatting replaces the older one), the picture's pixels, the paths.
    pub fn key(&self) -> u64 {
        let mut h = Fnv::new();
        match self {
            Content::Text { text, .. } => {
                h.write(b"t");
                h.write(text.as_bytes());
            }
            Content::Image(img) => {
                h.write(b"i");
                h.write(&img.width.to_le_bytes());
                h.write(&img.height.to_le_bytes());
                h.write(&img.pixels_hash.to_le_bytes());
            }
            Content::Files { paths, .. } => {
                h.write(b"f");
                for p in paths.iter() {
                    h.write(p.to_string_lossy().to_lowercase().as_bytes());
                    h.write(&[0]);
                }
            }
        }
        h.finish()
    }

    /// The bytes it holds, for the history's memory budget.
    pub fn bytes(&self) -> usize {
        match self {
            Content::Text { text, html, rtf } => {
                text.len() + html.as_ref().map_or(0, |b| b.len()) + rtf.as_ref().map_or(0, |b| b.len())
            }
            Content::Image(img) => img.png.len() + img.thumb.bgra.len(),
            Content::Files { paths, .. } => paths.iter().map(|p| p.as_os_str().len() * 2).sum(),
        }
    }

    pub fn is_image(&self) -> bool {
        matches!(self, Content::Image(_))
    }

    /// The text a plain-text paste puts down: the text, or the paths one per line. None for a
    /// picture.
    pub fn plain_text(&self) -> Option<String> {
        match self {
            Content::Text { text, .. } => Some(text.to_string()),
            Content::Files { paths, .. } => {
                Some(paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\r\n"))
            }
            Content::Image(_) => None,
        }
    }

    /// Whether `query` (already lower case, trimmed, not empty) finds it: in the text, or in the
    /// files' names. Pictures are found by "image" and "picture".
    pub fn matches(&self, query: &str) -> bool {
        match self {
            Content::Text { text, .. } => contains_lower(text, query),
            Content::Files { paths, .. } => paths.iter().any(|p| contains_lower(&p.to_string_lossy(), query)),
            Content::Image(_) => "image picture".contains(query),
        }
    }

    /// What a screen reader says for it, and what the list shows in one line when there is no
    /// room for more.
    pub fn describe(&self) -> String {
        match self {
            Content::Text { text, .. } => {
                let line = one_line(text, 120);
                if line.is_empty() {
                    "Text, blank".to_owned()
                } else {
                    format!("Text, {line}")
                }
            }
            Content::Image(img) => format!("Picture, {} by {}", img.width, img.height),
            Content::Files { paths, .. } => {
                let names: Vec<String> = paths.iter().take(3).map(|p| file_name(p)).collect();
                let more = paths.len().saturating_sub(names.len());
                let mut s = match paths.len() {
                    1 => format!("File, {}", names[0]),
                    n => format!("{n} files, {}", names.join(", ")),
                };
                if more > 0 {
                    s.push_str(&format!(" and {more} more"));
                }
                s
            }
        }
    }
}

/// A path's last part, or the whole path for a drive.
pub fn file_name(p: &std::path::Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

/// The text on one line, whitespace runs folded to one space, cut to `max` characters with an
/// ellipsis.
pub fn one_line(text: &str, max: usize) -> String {
    let mut out = String::new();
    let mut count = 0;
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
            count += 1;
        }
        for c in word.chars() {
            if count >= max {
                out.push('\u{2026}');
                return out;
            }
            out.push(c);
            count += 1;
        }
    }
    out
}

/// Whether `hay` contains `needle_lower` (lower case), ignoring case.
fn contains_lower(hay: &str, needle_lower: &str) -> bool {
    hay.to_lowercase().contains(needle_lower)
}

/// 64-bit FNV-1a: a fingerprint that stays the same across builds (the standard hasher may not),
/// so one kept on disk still matches.
pub struct Fnv(u64);

impl Fnv {
    pub fn new() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }

    pub fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 ^= *b as u64;
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }

    pub fn finish(&self) -> u64 {
        self.0
    }
}

pub fn fnv(bytes: &[u8]) -> u64 {
    let mut h = Fnv::new();
    h.write(bytes);
    h.finish()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn text(s: &str) -> Content {
        Content::Text { text: s.into(), html: None, rtf: None }
    }

    pub fn image(w: u32, h: u32, seed: u8) -> Content {
        Content::Image(Arc::new(Image {
            width: w,
            height: h,
            png: vec![seed; 100].into(),
            thumb: Thumb { width: 1, height: 1, bgra: vec![seed; 4] },
            pixels_hash: fnv(&[seed]),
        }))
    }

    #[test]
    fn same_text_with_other_formatting_is_the_same_item() {
        let html = Content::Text { text: "hello".into(), html: Some(b"<b>hello</b>".to_vec().into()), rtf: None };
        assert_eq!(text("hello").key(), html.key());
        assert_ne!(text("hello").key(), text("Hello").key());
        assert_ne!(image(2, 2, 1).key(), image(2, 2, 2).key());
        assert_eq!(image(2, 2, 1).key(), image(2, 2, 1).key());
    }

    #[test]
    fn file_paths_match_whatever_their_case() {
        let a = Content::Files { paths: vec![PathBuf::from("C:\\A\\b.txt")].into(), effect: None };
        let b = Content::Files { paths: vec![PathBuf::from("c:\\a\\B.TXT")].into(), effect: Some(2) };
        assert_eq!(a.key(), b.key());
    }

    #[test]
    fn descriptions_name_what_it_is() {
        assert_eq!(text("  two\n\n words ").describe(), "Text, two words");
        assert_eq!(text(" \n").describe(), "Text, blank");
        assert_eq!(image(1920, 1080, 0).describe(), "Picture, 1920 by 1080");
        let files: Arc<[PathBuf]> = ["C:\\x\\a.txt", "C:\\x\\b", "C:\\c.png", "D:\\d"].iter().map(PathBuf::from).collect();
        let f = Content::Files { paths: files, effect: None };
        assert_eq!(f.describe(), "4 files, a.txt, b, c.png and 1 more");
        assert_eq!(f.plain_text().unwrap(), "C:\\x\\a.txt\r\nC:\\x\\b\r\nC:\\c.png\r\nD:\\d");
        assert_eq!(one_line("abcdef", 3), "abc\u{2026}");
    }

    #[test]
    fn search_looks_in_text_and_names() {
        assert!(text("Hello World").matches("world"));
        assert!(!text("Hello").matches("bye"));
        let f = Content::Files { paths: vec![PathBuf::from("C:\\Docs\\Report.pdf")].into(), effect: None };
        assert!(f.matches("report"));
        assert!(image(1, 1, 0).matches("pic"));
    }
}
