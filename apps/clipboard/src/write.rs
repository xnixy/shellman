//! Putting a history item back on the clipboard, in every form it was kept in (or as plain text).

use crate::item::Content;
use crate::pixels;
use crate::read::Formats;
use std::path::PathBuf;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};

/// The forms to put down for `content`: (format, bytes). `plain`: text only.
pub fn forms(content: &Content, plain: bool, fmt: &Formats) -> Vec<(u32, Vec<u8>)> {
    let mut out = Vec::new();
    if plain {
        if let Some(text) = content.plain_text() {
            out.push((CF_UNICODETEXT.0 as u32, utf16z(&text)));
            return out;
        }
    }
    match content {
        Content::Text { text, html, rtf } => {
            out.push((CF_UNICODETEXT.0 as u32, utf16z(text)));
            if let Some(h) = html {
                out.push((fmt.html, nul_ended(h)));
            }
            if let Some(r) = rtf {
                out.push((fmt.rtf, nul_ended(r)));
            }
        }
        Content::Image(img) => {
            if let Some(rgba) = pixels::decode_png(&img.png) {
                out.push((CF_DIB.0 as u32, pixels::to_dib(&rgba)));
            }
            out.push((fmt.png, img.png.to_vec()));
        }
        Content::Files { paths, effect } => {
            out.push((CF_HDROP.0 as u32, dropfiles(paths)));
            if let Some(e) = effect {
                out.push((fmt.drop_effect, e.to_le_bytes().to_vec()));
            }
        }
    }
    out
}

/// Replaces the clipboard's content with `forms`, owned by `owner`. False when the clipboard
/// could not be opened.
pub fn put(owner: HWND, forms: &[(u32, Vec<u8>)]) -> bool {
    if !crate::read::open(owner) {
        return false;
    }
    unsafe {
        let _ = EmptyClipboard();
        for (format, bytes) in forms {
            let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) else { continue };
            let p = GlobalLock(mem) as *mut u8;
            if p.is_null() {
                let _ = GlobalFree(Some(mem));
                continue;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            let _ = GlobalUnlock(mem);
            // Once set, the memory is the clipboard's; only a refusal leaves it ours to free.
            if SetClipboardData(*format, Some(HANDLE(mem.0))).is_err() {
                let _ = GlobalFree(Some(mem));
            }
        }
        let _ = CloseClipboard();
    }
    true
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect()
}

fn nul_ended(b: &[u8]) -> Vec<u8> {
    let mut v = b.to_vec();
    v.push(0);
    v
}

/// A `CF_HDROP` block: a `DROPFILES` header (20 bytes, wide names), then each path and a NUL,
/// and a final NUL.
fn dropfiles(paths: &[PathBuf]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&20u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 12]);
    out.extend_from_slice(&1u32.to_le_bytes());
    for p in paths {
        out.extend(p.to_string_lossy().encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes));
    }
    out.extend_from_slice(&[0, 0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::tests::text;

    fn fmt() -> Formats {
        Formats { html: 1001, rtf: 1002, png: 1003, drop_effect: 1004, exclude: 1005, viewer_ignore: 1006, can_include: 1007 }
    }

    #[test]
    fn text_goes_down_with_its_formatting_unless_plain() {
        let c = Content::Text { text: "hi".into(), html: Some(b"<b>hi</b>".to_vec().into()), rtf: None };
        let all = forms(&c, false, &fmt());
        assert_eq!(all.iter().map(|f| f.0).collect::<Vec<_>>(), [CF_UNICODETEXT.0 as u32, 1001]);
        assert_eq!(all[0].1, vec![b'h', 0, b'i', 0, 0, 0]);
        assert_eq!(all[1].1.last(), Some(&0));
        assert_eq!(forms(&c, true, &fmt()).len(), 1);
        assert_eq!(forms(&text("x"), false, &fmt()).len(), 1);
    }

    #[test]
    fn files_as_a_drop_list_or_their_paths() {
        let c = Content::Files { paths: vec![PathBuf::from("C:\\a"), PathBuf::from("D:\\b")].into(), effect: Some(2) };
        let all = forms(&c, false, &fmt());
        assert_eq!(all[0].0, CF_HDROP.0 as u32);
        let wide: Vec<u16> = all[0].1[20..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(String::from_utf16_lossy(&wide), "C:\\a\0D:\\b\0\0");
        assert_eq!(all[1], (1004, vec![2, 0, 0, 0]));
        let plain = forms(&c, true, &fmt());
        assert_eq!(plain[0].0, CF_UNICODETEXT.0 as u32);
    }

    #[test]
    fn a_picture_goes_down_as_a_bitmap_and_png_even_when_plain_is_asked() {
        let rgba = pixels::Rgba { width: 1, height: 1, data: vec![1, 2, 3, 255] };
        let c = Content::Image(std::sync::Arc::new(pixels::image(&rgba, None).unwrap()));
        let all = forms(&c, true, &fmt());
        assert_eq!(all.iter().map(|f| f.0).collect::<Vec<_>>(), [CF_DIB.0 as u32, 1003]);
    }
}
