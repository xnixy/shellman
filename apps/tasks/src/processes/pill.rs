//! Bottom inline command card for Process actions (End task, End tree, Open location, Copy, Details,
//! and inline confirmation / elevation / closing prompts).

use crate::actions::{self, Act, Ask};
use crate::app::{State, TasksView};
use gpui::{div, px, AnyElement, ClipboardItem, Context, IntoElement, ParentElement, SharedString, Styled};
use shellman_core::procs::policy::Verdict;
use shellman_gpui::components::{card, danger_button, primary_button, secondary_button};

pub fn render(st: &mut State, cx: &mut Context<TasksView>) -> AnyElement {
    let p = st.palette;
    let ask = st.actions.ask.clone();
    let mut row = card(&p)
        .h(px(52.))
        .px(px(14.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.));

    match ask {
        Ask::Confirm { act, keys, name, warning } => {
            let q = match act {
                Act::End if keys.len() > 1 => format!("End {name}, all {} of its processes?", keys.len()),
                Act::End => format!("End {name}?"),
                Act::Tree if keys.len() > 1 => format!("End {name} and the {} processes it started?", keys.len() - 1),
                Act::Tree => format!("End {name}? It started no other processes."),
            };
            let yes = if warning.is_some() { "End anyway" } else { "End" };
            let mut left = div().flex().items_center().gap(px(10.))
                .child(div().text_size(px(13.)).text_color(p.text).child(q));
            if let Some(w) = warning {
                left = left.child(div().text_size(px(12.)).text_color(p.warn).child(w));
            }
            let right = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(secondary_button("ask-cancel", "Cancel", false, &p, cx.listener(|this, _, _, cx| {
                    this.st.actions.cancel();
                    cx.notify();
                })))
                .child(danger_button("ask-confirm", yes, false, &p, cx.listener(|this, _, _, cx| {
                    this.st.actions.confirm(&this.st.list, &this.st.control);
                    cx.notify();
                })));
            row = row.child(left).child(right);
        }
        Ask::Closing { name, .. } => {
            row = row
                .child(div().text_size(px(13.)).text_color(p.text).child(format!("Asked {name} to close.")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(secondary_button("ask-done", "Done", false, &p, cx.listener(|this, _, _, cx| {
                            this.st.actions.cancel();
                            cx.notify();
                        })))
                        .child(danger_button("ask-end-now", "End now", false, &p, cx.listener(|this, _, _, cx| {
                            this.st.actions.end_now(&this.st.control);
                            cx.notify();
                        }))),
                );
        }
        Ask::Waiting { name } => {
            row = row.child(div().text_size(px(13.)).text_color(p.muted).child(format!("Waiting for Windows' permission to end {name}...")));
        }
        Ask::Note(note) => {
            row = row
                .child(div().text_size(px(13.)).text_color(p.warn).child(SharedString::from(note)))
                .child(primary_button("ask-ok", "OK", false, &p, cx.listener(|this, _, _, cx| {
                    this.st.actions.cancel();
                    cx.notify();
                })));
        }
        Ask::Nothing => {
            let Some(t) = st.list.target() else {
                let apps = st.list.groups.iter().filter(|g| g.app).count();
                let left = format!("{} processes, {apps} apps. Select one to end it or see its details.", st.list.procs.len());
                let took = format!("Read in {:.1} ms", st.took.as_secs_f64() * 1000.0);
                return row
                    .child(div().text_size(px(12.5)).text_color(p.muted).child(left))
                    .child(div().text_size(px(12.)).text_color(p.muted).child(took))
                    .into_any_element();
            };

            let end = actions::verdict(&st.list, &actions::affected(&st.list, t, Act::End), st.own_pid);
            let tree = actions::verdict(&st.list, &actions::affected(&st.list, t, Act::Tree), st.own_pid);
            let proc_ref = &st.list.procs[t.proc];
            let exe = proc_ref.exe.clone();
            let exe_copy = exe.clone();
            let pid = proc_ref.key.pid;
            let has_folder = exe.as_ref().and_then(|e| e.parent()).is_some();
            let details_label = if st.list.details { "Hide details" } else { "Details" };

            let mut btns = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(danger_button("cmd-end", "End task", !end.can_end(), &p, cx.listener(|this, _, _, cx| {
                    this.st.actions.start(&this.st.list, Act::End, &this.st.control, this.st.own_pid);
                    cx.notify();
                })))
                .child(secondary_button("cmd-tree", "End tree", !tree.can_end(), &p, cx.listener(|this, _, _, cx| {
                    this.st.actions.start(&this.st.list, Act::Tree, &this.st.control, this.st.own_pid);
                    cx.notify();
                })))
                .child(secondary_button("cmd-loc", "Open location", !has_folder, &p, cx.listener(move |this, _, _, cx| {
                    if let Some(e) = &exe {
                        if !shellman_core::sibling::start_with("files", &["--select", &e.to_string_lossy()]) {
                            this.st.actions.ask = Ask::Note("Files (shellman-files.exe) was not found next to Task Manager.".into());
                            cx.notify();
                        }
                    }
                })))
                .child(secondary_button("cmd-copy-path", "Copy path", exe_copy.is_none(), &p, move |_, _, cx| {
                    if let Some(e) = &exe_copy {
                        cx.write_to_clipboard(ClipboardItem::new_string(e.display().to_string()));
                    }
                }))
                .child(secondary_button("cmd-copy-pid", "Copy PID", false, &p, move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(pid.to_string()));
                }))
                .child(secondary_button("cmd-details", details_label, false, &p, cx.listener(|this, _, _, cx| {
                    this.st.list.toggle_details();
                    cx.notify();
                })));

            if let Verdict::Protected(r) | Verdict::Critical(r) | Verdict::Denied(r) = end {
                btns = btns.child(div().pl(px(6.)).text_size(px(12.)).text_color(p.muted).truncate().child(r));
            }
            row = row.child(btns);
        }
    }
    row.into_any_element()
}
