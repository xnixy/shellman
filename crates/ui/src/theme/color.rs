//! The palette's colour type: sRGB in 0 to 255 per channel, premultiplied by alpha, alpha linear.
//!
//! The premultiplication is done in linear light ([`Color32::from_rgba_unmultiplied`]), the way the
//! colours have always been stored, so every palette entry and every value derived from one keeps
//! its exact bytes. GPUI reads the four bytes as they are (`shellman_gpui::theme::to_rgba`).

/// A colour as four bytes: red, green and blue in sRGB premultiplied by alpha, then alpha.
#[derive(Clone, Copy, Default, Eq, Hash, PartialEq)]
pub struct Color32([u8; 4]);

impl std::fmt::Debug for Color32 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [r, g, b, a] = self.0;
        write!(f, "#{r:02X}_{g:02X}_{b:02X}_{a:02X}")
    }
}

impl Color32 {
    pub const TRANSPARENT: Self = Self::from_rgba_premultiplied(0, 0, 0, 0);
    pub const BLACK: Self = Self::from_rgb(0, 0, 0);
    pub const WHITE: Self = Self::from_rgb(255, 255, 255);
    pub const RED: Self = Self::from_rgb(255, 0, 0);

    pub const fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }

    /// From sRGB already premultiplied by alpha.
    pub const fn from_rgba_premultiplied(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self([r, g, b, a])
    }

    /// From straight (not premultiplied) sRGB: each channel is taken to linear light, multiplied by
    /// alpha there, and taken back.
    pub fn from_rgba_unmultiplied(r: u8, g: u8, b: u8, a: u8) -> Self {
        match a {
            0 => Self::TRANSPARENT,
            255 => Self::from_rgb(r, g, b),
            a => {
                let alpha = a as f32 / 255.0;
                let m = |v: u8| gamma_u8_from_linear_f32(linear_f32_from_gamma_u8(v) * alpha);
                Self([m(r), m(g), m(b), a])
            }
        }
    }

    pub const fn from_gray(l: u8) -> Self {
        Self([l, l, l, 255])
    }

    pub const fn from_black_alpha(a: u8) -> Self {
        Self([0, 0, 0, a])
    }

    /// White at `a`, premultiplied in linear light.
    pub fn from_white_alpha(a: u8) -> Self {
        let alpha = a as f32 / 255.0;
        Self::from_linear([alpha; 4])
    }

    pub const fn r(&self) -> u8 {
        self.0[0]
    }

    pub const fn g(&self) -> u8 {
        self.0[1]
    }

    pub const fn b(&self) -> u8 {
        self.0[2]
    }

    pub const fn a(&self) -> u8 {
        self.0[3]
    }

    /// The four bytes as stored (premultiplied).
    pub const fn to_array(&self) -> [u8; 4] {
        self.0
    }

    /// Straight sRGB bytes: unpremultiplied in linear light.
    pub fn to_srgba_unmultiplied(&self) -> [u8; 4] {
        let [r, g, b, a] = self.to_linear();
        let [r, g, b] = if a == 0.0 { [r, g, b] } else { [r / a, g / a, b / a] };
        [gamma_u8_from_linear_f32(r), gamma_u8_from_linear_f32(g), gamma_u8_from_linear_f32(b), round_u8(a.abs() * 255.0)]
    }

    /// The same colour fully opaque: unpremultiplied in linear light.
    pub fn to_opaque(self) -> Self {
        let [r, g, b, a] = self.to_linear();
        let rgb = if a == 0.0 { [r, g, b] } else { [r / a, g / a, b / a] };
        Self::from_linear([rgb[0], rgb[1], rgb[2], 1.0])
    }

    /// Every channel, alpha included, scaled by `factor` as stored (perceptually even).
    pub fn gamma_multiply(self, factor: f32) -> Self {
        let Self([r, g, b, a]) = self;
        let m = |v: u8| (v as f32 * factor + 0.5) as u8;
        Self([m(r), m(g), m(b), m(a)])
    }

    /// Every channel, alpha included, scaled by `factor` in linear light.
    pub fn linear_multiply(self, factor: f32) -> Self {
        Self::from_linear(self.to_linear().map(|v| v * factor))
    }

    /// The bytes stored as 0 to 1, without any conversion.
    pub fn to_normalized_gamma_f32(self) -> [f32; 4] {
        self.0.map(|v| v as f32 / 255.0)
    }

    /// Premultiplied linear light, 0 to 1 per channel.
    fn to_linear(self) -> [f32; 4] {
        let [r, g, b, a] = self.0;
        [linear_f32_from_gamma_u8(r), linear_f32_from_gamma_u8(g), linear_f32_from_gamma_u8(b), a as f32 / 255.0]
    }

    fn from_linear([r, g, b, a]: [f32; 4]) -> Self {
        Self([gamma_u8_from_linear_f32(r), gamma_u8_from_linear_f32(g), gamma_u8_from_linear_f32(b), round_u8(a * 255.0)])
    }
}

/// Rounds half up, saturating at 0 and 255.
fn round_u8(v: f32) -> u8 {
    (v + 0.5) as u8
}

/// An sRGB byte as linear light, 0 to 1.
pub fn linear_f32_from_gamma_u8(s: u8) -> f32 {
    if s <= 10 {
        s as f32 / 3294.6
    } else {
        ((s as f32 + 14.025) / 269.025).powf(2.4)
    }
}

/// Linear light (0 to 1, clamped) as an sRGB byte.
pub fn gamma_u8_from_linear_f32(l: f32) -> u8 {
    if l <= 0.0 {
        0
    } else if l <= 0.0031308 {
        round_u8(3294.6 * l)
    } else if l <= 1.0 {
        round_u8(269.025 * l.powf(1.0 / 2.4) - 14.025)
    } else {
        255
    }
}

/// sRGB (0 to 1) to linear light, not clamped.
pub fn linear_from_gamma(gamma: f32) -> f32 {
    if gamma < 0.0 {
        -linear_from_gamma(-gamma)
    } else if gamma <= 0.04045 {
        gamma / 12.92
    } else {
        ((gamma + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear light (0 to 1) to sRGB, not clamped.
pub fn gamma_from_linear(linear: f32) -> f32 {
    if linear < 0.0 {
        -gamma_from_linear(-linear)
    } else if linear <= 0.0031308 {
        12.92 * linear
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(c: Color32) -> [u8; 4] {
        c.to_array()
    }

    /// Values the palette was built with before this type replaced the one it used; every
    /// conversion must keep giving the same bytes.
    #[test]
    fn conversions_keep_their_bytes() {
        let unmul = [
            ((255, 255, 255, 10), [56, 56, 56, 10]),
            ((196, 54, 78, 36), [79, 16, 27, 36]),
            ((30, 32, 48, 92), [15, 16, 27, 92]),
            ((4, 4, 6, 148), [2, 2, 3, 148]),
            ((242, 244, 248, 15), [65, 65, 66, 15]),
            ((10, 128, 250, 200), [8, 114, 225, 200]),
            ((1, 2, 3, 1), [0, 0, 0, 1]),
            ((255, 0, 0, 254), [255, 0, 0, 254]),
            ((9, 9, 9, 0), [0, 0, 0, 0]),
            ((9, 8, 7, 255), [9, 8, 7, 255]),
        ];
        for ((r, g, b, a), want) in unmul {
            assert_eq!(bytes(Color32::from_rgba_unmultiplied(r, g, b, a)), want, "{r},{g},{b},{a}");
        }
        let white = [(0, [0, 0, 0, 0]), (1, [13, 13, 13, 1]), (10, [56, 56, 56, 10]), (23, [85, 85, 85, 23]), (26, [90, 90, 90, 26]), (46, [118, 118, 118, 46]), (128, [188, 188, 188, 128]), (184, [221, 221, 221, 184]), (235, [246, 246, 246, 235]), (255, [255, 255, 255, 255])];
        for (a, want) in white {
            assert_eq!(bytes(Color32::from_white_alpha(a)), want, "white {a}");
        }
        let derived = [
            (Color32::from_rgba_premultiplied(40, 30, 20, 100), [66, 51, 36, 100], [15, 11, 7, 37], [22, 15, 9, 37]),
            (Color32::from_rgba_premultiplied(200, 100, 3, 210), [218, 110, 4, 210], [74, 37, 1, 78], [127, 61, 1, 78]),
            (Color32::from_white_alpha(46), [255, 255, 255, 46], [44, 44, 44, 17], [73, 73, 73, 17]),
        ];
        for (c, straight, gamma, linear) in derived {
            assert_eq!(c.to_srgba_unmultiplied(), straight, "{c:?}");
            assert_eq!(bytes(c.gamma_multiply(0.37)), gamma, "{c:?}");
            assert_eq!(bytes(c.linear_multiply(0.37)), linear, "{c:?}");
        }
        let opaque = [
            ([40, 30, 20, 100], [66, 51, 36, 255]),
            ([200, 100, 3, 210], [218, 110, 4, 255]),
            ([118, 118, 118, 46], [255, 255, 255, 255]),
            ([0, 0, 0, 0], [0, 0, 0, 255]),
            ([5, 5, 5, 1], [167, 167, 167, 255]),
            ([89, 19, 31, 46], [196, 53, 78, 255]),
        ];
        for ([r, g, b, a], want) in opaque {
            assert_eq!(bytes(Color32::from_rgba_premultiplied(r, g, b, a).to_opaque()), want, "{r},{g},{b},{a}");
        }
        assert_eq!(format!("{:?}", Color32::from_rgba_premultiplied(0x0f, 0x0d, 0x12, 0x8e)), "#0F_0D_12_8E");
    }

    #[test]
    fn transfer_functions_keep_their_bits() {
        let pins: [(f32, u32, u32); 7] = [
            (0.0, 0, 0),
            (0.002, 958550394, 1020505705),
            (0.03, 991439970, 1044532574),
            (0.2, 1023908060, 1056445494),
            (0.5, 1046162842, 1060913242),
            (0.9, 1061786587, 1064592991),
            (1.0, 1065353216, 1065353215),
        ];
        for (x, to_linear, to_gamma) in pins {
            assert_eq!(linear_from_gamma(x).to_bits(), to_linear, "{x}");
            assert_eq!(gamma_from_linear(x).to_bits(), to_gamma, "{x}");
        }
        for b in 0..=255u8 {
            assert_eq!(gamma_u8_from_linear_f32(linear_f32_from_gamma_u8(b)), b);
        }
    }
}
