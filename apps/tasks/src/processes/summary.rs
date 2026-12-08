//! Top summary card strip: CPU, Memory, GPU, Disk, Network mini sparkline tiles. Clicking
//! any tile opens Performance.

use crate::app::{Page, State, TasksView};
use crate::graph;
use gpui::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled,
};
use shellman_core::procs::format;
use shellman_core::procs::history::Ring;
use shellman_gpui::components::card;
use shellman_gpui::sparkline::sparkline;

struct Tile<'a> {
    label: &'static str,
    value: String,
    detail: String,
    ring: &'a Ring,
    max: f32,
}

pub fn render(st: &State, cx: &mut Context<TasksView>) -> AnyElement {
    let p = &st.palette;
    let s = &st.system;
    let h = &st.histories;
    let m = s.memory;
    let tiles = [
        Tile {
            label: "CPU",
            value: format::percent(s.cpu),
            detail: s.mhz.map(format::mhz).unwrap_or_default(),
            ring: &h.cpu,
            max: 100.0,
        },
        Tile {
            label: "Memory",
            value: format!("{} / {}", format::bytes(m.used()), format::bytes(m.total)),
            detail: if m.total > 0 { format!("{:.0}% in use", m.used() as f64 / m.total as f64 * 100.0) } else { String::new() },
            ring: &h.memory,
            max: 100.0,
        },
        Tile {
            label: "GPU",
            value: s.gpu().map(format::percent).unwrap_or_else(|| "—".into()),
            detail: s
                .gpus
                .iter()
                .max_by(|a, b| a.utilisation.total_cmp(&b.utilisation))
                .map(|g| short_gpu(&g.name))
                .unwrap_or_default(),
            ring: &h.gpu,
            max: 100.0,
        },
        Tile {
            label: "Disk",
            value: format::percent(s.disk_active()),
            detail: format::rate_any(s.disks.iter().map(|d| d.read + d.write).sum()),
            ring: &h.disk,
            max: 100.0,
        },
        Tile {
            label: "Network",
            value: format::bits(s.net_rate()),
            detail: String::new(),
            ring: &h.net,
            max: graph::scale(&h.net, 125_000.0),
        },
    ];

    let mut row = card(p).p(px(10.)).flex_shrink_0().flex().gap(px(10.));
    for (idx, t) in tiles.iter().enumerate() {
        let hover_bg = p.row_hover;
        let tile = div()
            .id(("proc-summary", idx))
            .flex_1()
            .min_w(px(0.))
            .p(px(8.))
            .rounded(px(10.))
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg))
            .on_click(cx.listener(|this, _, _, cx| {
                this.page = Page::Performance;
                cx.notify();
            }))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.))
                    .child(div().text_size(px(11.5)).text_color(p.muted).child(t.label))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.muted)
                            .truncate()
                            .child(SharedString::from(t.detail.clone())),
                    ),
            )
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .truncate()
                    .child(SharedString::from(t.value.clone())),
            )
            .child(sparkline(
                graph::series(t.ring),
                None,
                shellman_core::procs::history::LEN,
                t.max,
                28.0,
                p.accent,
                false,
                p,
            ));
        row = row.child(tile);
    }
    row.into_any_element()
}

/// A GPU's name without its maker's prefix, for a small tile: "GeForce RTX 5090".
fn short_gpu(name: &str) -> String {
    let n = name.trim();
    for prefix in ["NVIDIA ", "AMD ", "Intel(R) ", "Intel "] {
        if let Some(rest) = n.strip_prefix(prefix) {
            return rest.to_owned();
        }
    }
    n.to_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn gpu_names_lose_the_maker() {
        assert_eq!(super::short_gpu("NVIDIA GeForce RTX 5090"), "GeForce RTX 5090");
        assert_eq!(super::short_gpu("AMD Radeon(TM) Graphics"), "Radeon(TM) Graphics");
        assert_eq!(super::short_gpu("Something"), "Something");
    }
}
