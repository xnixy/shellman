//! The picture under the pointer while an item is dragged out of a fanned stack: one rounded card
//! in the Islands look with the item's icon glyph and name, as Files draws its own (see
//! `apps/files/src/app/drag_image.rs`, which this is a trimmed copy of: a single card, no badge).
//!
//! Drawn pixel by pixel, shapes by their distance from the edge for smooth corners, with Segoe UI
//! and Segoe Fluent Icons through GDI for the text, so it draws the same offscreen at any scale.

use crate::geom::{pos2, Pos2, Rect, Vec2};
use shellman_core::transfer::drag::Image;
use shellman_ui::theme::{colors, glyph, with_alpha, Color32};
use windows::Win32::Foundation::{COLORREF, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, GetTextExtentPoint32W, SelectObject, SetBkMode,
    SetTextColor, TextOutW, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DIB_RGB_COLORS, FF_DONTCARE, FW_NORMAL, HDC, HGDIOBJ, OUT_DEFAULT_PRECIS, TRANSPARENT,
};

/// The picture's size, in points.
const SIZE_PT: Vec2 = Vec2::new(140.0, 112.0);
const CARD: Rect = Rect { min: Pos2::new(8.0, 8.0), max: Pos2::new(132.0, 104.0) };
/// A tile, as Files' cards are.
const RADIUS: f32 = shellman_ui::theme::shape::TILE;

/// A canvas of premultiplied RGBA, `scale` pixels to the point.
struct Canvas {
    w: usize,
    h: usize,
    scale: f32,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    fn new(size: Vec2, scale: f32) -> Self {
        let (w, h) = ((size.x * scale).ceil() as usize, (size.y * scale).ceil() as usize);
        Self { w, h, scale, px: vec![[0.0; 4]; w * h] }
    }

    fn blend(&mut self, x: usize, y: usize, colour: Color32, coverage: f32) {
        if x >= self.w || y >= self.h || coverage <= 0.0 {
            return;
        }
        let [r, g, b, a] = colour.to_srgba_unmultiplied();
        let k = coverage.min(1.0);
        let a = a as f32 / 255.0 * k;
        let src = [r as f32 / 255.0 * a, g as f32 / 255.0 * a, b as f32 / 255.0 * a, a];
        let d = &mut self.px[y * self.w + x];
        for i in 0..4 {
            d[i] = src[i] + d[i] * (1.0 - a);
        }
    }

    /// A rounded rectangle (points), filled, with a line of `width` inside its edge.
    fn rounded(&mut self, r: Rect, radius: f32, fill: Color32, line: Color32, width: f32) {
        let s = self.scale;
        let (min, max) = (pos2(r.min.x * s, r.min.y * s), pos2(r.max.x * s, r.max.y * s));
        let (radius, width) = (radius * s, width * s);
        let (x0, x1) = (min.x.floor().max(0.0) as usize, max.x.ceil() as usize);
        let (y0, y1) = (min.y.floor().max(0.0) as usize, max.y.ceil() as usize);
        let c = pos2((min.x + max.x) / 2.0, (min.y + max.y) / 2.0);
        let half = Vec2::new((max.x - min.x) / 2.0 - radius, (max.y - min.y) / 2.0 - radius);
        for y in y0..y1.min(self.h) {
            for x in x0..x1.min(self.w) {
                let p = Vec2::new(x as f32 + 0.5 - c.x, y as f32 + 0.5 - c.y);
                let q = Vec2::new(p.x.abs() - half.x, p.y.abs() - half.y);
                let d = Vec2::new(q.x.max(0.0), q.y.max(0.0)).length() + q.x.max(q.y).min(0.0) - radius;
                let cover = (0.5 - d).clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                self.blend(x, y, fill, cover);
                if width > 0.0 {
                    let inner = (0.5 - (d + width)).clamp(0.0, 1.0);
                    self.blend(x, y, line, cover - inner);
                }
            }
        }
    }

    /// One line of text centred on `centre` (points) in the font `face` at `pt` points, cut with
    /// an ellipsis to `max_w`.
    fn text(&mut self, centre: Pos2, text: &str, pt: f32, face: &str, colour: Color32, max_w: f32) {
        let height = -(pt * self.scale).round() as i32;
        let face: Vec<u16> = face.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let dc = CreateCompatibleDC(None);
            let font = CreateFontW(
                height,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                FF_DONTCARE.0 as u32,
                windows::core::PCWSTR(face.as_ptr()),
            );
            let old_font = SelectObject(dc, HGDIOBJ(font.0));
            let scale = self.scale;
            let shown = cut(text, |t| extent(dc, t).cx as f32 / scale <= max_w);
            let wide: Vec<u16> = shown.encode_utf16().collect();
            let sz = extent(dc, &shown);
            let (bw, bh) = (sz.cx.max(1) + 4, sz.cy.max(1) + 4);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: bw,
                    biHeight: -bh,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            if let Ok(bmp) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                let old_bmp = SelectObject(dc, HGDIOBJ(bmp.0));
                let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), (bw * bh * 4) as usize);
                pixels.fill(0);
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, COLORREF(0x00FF_FFFF));
                let _ = TextOutW(dc, 2, 2, &wide);
                let ox = (centre.x * self.scale - sz.cx as f32 / 2.0).round() as i64 - 2;
                let oy = (centre.y * self.scale - sz.cy as f32 / 2.0).round() as i64 - 2;
                for ty in 0..bh as usize {
                    for tx in 0..bw as usize {
                        let i = (ty * bw as usize + tx) * 4;
                        let cover = pixels[i].max(pixels[i + 1]).max(pixels[i + 2]) as f32 / 255.0;
                        let (x, y) = (ox + tx as i64, oy + ty as i64);
                        if cover > 0.0 && x >= 0 && y >= 0 {
                            self.blend(x as usize, y as usize, colour, cover);
                        }
                    }
                }
                SelectObject(dc, old_bmp);
                let _ = DeleteObject(HGDIOBJ(bmp.0));
            }
            SelectObject(dc, old_font);
            let _ = DeleteObject(HGDIOBJ(font.0));
            let _ = DeleteDC(dc);
        }
    }

    /// As premultiplied BGRA bytes, top row first.
    fn bgra(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px {
            let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            out.extend_from_slice(&[b(p[2]), b(p[1]), b(p[0]), b(p[3])]);
        }
        out
    }
}

/// The size of `text` in the device context's font, in pixels.
unsafe fn extent(dc: HDC, text: &str) -> SIZE {
    let wide: Vec<u16> = text.encode_utf16().collect();
    let mut sz = SIZE::default();
    let _ = GetTextExtentPoint32W(dc, &wide, &mut sz);
    sz
}

/// `name`, or its start and its end around an ellipsis, as long as `fits` accepts it.
fn cut(name: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(name) {
        return name.to_owned();
    }
    let chars: Vec<char> = name.chars().collect();
    let tail = (chars.len() / 4).min(6);
    let tail: String = chars[chars.len() - tail..].iter().collect();
    let make = |head: usize| format!("{}…{tail}", chars[..head].iter().collect::<String>());
    let (mut lo, mut hi) = (0, chars.len().saturating_sub(tail.chars().count()));
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(&make(mid)) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    make(lo)
}

/// The picture for dragging the item at `path`, `scale` pixels to the point.
pub fn render(path: &std::path::Path, scale: f32) -> Option<Image> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let c = colors();
    let scale = scale.clamp(1.0, 4.0);
    let mut cv = Canvas::new(SIZE_PT, scale);
    // The popup sheet, a touch see-through, inside a hairline.
    cv.rounded(CARD, RADIUS, with_alpha(c.popup, 240), c.hairline, 1.0);
    let (g, tint) = if path.is_dir() { (glyph::FOLDER_FILL, c.accent_fill) } else { (glyph::FILE, c.text) };
    let well = Rect::from_min_max(CARD.min + Vec2::splat(9.0), pos2(CARD.max.x - 9.0, CARD.max.y - 28.0));
    cv.rounded(well, RADIUS - 6.0, with_alpha(tint, if c.light { 34 } else { 44 }), Color32::TRANSPARENT, 0.0);
    cv.text(well.center(), &g.to_string(), 26.0, "Segoe Fluent Icons", tint, well.width());
    cv.text(pos2(CARD.center().x, CARD.max.y - 15.0), &name, 11.5, "Segoe UI", c.text, CARD.width() - 18.0);
    Some(Image {
        width: cv.w as u32,
        height: cv.h as u32,
        bgra: cv.bgra(),
        hotspot: (((CARD.min.x + 24.0) * scale) as i32, ((CARD.min.y + 20.0) * scale) as i32),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_has_soft_edges_and_a_solid_middle() {
        let mut cv = Canvas::new(Vec2::new(40.0, 40.0), 2.0);
        cv.rounded(Rect::from_min_max(pos2(5.0, 5.0), pos2(35.0, 35.0)), 8.0, Color32::WHITE, Color32::TRANSPARENT, 0.0);
        assert!((cv.px[40 * cv.w + 40][3] - 1.0).abs() < 1e-4);
        assert_eq!(cv.px[0][3], 0.0);
        let bytes = cv.bgra();
        assert_eq!(bytes.len(), 80 * 80 * 4);
        for px in bytes.as_chunks::<4>().0 {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }
    }

    #[test]
    fn long_names_are_cut_in_the_middle_and_short_ones_left_alone() {
        let under = |n: usize| move |t: &str| t.chars().count() <= n;
        assert_eq!(cut("short.txt", under(24)), "short.txt");
        let c = cut("A very long file name for the final report.pdf", under(20));
        assert!(c.chars().count() <= 20 && c.contains('…') && c.ends_with(".pdf"), "{c}");
    }

    #[test]
    fn the_picture_carries_the_name_and_a_hotspot_on_the_card() {
        let img = render(std::path::Path::new("C:/Windows/win.ini"), 2.0).expect("a picture");
        assert_eq!((img.width, img.height), (280, 224));
        assert_eq!(img.bgra.len(), (img.width * img.height * 4) as usize);
        assert!(img.hotspot.0 > 0 && img.hotspot.1 > 0 && img.hotspot.0 < img.width as i32);
        // Text was drawn: some pixel in the name's line is neither the card's fill nor clear.
        let row = ((CARD.max.y - 15.0) * 2.0) as usize;
        let line = &img.bgra[row * img.width as usize * 4..(row + 1) * img.width as usize * 4];
        let distinct: std::collections::HashSet<&[u8; 4]> = line.as_chunks::<4>().0.iter().collect();
        assert!(distinct.len() > 3);
    }
}
