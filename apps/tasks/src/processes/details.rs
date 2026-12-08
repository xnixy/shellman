//! Inline expanded details card under a selected process row.

use crate::app::State;
use gpui::{div, px, AnyElement, FontWeight, IntoElement, ParentElement, SharedString, Styled};

pub fn render(proc_idx: usize, st: &mut State) -> AnyElement {
    let p = st.palette;
    let key = st.list.procs[proc_idx].key;
    let control = st.control;
    let details = st
        .details
        .entry(key)
        .or_insert_with(|| shellman_core::procs::Control::details(&control, key))
        .clone();
    let proc = &st.list.procs[proc_idx];
    let unknown = |s: Option<String>| s.unwrap_or_else(|| "Not readable".into());
    let parent = st
        .list
        .procs
        .iter()
        .find(|q| q.key.pid == proc.parent && q.key.created <= proc.key.created)
        .map(|q| format!("{} ({})", q.name, proc.parent))
        .unwrap_or_else(|| format!("{} (ended)", proc.parent));
    let path = proc
        .exe
        .as_ref()
        .map(|e| e.display().to_string())
        .unwrap_or_else(|| "Not readable".into());
    let command = if proc.command_line.is_empty() {
        "Not readable".to_owned()
    } else {
        proc.command_line.to_string()
    };
    let fields: [(&str, String); 8] = [
        ("User", unknown(details.user.clone())),
        ("Started", details.started.clone()),
        ("Architecture", details.architecture.map(str::to_owned).unwrap_or_else(|| "Not readable".into())),
        ("Elevated", details.elevated.map(|e| if e { "Yes" } else { "No" }.to_owned()).unwrap_or_else(|| "Not readable".into())),
        ("Threads", proc.threads.to_string()),
        ("Handles", proc.handles.to_string()),
        ("Parent", parent),
        ("Session", proc.session.to_string()),
    ];

    let cell = |label: &'static str, value: String| {
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().text_size(px(11.)).text_color(p.muted).child(label))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.text)
                    .truncate()
                    .child(SharedString::from(value)),
            )
    };

    let mut meta_grid = div().w_full().flex().flex_col().gap(px(8.));
    for chunk in fields.chunks(4) {
        let mut row = div().w_full().flex().gap(px(12.));
        for (l, v) in chunk {
            row = row.child(cell(l, v.clone()));
        }
        meta_grid = meta_grid.child(row);
    }

    div()
        .w_full()
        .mx(px(6.))
        .my(px(4.))
        .p(px(12.))
        .rounded(px(10.))
        .bg(p.surface0)
        .border_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .w_full()
                .flex()
                .gap(px(12.))
                .child(cell("Path", path))
                .child(cell("Command line", command)),
        )
        .child(meta_grid)
        .into_any_element()
}
