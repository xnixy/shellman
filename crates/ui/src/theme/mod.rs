//! Colors and the theme's state, ported from Blurman.
//!
//! Instead of a fixed rose, everything is derived from one accent color the user picks: the
//! Windows accent, a preset, or a custom color. Neutrals carry a faint tint of the accent, the
//! way Blurman's plum shell carries its rose. Dark and light follow the Windows app mode.

mod color;
pub mod env;
pub mod glyph;
pub mod shape;
pub mod window_style;

pub use color::{gamma_from_linear, linear_from_gamma, Color32};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Accent presets, each strong enough to carry its text color on dark and light.
/// Saved by index, so a new one only ever goes at the end.
pub const PRESETS: [(&str, [u8; 3]); 13] = [
    ("Rose", [196, 54, 78]),
    ("Coral", [214, 82, 52]),
    ("Amber", [204, 132, 0]),
    ("Green", [28, 138, 76]),
    ("Teal", [0, 128, 128]),
    ("Blue", [0, 103, 192]),
    ("Indigo", [84, 82, 214]),
    ("Violet", [136, 64, 200]),
    ("Slate", [96, 108, 128]),
    // Glasshouse's own blue (#2b59c3); on dark it shows as its soft #8fb4ff-like tone.
    ("Glasshouse", [43, 89, 195]),
    // Guesthouse GPUI (573bee7) presets.
    ("Guesthouse Blue", [30, 102, 245]),
    ("Guesthouse Mauve", [136, 57, 239]),
    ("Guesthouse Lavender", [114, 135, 253]),
];

/// Parses `#RRGGBB` or `RRGGBB` into `[r, g, b]`.
pub fn parse_hex_rgb(input: &str) -> Option<[u8; 3]> {
    let trimmed = input.trim().strip_prefix('#').unwrap_or(input.trim());
    if trimmed.len() != 6 || !trimmed.is_ascii() {
        return None;
    }
    let v = u32::from_str_radix(trimmed, 16).ok()?;
    Some([((v >> 16) & 0xff) as u8, ((v >> 8) & 0xff) as u8, (v & 0xff) as u8])
}

/// Formats `[r, g, b]` as `#rrggbb`.
pub fn format_hex_rgb(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// User-defined custom theme colors persisted in `appearance.json` as `#rrggbb` strings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CustomThemeColors {
    pub bg: [u8; 3],
    pub surface: [u8; 3],
    pub text: [u8; 3],
    pub accent: [u8; 3],
}

impl CustomThemeColors {
    /// Default OLED dark starter palette (Guesthouse `573bee7`).
    pub const fn dark_preset() -> Self {
        Self {
            bg: [0x05, 0x05, 0x07],
            surface: [0x11, 0x11, 0x16],
            text: [0xf2, 0xf4, 0xf8],
            accent: [0x89, 0xb4, 0xfa],
        }
    }

    /// Clean light starter palette (Guesthouse `573bee7`).
    pub const fn light_preset() -> Self {
        Self {
            bg: [0xef, 0xf1, 0xf5],
            surface: [0xff, 0xff, 0xff],
            text: [0x4c, 0x4f, 0x69],
            accent: [0x1e, 0x66, 0xf5],
        }
    }

    pub fn is_dark(self) -> bool {
        luminance(rgb(self.bg)) < 0.5
    }
}

impl Default for CustomThemeColors {
    fn default() -> Self {
        Self::dark_preset()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct CustomThemeHex {
    bg: String,
    surface: String,
    text: String,
    accent: String,
}

impl Default for CustomThemeHex {
    fn default() -> Self {
        let d = CustomThemeColors::dark_preset();
        Self {
            bg: format_hex_rgb(d.bg),
            surface: format_hex_rgb(d.surface),
            text: format_hex_rgb(d.text),
            accent: format_hex_rgb(d.accent),
        }
    }
}

impl Serialize for CustomThemeColors {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        CustomThemeHex {
            bg: format_hex_rgb(self.bg),
            surface: format_hex_rgb(self.surface),
            text: format_hex_rgb(self.text),
            accent: format_hex_rgb(self.accent),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for CustomThemeColors {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let hex = CustomThemeHex::deserialize(deserializer)?;
        let d = CustomThemeColors::dark_preset();
        Ok(Self {
            bg: parse_hex_rgb(&hex.bg).unwrap_or(d.bg),
            surface: parse_hex_rgb(&hex.surface).unwrap_or(d.surface),
            text: parse_hex_rgb(&hex.text).unwrap_or(d.text),
            accent: parse_hex_rgb(&hex.accent).unwrap_or(d.accent),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum AccentChoice {
    /// Follows the Windows accent color and changes with it.
    System,
    Preset(usize),
    Custom([u8; 3]),
}

impl Default for AccentChoice {
    fn default() -> Self {
        AccentChoice::System
    }
}

impl AccentChoice {
    pub fn resolve(self) -> Color32 {
        match self {
            AccentChoice::System => system_accent().unwrap_or(rgb(PRESETS[0].1)),
            AccentChoice::Preset(i) => rgb(PRESETS.get(i).unwrap_or(&PRESETS[0]).1),
            AccentChoice::Custom(c) => rgb(c),
        }
    }
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// The Windows accent color, from the same registry value the taskbar uses (0xAABBGGRR).
pub fn system_accent() -> Option<Color32> {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut value: u32 = 0;
    let mut size = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\DWM"),
            w!("AccentColor"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    status
        .is_ok()
        .then(|| Color32::from_rgb(value as u8, (value >> 8) as u8, (value >> 16) as u8))
}

/// Linear blend from `a` to `b`. Alpha comes from `a`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

pub fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

fn luminance(c: Color32) -> f32 {
    let ch = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
}

/// WCAG contrast ratio between two colors, 1 to 21.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Least contrast an accent fill needs against the surface it sits on.
pub const FILL_CONTRAST: f32 = 1.6;
/// Least contrast accent-coloured text or a glyph needs.
pub const TEXT_CONTRAST: f32 = 3.0;

/// `color` when it stands out from `surface` by at least `min`; otherwise `fallback` (the text
/// colour), so a black accent on dark or a white one on light never makes a state vanish.
pub fn legible(color: Color32, surface: Color32, fallback: Color32, min: f32) -> Color32 {
    if contrast(color, surface) >= min {
        color
    } else {
        fallback
    }
}

/// Every color that differs between dark and light, or depends on the accent.
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub struct Colors {
    pub light: bool,
    /// Windows' high contrast theme: Windows' own colours, every island and control outlined in
    /// the text colour, no tints or washes; a selected row is a highlight outline.
    pub high_contrast: bool,
    /// The accent as picked. Neutrals are tinted with it and the app icons are drawn from it.
    pub accent: Color32,
    /// The accent where it fills something or marks a state (selection, toggles, primary buttons,
    /// markers): the accent itself, or the text colour when it would hardly show on the page.
    pub accent_fill: Color32,
    /// Text drawn on a solid accent fill.
    pub on_accent: Color32,
    /// The accent, adjusted to read as text or a glyph on the page.
    pub accent_text: Color32,
    pub bg: Color32,
    pub popup: Color32,
    pub text: Color32,
    pub subtext: Color32,
    pub muted: Color32,
    pub warn: Color32,
    pub warn_bg: Color32,
    pub success: Color32,
    pub success_bg: Color32,
    pub row_hover: Color32,
    pub row_selected: Color32,
    pub hairline: Color32,
    pub border_strong: Color32,
    pub well: Color32,
    pub track: Color32,
    pub surface0: Color32,
    pub surface1: Color32,
    pub accent_bg: Color32,
    pub accent_border: Color32,
    pub danger: Color32,
    pub danger_bg: Color32,
    pub danger_text: Color32,
    pub card: Color32,
    pub shadow: Color32,
    pub modal_scrim: Color32,
    pub sidebar_glass: Color32,
    pub sidebar_solid: Color32,
    pub page_glass: Color32,
    /// The one tint over the whole window's glass, so every part of the shell reads as one surface.
    pub shell: Color32,
    /// The sheet the folder sits on.
    pub sheet: Color32,
    /// Pills: path bar, search, cards, hovered rows.
    pub control: Color32,
    pub control_hover: Color32,
    /// The active tab.
    pub control_active: Color32,
    /// The top bar's tint over its glass: dark or light, following the glass amount.
    pub bar: Color32,
    /// The top bar's 1 px line along its lower edge.
    pub bar_edge: Color32,
    /// Hover and pressed highlights on bar items: the text colour, faint.
    pub hover_soft: Color32,
    pub press_soft: Color32,
    /// A thin divider between groups of bar items.
    pub separator: Color32,
    /// The fill of a field, a quiet button, a chosen sidebar row or tab: the text colour, faint.
    pub field: Color32,
    /// The 1 px light along the top edge of a raised surface (a menu, a dialog).
    pub rim: Color32,
    /// The one main button of a view / active shell pill: near-black on light, near-white on dark.
    pub primary: Color32,
    /// Text on [`Colors::primary`].
    pub on_primary: Color32,
}

/// Guesthouse GPUI (`573bee7`) neutrals: OLED dark & clean light.
pub const LIGHT_MANTLE: Color32 = Color32::from_rgb(0xe6, 0xe9, 0xef);
pub const LIGHT_PAGE: Color32 = Color32::from_rgb(0xef, 0xf1, 0xf5);
pub const LIGHT_CARD: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);
pub const LIGHT_SURFACE0: Color32 = Color32::from_rgb(0xdc, 0xe0, 0xe8);
pub const LIGHT_SURFACE1: Color32 = Color32::from_rgb(0xcc, 0xd0, 0xda);
pub const LIGHT_TEXT: Color32 = Color32::from_rgb(0x4c, 0x4f, 0x69);
pub const LIGHT_SUBTEXT: Color32 = Color32::from_rgb(0x5c, 0x5f, 0x77);
pub const LIGHT_MUTED: Color32 = Color32::from_rgb(0x63, 0x66, 0x7c);

pub const DARK_MANTLE: Color32 = Color32::from_rgb(0x05, 0x05, 0x07);
pub const DARK_PAGE: Color32 = Color32::from_rgb(0x09, 0x09, 0x0c);
pub const DARK_CARD: Color32 = Color32::from_rgb(0x11, 0x11, 0x16);
pub const DARK_SURFACE0: Color32 = Color32::from_rgb(0x19, 0x19, 0x20);
pub const DARK_SURFACE1: Color32 = Color32::from_rgb(0x24, 0x24, 0x2e);
pub const DARK_TEXT: Color32 = Color32::from_rgb(0xf2, 0xf4, 0xf8);
pub const DARK_SUBTEXT: Color32 = Color32::from_rgb(0xc8, 0xcc, 0xd8);
pub const DARK_MUTED: Color32 = Color32::from_rgb(0x90, 0x95, 0xa5);

/// The accent a dark page shows: the picked one lifted toward white, the soft blue of
/// Glasshouse's dark accent (#8fb4ff) for its own blue, carrying dark text.
pub fn dark_accent(accent: Color32) -> Color32 {
    mix(accent, Color32::WHITE, 0.45)
}

/// White or near-black, whichever stands out more on `fill`.
fn ink_on(fill: Color32) -> Color32 {
    let dark = Color32::from_rgb(5, 5, 7);
    if contrast(Color32::WHITE, fill) >= contrast(dark, fill) {
        Color32::WHITE
    } else {
        dark
    }
}

impl Colors {
    /// Guesthouse GPUI (`573bee7`) + Glasshouse Shell (`43120c2`) palette.
    pub fn new(light: bool, accent: Color32) -> Self {
        let g = glass();
        let subtle = window_style::window_style().is_subtle();
        let see = |solid: u8, clear: u8| {
            let eff = if subtle { (clear as f32 + (solid as f32 - clear as f32) * 0.45).round() as u8 } else { clear };
            (solid as f32 + (eff as f32 - solid as f32) * g).round() as u8
        };
        let (bg, text, text_base) = if light {
            (LIGHT_PAGE, LIGHT_TEXT, mix(accent, Color32::BLACK, 0.25))
        } else {
            (DARK_PAGE, DARK_TEXT, mix(accent, Color32::WHITE, 0.4))
        };
        let shown = if light { accent } else { dark_accent(accent) };
        let accent_fill = legible(shown, bg, text, FILL_CONTRAST);
        let fell_back = accent_fill != shown || (!light && luminance(accent_fill) > 0.62);
        let accent_text = legible(text_base, bg, text, TEXT_CONTRAST);
        let on_accent = ink_on(accent_fill);
        use crate::glass::islands::shows_as;
        let faint = |a: u8| shows_as(with_alpha(text, a));
        let (surf_a, card_a, side_a, page_a) = if subtle {
            (222u8, 220u8, 219u8, 227u8)
        } else {
            (204u8, 194u8, 199u8, 209u8)
        };
        if light {
            let green = Color32::from_rgb(0x40, 0xa0, 0x2b);
            let amber = Color32::from_rgb(0xdf, 0x8e, 0x1d);
            let red = Color32::from_rgb(0xd2, 0x0f, 0x39);
            Self {
                light,
                high_contrast: false,
                accent,
                accent_fill,
                on_accent,
                accent_text,
                bg,
                popup: Color32::WHITE,
                text,
                subtext: LIGHT_SUBTEXT,
                muted: LIGHT_MUTED,
                warn: amber,
                warn_bg: with_alpha(amber, 36),
                success: green,
                success_bg: with_alpha(green, 36),
                row_hover: faint(15),
                row_selected: if fell_back { faint(24) } else { shows_as(with_alpha(accent_fill, 36)) },
                hairline: Color32::from_black_alpha(26),
                border_strong: Color32::from_black_alpha(46),
                well: with_alpha(LIGHT_SURFACE0, 200),
                track: LIGHT_SURFACE1,
                surface0: with_alpha(LIGHT_SURFACE0, surf_a),
                surface1: LIGHT_SURFACE1,
                accent_bg: if fell_back { faint(24) } else { with_alpha(accent_fill, 36) },
                accent_border: accent_fill,
                danger: red,
                danger_bg: with_alpha(red, 36),
                danger_text: red,
                card: with_alpha(LIGHT_CARD, card_a),
                shadow: Color32::from_black_alpha(22),
                modal_scrim: Color32::from_rgba_unmultiplied(0x1e, 0x20, 0x30, 92),
                sidebar_glass: with_alpha(LIGHT_MANTLE, side_a),
                sidebar_solid: LIGHT_MANTLE,
                page_glass: shows_as(with_alpha(LIGHT_PAGE, page_a)),
                shell: shell(true, accent, g),
                sheet: with_alpha(LIGHT_PAGE, see(245, 96)),
                control: faint(16),
                control_hover: faint(28),
                control_active: shows_as(Color32::from_white_alpha(235)),
                bar: with_alpha(Color32::from_rgb(247, 247, 244), bar_alpha(0.76, 0.68, g)),
                bar_edge: Color32::from_black_alpha(23),
                hover_soft: faint(18),
                press_soft: faint(30),
                separator: Color32::from_black_alpha(26),
                field: with_alpha(LIGHT_SURFACE0, surf_a),
                rim: Color32::from_white_alpha(184),
                primary: Color32::from_rgb(0x1b, 0x1c, 0x1f),
                on_primary: Color32::WHITE,
            }
        } else {
            let green = Color32::from_rgb(0xa6, 0xe3, 0xa1);
            let amber = Color32::from_rgb(0xf9, 0xe2, 0xaf);
            let red = Color32::from_rgb(0xf3, 0x8b, 0xa8);
            Self {
                light,
                high_contrast: false,
                accent,
                accent_fill,
                on_accent,
                accent_text,
                bg,
                popup: Color32::from_rgb(0x14, 0x17, 0x1c),
                text,
                subtext: DARK_SUBTEXT,
                muted: DARK_MUTED,
                warn: amber,
                warn_bg: shows_as(with_alpha(amber, 41)),
                success: green,
                success_bg: shows_as(with_alpha(green, 41)),
                row_hover: faint(20),
                row_selected: if fell_back { faint(30) } else { shows_as(with_alpha(accent_fill, 46)) },
                hairline: shows_as(Color32::from_white_alpha(26)),
                border_strong: shows_as(Color32::from_white_alpha(46)),
                well: with_alpha(DARK_MANTLE, 204),
                track: DARK_SURFACE1,
                surface0: with_alpha(DARK_SURFACE0, surf_a),
                surface1: DARK_SURFACE1,
                accent_bg: if fell_back { faint(30) } else { shows_as(with_alpha(accent_fill, 46)) },
                accent_border: accent_fill,
                danger: red,
                danger_bg: shows_as(with_alpha(red, 46)),
                danger_text: red,
                card: with_alpha(DARK_CARD, card_a),
                shadow: Color32::from_black_alpha(72),
                modal_scrim: Color32::from_rgba_unmultiplied(0x04, 0x04, 0x06, 148),
                sidebar_glass: with_alpha(DARK_MANTLE, side_a),
                sidebar_solid: DARK_MANTLE,
                page_glass: with_alpha(DARK_PAGE, page_a),
                shell: shell(false, accent, g),
                sheet: with_alpha(DARK_PAGE, see(245, 76)),
                control: faint(23),
                control_hover: faint(36),
                control_active: faint(44),
                bar: with_alpha(Color32::from_rgb(0x10, 0x12, 0x16), bar_alpha(0.68, 0.54, g)),
                bar_edge: shows_as(Color32::from_white_alpha(23)),
                hover_soft: faint(23),
                press_soft: faint(38),
                separator: shows_as(Color32::from_white_alpha(26)),
                field: with_alpha(DARK_SURFACE0, surf_a),
                rim: shows_as(Color32::from_white_alpha(46)),
                primary: Color32::from_rgb(0xf4, 0xf5, 0xf7),
                on_primary: Color32::from_rgb(0x07, 0x08, 0x0a),
            }
        }
    }

    /// Builds a palette from user-defined custom hex colors (matching `guesthouse` `ThemePalette`).
    pub fn from_custom(custom: CustomThemeColors) -> Self {
        let base = rgb(custom.bg);
        let light = luminance(base) >= 0.5;
        let card_rgb = rgb(custom.surface);
        let text = rgb(custom.text);
        let accent = rgb(custom.accent);
        let mantle = mix(base, if light { Color32::from_rgb(0xd0, 0xd4, 0xde) } else { Color32::BLACK }, 0.25);
        let surf0 = mix(card_rgb, text, 0.08);
        let surf1 = mix(card_rgb, text, 0.16);
        let subtext = mix(text, base, 0.28);
        let muted = mix(text, base, 0.50);
        let mut c = Self::new(light, accent);
        c.bg = base;
        c.text = text;
        c.subtext = subtext;
        c.muted = muted;
        c.sidebar_solid = mantle;
        c.sidebar_glass = with_alpha(mantle, 200);
        c.page_glass = with_alpha(base, 210);
        c.card = with_alpha(card_rgb, 205);
        c.popup = card_rgb;
        c.surface0 = with_alpha(surf0, 210);
        c.surface1 = surf1;
        c.field = with_alpha(surf0, 210);
        c.well = with_alpha(mantle, 204);
        c.track = surf1;
        c.accent_fill = legible(accent, base, text, FILL_CONTRAST);
        c.on_accent = ink_on(c.accent_fill);
        c.accent_text = legible(accent, base, text, TEXT_CONTRAST);
        c.accent_bg = with_alpha(c.accent_fill, if light { 36 } else { 46 });
        c.accent_border = c.accent_fill;
        c.row_selected = c.accent_bg;
        c
    }
}

impl Colors {
    /// Windows' high contrast theme: its own colours throughout (window, text, highlight, grey
    /// text, hyperlink), no tints or washes. Highlight only ever pairs with highlight text.
    pub fn high_contrast() -> Self {
        use windows::Win32::Graphics::Gdi::{GetSysColor, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_HOTLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT};
        let sys = |i| {
            // SAFETY: a plain read of a system colour (0x00BBGGRR).
            let c = unsafe { GetSysColor(i) };
            Color32::from_rgb((c & 0xff) as u8, (c >> 8 & 0xff) as u8, (c >> 16 & 0xff) as u8)
        };
        let (window, text, highlight, on_highlight, grey, link) =
            (sys(COLOR_WINDOW), sys(COLOR_WINDOWTEXT), sys(COLOR_HIGHLIGHT), sys(COLOR_HIGHLIGHTTEXT), sys(COLOR_GRAYTEXT), sys(COLOR_HOTLIGHT));
        let none = Color32::TRANSPARENT;
        Self {
            light: luminance(window) > 0.5,
            high_contrast: true,
            accent: highlight,
            accent_fill: highlight,
            on_accent: on_highlight,
            accent_text: link,
            bg: window,
            popup: window,
            text,
            subtext: text,
            muted: grey,
            warn: text,
            warn_bg: window,
            success: text,
            success_bg: window,
            // No hover wash: ordinary text on a highlight wash is not a pair Windows allows.
            row_hover: none,
            // Painted as an outline by the rows that know (`row_selected` is the outline colour).
            row_selected: highlight,
            hairline: text,
            border_strong: text,
            well: window,
            track: grey,
            surface0: window,
            surface1: window,
            accent_bg: window,
            accent_border: highlight,
            danger: highlight,
            danger_bg: window,
            danger_text: text,
            card: window,
            shadow: none,
            modal_scrim: none,
            sidebar_glass: window,
            sidebar_solid: window,
            page_glass: window,
            shell: window,
            sheet: window,
            control: window,
            // No hover wash: rows and buttons put ordinary text on it, and highlight only pairs
            // with highlight text. Hovered things are outlined instead where they can be.
            control_hover: window,
            control_active: highlight,
            bar: window,
            bar_edge: text,
            hover_soft: none,
            press_soft: none,
            separator: text,
            field: window,
            rim: none,
            primary: highlight,
            on_primary: on_highlight,
        }
    }
}

/// The window tint's opacity over the blurred backdrop for the user's glass amount (Settings →
/// Appearance → Glass clarity): nearly solid at 0, the style's usual tint at the default amount, and
/// clearer past it.
pub fn glass_alpha(style: window_style::WindowStyle, light: bool, glass: f32) -> u8 {
    const SOLID: f32 = 250.0;
    let (usual, clear) = match (style, light) {
        (window_style::WindowStyle::Frosted, false) => (195.0, 135.0),
        (window_style::WindowStyle::Frosted, true) => (205.0, 192.0),
        (window_style::WindowStyle::Subtle, false) => (228.0, 190.0),
        (window_style::WindowStyle::Subtle, true) => (235.0, 200.0),
        (window_style::WindowStyle::NoTransparency, _) => return 255,
    };
    let g = glass.clamp(0.0, 1.0);
    let d = DEFAULT_GLASS;
    let a = if g <= d {
        SOLID + (usual - SOLID) * (g / d)
    } else {
        usual + (clear - usual) * ((g - d) / (1.0 - d))
    };
    a.round().clamp(0.0, 255.0) as u8
}

/// The one tint over a glass window's acrylic (`Colors::shell`), for a mode, accent and glass
/// amount.
pub fn shell(light: bool, accent: Color32, glass: f32) -> Color32 {
    let page = if light { LIGHT_PAGE } else { DARK_PAGE };
    let clear_alpha = if window_style::window_style().is_subtle() { 165.0 } else { 110.0 };
    let alpha = (225.0 + (clear_alpha - 225.0) * glass.clamp(0.0, 1.0)).round() as u8;
    with_alpha(mix(page, accent, NEUTRAL_TINT), alpha)
}

/// How much of the accent the glass tints carry: barely any, Glasshouse's neutrals are untinted.
pub const NEUTRAL_TINT: f32 = 0.02;

/// Opacity (0..=255) of the top bar's tint: `solid` with no glass, `clear` with all of it.
fn bar_alpha(solid: f32, clear: f32, glass: f32) -> u8 {
    ((solid + (clear - solid) * glass) * 255.0).round() as u8
}

static LIGHT: AtomicBool = AtomicBool::new(false);
static ACCENT: AtomicU32 = AtomicU32::new(0xC4364E);
/// The glass amount, as `f32` bits.
static GLASS: AtomicU32 = AtomicU32::new(DEFAULT_GLASS.to_bits());
static CUSTOM_BG: AtomicU32 = AtomicU32::new(0x050507);
static CUSTOM_SURFACE: AtomicU32 = AtomicU32::new(0x111116);
static CUSTOM_TEXT: AtomicU32 = AtomicU32::new(0xf2f4f8);
static CUSTOM_ACCENT: AtomicU32 = AtomicU32::new(0x89b4fa);

fn pack_rgb(c: [u8; 3]) -> u32 {
    (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32
}

fn unpack_rgb(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

pub fn set_custom_theme(c: CustomThemeColors) {
    CUSTOM_BG.store(pack_rgb(c.bg), Ordering::Relaxed);
    CUSTOM_SURFACE.store(pack_rgb(c.surface), Ordering::Relaxed);
    CUSTOM_TEXT.store(pack_rgb(c.text), Ordering::Relaxed);
    CUSTOM_ACCENT.store(pack_rgb(c.accent), Ordering::Relaxed);
}

pub fn custom_theme() -> CustomThemeColors {
    CustomThemeColors {
        bg: unpack_rgb(CUSTOM_BG.load(Ordering::Relaxed)),
        surface: unpack_rgb(CUSTOM_SURFACE.load(Ordering::Relaxed)),
        text: unpack_rgb(CUSTOM_TEXT.load(Ordering::Relaxed)),
        accent: unpack_rgb(CUSTOM_ACCENT.load(Ordering::Relaxed)),
    }
}

/// The glass amount a fresh install starts with.
pub const DEFAULT_GLASS: f32 = 0.72;

/// How much of the backdrop shows through, from 0 (solid) to 1 (nearly clear).
pub fn glass() -> f32 {
    f32::from_bits(GLASS.load(Ordering::Relaxed))
}

/// Set how much of the acrylic shows through the window, from 0 (solid) to 1 (nearly clear).
pub fn set_glass_amount(amount: f32) {
    GLASS.store(amount.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
}

fn accent() -> Color32 {
    let v = ACCENT.load(Ordering::Relaxed);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// The colors for the mode and accent the window has now (Windows' own in high contrast).
pub fn colors() -> Colors {
    if env::high_contrast() {
        return Colors::high_contrast();
    }
    if window_style::theme_choice() == window_style::ThemeChoice::Custom {
        return Colors::from_custom(custom_theme());
    }
    Colors::new(LIGHT.load(Ordering::Relaxed), accent())
}

/// Switch the palette's mode. True when it changed.
pub fn set_light(light: bool) -> bool {
    LIGHT.swap(light, Ordering::Relaxed) != light
}

/// Switches the accent color. Returns true when it changed.
pub fn set_accent_color(c: Color32) -> bool {
    let v = (c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32;
    ACCENT.swap(v, Ordering::Relaxed) != v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_on_accent_contrasts() {
        for (_, c) in PRESETS {
            let colors = Colors::new(false, rgb(c));
            let (a, on) = (colors.accent_fill, colors.on_accent);
            let (la, lo) = (luminance(a), luminance(on));
            let ratio = (la.max(lo) + 0.05) / (la.min(lo) + 0.05);
            assert!(ratio >= 3.0, "{c:?} has contrast {ratio}");
        }
    }

    #[test]
    fn bright_accent_gets_dark_text() {
        let on = Colors::new(false, Color32::from_rgb(255, 220, 80)).on_accent;
        assert!(luminance(on) < 0.1);
    }

    #[test]
    fn black_accent_on_dark_and_white_on_light_stay_legible() {
        // White on light falls back to the text colour; black on dark is lifted to a grey that
        // shows (see `dark_accent`), so it needs no fallback.
        assert_eq!(Colors::new(true, Color32::WHITE).accent_fill, LIGHT_TEXT);
        for (light, accent) in [(false, Color32::BLACK), (true, Color32::WHITE)] {
            let c = Colors::new(light, accent);
            assert!(contrast(c.accent_fill, c.bg) >= FILL_CONTRAST);
            assert!(contrast(c.accent_text, c.bg) >= TEXT_CONTRAST);
            assert!(contrast(c.on_accent, c.accent_fill) >= 3.0);
            assert_eq!(c.accent, accent, "the picked accent stays for tints and icons");
            assert!(c.row_selected.a() > 0);
        }
    }

    /// Every accent, the presets and the extremes, in both modes: text and grey text read on the
    /// page, the popup and a card; the accent fill stands out; its ink reads on it; the main
    /// button's text reads on it.
    #[test]
    fn every_surface_reads_in_both_modes() {
        let mut accents: Vec<Color32> = PRESETS.iter().map(|(_, c)| rgb(*c)).collect();
        accents.extend([Color32::BLACK, Color32::WHITE, Color32::from_rgb(255, 220, 80), Color32::from_gray(128)]);
        for light in [false, true] {
            for &a in &accents {
                let c = Colors::new(light, a);
                // A card is translucent: judge it over the page it sits on.
                let card = over(c.card, c.bg);
                for surface in [c.bg, c.popup, card] {
                    assert!(contrast(c.text, surface) >= 7.0, "text {a:?} light={light}");
                    assert!(contrast(c.muted, surface) >= 4.5, "muted {a:?} light={light}");
                }
                assert!(contrast(c.accent_fill, c.bg) >= FILL_CONTRAST, "fill {a:?} light={light}");
                assert!(contrast(c.accent_text, c.bg) >= TEXT_CONTRAST, "accent text {a:?} light={light}");
                // A mid accent (a green, a grey) cannot give either ink 4.5:1; 3:1 is the floor, for the
                // semibold labels and glyphs that go on it.
                assert!(contrast(c.on_accent, c.accent_fill) >= 3.0, "on accent {a:?} light={light}");
                assert!(contrast(c.on_primary, c.primary) >= 7.0, "primary light={light}");
                assert!(contrast(c.danger_text, c.bg) >= 4.5, "danger light={light}");
            }
        }
    }

    /// `top` laid over the opaque `under`.
    fn over(top: Color32, under: Color32) -> Color32 {
        let a = top.a() as f32 / 255.0;
        let [r, g, b, _] = top.to_srgba_unmultiplied();
        let l = |t: u8, u: u8| (t as f32 * a + u as f32 * (1.0 - a)).round() as u8;
        Color32::from_rgb(l(r, under.r()), l(g, under.g()), l(b, under.b()))
    }

    #[test]
    fn accents_with_contrast_are_unchanged() {
        for light in [false, true] {
            for (_, p) in PRESETS {
                let a = rgb(p);
                let c = Colors::new(light, a);
                let shown = if light { a } else { dark_accent(a) };
                assert_eq!(c.accent_fill, shown, "{p:?} light={light}");
                let base = if light {
                    mix(a, Color32::BLACK, 0.25)
                } else {
                    mix(a, Color32::WHITE, 0.4)
                };
                assert_eq!(c.accent_text, base, "{p:?} light={light}");
            }
        }
    }

    #[test]
    fn mid_grey_stands_out_either_way() {
        let g = Color32::from_gray(128);
        assert_eq!(Colors::new(true, g).accent_fill, g);
        assert_eq!(Colors::new(false, g).accent_fill, dark_accent(g));
    }

    #[test]
    fn custom_theme_round_trips_hex_and_infers_dark_or_light() {
        let json = serde_json::to_string(&CustomThemeColors::dark_preset()).unwrap();
        assert!(json.contains("#050507") && json.contains("#89b4fa"), "{json}");
        let parsed: CustomThemeColors = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, CustomThemeColors::dark_preset());
        assert!(parsed.is_dark());

        let light = CustomThemeColors::light_preset();
        assert!(!light.is_dark());
        let c = Colors::from_custom(light);
        assert!(c.light);
        assert_eq!(c.bg, Color32::from_rgb(0xef, 0xf1, 0xf5));
        assert_eq!(c.accent, Color32::from_rgb(0x1e, 0x66, 0xf5));
    }
}

#[cfg(test)]
mod pinned {
    use super::*;

    fn fnv(text: &str) -> u64 {
        text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
    }

    /// Every palette colour for both modes and a spread of accents, the custom palette, and the
    /// floating glass style, as bytes. Pinned so a change to the colour maths (or the colour
    /// type) that moves any byte is noticed.
    #[test]
    fn palette_bytes_are_pinned() {
        let fmt = |c: Color32| format!("[{},{},{},{}]", c.r(), c.g(), c.b(), c.a());
        let mut out = String::new();
        for light in [false, true] {
            for acc in [PRESETS[0].1, PRESETS[9].1, [255, 220, 80], [0, 0, 0], [255, 255, 255]] {
                let c = Colors::new(light, rgb(acc));
                let all = [c.accent, c.accent_fill, c.on_accent, c.accent_text, c.bg, c.popup, c.text, c.subtext, c.muted, c.warn, c.warn_bg, c.success, c.success_bg, c.row_hover, c.row_selected, c.hairline, c.border_strong, c.well, c.track, c.surface0, c.surface1, c.accent_bg, c.accent_border, c.danger, c.danger_bg, c.danger_text, c.card, c.shadow, c.modal_scrim, c.sidebar_glass, c.sidebar_solid, c.page_glass, c.shell, c.sheet, c.control, c.control_hover, c.control_active, c.bar, c.bar_edge, c.hover_soft, c.press_soft, c.separator, c.field, c.rim, c.primary, c.on_primary];
                out += &format!("colors {light} {acc:?} -> {}
", all.iter().map(|c| fmt(*c)).collect::<String>());
            }
        }
        let c = Colors::from_custom(CustomThemeColors::light_preset());
        out += &format!("custom light -> {} {} {} {}
", fmt(c.card), fmt(c.surface0), fmt(c.row_selected), fmt(c.accent_bg));
        out += &format!("style -> {:?}
", crate::glass::Style::from_theme(12.0));
        // Spot checks that make a failure readable.
        assert!(out.starts_with("colors false [196, 54, 78] -> [196,54,78,255][223,144,158,255][5,5,7,255][220,134,149,255]"), "{out}");
        assert!(out.contains("custom light -> [232,232,232,205] [221,221,223,210] [6,37,101,36] [6,37,101,36]"), "{out}");
        assert!(out.ends_with("tint: #08_08_0B_CE, rim: #2E_2E_2E_2E, shadow: Shadow { offset_y: 8.0, blur: 32.0, color: #00_00_00_5A }, solid: #09_09_0C_FF }
"), "{out}");
        assert_eq!(fnv(&out), PINNED, "{out}");
    }

    const PINNED: u64 = 0xd5cd_f507_53a2_5b43;
}
