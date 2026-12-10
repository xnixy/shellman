//! Where a snip goes: the clipboard, as a picture every app can paste (`CF_DIBV5`, from which
//! Windows makes the older `CF_DIB` and `CF_BITMAP`) and as a PNG for the apps that prefer one
//! (and keep a free-form snip's transparency); and files, as PNG or JPEG. All of it runs off the
//! UI thread.

use crate::bitmap::Bitmap;
use shellman_core::settings::snip::Format;
use std::path::{Path, PathBuf};

/// The picture encoded as `format`. JPEG has no transparency: transparent parts become white.
pub fn encode(b: &Bitmap, format: Format) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    match format {
        Format::Png => {
            let enc = image::codecs::png::PngEncoder::new_with_quality(
                &mut out,
                image::codecs::png::CompressionType::Fast,
                image::codecs::png::FilterType::Adaptive,
            );
            enc.write_image(&b.to_rgba(), b.width, b.height, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())?;
        }
        Format::Jpeg => {
            let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92);
            enc.write_image(&on_white(b), b.width, b.height, image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
        }
    }
    Ok(out)
}

/// RGB, each pixel laid over white by its alpha.
pub fn on_white(b: &Bitmap) -> Vec<u8> {
    b.bgra
        .chunks_exact(4)
        .flat_map(|p| {
            let a = p[3] as u32;
            let over = |c: u8| ((c as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
            [over(p[2]), over(p[1]), over(p[0])]
        })
        .collect()
}

/// The format a path's extension names (PNG unless it says JPEG).
pub fn format_of(path: &Path) -> Format {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("jpg" | "jpeg") => Format::Jpeg,
        _ => Format::Png,
    }
}

/// Writes the snip to `path` in the format its extension names, making the folder if need be.
pub fn save_to(b: &Bitmap, path: &Path) -> Result<(), String> {
    let bytes = encode(b, format_of(path))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Saves the snip in `folder` (or Windows' Screenshots folder) under a new name of its own.
pub fn save_new(b: &Bitmap, folder: Option<&Path>, format: Format) -> Result<PathBuf, String> {
    let dir = crate::naming::folder(folder).ok_or("no Screenshots folder")?;
    let name = crate::naming::file_name(crate::naming::Stamp::now(), format.extension());
    let path = crate::naming::unique(&dir, &name, Path::exists);
    save_to(b, &path)?;
    Ok(path)
}

/// The `CF_DIBV5` block: a version 5 header (sRGB, with an alpha mask) then the rows, bottom row
/// first, 32 bits a pixel.
pub fn dib_v5(b: &Bitmap) -> Vec<u8> {
    const HEADER: usize = 124;
    let row = b.width as usize * 4;
    let mut out = Vec::with_capacity(HEADER + row * b.height as usize);
    let u32le = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
    u32le(&mut out, HEADER as u32);
    u32le(&mut out, b.width);
    // Positive: bottom-up rows.
    u32le(&mut out, b.height);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    // BI_BITFIELDS, the image size, 96 dpi (as pixels per metre), no palette.
    u32le(&mut out, 3);
    u32le(&mut out, (row * b.height as usize) as u32);
    u32le(&mut out, 3780);
    u32le(&mut out, 3780);
    u32le(&mut out, 0);
    u32le(&mut out, 0);
    // Red, green, blue and alpha masks.
    for mask in [0x00FF_0000u32, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000] {
        u32le(&mut out, mask);
    }
    // LCS_sRGB, then the unused endpoints (36 bytes) and gammas (12).
    u32le(&mut out, 0x7352_4742);
    out.extend_from_slice(&[0; 48]);
    // LCS_GM_IMAGES, then no profile data, size or reserved.
    u32le(&mut out, 4);
    out.extend_from_slice(&[0; 12]);
    debug_assert_eq!(out.len(), HEADER);
    for y in (0..b.height as usize).rev() {
        out.extend_from_slice(&b.bgra[y * row..(y + 1) * row]);
    }
    out
}

/// Puts the snip on the clipboard. Waits a little while another program has it open.
pub fn copy(b: &Bitmap) -> Result<(), String> {
    use windows::core::w;
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    const CF_DIBV5: u32 = 17;
    let png = encode(b, Format::Png)?;
    let dib = dib_v5(b);
    let opened = (0..20).any(|i| {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        unsafe { OpenClipboard(None) }.is_ok()
    });
    if !opened {
        return Err("the clipboard is busy".into());
    }
    let put = |format: u32, bytes: &[u8]| -> bool {
        unsafe {
            let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return false };
            let p = GlobalLock(mem);
            if p.is_null() {
                let _ = GlobalFree(Some(mem));
                return false;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p as *mut u8, bytes.len());
            let _ = GlobalUnlock(mem);
            // Once set, the clipboard owns the memory.
            if SetClipboardData(format, Some(HANDLE(mem.0))).is_err() {
                let _ = GlobalFree(Some(HGLOBAL(mem.0)));
                return false;
            }
            true
        }
    };
    let ok = unsafe {
        let _ = EmptyClipboard();
        let dib_ok = put(CF_DIBV5, &dib);
        let png_format = RegisterClipboardFormatW(w!("PNG"));
        let png_ok = png_format != 0 && put(png_format, &png);
        let _ = CloseClipboard();
        dib_ok || png_ok
    };
    if ok {
        Ok(())
    } else {
        Err("the clipboard would not take the picture".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dib_is_bottom_up_with_a_v5_header() {
        let mut b = Bitmap::filled(2, 2, [1, 2, 3, 255]);
        b.bgra[0..4].copy_from_slice(&[9, 9, 9, 128]);
        let d = dib_v5(&b);
        assert_eq!(d.len(), 124 + 16);
        assert_eq!(u32::from_le_bytes(d[0..4].try_into().unwrap()), 124);
        assert_eq!(u32::from_le_bytes(d[16..20].try_into().unwrap()), 3, "BI_BITFIELDS");
        // The top-left pixel is in the last row.
        assert_eq!(&d[124 + 8..124 + 12], &[9, 9, 9, 128]);
        assert_eq!(&d[124..128], &[1, 2, 3, 255]);
    }

    #[test]
    fn jpeg_lays_transparency_over_white() {
        let mut b = Bitmap::filled(1, 2, [0, 0, 255, 255]);
        b.bgra[4..8].copy_from_slice(&[0, 0, 0, 0]);
        assert_eq!(on_white(&b), [255, 0, 0, 255, 255, 255]);
    }

    #[test]
    fn pictures_encode_and_decode_again() {
        let b = Bitmap::filled(3, 2, [10, 20, 30, 255]);
        let png = encode(&b, Format::Png).unwrap();
        let back = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(Bitmap::from_rgba(3, 2, back.into_raw()), b);
        let jpg = encode(&b, Format::Jpeg).unwrap();
        assert_eq!(&jpg[..2], &[0xFF, 0xD8]);
        assert_eq!(format_of(Path::new("a.JPG")), Format::Jpeg);
        assert_eq!(format_of(Path::new("a.jpeg")), Format::Jpeg);
        assert_eq!(format_of(Path::new("a.png")), Format::Png);
        assert_eq!(format_of(Path::new("a")), Format::Png);
    }

    #[test]
    fn saving_writes_a_new_file_each_time() {
        let dir = std::env::temp_dir().join(format!("shellman-snip-save-{}", std::process::id()));
        let b = Bitmap::filled(2, 2, [0, 0, 0, 255]);
        let a = save_new(&b, Some(&dir), Format::Png).unwrap();
        let c = save_new(&b, Some(&dir), Format::Jpeg).unwrap();
        let d = save_new(&b, Some(&dir), Format::Png).unwrap();
        assert!(a.is_file() && c.is_file() && d.is_file());
        assert_ne!(a, d, "the same second gets a number");
        assert_eq!(c.extension().unwrap(), "jpg");
        let _ = std::fs::remove_dir_all(dir);
    }
}
