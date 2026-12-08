//! GPUI color palette (`Palette`) bridged directly from `shellman_ui::theme::Colors` and
//! `WindowStyle` so standalone GPUI windows match the shared shellman / Guesthouse theme.

use gpui::{Rgba, WindowBackgroundAppearance, rgba};
use shellman_ui::theme::window_style::{window_style, WindowStyle};
use shellman_ui::theme::{colors, with_alpha, Colors};

/// Semantic accent/feedback tone for badges, banners, and actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Accent,
    Success,
    Warn,
    Danger,
}

/// Complete GPUI palette matching `guesthouse/shared/ui/src/theme.rs` tokens.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub is_light: bool,
    pub high_contrast: bool,
    pub style: WindowStyle,
    pub bg: Rgba,
    pub mantle: Rgba,
    pub crust: Rgba,
    pub card: Rgba,
    pub surface0: Rgba,
    pub surface1: Rgba,
    pub border: Rgba,
    pub border_strong: Rgba,
    pub text: Rgba,
    pub subtext: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
    pub accent_text: Rgba,
    pub accent_bg: Rgba,
    pub accent_border: Rgba,
    pub on_accent: Rgba,
    pub primary: Rgba,
    pub on_primary: Rgba,
    pub success: Rgba,
    pub success_bg: Rgba,
    pub warn: Rgba,
    pub warn_bg: Rgba,
    pub danger: Rgba,
    pub danger_text: Rgba,
    pub danger_bg: Rgba,
    pub row_hover: Rgba,
    pub modal_scrim: Rgba,
    /// A menu's or popover's surface, opaque.
    pub popup: Rgba,
    /// The fill of a field, a quiet button, a chosen row: the text colour, faint (see [`field`]
    /// for one that steps deeper under the pointer).
    pub field: Rgba,
    /// A progress or level bar's empty track.
    pub track: Rgba,
    /// A selected row's wash.
    pub row_selected: Rgba,
    /// The 1 px line between and around things (the same as `border`).
    pub hairline: Rgba,
    /// The accent where it fills something or marks a state (the same as `accent`).
    pub accent_fill: Rgba,
}

impl Palette {
    /// Builds a GPUI palette from the current `shellman_ui::theme::colors()` and `window_style()`.
    pub fn current() -> Self {
        Self::from_colors(&colors(), window_style())
    }

    /// Converts any `shellman_ui::theme::Colors` + `WindowStyle` into GPUI `Rgba` tokens.
    pub fn from_colors(c: &Colors, style: WindowStyle) -> Self {
        // When the window background uses DWM Blurred backdrop (`Frosted` or `Subtle`), lower the
        // outer window alpha gently while keeping cards opaque enough for crisp readability.
        let bg_color = if !c.high_contrast && style != WindowStyle::NoTransparency {
            with_alpha(c.bg, glass_alpha(style, c.light, shellman_ui::theme::glass()))
        } else {
            c.bg
        };
        let mantle_color = if !c.high_contrast && style != WindowStyle::NoTransparency {
            with_alpha(c.sidebar_glass, bg_color.a().saturating_sub(12))
        } else {
            c.sidebar_solid
        };

        Self {
            is_light: c.light,
            high_contrast: c.high_contrast,
            style,
            bg: to_rgba(bg_color),
            mantle: to_rgba(mantle_color),
            crust: to_rgba(c.sheet),
            card: to_rgba(c.card),
            surface0: to_rgba(c.surface0),
            surface1: to_rgba(c.surface1),
            border: to_rgba(c.hairline),
            border_strong: to_rgba(c.border_strong),
            text: to_rgba(c.text),
            subtext: to_rgba(c.subtext),
            muted: to_rgba(c.muted),
            accent: to_rgba(c.accent_fill),
            accent_text: to_rgba(c.accent_text),
            accent_bg: to_rgba(c.accent_bg),
            accent_border: to_rgba(c.accent_border),
            on_accent: to_rgba(c.on_accent),
            primary: to_rgba(c.primary),
            on_primary: to_rgba(c.on_primary),
            success: to_rgba(c.success),
            success_bg: to_rgba(c.success_bg),
            warn: to_rgba(c.warn),
            warn_bg: to_rgba(c.warn_bg),
            danger: to_rgba(c.danger),
            danger_text: to_rgba(c.danger_text),
            danger_bg: to_rgba(c.danger_bg),
            row_hover: to_rgba(c.row_hover),
            modal_scrim: to_rgba(c.modal_scrim),
            popup: to_rgba(c.popup),
            field: to_rgba(c.field),
            track: to_rgba(c.track),
            row_selected: to_rgba(c.row_selected),
            hairline: to_rgba(c.hairline),
            accent_fill: to_rgba(c.accent_fill),
        }
    }

    /// Returns the GPUI `WindowBackgroundAppearance` matching `WindowStyle` & high-contrast state.
    pub fn backdrop_appearance(&self) -> WindowBackgroundAppearance {
        if !self.high_contrast && self.style != WindowStyle::NoTransparency {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Opaque
        }
    }

    /// Resolves `(foreground, background, border)` for a [`Tone`].
    pub fn tone_colors(&self, tone: Tone) -> (Rgba, Rgba, Rgba) {
        match tone {
            Tone::Neutral => (self.subtext, self.surface0, self.border),
            Tone::Accent => (self.accent_text, self.accent_bg, self.accent_border),
            Tone::Success => (self.success, self.success_bg, self.success),
            Tone::Warn => (self.warn, self.warn_bg, self.warn),
            Tone::Danger => (self.danger_text, self.danger_bg, self.danger),
        }
    }
}

pub use shellman_ui::theme::glass_alpha;

/// Converts a theme [`Color32`](shellman_ui::theme::Color32) to GPUI `Rgba`, byte for byte (the
/// sRGB channels as stored, premultiplied, and alpha).
pub fn to_rgba(c: shellman_ui::theme::Color32) -> Rgba {
    let packed = ((c.r() as u32) << 24) | ((c.g() as u32) << 16) | ((c.b() as u32) << 8) | (c.a() as u32);
    rgba(packed)
}

/// `a` led `t` of the way to `b`, opaque (as `shellman_ui::theme::mix`).
pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let l = |x: f32, y: f32| x + (y - x) * t;
    Rgba { r: l(a.r, b.r), g: l(a.g, b.g), b: l(a.b, b.b), a: 1.0 }
}

/// The fill of something quiet set on glass (a chip, a button, a pill): Glasshouse's field, the
/// text colour faint, a step deeper under the pointer. The window colour in high contrast, where
/// things are outlined instead.
pub fn field(p: &Palette, hovered: bool) -> Rgba {
    if p.high_contrast {
        return p.bg;
    }
    let a: u8 = match (p.is_light, hovered) {
        (true, false) => 18,
        (true, true) => 30,
        (false, false) => 22,
        (false, true) => 36,
    };
    Rgba { a: a as f32 / 255.0, ..p.text }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shellman_ui::theme::{CustomThemeColors, DARK_PAGE, LIGHT_PAGE};

    #[test]
    fn glass_clarity_changes_the_window_tint() {
        let d = shellman_ui::theme::DEFAULT_GLASS;
        for style in [WindowStyle::Frosted, WindowStyle::Subtle] {
            for light in [false, true] {
                let solid = glass_alpha(style, light, 0.0);
                let usual = glass_alpha(style, light, d);
                let clear = glass_alpha(style, light, 1.0);
                assert!(solid > usual && usual > clear, "{style:?} light={light}");
            }
        }
        assert_eq!(glass_alpha(WindowStyle::Frosted, false, d), 195);
        assert_eq!(glass_alpha(WindowStyle::NoTransparency, false, 1.0), 255);
    }

    #[test]
    fn palette_maps_dark_light_custom_and_high_contrast() {
        let dark = Colors::new(false, shellman_ui::theme::Color32::from_rgb(0x89, 0xb4, 0xfa));
        let p_dark = Palette::from_colors(&dark, WindowStyle::Frosted);
        assert!(!p_dark.is_light);
        assert_eq!(p_dark.backdrop_appearance(), WindowBackgroundAppearance::Blurred);

        let light = Colors::new(true, shellman_ui::theme::Color32::from_rgb(0x1e, 0x66, 0xf5));
        let p_light = Palette::from_colors(&light, WindowStyle::NoTransparency);
        assert!(p_light.is_light);
        assert_eq!(p_light.backdrop_appearance(), WindowBackgroundAppearance::Opaque);
        assert_eq!(p_light.bg, to_rgba(LIGHT_PAGE));
        assert_ne!(to_rgba(DARK_PAGE), to_rgba(LIGHT_PAGE));

        let custom = Colors::from_custom(CustomThemeColors::dark_preset());
        let p_custom = Palette::from_colors(&custom, WindowStyle::Subtle);
        assert!(!p_custom.is_light);
        assert_eq!(p_custom.backdrop_appearance(), WindowBackgroundAppearance::Blurred);
        assert_eq!(p_dark.hairline, p_dark.border);
        assert_eq!(p_dark.accent_fill, p_dark.accent);
        assert_eq!(p_light.track, to_rgba(light.track));
    }

    #[test]
    fn field_steps_deeper_under_the_pointer() {
        let p = Palette::from_colors(&Colors::new(false, shellman_ui::theme::Color32::from_rgb(0, 103, 192)), WindowStyle::Frosted);
        assert!(field(&p, true).a > field(&p, false).a);
        let hc = Palette { high_contrast: true, ..p };
        assert_eq!(field(&hc, true), hc.bg);
        let m = mix(Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.2 }, Rgba { r: 1.0, g: 0.5, b: 0.0, a: 1.0 }, 0.5);
        assert_eq!((m.r, m.g, m.b, m.a), (0.5, 0.25, 0.0, 1.0));
    }
}
