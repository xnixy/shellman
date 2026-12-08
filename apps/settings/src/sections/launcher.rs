//! Launcher: clearing the history that decides which apps come up first.

use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{AnyElement, Context, Entity, IntoElement, Window};

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    _cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = &st.palette;
    let count = st.launcher.apps_used();
    let detail = match count {
        0 => "Nothing kept yet. Every app you open from the launcher counts towards its most used list.".to_owned(),
        1 => "1 app in the most used list.".to_owned(),
        n => format!("{n} apps in the most used list."),
    };
    let rows = vec![page::row(
        "Most used history",
        &detail,
        page::action_button(
            "clear-launcher-history",
            "Clear history",
            false,
            false,
            count > 0,
            p,
            move |_, cx| {
                view.update(cx, |this, cx| {
                    this.st.launcher.clear_history();
                    this.st.save_launcher();
                    cx.notify();
                });
            },
        ),
        p,
    )
    .into_any_element()];

    page::group("", rows, p).into_any_element()
}
