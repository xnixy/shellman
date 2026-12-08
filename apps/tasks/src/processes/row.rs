//! Process row rendering (`28 px` tall) in GPUI, keeping `row_name`, `helper_kind`, and tests.

use super::details;
use crate::app::{State, TasksView};
use crate::model::Line;
use gpui::{
    div, img, px, ObjectFit, StyledImage, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, SharedString, StatefulInteractiveElement, Styled,
};
use shellman_core::procs::policy::{self, Verdict};
use shellman_core::procs::sort::Column;
use shellman_core::procs::{format, Key, Proc, Status};

pub struct Col {
    pub column: Column,
    pub title: &'static str,
    pub width: f32,
}

pub const COLUMNS: [Col; 6] = [
    Col { column: Column::Cpu, title: "CPU", width: 64.0 },
    Col { column: Column::Memory, title: "Memory", width: 98.0 },
    Col { column: Column::Disk, title: "Disk", width: 78.0 },
    Col { column: Column::Gpu, title: "GPU", width: 58.0 },
    Col { column: Column::Pid, title: "PID", width: 68.0 },
    Col { column: Column::Status, title: "Status", width: 112.0 },
];

pub struct Numbers {
    pub cpu: f32,
    pub memory: u64,
    pub disk: f64,
    pub gpu: Option<f32>,
    pub pid: u32,
    pub status: Status,
}

pub fn render(line: Line, row_idx: usize, st: &mut State, cx: &mut Context<TasksView>) -> AnyElement {
    let p = st.palette;
    match line {
        Line::Heading { apps, count } => {
            let title = if apps { "Apps" } else { "Background processes" };
            div()
                .w_full()
                .px(px(10.))
                .pt(px(8.))
                .pb(px(4.))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(title))
                .child(div().text_size(px(12.)).text_color(p.muted).child(format!("({count})")))
                .into_any_element()
        }
        Line::Details { proc } => details::render(proc, st),
        Line::Group { group, open } => {
            let g = &st.list.groups[group];
            let root = g.root;
            let t = st.list.totals[group];
            let n = Numbers {
                cpu: t.cpu,
                memory: t.memory,
                disk: t.disk,
                gpu: t.gpu,
                pid: st.list.procs[root].key.pid,
                status: st.list.group_status(group),
            };
            let label = st.list.group_label(group).to_owned();
            let members = g.members.len();
            let extra = if members > 0 {
                format!("({})", members + 1)
            } else if g.app && *st.list.procs[root].description != label {
                st.list.procs[root].description.to_string()
            } else {
                String::new()
            };
            let open_opt = (members > 0).then_some(open);
            draw_row(row_idx, root, 0.0, open_opt, &label, &extra, &n, st, cx)
        }
        Line::Member { proc, .. } => {
            let proc_ref = &st.list.procs[proc];
            let n = Numbers {
                cpu: proc_ref.cpu,
                memory: proc_ref.memory,
                disk: proc_ref.disk,
                gpu: proc_ref.gpu,
                pid: proc_ref.key.pid,
                status: proc_ref.status(),
            };
            let label = proc_ref.title().map(str::to_owned).unwrap_or_else(|| proc_ref.description.to_string());
            let extra = match proc_ref.title() {
                Some(_) => proc_ref.description.to_string(),
                None => helper_kind(&proc_ref.command_line).unwrap_or_default().to_owned(),
            };
            draw_row(row_idx, proc, 22.0, None, &label, &extra, &n, st, cx)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_row(
    row_idx: usize,
    proc_idx: usize,
    indent: f32,
    open: Option<bool>,
    label: &str,
    extra: &str,
    n: &Numbers,
    st: &mut State,
    cx: &mut Context<TasksView>,
) -> AnyElement {
    let p = st.palette;
    let icon = st.list.procs[proc_idx].exe.clone().and_then(|exe| st.icons.get(&exe, false));
    let proc_ref: &Proc = &st.list.procs[proc_idx];
    let key: Key = proc_ref.key;
    let member_row = indent > 0.0;
    let is_group = st.list.groups.iter().any(|g| g.root == proc_idx && !g.members.is_empty());
    let selected = st.list.selected == Some(key) && (st.list.as_member == member_row || !is_group);
    let verdict = policy::may_end(proc_ref, st.own_pid);
    let hover_bg = p.row_hover;

    let mut row = div()
        .id(("proc-row", row_idx))
        .w_full()
        .h(px(30.))
        .px(px(6.))
        .rounded(px(9.))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                if ev.click_count >= 2 {
                    if open.is_some() {
                        this.st.list.toggle(key);
                    } else {
                        this.st.list.select_row(key, member_row);
                        this.st.list.toggle_details();
                    }
                } else {
                    this.st.list.select_row(key, member_row);
                }
                cx.notify();
            }),
        );

    if selected {
        row = row.bg(p.accent_bg).border_1().border_color(p.accent_border);
    } else {
        row = row.hover(move |s| s.bg(hover_bg));
    }

    let chevron_slot: AnyElement = if let Some(is_open) = open {
        div()
            .id(("proc-chevron", row_idx))
            .w(px(22.))
            .h(px(22.))
            .flex_shrink_0()
            .rounded(px(5.))
            .flex()
            .items_center()
            .justify_center()
            .font_family("Segoe MDL2 Assets")
            .text_size(px(9.))
            .text_color(p.muted)
            .hover(move |s| s.bg(p.surface1).text_color(p.text))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.st.list.toggle(key);
                cx.notify();
            }))
            .child(if is_open { "\u{E70D}" } else { "\u{E76C}" })
            .into_any_element()
    } else {
        div().w(px(22.)).h(px(22.)).flex_shrink_0().into_any_element()
    };

    let lock_glyph = match verdict {
        Verdict::Critical(_) | Verdict::Denied(_) => Some("\u{E72E}"),
        Verdict::Protected(_) => Some("\u{EA18}"),
        Verdict::Allowed => None,
    };

    let mut name_col = div()
        .flex_1()
        .min_w(px(0.))
        .pl(px(indent))
        .flex()
        .items_center()
        .gap(px(6.))
        .child(chevron_slot)
        .child(match icon {
            // The program's own icon, as Windows' Task Manager shows it.
            Some(image) => div()
                .w(px(18.))
                .h(px(18.))
                .flex_shrink_0()
                .child(img(image).size_full().object_fit(ObjectFit::Contain))
                .into_any_element(),
            None => div()
                .w(px(18.))
                .h(px(18.))
                .flex_shrink_0()
                .rounded(px(5.))
                .bg(p.surface0)
                .flex()
                .items_center()
                .justify_center()
                .font_family("Segoe MDL2 Assets")
                .text_size(px(10.))
                .text_color(if selected { p.accent_text } else { p.muted })
                .child("\u{E737}")
                .into_any_element(),
        })
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                .text_color(p.text)
                .truncate()
                .child(SharedString::from(label.to_owned())),
        );

    if !extra.is_empty() {
        name_col = name_col.child(
            div()
                .text_size(px(11.5))
                .text_color(p.muted)
                .truncate()
                .child(SharedString::from(extra.to_owned())),
        );
    }
    if let Some(lg) = lock_glyph {
        name_col = name_col.child(
            div()
                .font_family("Segoe MDL2 Assets")
                .text_size(px(10.))
                .text_color(p.muted)
                .flex_shrink_0()
                .child(lg),
        );
    }

    let gpu_str = n.gpu.map(format::percent).unwrap_or_else(|| "—".into());
    let (status_str, status_color) = match n.status {
        Status::Running => ("", p.muted),
        Status::Suspended => ("Suspended", p.muted),
        Status::NotResponding => ("Not responding", p.warn),
    };

    let num_cell = |w: f32, val: String, busy: bool| {
        div()
            .w(px(w))
            .flex_shrink_0()
            .px(px(6.))
            .text_size(px(12.))
            .text_color(if busy { p.text } else { p.muted })
            .flex()
            .justify_end()
            .child(SharedString::from(val))
    };

    row.child(name_col)
        .child(num_cell(COLUMNS[0].width, format::percent(n.cpu), n.cpu >= 0.05))
        .child(num_cell(COLUMNS[1].width, format::memory_mb(n.memory), true))
        .child(num_cell(COLUMNS[2].width, format::rate(n.disk), n.disk >= 50_000.0))
        .child(num_cell(COLUMNS[3].width, gpu_str, n.gpu.is_some_and(|g| g >= 0.05)))
        .child(num_cell(COLUMNS[4].width, n.pid.to_string(), false))
        .child(
            div()
                .w(px(COLUMNS[5].width))
                .flex_shrink_0()
                .px(px(6.))
                .text_size(px(12.))
                .text_color(status_color)
                .truncate()
                .child(status_str),
        )
        .into_any_element()
}

/// Preserved spoken screen-reader formatter (tested).
#[allow(dead_code)]
pub fn row_name(label: &str, extra: &str, n: &Numbers, open: Option<bool>, locked: bool) -> String {
    let mut s = label.to_owned();
    if !extra.is_empty() {
        s += &format!(" {extra}");
    }
    let gpu = n.gpu.map(format::percent).unwrap_or_else(|| "none".into());
    s += &format!(
        ", CPU {}, Memory {}, Disk {}, GPU {gpu}, PID {}",
        format::percent(n.cpu),
        format::memory_mb(n.memory),
        format::rate(n.disk),
        n.pid
    );
    match n.status {
        Status::Running => {}
        Status::Suspended => s += ", Suspended",
        Status::NotResponding => s += ", Not responding",
    }
    match open {
        Some(true) => s += ", expanded",
        Some(false) => s += ", collapsed",
        None => {}
    }
    if locked {
        s += ", cannot be ended";
    }
    s
}

/// What a browser-style helper is for, from its command line.
fn helper_kind(command_line: &str) -> Option<&str> {
    if let Some(at) = command_line.find("--type=") {
        let rest = &command_line[at + 7..];
        let end = rest.find(|c: char| c.is_whitespace() || c == '"').unwrap_or(rest.len());
        let kind = &rest[..end];
        if kind == "utility" {
            if let Some(sub) = command_line.find("--utility-sub-type=") {
                let s = &command_line[sub + 19..];
                let s = &s[..s.find(|c: char| c.is_whitespace() || c == '"').unwrap_or(s.len())];
                return s.split('.').next().filter(|s| !s.is_empty()).or(Some(kind));
            }
        }
        return (!kind.is_empty()).then_some(kind);
    }
    if command_line.contains("-contentproc") {
        return command_line.split_whitespace().last().filter(|w| w.chars().all(|c| c.is_ascii_alphabetic()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{helper_kind, row_name, Numbers};
    use shellman_core::procs::Status;

    #[test]
    fn rows_say_every_column() {
        let n = Numbers { cpu: 3.0, memory: 512 * 1024 * 1024, disk: 0.0, gpu: None, pid: 42, status: Status::NotResponding };
        let s = row_name("Firefox", "(5)", &n, Some(false), true);
        assert!(s.starts_with("Firefox (5), CPU "), "{s}");
        assert!(s.contains("PID 42") && s.contains("GPU none") && s.contains("Memory "), "{s}");
        assert!(s.ends_with("Not responding, collapsed, cannot be ended"), "{s}");
        let plain = row_name("x", "", &Numbers { status: Status::Running, ..n }, None, false);
        assert!(plain.starts_with("x, CPU ") && plain.ends_with("PID 42"), "{plain}");
    }

    #[test]
    fn helpers_say_what_they_are_for() {
        assert_eq!(helper_kind(r#""C:\x\helium.exe" --type=renderer --lang=en"#), Some("renderer"));
        assert_eq!(helper_kind("x.exe --type=gpu-process"), Some("gpu-process"));
        assert_eq!(helper_kind("x.exe --type=utility --utility-sub-type=network.mojom.NetworkService"), Some("network"));
        assert_eq!(helper_kind(r#""firefox.exe" -contentproc -childID 3 -isForBrowser 12 tab"#), Some("tab"));
        assert_eq!(helper_kind("notepad.exe"), None);
    }
}
