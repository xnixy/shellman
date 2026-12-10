//! An HDR monitor's picture brought down to an ordinary (SDR) one, as the user sees it.
//!
//! With HDR on, the compositor works in scRGB: linear light in half floats, 1.0 being 80 nits.
//! Ordinary content is drawn at Windows' "SDR content brightness" (the SDR white level), so the
//! white of a window is that level, not 1.0. Taken as 8-bit, such a picture comes out washed out
//! or clipped; taken as half floats and divided by the white level, ordinary content comes out
//! exactly as it was drawn. What is brighter than that white (HDR video, games) is rolled off
//! smoothly into the top of the range instead of clipped flat. Then the sRGB curve, to 8 bits.
//!
//! Every half float maps to one 8-bit value for a given white level, so the work is one table of
//! 65536 entries per capture and a lookup per channel.

/// A half float (IEEE 754 binary16) as an `f32`.
pub fn half_to_f32(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = ((h >> 10) & 0x1f) as i32;
    let frac = (h & 0x3ff) as f32;
    match exp {
        0 => sign * frac * 2f32.powi(-24),
        31 if frac == 0.0 => sign * f32::INFINITY,
        31 => f32::NAN,
        _ => sign * (1.0 + frac / 1024.0) * 2f32.powi(exp - 15),
    }
}

/// Where the roll-off starts, as a share of SDR white.
const KNEE: f32 = 0.9;

/// Linear light relative to SDR white (1.0 is white) brought into 0..1: unchanged up to the knee,
/// then a curve that approaches 1 without reaching it, so highlights keep some shape.
pub fn roll_off(x: f32) -> f32 {
    if x.is_nan() || x <= 0.0 {
        return 0.0;
    }
    if x <= KNEE {
        return x;
    }
    let room = 1.0 - KNEE;
    KNEE + room * (1.0 - (-(x - KNEE) / room).exp())
}

/// The sRGB transfer curve: linear 0..1 to encoded 0..1.
pub fn srgb_encode(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// For each half float, the 8-bit sRGB value it becomes on a monitor whose SDR white is
/// `white` (scRGB units: the white level in nits over 80; Windows' default 200 nits is 2.5).
pub fn table(white: f32) -> Vec<u8> {
    let white = if white.is_finite() && white > 0.0 { white } else { 1.0 };
    (0..=u16::MAX)
        .map(|h| (srgb_encode(roll_off(half_to_f32(h) / white)) * 255.0 + 0.5) as u8)
        .collect()
}

/// One row of half float RGBA pixels (as the GPU wrote them, little-endian) into BGRA, opaque.
pub fn convert_row(src: &[u8], dst: &mut [u8], table: &[u8]) {
    for (s, d) in src.chunks_exact(8).zip(dst.chunks_exact_mut(4)) {
        let ch = |i: usize| table[u16::from_le_bytes([s[i], s[i + 1]]) as usize];
        d[0] = ch(4);
        d[1] = ch(2);
        d[2] = ch(0);
        d[3] = 255;
    }
}

/// The SDR white level Windows reports, in thousandths of 80 nits, as a divisor in scRGB units.
pub fn white_from_level(level: Option<u32>) -> f32 {
    match level {
        Some(l) if l > 0 => l as f32 / 1000.0,
        // Windows' default "SDR content brightness" is 200 nits.
        _ => 2.5,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_floats_decode() {
        assert_eq!(half_to_f32(0x0000), 0.0);
        assert_eq!(half_to_f32(0x3c00), 1.0);
        assert_eq!(half_to_f32(0x4000), 2.0);
        assert_eq!(half_to_f32(0xc000), -2.0);
        assert_eq!(half_to_f32(0x3800), 0.5);
        assert_eq!(half_to_f32(0x7bff), 65504.0);
        assert_eq!(half_to_f32(0x0001), 2f32.powi(-24));
        assert!(half_to_f32(0x7c00).is_infinite());
        assert!(half_to_f32(0x7e00).is_nan());
    }

    #[test]
    fn ordinary_content_keeps_its_value_and_highlights_roll_off() {
        assert_eq!(roll_off(0.5), 0.5);
        assert_eq!(roll_off(KNEE), KNEE);
        assert!(roll_off(1.0) > KNEE && roll_off(1.0) < 1.0);
        assert!(roll_off(1.1) > roll_off(1.0), "brighter stays brighter");
        // Far above white it reaches 1 (in f32) and goes no further.
        assert!(roll_off(4.0) > roll_off(1.1) - 1e-6 && roll_off(4.0) <= 1.0);
        assert_eq!(roll_off(-1.0), 0.0);
        assert_eq!(roll_off(f32::NAN), 0.0);
        // The curve meets the straight part smoothly: no jump at the knee.
        assert!((roll_off(KNEE + 1e-4) - (KNEE + 1e-4)).abs() < 1e-4);
    }

    #[test]
    fn srgb_curve_ends_and_middle() {
        assert_eq!(srgb_encode(0.0), 0.0);
        assert!((srgb_encode(1.0) - 1.0).abs() < 1e-6);
        // Linear 18% grey is about 46% encoded.
        assert!((srgb_encode(0.18) - 0.4613).abs() < 1e-3);
        assert_eq!(srgb_encode(2.0), srgb_encode(1.0));
    }

    #[test]
    fn sdr_white_comes_out_near_white_and_black_black() {
        // White level 200 nits (2.5 in scRGB): a window's white is drawn at 2.5.
        let t = table(white_from_level(Some(2500)));
        let two_and_a_half = 0x4100; // 2.5 as a half float.
        assert_eq!(half_to_f32(two_and_a_half), 2.5);
        assert!(t[two_and_a_half as usize] >= 250, "{}", t[two_and_a_half as usize]);
        assert_eq!(t[0], 0);
        // A grey at a quarter of SDR white keeps its ordinary sRGB value (137).
        let quarter = 0x3a00; // 0.75 = 0.3 of 2.5
        assert_eq!(t[quarter as usize], (srgb_encode(0.3) * 255.0 + 0.5) as u8);
    }

    #[test]
    fn a_row_converts_to_bgra() {
        let t = table(1.0);
        // R = 1.0, G = 0, B = 0.5, A = 1.
        let px: Vec<u8> = [0x3c00u16, 0x0000, 0x3800, 0x3c00].iter().flat_map(|v| v.to_le_bytes()).collect();
        let mut out = [0u8; 4];
        convert_row(&px, &mut out, &t);
        assert_eq!(out[3], 255);
        assert_eq!(out[1], 0);
        assert_eq!(out[0], t[0x3800]);
        assert_eq!(out[2], t[0x3c00]);
        assert_eq!(white_from_level(None), 2.5);
        assert_eq!(white_from_level(Some(1000)), 1.0);
    }
}
