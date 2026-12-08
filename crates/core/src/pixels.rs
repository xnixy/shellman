//! A picture in memory: RGBA pixels premultiplied by alpha, rows top to bottom. What the shell's
//! bitmaps and the SVG rasteriser hand over, before a UI turns it into a texture.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// Width and height in pixels.
    pub size: [usize; 2],
    /// `[r, g, b, a]`, premultiplied, `size[0] * size[1]` of them.
    pub pixels: Vec<[u8; 4]>,
}

impl Image {
    /// `size` pixels all of one premultiplied colour.
    pub fn new(size: [usize; 2], fill: [u8; 4]) -> Self {
        Self { size, pixels: vec![fill; size[0] * size[1]] }
    }

    /// From premultiplied RGBA bytes, four per pixel.
    pub fn from_rgba_premultiplied(size: [usize; 2], rgba: &[u8]) -> Self {
        let pixels = rgba.as_chunks::<4>().0.to_vec();
        Self { size, pixels }
    }

    /// `(width, height, straight RGBA bytes)`: each colour divided back out of its alpha, where
    /// the alpha is neither 0 nor 255.
    pub fn into_unmultiplied(self) -> (u32, u32, Vec<u8>) {
        let [w, h] = self.size;
        let mut rgba = Vec::with_capacity(w * h * 4);
        for [mut r, mut g, mut b, a] in self.pixels {
            if a > 0 && a < 255 {
                let a16 = a as u16;
                r = ((r as u16 * 255) / a16).min(255) as u8;
                g = ((g as u16 * 255) / a16).min(255) as u8;
                b = ((b as u16 * 255) / a16).min(255) as u8;
            }
            rgba.extend_from_slice(&[r, g, b, a]);
        }
        (w as u32, h as u32, rgba)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unmultiplies_only_the_partly_clear() {
        let img = Image::from_rgba_premultiplied([3, 1], &[100, 50, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0]);
        assert_eq!(img.pixels.len(), 3);
        let (w, h, rgba) = img.into_unmultiplied();
        assert_eq!((w, h), (3, 1));
        assert_eq!(rgba, vec![199, 99, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0]);
    }
}
