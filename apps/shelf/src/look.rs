//! The shelf's look: the saved Appearance (theme, accent, glass), Windows' light or dark mode and
//! high contrast, read again whenever any of them changes. `SHELLMAN_FORCE_LIGHT` /
//! `SHELLMAN_FORCE_DARK` show one palette without changing Windows' setting.

use shellman_ui::appearance::Appearance;

/// Applies the look as it is now and returns the saved Appearance.
pub fn current() -> Appearance {
    let look = shellman_gpui::init_theme();
    if std::env::var_os("SHELLMAN_FORCE_LIGHT").is_some() {
        shellman_ui::theme::set_light(true);
    } else if std::env::var_os("SHELLMAN_FORCE_DARK").is_some() {
        shellman_ui::theme::set_light(false);
    }
    look
}
