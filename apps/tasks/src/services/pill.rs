//! Bottom command bar for Services (`Go to process`, `Copy name`, `Copy PID`, `"Read only"`).

use crate::app::{Page as Tab, State, TasksView};
use gpui::{div, px, AnyElement, ClipboardItem, Context, IntoElement, ParentElement, SharedString, Styled};
use shellman_core::services::logic;
use shellman_gpui::components::{card, secondary_button};

pub fn render(st: &State, cx: &mut Context<TasksView>) -> AnyElement {
    let p = st.palette;
    let bar = card(&p)
        .h(px(52.))
        .px(px(14.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.));

    let Some(s) = st.services.current().cloned() else {
        let all = &st.services.all;
        let msg = if st.services.loaded {
            format!("{} services, {} running. Select one to read what it does.", all.len(), logic::running(all))
        } else {
            "Reading services...".to_owned()
        };
        return bar
            .child(div().text_size(px(12.5)).text_color(p.muted).child(SharedString::from(msg)))
            .into_any_element();
    };

    let running = s.pid != 0;
    let pid = s.pid;
    let svc_name = s.name.clone();
    let pid_str = s.pid.to_string();

    let left = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(secondary_button("svc-goto", "Go to process", !running, &p, cx.listener(move |this, _, _, cx| {
            if let Some(key) = this.st.list.procs.iter().find(|pr| pr.key.pid == pid).map(|pr| pr.key) {
                this.st.list.select(Some(key));
                this.st.list.reveal = true;
            }
            this.st.clear_search = true;
            this.st.go_to = Some(Tab::Processes);
            cx.notify();
        })))
        .child(secondary_button("svc-copy-name", "Copy name", false, &p, move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(svc_name.clone()));
        }))
        .child(secondary_button("svc-copy-pid", "Copy PID", !running, &p, move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(pid_str.clone()));
        }));

    bar.child(left)
        .child(div().text_size(px(12.)).text_color(p.muted).child("Read only"))
        .into_any_element()
}
