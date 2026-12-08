//! Services table & selected service detail card in GPUI.

use crate::app::{State, TasksView};
use gpui::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled,
};
use shellman_core::services::logic::Column;
use shellman_core::services::State as Run;
use shellman_gpui::components::{card, divider};

const COLUMNS: [(Column, &str, f32); 4] = [
    (Column::Name, "Service name", 190.0),
    (Column::Status, "Status", 104.0),
    (Column::Startup, "Startup type", 150.0),
    (Column::Pid, "PID", 70.0),
];

pub fn render(st: &mut State, cx: &mut Context<TasksView>) -> AnyElement {
    let p = st.palette;
    let sort = st.services.sort;

    let col_hdr = |col_idx: usize, col: Column, title: &'static str, width: Option<f32>, align_right: bool| {
        let current = sort.column == col;
        let color = if current { p.text } else { p.muted };
        let arrow = if sort.descending { "\u{E70D}" } else { "\u{E70E}" };
        let mut el = div()
            .id(("svc-hdr", col_idx))
            .h_full()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(if current { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
            .text_color(color)
            .hover(move |s| s.text_color(p.text))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.st.services.sort = this.st.services.sort.clicked(col);
                cx.notify();
            }));

        if let Some(w) = width {
            el = el.w(px(w)).flex_shrink_0();
        } else {
            el = el.flex_1().min_w(px(0.));
        }
        if align_right {
            el = el.justify_end();
        } else {
            el = el.justify_start();
        }
        if align_right && current {
            el = el.child(div().font_family("Segoe MDL2 Assets").text_size(px(8.)).child(arrow));
        }
        el = el.child(title);
        if !align_right && current {
            el = el.child(div().font_family("Segoe MDL2 Assets").text_size(px(8.)).child(arrow));
        }
        el
    };

    let mut header = div()
        .w_full()
        .h(px(36.))
        .px(px(10.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .child(col_hdr(0, Column::Display, "Name", None, false));
    for (idx, (col, title, w)) in COLUMNS.iter().enumerate() {
        header = header.child(col_hdr(idx + 1, *col, title, Some(*w), *col == Column::Pid));
    }

    let body: AnyElement = if st.services.rows.is_empty() {
        let msg = if !st.services.loaded {
            "Reading services..."
        } else if st.services.all.is_empty() {
            "Windows did not list any services."
        } else {
            "No service matches the search."
        };
        div()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(13.))
            .text_color(p.muted)
            .child(msg)
            .into_any_element()
    } else {
        let mut scroll = div()
            .id("service-scroll")
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .px(px(6.))
            .py(px(6.))
            .flex()
            .flex_col()
            .gap(px(1.));

        for (r_idx, &svc_idx) in st.services.rows.iter().enumerate() {
            let s = &st.services.all[svc_idx];
            let name_owned = s.name.clone();
            let selected = st.services.selected.as_deref() == Some(s.name.as_str());
            let (dot, tone) = match s.state {
                Run::Running => (p.accent_text, p.text),
                Run::Stopped => (p.muted, p.muted),
                Run::Starting | Run::Stopping | Run::Paused => (p.warn, p.text),
            };
            let hover_bg = p.row_hover;

            let mut row = div()
                .id(("svc-row", r_idx))
                .w_full()
                .h(px(30.))
                .px(px(8.))
                .rounded(px(9.))
                .flex()
                .items_center()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.st.services.selected = Some(name_owned.clone());
                    cx.notify();
                }));

            if selected {
                row = row.bg(p.accent_bg).border_1().border_color(p.accent_border);
            } else {
                row = row.hover(move |s| s.bg(hover_bg));
            }

            row = row
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .pr(px(8.))
                        .text_size(px(12.5))
                        .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                        .text_color(p.text)
                        .truncate()
                        .child(SharedString::from(s.display.clone())),
                )
                .child(
                    div()
                        .w(px(COLUMNS[0].2))
                        .flex_shrink_0()
                        .px(px(8.))
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .truncate()
                        .child(SharedString::from(s.name.clone())),
                )
                .child(
                    div()
                        .w(px(COLUMNS[1].2))
                        .flex_shrink_0()
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().w(px(6.)).h(px(6.)).rounded(px(999.)).bg(dot))
                        .child(div().text_size(px(12.)).text_color(tone).child(s.state.label())),
                )
                .child(
                    div()
                        .w(px(COLUMNS[2].2))
                        .flex_shrink_0()
                        .px(px(8.))
                        .text_size(px(12.))
                        .text_color(if s.startup.is_some() { p.text } else { p.muted })
                        .truncate()
                        .child(s.startup_label()),
                )
                .child(
                    div()
                        .w(px(COLUMNS[3].2))
                        .flex_shrink_0()
                        .px(px(8.))
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .flex()
                        .justify_end()
                        .child(SharedString::from(s.pid_label())),
                );

            scroll = scroll.child(row);
        }
        scroll.into_any_element()
    };

    card(&p)
        .flex_1()
        .min_h(px(0.))
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(header)
        .child(divider(&p))
        .child(body)
        .into_any_element()
}

/// Detail card for the selected service: display name, metadata line, and description.
pub fn detail_card(st: &State) -> Option<AnyElement> {
    let s = st.services.current()?;
    let p = st.palette;
    let pid = if s.pid == 0 { String::new() } else { format!("  ·  PID {}", s.pid) };
    let meta = format!("{}  ·  {}  ·  {}{pid}", s.name, s.state.label(), s.startup_label());
    let (desc, desc_color) = match &s.description {
        Some(d) => (d.clone(), p.text),
        None => ("No description.".to_owned(), p.muted),
    };

    Some(
        card(&p)
            .p(px(14.))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .child(SharedString::from(s.display.clone())),
            )
            .child(div().text_size(px(12.)).text_color(p.muted).child(SharedString::from(meta)))
            .child(
                div()
                    .pt(px(4.))
                    .text_size(px(12.5))
                    .text_color(desc_color)
                    .child(SharedString::from(desc)),
            )
            .into_any_element(),
    )
}
