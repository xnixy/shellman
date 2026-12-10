//! Shared GPUI component library for shellman's standalone windows, built on top of
//! `shellman-ui`'s Guesthouse GPUI (`573bee7`) palette, semantic tokens, and persisted
//! `Appearance` settings.

pub mod access;
pub mod components;
pub mod icons;
pub mod line_edit;
pub mod menu;
pub mod motion;
pub mod setup;
pub mod sidebar;
pub mod slider;
pub mod sparkline;
pub mod surface;
pub mod text_field;
pub mod theme;
pub mod titlebar;
pub mod wake;
pub mod window;

pub use shellman_ui::appearance::Appearance;
pub use text_field::TextField;
pub use theme::{Palette, Tone};

/// Loads and applies `Appearance` from disk (`%APPDATA%\shellman\appearance.json`) so
/// `shellman_ui::theme::colors()` and [`Palette::current()`] reflect user preferences and
/// Windows dark/light/high-contrast settings.
pub fn init_theme() -> Appearance {
    let appearance = Appearance::load_or(Appearance::default());
    apply_look(&appearance);
    appearance
}

/// Makes the theme use `look`: its window style, colours, accent, glass and light or dark.
pub fn apply_look(look: &Appearance) {
    look.apply_headless();
    shellman_ui::theme::set_light(is_light(look));
}

/// Follows Windows: when `look` takes light or dark mode or the accent from Windows, re-reads
/// them (at most every 2 s; cheap to call each tick) and applies them. True when the theme changed,
/// so the caller refreshes its palette and redraws.
pub fn follow_system(look: &Appearance) -> bool {
    use shellman_ui::theme::window_style::ThemeChoice;
    use shellman_ui::theme::AccentChoice;
    use std::cell::Cell;
    use std::time::{Duration, Instant};
    thread_local!(static LAST: Cell<Option<Instant>> = const { Cell::new(None) });
    if look.theme != ThemeChoice::Windows && look.accent != AccentChoice::System {
        return false;
    }
    let now = Instant::now();
    if LAST.with(|l| l.get()).is_some_and(|t| now - t < Duration::from_secs(2)) {
        return false;
    }
    LAST.with(|l| l.set(Some(now)));
    let key = |p: &Palette| (p.is_light, p.accent, p.bg);
    let before = key(&Palette::current());
    apply_look(look);
    key(&Palette::current()) != before
}

/// Whether `look` is light: its theme choice, Windows' mode for "Windows", with
/// `SHELLMAN_THEME=light|dark` (or `SHELLMAN_FORCE_LIGHT`) overriding it for previews.
pub fn is_light(look: &Appearance) -> bool {
    use shellman_ui::theme::window_style::ThemeChoice;
    if std::env::var_os("SHELLMAN_FORCE_LIGHT").is_some() {
        return true;
    }
    match std::env::var("SHELLMAN_THEME").as_deref() {
        Ok("light") => return true,
        Ok("dark") => return false,
        _ => {}
    }
    match look.theme {
        ThemeChoice::Light => true,
        ThemeChoice::Dark => false,
        ThemeChoice::Custom => !look.custom_theme.is_dark(),
        ThemeChoice::Windows => detect_windows_light_mode(),
    }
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

/// A GPUI application on this platform's backend (GPUI 0.3 keeps the backends in `gpui_platform`).
pub fn application() -> gpui::Application {
    gpui_platform::application()
}
