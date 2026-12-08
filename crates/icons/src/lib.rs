//! Shellman's own app icons ("Neon"), drawn in whatever accent color is asked for: SVG templates
//! (`svg/`) coloured from the accent and rasterised with resvg. `tools/icongen` uses this for the
//! committed `.ico` files; the apps use it at run time so their icons follow the user's accent.

mod art;
mod color;

pub use art::{render, Kind};

/// The accent the committed `.ico` files are drawn in (the default rose).
pub const DEFAULT_ACCENT: [u8; 3] = [196, 54, 78];

#[cfg(test)]
mod tests {
    use super::*;

    fn at(px: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    }

    fn lum(c: [u8; 4]) -> f32 {
        let lin = |v: u8| {
            let c = v as f32 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
    }

    /// WCAG contrast ratio.
    fn contrast(a: [u8; 4], b: [u8; 4]) -> f32 {
        let (hi, lo) = if lum(a) > lum(b) { (lum(a), lum(b)) } else { (lum(b), lum(a)) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn size_and_alpha_are_right() {
        let px = render(Kind::Files, 32, DEFAULT_ACCENT);
        assert_eq!(px.len(), 32 * 32 * 4);
        // The plate's rounded corner is clear, its middle solid.
        assert_eq!(px[3], 0);
        assert_eq!(px[(16 * 32 + 16) * 4 + 3], 255);
        assert!(render(Kind::Files, 0, DEFAULT_ACCENT).is_empty());
    }

    #[test]
    fn every_kind_renders_at_every_size() {
        for kind in Kind::ALL {
            for size in [16, 24, 32, 48, 256] {
                let px = render(kind, size, DEFAULT_ACCENT);
                assert_eq!(px.len(), (size * size * 4) as usize, "{kind:?} {size}");
                let last = size - 1;
                for (x, y) in [(0, 0), (last, 0), (0, last), (last, last)] {
                    assert_eq!(at(&px, size, x, y)[3], 0, "{kind:?} {size}: corner ({x}, {y}) is not clear");
                }
                assert_eq!(at(&px, size, size / 2, size / 2)[3], 255, "{kind:?} {size}: middle is not solid");
                // A glyph stands out from the plate: something inside is far brighter than the plate's
                // edge just inside the rim, on the left halfway down.
                let plate = at(&px, size, size * 8 / 100, size / 2);
                let brightest = (size / 5..size * 4 / 5)
                    .flat_map(|y| (size / 5..size * 4 / 5).map(move |x| (x, y)))
                    .map(|(x, y)| at(&px, size, x, y))
                    .max_by(|a, b| lum(*a).total_cmp(&lum(*b)))
                    .unwrap();
                assert!(contrast(brightest, plate) > 4.5, "{kind:?} {size}: {brightest:?} on {plate:?}");
            }
        }
    }

    #[test]
    fn a_different_accent_gives_different_pixels() {
        for kind in Kind::ALL {
            for size in [16, 48] {
                assert_ne!(render(kind, size, DEFAULT_ACCENT), render(kind, size, [0, 103, 192]), "{kind:?} {size}");
            }
        }
    }

    #[test]
    fn light_white_and_black_accents_stay_legible() {
        for accent in [[255, 220, 80], [255, 255, 255], [0, 0, 0], [26, 26, 26], [244, 244, 246], [16, 24, 80]] {
            for kind in Kind::ALL {
                let px = render(kind, 64, accent);
                // The plate stays dark graphite whatever the accent...
                let plate = at(&px, 64, 5, 32);
                assert!(lum(plate) < 0.08, "{kind:?} {accent:?}: plate {plate:?}");
                // ...and the glyph bright on it.
                let brightest = (12..52)
                    .flat_map(|y| (12..52).map(move |x| (x, y)))
                    .map(|(x, y)| at(&px, 64, x, y))
                    .max_by(|a, b| lum(*a).total_cmp(&lum(*b)))
                    .unwrap();
                assert!(contrast(brightest, plate) > 6.0, "{kind:?} {accent:?}: {brightest:?} on {plate:?}");
            }
        }
    }

    #[test]
    fn the_shellman_pane_is_light_on_the_graphite_plate() {
        // The white pane (16..70 x 26..62 of 100) over the plate's left edge, in a few accents.
        for accent in [DEFAULT_ACCENT, [0, 0, 0], [255, 255, 255], [255, 220, 80]] {
            let px = render(Kind::Shellman, 100, accent);
            let pane = at(&px, 100, 40, 48);
            let plate = at(&px, 100, 8, 50);
            assert!(lum(pane) > 0.35, "{accent:?}: pane {pane:?}");
            assert!(contrast(pane, plate) > 7.0, "{accent:?}: {pane:?} on {plate:?}");
        }
    }

    /// Run with `cargo test -p shellman-icons -- --ignored --nocapture` (the dev profile optimises
    /// this crate and resvg already).
    #[test]
    #[ignore]
    fn timing() {
        for size in [16, 32, 96, 256] {
            let start = std::time::Instant::now();
            for kind in Kind::ALL {
                render(kind, size, DEFAULT_ACCENT);
            }
            println!("{size} px: {:?} per icon", start.elapsed() / Kind::ALL.len() as u32);
        }
    }
}
