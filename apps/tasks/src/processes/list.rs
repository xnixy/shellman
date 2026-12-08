//! Sortable process table inside a Guesthouse `12 px` card. Pauses automatic resort while hovered.

use super::row::{self, COLUMNS};
use crate::app::{State, TasksView};
use gpui::{
    div, list, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled,
};
use shellman_core::procs::sort::Column;
use shellman_gpui::components::{card, divider};

pub fn render(st: &mut State, cx: &mut Context<TasksView>) -> AnyElement {
    let p = st.palette;
    let sort = st.list.sort;

    let col_hdr = |col_idx: usize, col: Column, title: &'static str, width: Option<f32>, align_right: bool| {
        let current = sort.column == col;
        let color = if current { p.text } else { p.muted };
        let arrow = if sort.descending { "\u{E70D}" } else { "\u{E70E}" };
        let mut el = div()
            .id(("proc-hdr", col_idx))
            .h_full()
            .px(px(6.))
            .flex()
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(if current { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
            .text_color(color)
            .hover(move |s| s.text_color(p.text))
            .on_click(cx.listener(move |this, _, _, cx| {
                let s = this.st.list.sort.clicked(col);
                this.st.list.set_sort(s);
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
        .child(col_hdr(0, Column::Name, "Name", None, false));
    for (idx, c) in COLUMNS.iter().enumerate() {
        let right = c.column != Column::Status;
        header = header.child(col_hdr(idx + 1, c.column, c.title, Some(c.width), right));
    }

    // Only the rows on screen are built: hundreds of processes each second made every frame (and
    // dragging the window) slow. Told about new lines only when they changed, so the scroll stays.
    if st.proc_lines != st.list.lines {
        let old = st.proc_rows.item_count();
        st.proc_rows.splice(0..old, st.list.lines.len());
        st.proc_lines = st.list.lines.clone();
    }
    let rows = list(
        st.proc_rows.clone(),
        cx.processor(|this, ix: usize, _window, cx| match this.st.proc_lines.get(ix).copied() {
            Some(line) => div().w_full().pb(px(1.)).child(row::render(line, ix, &mut this.st, cx)).into_any_element(),
            None => div().into_any_element(),
        }),
    )
    .size_full();
    let body = div().id("process-scroll").flex_1().min_h(px(0.)).w_full().px(px(6.)).py(px(6.)).child(rows);

    card(&p)
        .id("process-card")
        .flex_1()
        .min_h(px(0.))
        .overflow_hidden()
        .on_hover(cx.listener(|this, hovered: &bool, _, _| {
            this.st.list.hold(*hovered);
        }))
        .flex()
        .flex_col()
        .child(header)
        .child(divider(&p))
        .child(body)
        .into_any_element()
}

/// A column header as a screen reader says it: "CPU, sorted descending".
#[allow(dead_code)]
pub fn header_name(title: &str, current: bool, descending: bool) -> String {
    match (current, descending) {
        (false, _) => format!("{title}, sort by"),
        (true, true) => format!("{title}, sorted descending"),
        (true, false) => format!("{title}, sorted ascending"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn headers_say_their_sort() {
        assert_eq!(super::header_name("CPU", true, true), "CPU, sorted descending");
        assert_eq!(super::header_name("Name", true, false), "Name, sorted ascending");
        assert_eq!(super::header_name("PID", false, true), "PID, sort by");
    }
}
