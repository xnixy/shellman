//! The picture under the pointer while items are dragged out: a small stack of cards in the
//! cards view's look (one card per item, up to three), the first item's icon and name on the front
//! card, and a count badge in the accent when there is more than one.
//!
//! It is drawn here pixel by pixel (shapes by their distance from the edge, for smooth corners),
//! with Segoe UI via GDI so it renders cleanly offscreen at any scale; the icon is the Neon tile
//! of the item's kind (see `rows`).

use super::geom::{pos2, vec2, Pos2, Rect, Vec2};
use shellman_core::fsops::Entry;
use shellman_core::transfer::drag::Image;
use shellman_gpui::Palette;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject,
    GetTextExtentPoint32W, SelectObject, SetBkMode, SetTextColor, TextOutW, ANTIALIASED_QUALITY,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS,
    FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, HGDIOBJ, OUT_DEFAULT_PRECIS, TRANSPARENT,
};

/// The picture's size, in points.
const SIZE_PT: Vec2 = Vec2::new(150.0, 128.0);
/// The front card, in points.
const CARD: Rect = Rect {
    min: Pos2::new(10.0, 26.0),
    max: Pos2::new(120.0, 118.0),
};
/// How far each card behind is shifted.
const STEP: Vec2 = Vec2::new(7.0, -7.0);
/// A tile, as the cards view's cards are.
const CARD_RADIUS: f32 = shellman_ui::theme::shape::TILE;

/// Premultiplied RGBA color helper (`[r, g, b, a]` bytes).
#[derive(Clone, Copy)]
struct Px([u8; 4]);

impl Px {
    const TRANSPARENT: Self = Self([0, 0, 0, 0]);
    #[cfg(test)]
    const WHITE: Self = Self([255, 255, 255, 255]);

    fn from_rgba(c: gpui::Rgba, alpha_scale: f32) -> Self {
        let a = (c.a * alpha_scale).clamp(0.0, 1.0);
        let ch = |v: f32| (v.clamp(0.0, 1.0) * a * 255.0).round() as u8;
        Self([ch(c.r), ch(c.g), ch(c.b), (a * 255.0).round() as u8])
    }

    fn mix(a: gpui::Rgba, b: gpui::Rgba, t: f32) -> gpui::Rgba {
        let t = t.clamp(0.0, 1.0);
        gpui::Rgba {
            r: a.r + (b.r - a.r) * t,
            g: a.g + (b.g - a.g) * t,
            b: a.b + (b.b - a.b) * t,
            a: a.a + (b.a - a.a) * t,
        }
    }
}

/// A canvas of premultiplied RGBA, `scale` pixels to the point.
pub(super) struct Canvas {
    w: usize,
    h: usize,
    scale: f32,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    pub(super) fn new(size: Vec2, scale: f32) -> Self {
        let (w, h) = ((size.x * scale).ceil() as usize, (size.y * scale).ceil() as usize);
        Self {
            w,
            h,
            scale,
            px: vec![[0.0; 4]; w * h],
        }
    }

    /// Lay `colour` over pixel (x, y) at `coverage`.
    fn blend(&mut self, x: usize, y: usize, colour: Px, coverage: f32) {
        if x >= self.w || y >= self.h || coverage <= 0.0 {
            return;
        }
        let [r, g, b, a] = colour.0;
        let k = coverage.min(1.0);
        let a = a as f32 / 255.0 * k;
        let src = [r as f32 / 255.0 * k, g as f32 / 255.0 * k, b as f32 / 255.0 * k, a];
        let d = &mut self.px[y * self.w + x];
        for i in 0..4 {
            d[i] = src[i] + d[i] * (1.0 - a);
        }
    }

    /// A rounded rectangle (in points), filled, with a line of `line` width inside its edge.
    fn rounded(&mut self, r: Rect, radius: f32, fill: Px, line: Px, width: f32) {
        let s = self.scale;
        let (r, radius, width) = (Rect::from_min_max(r.min * s, r.max * s), radius * s, width * s);
        let (x0, x1) = (r.min.x.floor().max(0.0) as usize, r.max.x.ceil() as usize);
        let (y0, y1) = (r.min.y.floor().max(0.0) as usize, r.max.y.ceil() as usize);
        let c = r.center();
        let half = r.size() / 2.0 - Vec2::splat(radius);
        for y in y0..y1.min(self.h) {
            for x in x0..x1.min(self.w) {
                let p = Vec2::new(x as f32 + 0.5 - c.x, y as f32 + 0.5 - c.y);
                let q = Vec2::new(p.x.abs() - half.x, p.y.abs() - half.y);
                let outside = Vec2::new(q.x.max(0.0), q.y.max(0.0)).length();
                let d = outside + q.x.max(q.y).min(0.0) - radius;
                let cover = (0.5f32 - d).clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                self.blend(x, y, fill, cover);
                if width > 0.0 {
                    let inner = (0.5f32 - (d + width)).clamp(0.0, 1.0);
                    self.blend(x, y, line, cover - inner);
                }
            }
        }
    }

    /// A picture of straight RGBA, `size` pixels square, centred on `centre` (in points).
    fn picture(&mut self, centre: Pos2, rgba: &[u8], size: usize) {
        if rgba.len() != size * size * 4 {
            return;
        }
        let half = size as f32 / 2.0;
        let x0 = (centre.x * self.scale - half).round();
        let y0 = (centre.y * self.scale - half).round();
        for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
            let a = px[3] as f32 / 255.0;
            if a <= 0.0 {
                continue;
            }
            let (x, y) = (x0 + (i % size) as f32, y0 + (i / size) as f32);
            if x < 0.0 || y < 0.0 {
                continue;
            }
            let pre = |v: u8| (v as f32 * a).round() as u8;
            self.blend(x as usize, y as usize, Px([pre(px[0]), pre(px[1]), pre(px[2]), px[3]]), 1.0);
        }
    }

    /// One line of text, centred on `centre` (in points), cut to `max_w`.
    fn text(&mut self, centre: Pos2, text: &str, pt: f32, semibold: bool, face: &str, colour: Px, max_w: f32) {
        let px_h = -(pt * self.scale * 96.0 / 72.0).round() as i32;
        let face_w: Vec<u16> = face.encode_utf16().chain(Some(0)).take(32).collect();
        let mut face_buf = [0u16; 32];
        face_buf[..face_w.len()].copy_from_slice(&face_w);
        unsafe {
            let dc = CreateCompatibleDC(None);
            let font = CreateFontW(
                px_h,
                0,
                0,
                0,
                if semibold { FW_SEMIBOLD.0 as i32 } else { FW_NORMAL.0 as i32 },
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                FF_DONTCARE.0 as u32,
                windows::core::PCWSTR(face_buf.as_ptr()),
            );
            let old_font = SelectObject(dc, HGDIOBJ(font.0));
            let measure = |s: &str| -> f32 {
                let w: Vec<u16> = s.encode_utf16().collect();
                let mut sz = SIZE::default();
                let _ = GetTextExtentPoint32W(dc, &w, &mut sz);
                sz.cx as f32 / self.scale
            };
            let shown = super::text::middle_ellipsis(text, |t| measure(t) <= max_w);
            let w: Vec<u16> = shown.encode_utf16().collect();
            let mut sz = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, &w, &mut sz);
            let bw = sz.cx.max(1) + 4;
            let bh = sz.cy.max(1) + 4;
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
                std::slice::from_raw_parts_mut(bits.cast::<u8>(), (bw * bh * 4) as usize).fill(0);
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, windows::Win32::Foundation::COLORREF(0x00FF_FFFF));
                let _ = TextOutW(dc, 2, 2, &w);
                let ox = ((centre.x * self.scale) - sz.cx as f32 * 0.5).round() as i64 - 2;
                let oy = ((centre.y * self.scale) - sz.cy as f32 * 0.5).round() as i64 - 2;
                let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), (bw * bh * 4) as usize);
                for ty in 0..bh as usize {
                    for tx in 0..bw as usize {
                        let i = (ty * bw as usize + tx) * 4;
                        let cover = pixels[i].max(pixels[i + 1]).max(pixels[i + 2]) as f32 / 255.0;
                        let x = ox + tx as i64;
                        let y = oy + ty as i64;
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
    pub(super) fn bgra(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px {
            let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            out.extend_from_slice(&[b(p[2]), b(p[1]), b(p[0]), b(p[3])]);
        }
        out
    }

    #[cfg(test)]
    fn alpha_at(&self, x: usize, y: usize) -> f32 {
        self.px[y * self.w + x][3]
    }
}

/// The picture for dragging `items`, at `scale` pixels to the point.
pub(super) fn render(items: &[Entry], scale: f32) -> Option<Image> {
    let first = items.first()?;
    let p = Palette::current();
    let scale = scale.clamp(1.0, 4.0);
    let mut cv = Canvas::new(SIZE_PT, scale);
    let fill = Px::from_rgba(p.card, 240.0 / 255.0);
    let back = Px::from_rgba(Px::mix(p.card, p.bg, 0.5), 225.0 / 255.0);
    let line = Px::from_rgba(p.border, 1.0);
    // The cards behind, back to front.
    let behind = items.len().clamp(1, 3) - 1;
    for i in (1..=behind).rev() {
        cv.rounded(CARD.translate(STEP * i as f32), CARD_RADIUS, back, line, 1.0);
    }
    cv.rounded(CARD, CARD_RADIUS, fill, line, 1.0);
    // The first item's icon and name.
    let kind = super::rows::kind_of(first);
    let well = Rect::from_min_max(CARD.min + Vec2::splat(9.0), pos2(CARD.max.x - 9.0, CARD.max.y - 28.0));
    cv.rounded(
        well,
        CARD_RADIUS - 6.0,
        Px::from_rgba(p.surface0, 1.0),
        Px::TRANSPARENT,
        0.0,
    );
    let icon = super::rows::icon_px(38.0, scale);
    if let Some(rgba) = super::rows::tile_rgba(kind, icon) {
        cv.picture(well.center(), &rgba, icon as usize);
    }
    cv.text(
        pos2(CARD.center().x, CARD.max.y - 15.0),
        &first.name,
        11.5,
        false,
        "Segoe UI",
        Px::from_rgba(p.text, 1.0),
        CARD.width() - 18.0,
    );
    // How many.
    if items.len() > 1 {
        let n = if items.len() > 999 { "999+".to_owned() } else { items.len().to_string() };
        let w = (n.len() as f32 * 7.5).max(10.0);
        let at = pos2(CARD.max.x - 4.0, CARD.min.y + 2.0);
        let badge = Rect::from_center_size(at, vec2((w + 14.0).max(24.0), 24.0));
        cv.rounded(badge.expand(2.0), 14.0, fill, Px::TRANSPARENT, 0.0);
        cv.rounded(badge, 12.0, Px::from_rgba(p.accent, 1.0), Px::TRANSPARENT, 0.0);
        cv.text(badge.center(), &n, 12.0, true, "Segoe UI", Px::from_rgba(p.on_accent, 1.0), 60.0);
    }
    Some(Image {
        width: cv.w as u32,
        height: cv.h as u32,
        bgra: cv.bgra(),
        // The pointer holds the front card a little in from its top left.
        hotspot: (
            ((CARD.min.x + 24.0) * scale) as i32,
            ((CARD.min.y + 20.0) * scale) as i32,
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_shapes_have_soft_edges_and_solid_middles() {
        let mut cv = Canvas::new(vec2(40.0, 40.0), 2.0);
        cv.rounded(
            Rect::from_min_max(pos2(5.0, 5.0), pos2(35.0, 35.0)),
            8.0,
            Px::WHITE,
            Px::TRANSPARENT,
            0.0,
        );
        assert!((cv.alpha_at(40, 40) - 1.0).abs() < 1e-4, "the middle is solid");
        assert_eq!(cv.alpha_at(0, 0), 0.0, "outside is clear");
        // The very corner is cut away by the radius.
        assert!(cv.alpha_at(11, 11) < 0.05);
        // Along the corner's curve, pixels are partly covered.
        let edge: Vec<f32> = (10..20).map(|x| cv.alpha_at(x, 13)).collect();
        assert!(edge.iter().any(|&a| a > 0.05 && a < 0.95), "{edge:?}");
        let bytes = cv.bgra();
        assert_eq!(bytes.len(), 80 * 80 * 4);
        // A picture lands centred, and keeps the canvas premultiplied.
        let mut pic = Canvas::new(vec2(20.0, 20.0), 1.0);
        let red = [255u8, 0, 0, 128].repeat(4 * 4);
        pic.picture(pos2(10.0, 10.0), &red, 4);
        assert!((pic.alpha_at(9, 9) - 128.0 / 255.0).abs() < 0.01);
        assert_eq!(pic.alpha_at(7, 7), 0.0);
        for px in pic.bgra().as_chunks::<4>().0 {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }
        // Premultiplied: no channel above alpha.
        for px in bytes.as_chunks::<4>().0 {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }
    }
}
