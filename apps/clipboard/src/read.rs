//! Reading what was just copied off the clipboard, as the history keeps it.
//!
//! Content its source marked as private is left alone, as Windows' own history does: anything
//! with `ExcludeClipboardContentFromMonitorProcessing` or `Clipboard Viewer Ignore` on it, and
//! anything whose `CanIncludeInClipboardHistory` is 0 (password managers set these).

use crate::item::Content;
use crate::pixels;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

/// Text longer than this (in bytes) is not kept: Windows' own history stops at 4 MB.
pub const MAX_TEXT: usize = 4 << 20;
/// Nor PNG data larger than this.
const MAX_PNG: usize = 32 << 20;

/// The registered formats the history reads, by name.
pub struct Formats {
    pub html: u32,
    pub rtf: u32,
    pub png: u32,
    pub drop_effect: u32,
    pub exclude: u32,
    pub viewer_ignore: u32,
    pub can_include: u32,
}

impl Formats {
    pub fn register() -> Self {
        let reg = |name: PCWSTR| unsafe { RegisterClipboardFormatW(name) };
        Self {
            html: reg(w!("HTML Format")),
            rtf: reg(w!("Rich Text Format")),
            png: reg(w!("PNG")),
            drop_effect: reg(w!("Preferred DropEffect")),
            exclude: reg(w!("ExcludeClipboardContentFromMonitorProcessing")),
            viewer_ignore: reg(w!("Clipboard Viewer Ignore")),
            can_include: reg(w!("CanIncludeInClipboardHistory")),
        }
    }
}

/// What the source said about history. Pure, so it can be tested.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    pub exclude: bool,
    pub viewer_ignore: bool,
    /// The `CanIncludeInClipboardHistory` value, when there is one.
    pub can_include: Option<u32>,
}

/// Whether the history must leave it alone.
pub fn excluded(m: Marks) -> bool {
    m.exclude || m.viewer_ignore || m.can_include == Some(0)
}

/// The forms found on the clipboard, raw.
#[derive(Default, Debug)]
pub struct Found {
    pub text: Option<String>,
    pub html: Option<Vec<u8>>,
    pub rtf: Option<Vec<u8>>,
    pub png: Option<Vec<u8>>,
    pub dib: Option<Vec<u8>>,
    pub files: Option<Vec<PathBuf>>,
    pub effect: Option<u32>,
}

/// Which item it makes: files first, then text (with its formatting), then a picture. Text
/// that is empty is nothing; HTML without text gives its own text. Pure, apart from decoding a
/// picture.
pub fn content(f: Found) -> Option<Content> {
    if let Some(paths) = f.files.filter(|p| !p.is_empty()) {
        return Some(Content::Files { paths: paths.into(), effect: f.effect });
    }
    let text = f
        .text
        .filter(|t| !t.is_empty())
        .or_else(|| f.html.as_deref().map(crate::html::text).filter(|t| !t.is_empty()));
    if let Some(text) = text.filter(|t| t.len() <= MAX_TEXT) {
        let small = |b: Vec<u8>| (b.len() <= MAX_TEXT).then(|| Arc::from(b));
        return Some(Content::Text { text: text.into(), html: f.html.and_then(small), rtf: f.rtf.and_then(small) });
    }
    // The source's own PNG keeps transparency; the bitmap is what every source gives.
    if let Some(png) = f.png.filter(|p| p.len() <= MAX_PNG) {
        if let Some(rgba) = pixels::decode_png(&png) {
            return pixels::image(&rgba, Some(png)).map(|i| Content::Image(Arc::new(i)));
        }
    }
    let rgba = pixels::from_dib(&f.dib?)?;
    pixels::image(&rgba, None).map(|i| Content::Image(Arc::new(i)))
}

/// Opens the clipboard for `owner`, trying for a moment while another program holds it.
pub fn open(owner: HWND) -> bool {
    for _ in 0..20 {
        if unsafe { OpenClipboard(Some(owner)) }.is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    false
}

/// Reads the clipboard: None when it is private, could not be opened or holds nothing kept.
pub fn read(owner: HWND, fmt: &Formats) -> Option<Found> {
    let has = |f: u32| f != 0 && unsafe { IsClipboardFormatAvailable(f) }.is_ok();
    // These two are looked for before opening, so a private copy is never even opened.
    if has(fmt.exclude) || has(fmt.viewer_ignore) {
        return None;
    }
    if !open(owner) {
        return None;
    }
    let found = (|| {
        let can_include = has(fmt.can_include).then(|| bytes(fmt.can_include, 4)).flatten().map(|b| dword(&b));
        let marks = Marks { can_include, ..Marks::default() };
        if excluded(marks) {
            return None;
        }
        let mut f = Found::default();
        if has(CF_HDROP.0 as u32) {
            f.files = files();
            f.effect = has(fmt.drop_effect).then(|| bytes(fmt.drop_effect, 4)).flatten().map(|b| dword(&b));
            return Some(f);
        }
        if has(CF_UNICODETEXT.0 as u32) {
            f.text = text().filter(|t| !t.is_empty());
        }
        // Read even without text: some programs give HTML alone, and its text is used then.
        f.html = has(fmt.html).then(|| bytes(fmt.html, MAX_TEXT)).flatten().map(trim_nul);
        if f.text.is_some() {
            f.rtf = has(fmt.rtf).then(|| bytes(fmt.rtf, MAX_TEXT)).flatten().map(trim_nul);
            return Some(f);
        }
        if has(fmt.png) {
            f.png = bytes(fmt.png, MAX_PNG);
        }
        if f.png.is_none() && has(CF_DIB.0 as u32) {
            f.dib = bytes(CF_DIB.0 as u32, (pixels::MAX_PIXELS * 4) as usize + 4096);
        }
        Some(f)
    })();
    unsafe {
        let _ = CloseClipboard();
    }
    found
}

fn dword(b: &[u8]) -> u32 {
    b.get(..4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Text formats end in a NUL, which pasting adds back.
fn trim_nul(mut b: Vec<u8>) -> Vec<u8> {
    while b.last() == Some(&0) {
        b.pop();
    }
    b
}

/// The bytes of a format held in global memory, when there are at most `max`.
fn bytes(format: u32, max: usize) -> Option<Vec<u8>> {
    unsafe {
        let handle = GetClipboardData(format).ok()?;
        let mem = HGLOBAL(handle.0);
        let size = GlobalSize(mem);
        if size == 0 || size > max {
            return None;
        }
        let p = GlobalLock(mem) as *const u8;
        if p.is_null() {
            return None;
        }
        let out = std::slice::from_raw_parts(p, size).to_vec();
        let _ = GlobalUnlock(mem);
        Some(out)
    }
}

fn text() -> Option<String> {
    let raw = bytes(CF_UNICODETEXT.0 as u32, MAX_TEXT * 2 + 2)?;
    let units: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    Some(String::from_utf16_lossy(&units))
}

fn files() -> Option<Vec<PathBuf>> {
    unsafe {
        let handle: HANDLE = GetClipboardData(CF_HDROP.0 as u32).ok()?;
        let drop = HDROP(handle.0);
        let n = DragQueryFileW(drop, u32::MAX, None);
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n {
            let len = DragQueryFileW(drop, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            let got = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
            out.push(PathBuf::from(String::from_utf16_lossy(&buf[..got.min(len)])));
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_content_is_left_alone() {
        assert!(!excluded(Marks::default()));
        assert!(excluded(Marks { exclude: true, ..Marks::default() }));
        assert!(excluded(Marks { viewer_ignore: true, ..Marks::default() }));
        assert!(excluded(Marks { can_include: Some(0), ..Marks::default() }));
        assert!(!excluded(Marks { can_include: Some(1), ..Marks::default() }));
    }

    #[test]
    fn files_then_text_then_pictures() {
        let rgba = pixels::Rgba { width: 1, height: 1, data: vec![1, 2, 3, 255] };
        let dib = pixels::to_dib(&rgba);
        let f = Found { text: Some("a".into()), files: Some(vec![PathBuf::from("C:\\a")]), dib: Some(dib.clone()), ..Found::default() };
        assert!(matches!(content(f), Some(Content::Files { .. })));
        let f = Found { text: Some("a".into()), html: Some(b"<p>a</p>".to_vec()), dib: Some(dib.clone()), ..Found::default() };
        assert!(matches!(content(f), Some(Content::Text { html: Some(_), .. })));
        let f = Found { text: Some(String::new()), dib: Some(dib), ..Found::default() };
        assert!(matches!(content(f), Some(Content::Image(_))), "empty text with a picture is the picture");
        assert!(content(Found::default()).is_none());
        let f = Found { text: Some("x".repeat(MAX_TEXT + 1)), ..Found::default() };
        assert!(content(f).is_none(), "too long to keep");
    }

    #[test]
    fn html_alone_gives_its_text() {
        let f = Found { html: Some(b"<b>Bold</b> &amp; <i>plain</i>".to_vec()), ..Found::default() };
        let Some(Content::Text { text, html, .. }) = content(f) else { panic!("text") };
        assert_eq!(&*text, "Bold & plain");
        assert!(html.is_some(), "the formatting is kept for pasting");
        // A browser's copied picture comes with an <img> tag and no text: it is the picture.
        let rgba = pixels::Rgba { width: 1, height: 1, data: vec![1, 2, 3, 255] };
        let f = Found { html: Some(b"<img src=\"a.png\">".to_vec()), dib: Some(pixels::to_dib(&rgba)), ..Found::default() };
        assert!(matches!(content(f), Some(Content::Image(_))));
    }

    #[test]
    fn a_broken_png_falls_back_to_the_bitmap() {
        let rgba = pixels::Rgba { width: 1, height: 1, data: vec![9, 8, 7, 255] };
        let f = Found { png: Some(b"junk".to_vec()), dib: Some(pixels::to_dib(&rgba)), ..Found::default() };
        let Some(Content::Image(img)) = content(f) else { panic!("a picture") };
        assert_eq!((img.width, img.height), (1, 1));
    }

    #[test]
    fn trailing_nuls_go() {
        assert_eq!(trim_nul(b"<p>\0\0".to_vec()), b"<p>");
    }
}
