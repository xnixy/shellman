//! The colour maths of the Neon icons: every colour is an oklch colour whose hue is turned from the
//! accent's (or, for a semantic colour such as the folder's amber, a fixed hue), written into the
//! SVG as `#rrggbbaa`.

/// sRGB (0..255) to OKLab.
fn oklab(rgb: [u8; 3]) -> [f32; 3] {
    let lin = rgb.map(|v| {
        let c = v as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    let [r, g, b] = lin;
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// The accent's oklch hue in degrees. A grey (black, white) has none; like CSS's relative colour
/// syntax, that counts as 0.
pub fn hue(accent: [u8; 3]) -> f32 {
    let [_, a, b] = oklab(accent);
    if a.hypot(b) < 2e-3 {
        0.0
    } else {
        b.atan2(a).to_degrees().rem_euclid(360.0)
    }
}

/// oklch to sRGB (0..255), clipped to the gamut the way a browser shows it.
pub fn oklch_to_srgb(l: f32, c: f32, h: f32) -> [u8; 3] {
    let (sin, cos) = h.to_radians().sin_cos();
    let (a, b) = (c * cos, c * sin);
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let lin = [
        4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_,
        -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_,
        -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_,
    ];
    lin.map(|v| {
        let v = v.clamp(0.0, 1.0);
        let e = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (e * 255.0 + 0.5) as u8
    })
}

/// One colour token of a template, `L C H A` where H is `r<turn>` (the accent's hue turned by that
/// many degrees) or `a<hue>` (a fixed hue), as `#rrggbbaa`. A turned colour that is not already very
/// light is lifted near yellow (hue 100), so a turn that lands there stays yellow and not olive.
pub fn token(spec: &str, accent_hue: f32) -> Option<[u8; 4]> {
    let mut it = spec.split_ascii_whitespace();
    let mut l: f32 = it.next()?.parse().ok()?;
    let c: f32 = it.next()?.parse().ok()?;
    let h = it.next()?;
    let alpha: f32 = it.next()?.parse().ok()?;
    let h = match (h.strip_prefix('r'), h.strip_prefix('a')) {
        (Some(turn), _) => {
            let h = accent_hue + turn.parse::<f32>().ok()?;
            if l < 0.85 && c >= 0.1 {
                l += 0.15 * (h - 100.0).to_radians().cos().max(0.0).powi(2);
            }
            h
        }
        (_, Some(fixed)) => fixed.parse().ok()?,
        _ => return None,
    };
    let [r, g, b] = oklch_to_srgb(l, c, h);
    Some([r, g, b, (alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_oklab() {
        for rgb in [[196, 54, 78], [0, 103, 192], [255, 220, 80], [12, 200, 40]] {
            let [l, a, b] = oklab(rgb);
            assert_eq!(oklch_to_srgb(l, a.hypot(b), b.atan2(a).to_degrees()), rgb);
        }
    }

    #[test]
    fn known_hues() {
        // CSS: oklch(from #c4364e ...) has h of about 15.8.
        assert!((hue([196, 54, 78]) - 15.8).abs() < 0.5, "{}", hue([196, 54, 78]));
        assert_eq!(hue([0, 0, 0]), 0.0);
        assert_eq!(hue([255, 255, 255]), 0.0);
        assert_eq!(hue([128, 128, 128]), 0.0);
    }
}
