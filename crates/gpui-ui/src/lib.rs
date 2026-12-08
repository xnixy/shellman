//! Shared GPUI component library for shellman's standalone windows, built on top of
//! `shellman-ui`'s Guesthouse GPUI (`573bee7`) palette, semantic tokens, and persisted
//! `Appearance` settings.

pub mod components;
pub mod icons;
pub mod line_edit;
pub mod setup;
pub mod sidebar;
pub mod slider;
pub mod sparkline;
pub mod text_field;
pub mod theme;
pub mod titlebar;
pub mod window;

pub use shellman_ui::appearance::Appearance;
pub use text_field::TextField;
pub use theme::{Palette, Tone};

/// Loads and applies `Appearance` from disk (`%APPDATA%\shellman\appearance.json`) so
/// `shellman_ui::theme::colors()` and [`Palette::current()`] reflect user preferences and
/// Windows dark/light/high-contrast settings.
pub fn init_theme() -> Appearance {
    use shellman_ui::theme::window_style::ThemeChoice;
    let appearance = Appearance::load_or(Appearance::default());
    appearance.apply_headless();
    let light = match appearance.theme {
        ThemeChoice::Light => true,
        ThemeChoice::Dark => false,
        ThemeChoice::Custom => !appearance.custom_theme.is_dark(),
        ThemeChoice::Windows => detect_windows_light_mode(),
    };
    shellman_ui::theme::set_light(light);
    appearance
}

/// Reads Windows' `AppsUseLightTheme` registry preference (defaults to dark if unavailable).
pub fn detect_windows_light_mode() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut val: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut val).cast()),
            Some(&mut size),
        )
        .is_ok()
    };
    ok && val != 0
}
