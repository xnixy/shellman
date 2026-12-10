//! Rounded, turned cards: a stack's three overlapped pictures, and a fan item's round picture.
//! GPUI draws pictures only upright, so a card is drawn here pixel by pixel into a picture of its
//! own (its soft shadow, its fill or the item's preview, its 1 px rim and an icon on it), each
//! edge from its distance to the card's turned outline for smooth corners, and that picture is
//! laid upright on the shelf.
//!
//! Each shelf window keeps the cards it drew last ([`Cards`]); a card not drawn in a frame is
//! taken out of the window's atlas, so pictures of items gone from the shelf do not pile up.

use crate::geom::{pos2, Pos2, Rect, Vec2};
use crate::thumbs::Pic;
use gpui::{Bounds, Corners, RenderImage, Window};
use shellman_ui::theme::Color32;
use std::collections::HashMap;
use std::sync::Arc;

/// What fills a card.
#[derive(Clone)]
pub enum Fill {
    Color(Color32),
    /// A picture, the part of it in `uv` (0 to 1), covering the card.
    Picture(Arc<Pic>, Rect),
}

/// One card to draw.
#[derive(Clone)]
pub struct Card {
    pub size: f32,
    pub radius: f32,
    /// Turned by this many radians, clockwise.
    pub angle: f32,
    pub fill: Fill,
    /// The 1 px line around it; none for a plain tile.
    pub rim: Option<Color32>,
    /// The soft shadow under it (never in high contrast).
    pub shadow: bool,
    /// A picture laid on it, turned with it: an icon `side` points across at its longer side.
    pub icon: Option<(Arc<Pic>, f32)>,
    /// Dims all of it, 0 to 1.
    pub opacity: f32,
}

impl Card {
    /// What makes two cards look the same, for the cache.
    fn key(&self, scale: f32) -> Key {
        let pic = |p: &Pic| p.serial;
        let col = |c: Color32| u32::from_be_bytes(c.to_array());
        let (fill, uv) = match &self.fill {
            Fill::Color(c) => (col(*c) as u64, [0; 4]),
            Fill::Picture(p, uv) => (pic(p) | 1 << 63, [uv.min.x, uv.min.y, uv.max.x, uv.max.y].map(f32::to_bits)),
        };
        Key {
            numbers: [self.size, self.radius, self.angle, self.opacity, scale].map(f32::to_bits),
            fill,
            uv,
            rim: self.rim.map(col),
            shadow: self.shadow,
            icon: self.icon.as_ref().map(|(p, s)| (pic(p), s.to_bits())),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    numbers: [u32; 5],
    fill: u64,
    uv: [u32; 4],
    rim: Option<u32>,
    shadow: bool,
    icon: Option<(u64, u32)>,
}

/// The part of a `size` picture that covers a square without stretching: its middle.
pub fn cover_uv(size: Vec2) -> Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    }
    let (w, h) = (size.x, size.y);
    if w > h {
        let cut = (1.0 - h / w) / 2.0;
        Rect::from_min_max(pos2(cut, 0.0), pos2(1.0 - cut, 1.0))
    } else {
        let cut = (1.0 - w / h) / 2.0;
        Rect::from_min_max(pos2(0.0, cut), pos2(1.0, 1.0 - cut))
    }
}

/// [`cover_uv`] for a picture.
pub fn cover(p: &Pic) -> Rect {
    cover_uv(Vec2::new(p.w as f32, p.h as f32))
}

fn turn(v: Vec2, angle: f32) -> Vec2 {
    let (s, c) = angle.sin_cos();
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}

/// How far `p` is outside an upright rounded box of half size `half` and corner `radius`,
/// centred on the origin (negative inside).
fn distance(p: Vec2, half: Vec2, radius: f32) -> f32 {
    let r = radius.clamp(0.0, half.x.min(half.y));
    let q = Vec2::new(p.x.abs() - half.x + r, p.y.abs() - half.y + r);
    Vec2::new(q.x.max(0.0), q.y.max(0.0)).length() + q.x.max(q.y).min(0.0) - r
}

/// Shadow layers, as the mockup's `0 4px 10px #0003`: faint copies growing outward, each one
/// a little bigger, which add up to a blurred edge.
const LAYERS: usize = 8;

/// A drawn card: straight BGRA pixels, and how far its picture reaches from the card's centre
/// (points) on every side.
pub struct Drawn {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
    pub reach: f32,
}

/// Draws `card` at `scale` pixels per point.
pub fn draw(card: &Card, scale: f32, high_contrast: bool) -> Drawn {
    let scale = scale.clamp(0.5, 8.0);
    let half = Vec2::splat(card.size / 2.0);
    let blur = (card.size * 0.22).clamp(3.0, 9.0);
    let drop = blur * 0.45;
    let shadow = card.shadow && !high_contrast;
    let reach = half.length() + if shadow { blur + drop } else { 0.0 } + 2.0;
    let side = (2.0 * reach * scale).ceil() as usize;
    let mut px = vec![[0.0f32; 4]; side * side];
    let opacity = card.opacity.clamp(0.0, 1.0);
    let over = |d: &mut [f32; 4], src: [f32; 4], k: f32| {
        // `src` is premultiplied.
        let a = src[3] * k;
        for i in 0..3 {
            d[i] = src[i] * k + d[i] * (1.0 - a);
        }
        d[3] = a + d[3] * (1.0 - a);
    };
    let premul = |c: Color32| {
        let [r, g, b, a] = c.to_srgba_unmultiplied();
        let a = a as f32 / 255.0;
        [r as f32 / 255.0 * a, g as f32 / 255.0 * a, b as f32 / 255.0 * a, a]
    };
    let shadow_col = [0.0, 0.0, 0.0, 9.0 / 255.0];
    let line = 1.0 * scale;
    for y in 0..side {
        for x in 0..side {
            // This pixel's centre in points from the card's centre, and in the card's own turn.
            let p = Vec2::new((x as f32 + 0.5) / scale - reach, (y as f32 + 0.5) / scale - reach);
            let local = turn(p, -card.angle);
            let d = &mut px[y * side + x];
            if shadow {
                let shifted = turn(Vec2::new(p.x, p.y - drop), -card.angle);
                for i in 0..LAYERS {
                    let grow = blur * (i as f32 + 1.0) / LAYERS as f32 - blur * 0.35;
                    let dist = distance(shifted, half + Vec2::splat(grow), card.radius + grow) * scale;
                    let k = (0.5 - dist).clamp(0.0, 1.0);
                    if k > 0.0 {
                        over(d, shadow_col, k * opacity);
                    }
                }
            }
            let dist = distance(local, half, card.radius) * scale;
            let cover = (0.5 - dist).clamp(0.0, 1.0);
            if cover > 0.0 {
                let src = match &card.fill {
                    Fill::Color(c) => premul(*c),
                    Fill::Picture(pic, uv) => {
                        let t = Vec2::new((local.x / card.size + 0.5).clamp(0.0, 1.0), (local.y / card.size + 0.5).clamp(0.0, 1.0));
                        pic.sample(uv.min.x + uv.width() * t.x, uv.min.y + uv.height() * t.y, true)
                    }
                };
                over(d, src, cover * opacity);
            }
            if let Some(rim) = card.rim {
                let k = (line / 2.0 + 0.5 - dist.abs()).clamp(0.0, 1.0);
                if k > 0.0 {
                    over(d, premul(rim), k * opacity);
                }
            }
            if let Some((pic, fit)) = &card.icon {
                let longer = pic.w.max(pic.h).max(1) as f32;
                let (iw, ih) = (pic.w as f32 * fit / longer, pic.h as f32 * fit / longer);
                if local.x.abs() <= iw / 2.0 + 1.0 && local.y.abs() <= ih / 2.0 + 1.0 {
                    let src = pic.sample(local.x / iw + 0.5, local.y / ih + 0.5, false);
                    over(d, src, opacity);
                }
            }
        }
    }
    let mut bgra = Vec::with_capacity(side * side * 4);
    for p in &px {
        // Straight alpha, as GPUI's pictures are.
        let a = p[3].clamp(0.0, 1.0);
        let un = |v: f32| if a > 0.0 { ((v / a).clamp(0.0, 1.0) * 255.0).round() as u8 } else { 0 };
        bgra.extend_from_slice(&[un(p[2]), un(p[1]), un(p[0]), (a * 255.0).round() as u8]);
    }
    Drawn { w: side as u32, h: side as u32, bgra, reach }
}

fn render_image(d: Drawn) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(d.w, d.h, d.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// A card ready to lay on the window: its picture and the square it covers, centred on the
/// card's centre (points).
#[derive(Clone)]
pub struct Placed {
    pub image: Arc<RenderImage>,
    pub center: Pos2,
    pub reach: f32,
}

impl Placed {
    /// Paints it, in a canvas's paint (the shelf lays its window out in window points).
    pub fn paint(&self, window: &mut Window) {
        let r = self.reach;
        let bounds = Bounds::new(gpui::point(gpui::px(self.center.x - r), gpui::px(self.center.y - r)), gpui::size(gpui::px(2.0 * r), gpui::px(2.0 * r)));
        let _ = window.paint_image(bounds, bounds, Corners::default(), self.image.clone(), 0, false);
    }
}

/// One window's cards: drawn once, kept while they keep being shown.
#[derive(Default)]
pub struct Cards {
    kept: HashMap<Key, (Arc<RenderImage>, f32)>,
    used: Vec<Key>,
}

impl Cards {
    /// The card's picture, drawn now if it was not shown last frame.
    pub fn get(&mut self, card: &Card, center: Pos2, scale: f32, high_contrast: bool) -> Option<Placed> {
        let key = card.key(scale);
        self.used.push(key.clone());
        if let Some((image, reach)) = self.kept.get(&key) {
            return Some(Placed { image: image.clone(), center, reach: *reach });
        }
        let drawn = draw(card, scale, high_contrast);
        let reach = drawn.reach;
        let image = render_image(drawn)?;
        self.kept.insert(key, (image.clone(), reach));
        Some(Placed { image, center, reach })
    }

    /// Ends a frame: the cards not asked for in it leave the window's atlas.
    pub fn end_frame(&mut self, window: &mut Window) {
        let used = std::mem::take(&mut self.used);
        let gone: Vec<Key> = self.kept.keys().filter(|k| !used.contains(k)).cloned().collect();
        for k in gone {
            if let Some((image, _)) = self.kept.remove(&k) {
                let _ = window.drop_image(image);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_and_tall_pictures_are_cropped_to_their_middle() {
        let wide = cover_uv(Vec2::new(200.0, 100.0));
        assert_eq!((wide.min.x, wide.max.x, wide.min.y, wide.max.y), (0.25, 0.75, 0.0, 1.0));
        let tall = cover_uv(Vec2::new(100.0, 400.0));
        assert_eq!((tall.min.y, tall.max.y), (0.375, 0.625));
        let square = cover_uv(Vec2::new(64.0, 64.0));
        assert_eq!(square, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)));
    }

    #[test]
    fn turning_keeps_lengths() {
        let v = turn(Vec2::new(3.0, 4.0), 0.7);
        assert!((v.length() - 5.0).abs() < 1e-4);
    }

    #[test]
    fn the_distance_is_zero_on_the_edge_and_rounds_the_corners() {
        let half = Vec2::new(20.0, 15.0);
        assert!((distance(Vec2::new(20.0, 0.0), half, 8.0)).abs() < 1e-4);
        assert!(distance(Vec2::ZERO, half, 8.0) < 0.0);
        // The box's corner point is outside the rounded corner.
        assert!(distance(Vec2::new(20.0, 15.0), half, 8.0) > 1.0);
        // A radius past half the shorter side is a capsule, not a mess.
        assert!((distance(Vec2::new(0.0, 15.0), half, 99.0)).abs() < 1e-4);
    }

    fn alpha(d: &Drawn, x: usize, y: usize) -> u8 {
        d.bgra[(y * d.w as usize + x) * 4 + 3]
    }

    #[test]
    fn a_turned_card_is_solid_in_the_middle_soft_at_its_edge_and_clear_outside() {
        let card = Card { size: 40.0, radius: 10.0, angle: 0.3, fill: Fill::Color(Color32::WHITE), rim: Some(Color32::BLACK), shadow: true, icon: None, opacity: 1.0 };
        let d = draw(&card, 2.0, false);
        assert_eq!(d.w, d.h);
        assert_eq!(d.bgra.len(), (d.w * d.h * 4) as usize);
        let mid = d.w as usize / 2;
        assert_eq!(alpha(&d, mid, mid), 255);
        assert_eq!(&d.bgra[(mid * d.w as usize + mid) * 4..][..3], &[255, 255, 255]);
        assert_eq!(alpha(&d, 0, 0), 0);
        // Somewhere along a row through the middle the edge is partly covered (shadow or rim).
        let row: Vec<u8> = (0..d.w as usize).map(|x| alpha(&d, x, mid)).collect();
        assert!(row.iter().any(|a| *a > 0 && *a < 255), "{row:?}");
        // High contrast has no shadow: the picture is smaller.
        assert!(draw(&card, 2.0, true).w < d.w);
        // Half opacity: half the alpha (without the shadow, which shows through a faint card).
        let faint = draw(&Card { opacity: 0.5, shadow: false, ..card }, 2.0, false);
        assert!((alpha(&faint, mid, mid) as i32 - 128).abs() <= 1);
    }

    #[test]
    fn a_picture_fills_the_card_and_an_icon_sits_on_it() {
        let red = Arc::new(Pic { w: 4, h: 2, rgba: [255, 0, 0, 255].repeat(8), serial: 7 });
        let card = Card { size: 20.0, radius: 4.0, angle: 0.0, fill: Fill::Picture(red.clone(), cover(&red)), rim: None, shadow: false, icon: None, opacity: 1.0 };
        let d = draw(&card, 1.0, false);
        let mid = d.w as usize / 2;
        assert_eq!(&d.bgra[(mid * d.w as usize + mid) * 4..][..4], &[0, 0, 255, 255]);
        let blue = Arc::new(Pic { w: 2, h: 2, rgba: [0, 0, 255, 255].repeat(4), serial: 8 });
        let paper = Card { fill: Fill::Color(Color32::WHITE), icon: Some((blue, 10.0)), ..card };
        let d = draw(&paper, 1.0, false);
        assert_eq!(&d.bgra[(mid * d.w as usize + mid) * 4..][..4], &[255, 0, 0, 255]);
        // Away from the icon, the paper.
        assert_eq!(&d.bgra[(mid * d.w as usize + mid - 8) * 4..][..4], &[255, 255, 255, 255]);
    }
}
