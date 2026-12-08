//! The Performance page in GPUI: scrollable stack of resource cards (CPU + cores, Memory,
//! GPUs, Disks, Network).

mod cards;

use crate::app::State;
use gpui::{div, px, AnyElement, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled};

pub fn render(st: &State) -> AnyElement {
    div()
        .id("performance-scroll")
        .flex_1()
        .min_h(px(0.))
        .w_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(14.))
        .children(cards::render_all(st))
        .into_any_element()
}

/// A box as a screen reader says it: "CPU graph, Intel..., last minute. Utilisation 12%, ...".
#[allow(dead_code)]
pub fn spoken(name: &str, about: &str, pairs: &[(&str, String)]) -> String {
    let mut s = format!("{name} graph");
    if !about.is_empty() {
        s += &format!(", {about}");
    }
    s += ", last minute.";
    let numbers: Vec<String> = pairs.iter().filter(|(l, _)| !l.is_empty()).map(|(l, v)| format!("{l} {v}")).collect();
    if !numbers.is_empty() {
        s += &format!(" {}", numbers.join(", "));
    }
    s
}

#[cfg(test)]
mod tests {
    #[test]
    fn boxes_read_their_numbers() {
        let s = super::spoken("Disk 0", "Active time", &[("Active time", "3%".into()), ("", String::new()), ("Read", "1 MB/s".into())]);
        assert_eq!(s, "Disk 0 graph, Active time, last minute. Active time 3%, Read 1 MB/s");
        assert_eq!(super::spoken("CPU", "", &[]), "CPU graph, last minute.");
    }
}
