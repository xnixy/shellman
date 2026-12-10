//! A picture in memory: rows of BGRA pixels, straight (not premultiplied) alpha, top row first.
//! The order is the one desktop duplication delivers and GPUI's images take, so a capture goes
//! to the screen without a pass over its pixels.

use crate::geom::{Piece, Rect};

/// Pixels held elsewhere (a capture already handed to GPUI), in the same layout as a [`Bitmap`].
#[derive(Clone, Copy)]
pub struct Pixels<'a> {
    pub width: u32,
    pub height: u32,
    pub bgra: &'a [u8],
}

#[derive(Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl std::fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Bitmap({}x{})", self.width, self.height)
    }
}

impl Bitmap {
    /// All transparent.
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height, bgra: vec![0; (width as usize) * (height as usize) * 4] }
    }

    #[cfg(test)]
    pub fn filled(width: u32, height: u32, px: [u8; 4]) -> Self {
        Self { width, height, bgra: px.repeat((width as usize) * (height as usize)) }
    }

    pub fn pixels(&self) -> Pixels<'_> {
        Pixels { width: self.width, height: self.height, bgra: &self.bgra }
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y as usize) * (self.width as usize) + x as usize) * 4;
        [self.bgra[i], self.bgra[i + 1], self.bgra[i + 2], self.bgra[i + 3]]
    }

    /// A snip of `size` put together from the monitors' captures (`sources`, by the pieces'
    /// `screen`). Pixels no piece covers stay transparent.
    pub fn stitch(size: (i32, i32), pieces: &[Piece], sources: &[Pixels]) -> Bitmap {
        let (w, h) = (size.0.max(0) as u32, size.1.max(0) as u32);
        let mut out = Bitmap::new(w, h);
        for p in pieces {
            let Some(src) = sources.get(p.screen) else { continue };
            // Kept inside both pictures, whatever the piece says.
            let bounds = Rect::new(0, 0, src.width as i32, src.height as i32);
            let Some(s) = p.src.intersect(&bounds) else { continue };
            let (dx, dy) = (p.dst.0 + (s.left - p.src.left), p.dst.1 + (s.top - p.src.top));
            let fit = Rect::new(dx, dy, dx + s.width(), dy + s.height()).intersect(&Rect::new(0, 0, w as i32, h as i32));
            let Some(d) = fit else { continue };
            let (sx, sy) = (s.left + (d.left - dx), s.top + (d.top - dy));
            let len = d.width() as usize * 4;
            for row in 0..d.height() {
                let si = ((sy + row) as usize * src.width as usize + sx as usize) * 4;
                let di = ((d.top + row) as usize * w as usize + d.left as usize) * 4;
                out.bgra[di..di + len].copy_from_slice(&src.bgra[si..si + len]);
            }
        }
        out
    }

    /// Leaves only what lies inside the closed shape `outline` (points in this picture's pixels,
    /// even-odd rule, tested at each pixel's centre); the rest becomes transparent.
    pub fn keep_inside(&mut self, outline: &[(f32, f32)]) {
        if outline.len() < 3 {
            return;
        }
        let w = self.width as usize;
        let mut crossings: Vec<f32> = Vec::new();
        for y in 0..self.height as usize {
            let cy = y as f32 + 0.5;
            crossings.clear();
            for (i, &(x0, y0)) in outline.iter().enumerate() {
                let (x1, y1) = outline[(i + 1) % outline.len()];
                if (y0 <= cy) != (y1 <= cy) {
                    crossings.push(x0 + (cy - y0) / (y1 - y0) * (x1 - x0));
                }
            }
            crossings.sort_by(f32::total_cmp);
            let row = &mut self.bgra[y * w * 4..(y + 1) * w * 4];
            let mut inside_from = None::<usize>;
            let mut keep = vec![false; w];
            for (k, &x) in crossings.iter().enumerate() {
                // The first pixel whose centre lies past the crossing.
                let at = (x - 0.5).ceil().clamp(0.0, w as f32) as usize;
                if k % 2 == 0 {
                    inside_from = Some(at);
                } else if let Some(from) = inside_from.take() {
                    keep[from..at.max(from)].iter_mut().for_each(|k| *k = true);
                }
            }
            for (x, kept) in keep.iter().enumerate() {
                if !kept {
                    row[x * 4..x * 4 + 4].copy_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
    }

    /// A smaller copy at most `max_w` x `max_h`, each pixel the average of those it covers (never
    /// enlarged).
    pub fn thumbnail(&self, max_w: u32, max_h: u32) -> Bitmap {
        let (fw, fh) = crate::geom::fit(self.width as f32, self.height as f32, max_w as f32, max_h as f32);
        let (tw, th) = ((fw.round() as u32).max(1), (fh.round() as u32).max(1));
        if self.width == 0 || self.height == 0 {
            return Bitmap::new(0, 0);
        }
        if (tw, th) == (self.width, self.height) {
            return self.clone();
        }
        let mut out = Bitmap::new(tw, th);
        for ty in 0..th {
            let y0 = (ty as u64 * self.height as u64 / th as u64) as u32;
            let y1 = (((ty + 1) as u64 * self.height as u64).div_ceil(th as u64) as u32).max(y0 + 1);
            for tx in 0..tw {
                let x0 = (tx as u64 * self.width as u64 / tw as u64) as u32;
                let x1 = (((tx + 1) as u64 * self.width as u64).div_ceil(tw as u64) as u32).max(x0 + 1);
                // Colour weighted by alpha, so transparent pixels lend no colour to the edge.
                let mut sum = [0u64; 4];
                for y in y0..y1 {
                    for x in x0..x1 {
                        let p = self.pixel(x, y);
                        let a = p[3] as u64;
                        sum[0] += p[0] as u64 * a;
                        sum[1] += p[1] as u64 * a;
                        sum[2] += p[2] as u64 * a;
                        sum[3] += a;
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)) as u64;
                let px = if sum[3] == 0 {
                    [0, 0, 0, 0]
                } else {
                    [(sum[0] / sum[3]) as u8, (sum[1] / sum[3]) as u8, (sum[2] / sum[3]) as u8, (sum[3] / n) as u8]
                };
                let i = ((ty * tw + tx) * 4) as usize;
                out.bgra[i..i + 4].copy_from_slice(&px);
            }
        }
        out
    }

    /// The pixels as RGBA, for encoders.
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut out = self.bgra.clone();
        for px in out.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        out
    }

    #[cfg(test)]
    /// From RGBA pixels.
    pub fn from_rgba(width: u32, height: u32, mut rgba: Vec<u8>) -> Bitmap {
        for px in rgba.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        Bitmap { width, height, bgra: rgba }
    }

    #[cfg(test)]
    /// Whether every pixel is opaque (a free-form snip is not).
    pub fn is_opaque(&self) -> bool {
        self.bgra.chunks_exact(4).all(|p| p[3] == 255)
    }

    /// The part inside `r` (this picture's pixels, cut to it).
    pub fn crop(&self, r: &Rect) -> Bitmap {
        let Some(r) = r.intersect(&Rect::new(0, 0, self.width as i32, self.height as i32)) else {
            return Bitmap::new(0, 0);
        };
        let piece = Piece { screen: 0, src: r, dst: (0, 0) };
        Bitmap::stitch((r.width(), r.height()), &[piece], &[self.pixels()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each pixel's blue and green say where it came from; red says which picture.
    fn marked(w: u32, h: u32, id: u8) -> Bitmap {
        let mut b = Bitmap::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                b.bgra[i..i + 4].copy_from_slice(&[x as u8, y as u8, id, 255]);
            }
        }
        b
    }

    #[test]
    fn stitching_puts_each_piece_where_it_goes() {
        let a = marked(10, 10, 1);
        let b = marked(10, 10, 2);
        let pieces = [
            Piece { screen: 0, src: Rect::new(8, 2, 10, 6), dst: (0, 0) },
            Piece { screen: 1, src: Rect::new(0, 0, 3, 2), dst: (2, 2) },
        ];
        let s = Bitmap::stitch((5, 4), &pieces, &[a.pixels(), b.pixels()]);
        assert_eq!((s.width, s.height), (5, 4));
        assert_eq!(s.pixel(0, 0), [8, 2, 1, 255]);
        assert_eq!(s.pixel(1, 3), [9, 5, 1, 255]);
        assert_eq!(s.pixel(2, 2), [0, 0, 2, 255]);
        assert_eq!(s.pixel(4, 3), [2, 1, 2, 255]);
        // Covered by neither: transparent.
        assert_eq!(s.pixel(3, 0), [0, 0, 0, 0]);
    }

    #[test]
    fn stitching_ignores_what_lies_outside_either_picture() {
        let a = marked(4, 4, 1);
        let pieces = [Piece { screen: 0, src: Rect::new(2, 2, 9, 9), dst: (1, 1) }, Piece { screen: 5, src: Rect::new(0, 0, 1, 1), dst: (0, 0) }];
        let s = Bitmap::stitch((3, 3), &pieces, &[a.pixels()]);
        assert_eq!(s.pixel(1, 1), [2, 2, 1, 255]);
        assert_eq!(s.pixel(2, 2), [3, 3, 1, 255]);
        assert_eq!(s.pixel(0, 0), [0, 0, 0, 0]);
        assert_eq!(a.crop(&Rect::new(3, 3, 10, 10)).pixel(0, 0), [3, 3, 1, 255]);
        assert_eq!(a.crop(&Rect::new(5, 5, 10, 10)).width, 0);
    }

    #[test]
    fn a_free_form_keeps_what_is_inside() {
        let mut b = Bitmap::filled(10, 10, [9, 9, 9, 255]);
        // A triangle: its top-left half.
        b.keep_inside(&[(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)]);
        assert_eq!(b.pixel(1, 1), [9, 9, 9, 255]);
        assert_eq!(b.pixel(8, 0), [9, 9, 9, 255]);
        assert_eq!(b.pixel(8, 8), [0, 0, 0, 0]);
        assert_eq!(b.pixel(9, 1), [0, 0, 0, 0]);
        assert!(!b.is_opaque());
        // Too few points to be a shape: nothing changes.
        let mut c = Bitmap::filled(3, 3, [1, 2, 3, 255]);
        c.keep_inside(&[(0.0, 0.0), (2.0, 2.0)]);
        assert!(c.is_opaque());
    }

    #[test]
    fn a_shape_crossing_itself_uses_even_odd() {
        // A bow tie (corner to corner, down the right edge, corner to corner, up the left edge)
        // keeps both its lobes and leaves out the space above and below the crossing.
        let mut b = Bitmap::filled(10, 10, [1, 1, 1, 255]);
        b.keep_inside(&[(0.0, 0.0), (10.0, 10.0), (10.0, 0.0), (0.0, 10.0)]);
        assert_eq!(b.pixel(1, 5), [1, 1, 1, 255], "the left lobe");
        assert_eq!(b.pixel(8, 5), [1, 1, 1, 255], "the right lobe");
        assert_eq!(b.pixel(5, 1), [0, 0, 0, 0], "above the crossing");
        assert_eq!(b.pixel(5, 8), [0, 0, 0, 0], "below the crossing");
    }

    #[test]
    fn thumbnails_average_and_keep_the_shape() {
        let mut b = Bitmap::new(4, 2);
        // Left half white, right half black, all opaque.
        for y in 0..2 {
            for x in 0..4 {
                let v = if x < 2 { 255 } else { 0 };
                let i = ((y * 4 + x) * 4) as usize;
                b.bgra[i..i + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        let t = b.thumbnail(2, 2);
        assert_eq!((t.width, t.height), (2, 1));
        assert_eq!(t.pixel(0, 0), [255, 255, 255, 255]);
        assert_eq!(t.pixel(1, 0), [0, 0, 0, 255]);
        let half = Bitmap::filled(2, 2, [200, 100, 50, 255]);
        let mut mixed = half.clone();
        mixed.bgra[4..8].copy_from_slice(&[0, 0, 0, 0]);
        // A transparent pixel lends no colour, only its alpha.
        assert_eq!(mixed.thumbnail(1, 1).pixel(0, 0), [200, 100, 50, 191]);
        assert_eq!(half.thumbnail(10, 10), half, "never enlarged");
    }

    #[test]
    fn rgba_round_trips() {
        let b = marked(3, 2, 7);
        let rgba = b.to_rgba();
        assert_eq!(&rgba[4..8], &[7, 0, 1, 255]);
        assert_eq!(Bitmap::from_rgba(3, 2, rgba), b);
    }
}
