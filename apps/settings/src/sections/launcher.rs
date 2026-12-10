//! Launcher: clearing the history that decides which apps come up first and the run mode's
//! history of commands, and what the search looks through besides apps (Launcher › Search):
//! files and folders on or off, and folders to search besides the standard ones.

use crate::app::SettingsView;
use crate::page;
use crate::pick::Pick;
use crate::state::State;
use gpui::{div, px, AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use shellman_pick::Mode;
use shellman_ui::theme::glyph;

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    _cx: &mut Context<SettingsView>,
) -> AnyElement {
    // A folder chosen in the picker (`tick` keeps frames coming while it is open).
    if let Some(choice) = st.launcher_pick.as_mut().and_then(Pick::poll) {
        st.launcher_pick = None;
        if let Some(folder) = choice {
            if st.launcher.search.add_folder(folder) {
                st.save_launcher();
            }
        }
    }
    let p = st.palette;
    let count = st.launcher.apps_used();
    let detail = match count {
        0 => "Nothing kept yet. Every app you open from the launcher counts towards its most used list.".to_owned(),
        1 => "1 app in the most used list.".to_owned(),
        n => format!("{n} apps in the most used list."),
    };
    let v = view.clone();
    let history = vec![page::row(
        "Most used history",
        &detail,
        page::action_button("clear-launcher-history", "Clear history", false, false, count > 0, &p, move |_, cx| {
            v.update(cx, |this, cx| {
                this.st.launcher.clear_history();
                this.st.save_launcher();
                cx.notify();
            });
        }),
        &p,
    )
    .into_any_element()];

    let commands = st.run_history.commands.len();
    let run_detail = match commands {
        0 => "Nothing kept yet. Commands run with Win+R are offered again as you type.".to_owned(),
        1 => "1 command kept.".to_owned(),
        n => format!("{n} commands kept."),
    };
    let v = view.clone();
    let run = vec![page::row(
        "Run history",
        &run_detail,
        page::action_button("clear-run-history", "Clear history", false, false, commands > 0, &p, move |_, cx| {
            v.update(cx, |this, cx| {
                this.st.run_history.clear();
                this.st.save_run_history();
                cx.notify();
            });
        }),
        &p,
    )
    .into_any_element()];

    let files = st.launcher.search.files;
    let v = view.clone();
    let mut search = vec![page::row(
        "Files and folders",
        "Find files and folders by name, after the apps: Desktop, Documents, Downloads, Pictures, Music, Videos, recent items and the folders below.",
        page::toggle("launcher-search-files", files, false, &p, move |on, _, cx| {
            v.update(cx, |this, cx| {
                this.st.launcher.search.files = on;
                this.st.save_launcher();
                cx.notify();
            });
        }),
        &p,
    )
    .into_any_element()];
    let folders = st.launcher.search.folders.clone();
    if folders.is_empty() {
        search.push(page::muted_row("No other folders. Add one to find what is in it too.", &p));
    }
    for (i, folder) in folders.iter().enumerate() {
        let v = view.clone();
        let name = folder.file_name().map_or_else(|| folder.display().to_string(), |n| n.to_string_lossy().into_owned());
        let remove = div()
            .id(("launcher-folder-remove", i))
            .w(px(28.))
            .h(px(28.))
            .rounded(px(14.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(p.surface1))
            .child(page::icon_glyph(glyph::CLOSE, 12.0, p.text))
            .on_click(move |_, _, cx| {
                v.update(cx, |this, cx| {
                    this.st.launcher.search.remove_folder(i);
                    this.st.save_launcher();
                    cx.notify();
                });
            });
        search.push(page::row(&name, &folder.display().to_string(), remove, &p).into_any_element());
    }
    let v = view.clone();
    let choosing = st.launcher_pick.is_some();
    search.push(
        page::row(
            "Add a folder",
            "Its files and folders, and everything below them, are found by name.",
            page::action_button("launcher-folder-add", if choosing { "Choosing…" } else { "Add folder…" }, false, false, !choosing, &p, move |_, cx| {
                v.update(cx, |this, cx| {
                    if let Ok(pick) = Pick::start(Mode::Folder, "Choose a folder to search", Vec::new()) {
                        this.st.launcher_pick = Some(pick);
                    }
                    cx.notify();
                });
            }),
            &p,
        )
        .into_any_element(),
    );

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(page::group("", history, &p))
        .child(page::group("Run", run, &p))
        .child(page::group("Search", search, &p))
        .into_any_element()
}
