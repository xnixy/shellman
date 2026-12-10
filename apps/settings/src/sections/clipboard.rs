//! Clipboard: the history Win+V shows (`shellman-clipboard`), on or off, kept across restarts or
//! not, and cleared. The history follows `clipboard.json`; Clear is a request in it (see
//! `shellman_core::settings::clipboard`), so it works whether the history is running or not.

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
    let c = st.clipboard.clone();
    let rows = vec![
        page::row(
            "Clipboard history",
            "Keep what you copy, and press Win+V to paste it again. Text, pictures and files; up to 50 items, and pinned ones.",
            page::toggle("clipboard-history", c.history, false, p, {
                let v = view.clone();
                move |on, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.clipboard.history = on;
                        this.st.save_clipboard();
                        cx.notify();
                    });
                }
            }),
            p,
        )
        .into_any_element(),
        page::row(
            "Keep after restarting",
            "Save unpinned items to disk too, so they are still there after you sign in again. Pinned items are always kept.",
            page::toggle("clipboard-keep", c.keep_unpinned, !c.history, p, {
                let v = view.clone();
                move |on, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.clipboard.keep_unpinned = on;
                        this.st.save_clipboard();
                        cx.notify();
                    });
                }
            }),
            p,
        )
        .into_any_element(),
        page::row(
            "Clear clipboard history",
            "Removes every item except pinned ones. What is on the clipboard now stays.",
            page::action_button("clipboard-clear", "Clear", false, false, true, p, move |_, cx| {
                view.update(cx, |this, cx| {
                    this.st.clipboard.request_clear();
                    this.st.save_clipboard();
                    cx.notify();
                });
            }),
            p,
        )
        .into_any_element(),
    ];
    page::group("", rows, p).into_any_element()
}
