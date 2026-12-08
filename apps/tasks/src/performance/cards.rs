//! Resource cards for the Performance page in GPUI (`12 px` card, `sparkline` chart + 2-column stats).

use crate::app::State;
use crate::graph;
use gpui::{div, px, AnyElement, FontWeight, IntoElement, ParentElement, SharedString, Styled};
use shellman_core::procs::format;
use shellman_core::procs::history::{Ring, LEN};
use shellman_gpui::components::card;
use shellman_gpui::sparkline::sparkline;
use std::sync::OnceLock;

pub fn render_all(st: &State) -> Vec<AnyElement> {
    let mut out = Vec::new();
    out.push(cpu(st));
    out.push(memory(st));
    for g in &st.system.gpus {
        out.push(gpu(st, g));
    }
    for d in &st.system.disks {
        out.push(disk(st, d));
    }
    for n in &st.system.nets {
        out.push(net(st, n));
    }
    out
}

fn card_header(title: String, about: String, st: &State) -> AnyElement {
    let p = &st.palette;
    div()
        .w_full()
        .flex()
        .items_baseline()
        .gap(px(10.))
        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(SharedString::from(title)))
        .child(div().text_size(px(12.)).text_color(p.muted).truncate().child(SharedString::from(about)))
        .into_any_element()
}

fn stats_grid(pairs: &[(&str, String)], st: &State) -> AnyElement {
    let p = &st.palette;
    let mut col = div().w(px(280.)).flex_shrink_0().flex().flex_col().gap(px(10.));
    for chunk in pairs.chunks(2) {
        let mut row = div().w_full().flex().gap(px(12.));
        for (label, value) in chunk {
            row = row.child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(11.5)).text_color(p.muted).child(SharedString::from((*label).to_owned())))
                    .child(
                        div()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .truncate()
                            .child(SharedString::from(value.clone())),
                    ),
            );
        }
        col = col.child(row);
    }
    col.into_any_element()
}

fn cpu(st: &State) -> AnyElement {
    static NAME: OnceLock<String> = OnceLock::new();
    let name = NAME.get_or_init(|| shellman_core::procs::cpu_name().unwrap_or_default());
    let s = &st.system;
    let p = &st.palette;
    let cores = s.cores.len().max(1);
    let pairs = [
        ("Utilisation", format::percent(s.cpu)),
        ("Speed", s.mhz.map(format::mhz).unwrap_or_else(|| "—".into())),
        ("Processes", format::thousands(s.processes as u64)),
        ("Threads", format::thousands(s.threads as u64)),
        ("Handles", format::thousands(s.handles as u64)),
        ("Up time", format::duration(s.uptime_secs)),
    ];

    let mut core_grid = div().w_full().flex().flex_wrap().gap(px(8.));
    for ring in &st.histories.cores {
        core_grid = core_grid.child(
            div().w(px(92.)).child(sparkline(graph::series(ring), None, LEN, 100.0, 42.0, p.accent, false, p)),
        );
    }

    card(p)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(card_header("CPU".into(), name.clone(), st))
        .child(
            div()
                .w_full()
                .flex()
                .gap(px(20.))
                .child(div().flex_1().min_w(px(0.)).child(sparkline(graph::series(&st.histories.cpu), None, LEN, 100.0, 140.0, p.accent, true, p)))
                .child(stats_grid(&pairs, st)),
        )
        .child(div().text_size(px(12.)).text_color(p.muted).child(format!("{cores} logical processors")))
        .child(core_grid)
        .into_any_element()
}

fn memory(st: &State) -> AnyElement {
    let m = st.system.memory;
    let p = &st.palette;
    let about = format!("{} installed", format::bytes(m.total));
    let pairs = [
        ("In use", format::bytes(m.used())),
        ("Available", format::bytes(m.available)),
        ("Committed", format!("{} / {}", format::bytes(m.committed), format::bytes(m.commit_limit))),
        ("Cached", format::bytes(m.cached)),
        ("In use", if m.total > 0 { format!("{:.0}%", m.used() as f64 / m.total as f64 * 100.0) } else { "—".into() }),
    ];

    card(p)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(card_header("Memory".into(), about, st))
        .child(
            div()
                .w_full()
                .flex()
                .gap(px(20.))
                .child(div().flex_1().min_w(px(0.)).child(sparkline(graph::series(&st.histories.memory), None, LEN, 100.0, 140.0, p.accent, true, p)))
                .child(stats_grid(&pairs, st)),
        )
        .into_any_element()
}

fn gpu(st: &State, g: &shellman_core::procs::Gpu) -> AnyElement {
    let empty = Ring::default();
    let ring = st.histories.gpus.get(&g.name).map_or(&empty, |r| &r[0]);
    let p = &st.palette;
    let of = |used: u64, total: u64| if total > 0 { format!("{} / {}", format::bytes(used), format::bytes(total)) } else { format::bytes(used) };
    let pairs = [
        ("Utilisation", format::percent(g.utilisation)),
        ("Temperature", "Not available".into()),
        ("Dedicated memory", of(g.dedicated_used, g.dedicated_total)),
        ("Shared memory", of(g.shared_used, g.shared_total)),
    ];

    card(p)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(card_header("GPU".into(), g.name.clone(), st))
        .child(
            div()
                .w_full()
                .flex()
                .gap(px(20.))
                .child(div().flex_1().min_w(px(0.)).child(sparkline(graph::series(ring), None, LEN, 100.0, 140.0, p.accent, true, p)))
                .child(stats_grid(&pairs, st)),
        )
        .into_any_element()
}

fn disk_title(name: &str) -> String {
    match name.split_once(' ') {
        Some((n, letters)) if !letters.trim().is_empty() => format!("Disk {n} ({})", letters.trim()),
        _ => format!("Disk {}", name.trim()),
    }
}

fn disk(st: &State, d: &shellman_core::procs::Disk) -> AnyElement {
    let empty = Ring::default();
    let ring = st.histories.disks.get(&d.name).map_or(&empty, |r| &r[0]);
    let p = &st.palette;
    let title = disk_title(&d.name);
    let pairs = [
        ("Active time", format::percent(d.active)),
        ("", String::new()),
        ("Read", format::rate_any(d.read)),
        ("Write", format::rate_any(d.write)),
    ];

    card(p)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(card_header(title, "Active time".into(), st))
        .child(
            div()
                .w_full()
                .flex()
                .gap(px(20.))
                .child(div().flex_1().min_w(px(0.)).child(sparkline(graph::series(ring), None, LEN, 100.0, 140.0, p.accent, true, p)))
                .child(stats_grid(&pairs, st)),
        )
        .into_any_element()
}

fn net(st: &State, n: &shellman_core::procs::Net) -> AnyElement {
    let empty = Ring::default();
    let (send, receive) = st.histories.nets.get(&n.name).map_or((&empty, &empty), |r| (&r[0], &r[1]));
    let max = graph::scale(send, 125_000.0).max(graph::scale(receive, 125_000.0));
    let p = &st.palette;
    let pairs = [
        ("Receive", format::bits(n.receive)),
        ("Send (dashed)", format::bits(n.send)),
        ("IPv4 address", if n.address.is_empty() { "—".into() } else { n.address.clone() }),
        ("Scale", format::bits(max as f64)),
    ];

    card(p)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(card_header(n.name.clone(), n.description.clone(), st))
        .child(
            div()
                .w_full()
                .flex()
                .gap(px(20.))
                .child(
                    div().flex_1().min_w(px(0.)).child(sparkline(
                        graph::series(receive),
                        Some(graph::series(send)),
                        LEN,
                        max,
                        140.0,
                        p.accent,
                        true,
                        p,
                    )),
                )
                .child(stats_grid(&pairs, st)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    #[test]
    fn disks_are_titled_like_task_manager() {
        assert_eq!(super::disk_title("0 C: D:"), "Disk 0 (C: D:)");
        assert_eq!(super::disk_title("1"), "Disk 1");
    }
}
