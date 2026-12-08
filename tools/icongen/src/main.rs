//! Writes shellman's exe icons. Run from the repo root:
//!
//!     cargo run --manifest-path tools/icongen/Cargo.toml
//!
//! The drawing lives in `crates/icons` (the apps use it too, to follow the accent at run time).
//! This writes `assets/icons/<app>.ico` for every icon in the default accent, plus two pictures
//! for a quick look: `preview.png` (default accent, dark and light backgrounds; true size, then
//! 16 and 24 px blown up 4x) and `preview-accents.png` (the icons in several accents).

mod ico;

use shellman_icons::{render, Kind, DEFAULT_ACCENT};
use std::{fs, path::Path};

const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];
const ACCENTS: [[u8; 3]; 12] = [
    DEFAULT_ACCENT,
    [0, 103, 192],
    [28, 138, 76],
    [136, 64, 200],
    [204, 132, 0],
    [255, 220, 80],
    [0, 0, 0],
    [26, 26, 26],
    [128, 128, 128],
    [255, 255, 255],
    [16, 24, 80],
    [244, 244, 246],
];

fn main() {
    let dir = Path::new("assets/icons");
    fs::create_dir_all(dir).unwrap();
    for kind in Kind::ALL {
        let images: Vec<_> = SIZES.iter().map(|&s| (s, render(kind, s, DEFAULT_ACCENT))).collect();
        fs::write(dir.join(format!("{}.ico", kind.name())), ico::write(&images)).unwrap();
    }
    write_preview(&dir.join("preview.png"));
    write_accents(&dir.join("preview-accents.png"));
}

/// Over a background color, straight alpha.
fn blend(bg: [u8; 3], px: &[u8]) -> [u8; 3] {
    let a = px[3] as f32 / 255.0;
    [0, 1, 2].map(|k| (px[k] as f32 * a + bg[k] as f32 * (1.0 - a)) as u8)
}

/// A picture to fill in by `put`, which draws RGBA at a position over the band's background.
struct Sheet {
    w: u32,
    pixels: Vec<u8>,
}

impl Sheet {
    fn new(w: u32, h: u32) -> Self {
        Self { w, pixels: vec![0; (w * h * 3) as usize] }
    }

    fn fill(&mut self, x0: u32, y0: u32, w: u32, h: u32, bg: [u8; 3]) {
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let at = ((y * self.w + x) * 3) as usize;
                self.pixels[at..at + 3].copy_from_slice(&bg);
            }
        }
    }

    /// Draws a `size` px image enlarged `zoom` times (nearest) with its corner at (x, y).
    fn put(&mut self, x: u32, y: u32, rgba: &[u8], size: u32, zoom: u32, bg: [u8; 3]) {
        for dy in 0..size * zoom {
            for dx in 0..size * zoom {
                let src = (((dy / zoom) * size + dx / zoom) * 4) as usize;
                let at = (((y + dy) * self.w + x + dx) * 3) as usize;
                self.pixels[at..at + 3].copy_from_slice(&blend(bg, &rgba[src..src + 4]));
            }
        }
    }

    fn save(&self, path: &Path) {
        let h = self.pixels.len() as u32 / (self.w * 3);
        let mut enc = png::Encoder::new(fs::File::create(path).unwrap(), self.w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&self.pixels).unwrap();
    }
}

const DARK: [u8; 3] = [32, 32, 32];
const LIGHT: [u8; 3] = [243, 243, 243];

/// Per background, one column per icon: 96 px; then 48, 32, 24 and 16 px; then 16 and 24 px
/// blown up 4x. All at true size but the last row.
fn write_preview(path: &Path) {
    const COL: u32 = 184;
    const ROWS: [u32; 3] = [112, 64, 112];
    let band: u32 = ROWS.iter().sum();
    let w = 16 + COL * Kind::ALL.len() as u32;
    let mut sheet = Sheet::new(w, band * 2);
    for (half, bg) in [DARK, LIGHT].into_iter().enumerate() {
        let top = half as u32 * band;
        sheet.fill(0, top, w, band, bg);
        for (i, kind) in Kind::ALL.into_iter().enumerate() {
            let x0 = 16 + i as u32 * COL;
            let img = render(kind, 96, DEFAULT_ACCENT);
            sheet.put(x0, top + 8, &img, 96, 1, bg);
            let mut x = x0;
            for size in [48, 32, 24, 16] {
                sheet.put(x, top + ROWS[0] + (ROWS[1] - size) / 2, &render(kind, size, DEFAULT_ACCENT), size, 1, bg);
                x += size + 8;
            }
            let mut x = x0;
            for size in [16, 24] {
                let y = top + ROWS[0] + ROWS[1] + (ROWS[2] - size * 4) / 2;
                sheet.put(x, y, &render(kind, size, DEFAULT_ACCENT), size, 4, bg);
                x += size * 4 + 8;
            }
        }
    }
    sheet.save(path);
}

/// One row per accent; each icon at 48, 24 and 16 px, on dark (left) and light (right).
fn write_accents(path: &Path) {
    const BAND: u32 = 64;
    const SHOWN: [u32; 3] = [48, 24, 16];
    let cell = SHOWN.iter().map(|s| s + 6).sum::<u32>() + 10;
    let half = 16 + cell * Kind::ALL.len() as u32;
    let mut sheet = Sheet::new(half * 2, BAND * ACCENTS.len() as u32);
    for (row, accent) in ACCENTS.iter().enumerate() {
        for (side, bg) in [DARK, LIGHT].into_iter().enumerate() {
            let mut x = side as u32 * half + 16;
            sheet.fill(side as u32 * half, row as u32 * BAND, half, BAND, bg);
            for kind in Kind::ALL {
                for size in SHOWN {
                    let img = render(kind, size, *accent);
                    sheet.put(x, row as u32 * BAND + (BAND - size) / 2, &img, size, 1, bg);
                    x += size + 6;
                }
                x += 10;
            }
        }
    }
    sheet.save(path);
}
