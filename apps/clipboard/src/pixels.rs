//! Pictures between the clipboard's forms and the history's: a device-independent bitmap
//! (`CF_DIB`) or PNG in, PNG and a small preview kept, a DIB and PNG out again. Pure.

use crate::item::{fnv, Image, Thumb};
use std::sync::Arc;

/// Pictures larger than this (in pixels) are not kept: 8K is 33 million.
pub const MAX_PIXELS: u64 = 40_000_000;
/// The preview's largest size, in pixels: twice the 120 by 72 points the list gives it, so it
/// stays sharp up to 200 % scaling.
pub const THUMB_W: u32 = 240;
pub const THUMB_H: u32 = 144;

/// Straight RGBA, top row first.
#[derive(Clone, Debug, PartialEq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

const BI_RGB: u32 = 0;
const BI_BITFIELDS: u32 = 3;

/// A `CF_DIB` (or `CF_DIBV5`) block: the header, the masks or palette, then the rows. Reads 24
/// and 32 bits per pixel (plain or with bit fields) and 1, 4 and 8 bits with a palette; None for
/// anything else (compressed bitmaps, which the clipboard rarely carries).
pub fn from_dib(dib: &[u8]) -> Option<Rgba> {
    let u32_at = |at: usize| dib.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let u16_at = |at: usize| dib.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let header = u32_at(0)? as usize;
    if header < 40 {
        return None;
    }
    let width = u32_at(4)? as i32;
    let height = u32_at(8)? as i32;
    let bits = u16_at(14)?;
    let compression = u32_at(16)?;
    let used = u32_at(32)?;
    if width <= 0 || height == 0 {
        return None;
    }
    let (w, h) = (width as u32, height.unsigned_abs());
    if (w as u64) * (h as u64) > MAX_PIXELS {
        return None;
    }
    let top_down = height < 0;
    // Bit fields follow a 40-byte header; a V4 or V5 header holds them itself (at the same place).
    let (masks, mut data_at) = match compression {
        BI_BITFIELDS if bits == 32 || bits == 16 => {
            let m = [u32_at(40)?, u32_at(44)?, u32_at(48)?];
            let alpha = if header >= 56 { u32_at(52)? } else { 0 };
            (Some((m, alpha)), header + if header == 40 { 12 } else { 0 })
        }
        BI_RGB => (None, header),
        _ => return None,
    };
    let palette = if bits <= 8 {
        let n = if used == 0 { 1usize << bits } else { used as usize };
        let p = dib.get(data_at..data_at + n * 4)?.to_vec();
        data_at += n * 4;
        Some(p)
    } else {
        None
    };
    let stride = ((w as usize * bits as usize + 31) / 32) * 4;
    let rows = dib.get(data_at..data_at + stride * h as usize)?;
    let mut out = vec![0u8; w as usize * h as usize * 4];
    let mut any_alpha = false;
    for y in 0..h as usize {
        let src_row = if top_down { y } else { h as usize - 1 - y };
        let row = &rows[src_row * stride..src_row * stride + stride];
        for x in 0..w as usize {
            let (r, g, b, a) = match (bits, &masks, &palette) {
                (32, None, _) => {
                    let p = &row[x * 4..x * 4 + 4];
                    (p[2], p[1], p[0], p[3])
                }
                (32, Some((m, am)), _) => {
                    let v = u32::from_le_bytes([row[x * 4], row[x * 4 + 1], row[x * 4 + 2], row[x * 4 + 3]]);
                    (channel(v, m[0]), channel(v, m[1]), channel(v, m[2]), if *am != 0 { channel(v, *am) } else { 0 })
                }
                (24, _, _) => {
                    let p = &row[x * 3..x * 3 + 3];
                    (p[2], p[1], p[0], 255)
                }
                (16, m, _) => {
                    let v = u16::from_le_bytes([row[x * 2], row[x * 2 + 1]]) as u32;
                    let m = m.map(|(m, _)| m).unwrap_or([0x7C00, 0x03E0, 0x001F]);
                    (channel(v, m[0]), channel(v, m[1]), channel(v, m[2]), 255)
                }
                (1 | 4 | 8, _, Some(pal)) => {
                    let per = 8 / bits as usize;
                    let byte = row[x / per];
                    let shift = 8 - bits as usize * (x % per + 1);
                    let i = ((byte >> shift) & ((1u16 << bits) - 1) as u8) as usize;
                    let c = pal.get(i * 4..i * 4 + 4)?;
                    (c[2], c[1], c[0], 255)
                }
                _ => return None,
            };
            any_alpha |= a != 0;
            let o = (y * w as usize + x) * 4;
            out[o..o + 4].copy_from_slice(&[r, g, b, a]);
        }
    }
    // Most 32-bit bitmaps leave the fourth byte at zero, meaning "no alpha", not "invisible".
    if !any_alpha {
        for px in out.chunks_exact_mut(4) {
            px[3] = 255;
        }
    }
    Some(Rgba { width: w, height: h, data: out })
}

/// The value under `mask`, scaled to 0 to 255.
fn channel(v: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let max = mask >> shift;
    (((v & mask) >> shift) * 255 / max) as u8
}

/// A 32-bit bottom-up `CF_DIB` (a 40-byte header, then the rows): what every app can paste.
pub fn to_dib(img: &Rgba) -> Vec<u8> {
    let (w, h) = (img.width as usize, img.height as usize);
    let mut out = Vec::with_capacity(40 + w * h * 4);
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&BI_RGB.to_le_bytes());
    out.extend_from_slice(&((w * h * 4) as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    for y in (0..h).rev() {
        for px in img.data[y * w * 4..(y + 1) * w * 4].chunks_exact(4) {
            out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    out
}

/// PNG bytes for the picture, fast rather than small: copies are frequent, and the history keeps
/// them in memory only a while.
pub fn encode_png(img: &Rgba) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.width, img.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(&img.data).ok()?;
    }
    Some(out)
}

/// The picture a PNG holds, as 8-bit RGBA; None when it is not one, or too large.
pub fn decode_png(bytes: &[u8]) -> Option<Rgba> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().ok()?;
    let (w, h) = {
        let info = reader.info();
        (info.width, info.height)
    };
    if w == 0 || h == 0 || (w as u64) * (h as u64) > MAX_PIXELS {
        return None;
    }
    let mut buf = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..frame.buffer_size()];
    let n = (w * h) as usize;
    let rgba = match frame.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => data.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    (rgba.len() == n * 4).then_some(Rgba { width: w, height: h, data: rgba })
}

/// The preview: the picture shrunk (never enlarged) to fit [`THUMB_W`] by [`THUMB_H`], each
/// pixel the average of those it covers, as BGRA.
pub fn thumb(img: &Rgba) -> Thumb {
    let scale = (THUMB_W as f64 / img.width as f64).min(THUMB_H as f64 / img.height as f64).min(1.0);
    let tw = ((img.width as f64 * scale).round() as u32).max(1);
    let th = ((img.height as f64 * scale).round() as u32).max(1);
    let mut bgra = vec![0u8; (tw * th * 4) as usize];
    for ty in 0..th {
        let y0 = (ty as u64 * img.height as u64 / th as u64) as u32;
        let y1 = (((ty + 1) as u64 * img.height as u64 / th as u64) as u32).max(y0 + 1);
        for tx in 0..tw {
            let x0 = (tx as u64 * img.width as u64 / tw as u64) as u32;
            let x1 = (((tx + 1) as u64 * img.width as u64 / tw as u64) as u32).max(x0 + 1);
            let mut sum = [0u64; 4];
            for y in y0..y1 {
                let row = (y * img.width) as usize * 4;
                for x in x0..x1 {
                    let p = &img.data[row + x as usize * 4..row + x as usize * 4 + 4];
                    for c in 0..4 {
                        sum[c] += p[c] as u64;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            let o = ((ty * tw + tx) * 4) as usize;
            bgra[o..o + 4].copy_from_slice(&[(sum[2] / n) as u8, (sum[1] / n) as u8, (sum[0] / n) as u8, (sum[3] / n) as u8]);
        }
    }
    Thumb { width: tw, height: th, bgra }
}

/// The history's picture for pixels just read: compressed, previewed and fingerprinted. `png`:
/// the source's own PNG, when it gave one (kept as it is).
pub fn image(rgba: &Rgba, png: Option<Vec<u8>>) -> Option<Image> {
    let png = match png {
        Some(p) => p,
        None => encode_png(rgba)?,
    };
    Some(Image {
        width: rgba.width,
        height: rgba.height,
        thumb: thumb(rgba),
        pixels_hash: fnv(&rgba.data),
        png: Arc::from(png),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Rgba {
        // 3 by 2: red, green, blue / white, black, half-transparent grey.
        let data = vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255, 0, 0, 0, 255, 128, 128, 128, 128];
        Rgba { width: 3, height: 2, data }
    }

    #[test]
    fn a_dib_round_trips() {
        let img = sample();
        let dib = to_dib(&img);
        assert_eq!(dib.len(), 40 + 3 * 2 * 4);
        assert_eq!(from_dib(&dib).unwrap(), img);
    }

    #[test]
    fn a_24_bit_bottom_up_dib_with_padded_rows() {
        // 1 by 2: the bottom row (stored first) blue, the top red; each row padded to 4 bytes.
        let mut dib = vec![0u8; 40];
        dib[0] = 40;
        dib[4] = 1;
        dib[8] = 2;
        dib[12] = 1;
        dib[14] = 24;
        dib.extend_from_slice(&[255, 0, 0, 0, 0, 0, 255, 0]);
        let img = from_dib(&dib).unwrap();
        assert_eq!(img.data, vec![255, 0, 0, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn zero_alpha_everywhere_means_opaque() {
        let mut img = sample();
        let mut dib = to_dib(&img);
        for px in dib[40..].chunks_exact_mut(4) {
            px[3] = 0;
        }
        for px in img.data.chunks_exact_mut(4) {
            px[3] = 255;
        }
        assert_eq!(from_dib(&dib).unwrap(), img);
    }

    #[test]
    fn bit_fields_and_palettes() {
        // 32-bit with masks after the header (red in the low byte here).
        let mut dib = vec![0u8; 40];
        dib[0] = 40;
        dib[4] = 1;
        dib[8] = 1;
        dib[14] = 32;
        dib[16] = 3;
        for m in [0x0000_00FFu32, 0x0000_FF00, 0x00FF_0000] {
            dib.extend_from_slice(&m.to_le_bytes());
        }
        dib.extend_from_slice(&[10, 20, 30, 0]);
        assert_eq!(from_dib(&dib).unwrap().data, vec![10, 20, 30, 255]);
        // 1 bit, two colours: black, white; the pixels 1, 0.
        let mut mono = vec![0u8; 40];
        mono[0] = 40;
        mono[4] = 2;
        mono[8] = 1;
        mono[14] = 1;
        mono.extend_from_slice(&[0, 0, 0, 0, 255, 255, 255, 0]);
        mono.extend_from_slice(&[0b1000_0000, 0, 0, 0]);
        assert_eq!(from_dib(&mono).unwrap().data, vec![255, 255, 255, 255, 0, 0, 0, 255]);
    }

    #[test]
    fn broken_or_huge_dibs_are_refused() {
        assert!(from_dib(&[1, 2, 3]).is_none());
        let mut dib = to_dib(&sample());
        dib.truncate(50);
        assert!(from_dib(&dib).is_none(), "rows cut short");
        let mut huge = to_dib(&sample());
        huge[4..8].copy_from_slice(&100_000i32.to_le_bytes());
        huge[8..12].copy_from_slice(&100_000i32.to_le_bytes());
        assert!(from_dib(&huge).is_none());
    }

    #[test]
    fn png_round_trips_and_previews_shrink_only() {
        let img = sample();
        let png = encode_png(&img).unwrap();
        assert_eq!(decode_png(&png).unwrap(), img);
        assert!(decode_png(b"not a png").is_none());
        let t = thumb(&img);
        assert_eq!((t.width, t.height), (3, 2));
        assert_eq!(&t.bgra[..4], &[0, 0, 255, 255], "BGRA");
        let big = Rgba { width: 960, height: 288, data: vec![200; 960 * 288 * 4] };
        let t = thumb(&big);
        assert_eq!((t.width, t.height), (240, 72));
        assert_eq!(&t.bgra[..4], &[200, 200, 200, 200]);
    }

    #[test]
    fn the_same_pixels_from_png_or_dib_are_the_same_picture() {
        let img = sample();
        let a = image(&img, None).unwrap();
        let b = image(&from_dib(&to_dib(&img)).unwrap(), Some(vec![1, 2, 3])).unwrap();
        assert_eq!(a.pixels_hash, b.pixels_hash);
    }
}
