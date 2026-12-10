//! The bar along the bottom of the pane, under a hairline: selection summary and contextual
//! actions (with compact label shedding and responsive toast placement).

use super::actions::Action;
use super::geom::{pos2, vec2, Rect};
use super::plan::INSET;
use super::popup::Anchor;
use super::tab::Loc;
use crate::settings::ViewMode;
use gpui::{
    div, px, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled,
};
use shellman_core::fsops::{self, Op};
use shellman_gpui::Palette;
use shellman_ui::theme::glyph;

pub(super) const TOAST_SECS: f64 = 3.0;
const PAD: f32 = 16.0;
const SPACE: f32 = 6.0;
#[cfg_attr(not(test), allow(dead_code))]
const TOAST_GAP: f32 = 10.0;
const ICON_ONLY_W: f32 = 38.0;
#[cfg_attr(not(test), allow(dead_code))]
const TOAST_H: f32 = 32.0;

/// How strongly a button of the bar is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Chip {
    Soft,
    Danger,
}

/// What a button of the bar does when clicked.
#[derive(Clone, Debug)]
pub(super) enum Does {
    Act(Action),
    Dest(Op),
    Sort,
}

/// One button of the command bar.
pub(super) struct Button {
    pub(super) label: &'static str,
    pub(super) icon: char,
    pub(super) kind: Chip,
    pub(super) does: Does,
    pub(super) enabled: bool,
}

/// Where the bar is, for what it offers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Place {
    Folder,
    Bin,
    Tag,
    /// The Network, or a computer's shared folders: places to go to, not files to change.
    Network,
}

/// The buttons for `count` selected items in `place`.
pub(super) fn buttons(place: Place, count: usize, clip: bool, view: ViewMode) -> Vec<Button> {
    let b = |label, icon, kind, does| Button {
        label,
        icon,
        kind,
        does,
        enabled: true,
    };
    let act = Does::Act;
    if place == Place::Bin {
        if count == 0 {
            return Vec::new();
        }
        return vec![
            b("Restore", glyph::UNDO, Chip::Soft, act(Action::BinRestore)),
            b("Delete for good", glyph::DELETE, Chip::Danger, act(Action::BinDelete)),
        ];
    }
    if count == 0 {
        let (view_label, view_icon, other) = match view {
            ViewMode::Grid => ("List", glyph::VIEW_LIST, ViewMode::List),
            ViewMode::List => ("Cards", glyph::VIEW_GRID, ViewMode::Grid),
        };
        let mut list = Vec::new();
        if place == Place::Folder {
            list.push(b("New folder", glyph::NEW_FOLDER, Chip::Soft, act(Action::NewFolder)));
            let mut paste = b("Paste", glyph::PASTE, Chip::Soft, act(Action::Paste));
            paste.enabled = clip;
            list.push(paste);
        }
        list.push(b("Select all", glyph::CHECK, Chip::Soft, act(Action::SelectAll)));
        list.push(b("Sort", glyph::SORT_DOWN, Chip::Soft, Does::Sort));
        list.push(b(view_label, view_icon, Chip::Soft, act(Action::SetView(other))));
        return list;
    }
    if place == Place::Network {
        return vec![b("Open", glyph::OPEN_EXTERNAL, Chip::Soft, act(Action::OpenSelected))];
    }
    let mut list = vec![
        b("Open", glyph::OPEN_EXTERNAL, Chip::Soft, act(Action::OpenSelected)),
        b("Copy", glyph::COPY, Chip::Soft, act(Action::Clip(Op::Copy))),
        b("Cut", glyph::CUT, Chip::Soft, act(Action::Clip(Op::Move))),
    ];
    if count == 1 {
        list.push(b("Rename", glyph::RENAME, Chip::Soft, act(Action::Rename)));
    }
    list.push(b("Move to…", glyph::FORWARD, Chip::Soft, Does::Dest(Op::Move)));
    list.push(b("Copy to…", glyph::COPY, Chip::Soft, Does::Dest(Op::Copy)));
    list.push(b("Delete", glyph::DELETE, Chip::Danger, act(Action::Recycle)));
    list.push(b("Properties", glyph::INFO, Chip::Soft, act(Action::Properties)));
    list
}

/// Which buttons keep their labels when the bar has `room`.
pub(super) fn fit(lead: f32, full: &[f32], bare: f32, room: f32) -> (Vec<bool>, f32) {
    let gaps = SPACE * full.len().saturating_sub(1) as f32;
    let width = |labels: &[bool]| {
        lead + gaps
            + PAD
            + full
                .iter()
                .zip(labels)
                .map(|(w, &on)| if on { *w } else { bare })
                .sum::<f32>()
    };
    let mut labels = vec![true; full.len()];
    let mut order: Vec<usize> = (1..full.len()).rev().collect();
    if !full.is_empty() {
        order.push(0);
    }
    for i in order {
        if width(&labels) <= room {
            break;
        }
        labels[i] = false;
    }
    let w = width(&labels);
    (labels, w)
}

/// Where a message of `w` goes: at the right of `free`, else `top`, else whichever has more room.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn toast_slot(free: Rect, top: Rect, w: f32) -> Rect {
    let at = |area: Rect| {
        let h = TOAST_H.min(area.height());
        let w = w.min(area.width()).max(0.0);
        Rect::from_min_size(pos2(area.right() - w, area.center().y - h / 2.0), vec2(w, h))
    };
    let free = Rect::from_min_max(pos2(free.left() + TOAST_GAP, free.top()), pos2(free.right() - TOAST_GAP, free.bottom()));
    let top = Rect::from_min_max(pos2(top.left() + TOAST_GAP, top.top()), top.max);
    if free.width() >= w {
        return at(free);
    }
    if top.width() >= w {
        return at(top);
    }
    at(if top.width() > free.width() { top } else { free })
}

fn approx_chip_w(label: &str) -> f32 {
    40.0 + label.chars().count() as f32 * 6.8
}

impl super::FilesView {
    pub(super) fn active_toast(&self, now: f64) -> Option<String> {
        let (msg, at) = self.app.toast.as_ref()?;
        (now - at < TOAST_SECS).then(|| msg.clone())
    }

    pub(super) fn render_band(
        &self,
        band_rect: Rect,
        p: &Palette,
        toast: Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let inner_w = (band_rect.width() - INSET * 2.0).max(120.0);
        let tab = &self.app.tabs[self.app.active];
        let place = match tab.loc {
            Loc::Pc => {
                let text = match self.app.linux.len() {
                    0 => format!("{} drives", self.app.drives.len()),
                    n => format!("{} drives, {n} Linux", self.app.drives.len()),
                };
                return self.muted_band(text, toast, p);
            }
            Loc::Bin => Place::Bin,
            Loc::Tag(_) => Place::Tag,
            Loc::Net => Place::Network,
            Loc::Dir(ref d) if crate::net::server_root(d).is_some() => Place::Network,
            Loc::Dir(_) => Place::Folder,
        };
        let (count, bytes) = tab.selection_stats();
        let list = buttons(place, count, self.app.clip.can_paste(), self.app.settings.view);
        let (lead_text, lead_bold, lead_color) = if count > 0 {
            (format!("{count} selected"), true, p.text)
        } else {
            let n = tab.view.len();
            let mut t = super::text::count(n, "item");
            if tab.loading {
                t += " · Loading…";
            }
            if let Some((n, cut)) = self.app.clip.summary() {
                let verb = if cut { "cut" } else { "copied" };
                t += &format!(" · {n} {verb}");
            }
            (t, false, p.muted)
        };
        let size = (count > 0 && bytes > 0).then(|| fsops::format_size(bytes));
        if list.is_empty() {
            return self.muted_band(lead_text, toast, p);
        }

        let lead_w = lead_text.chars().count() as f32 * 7.2
            + size.as_ref().map_or(0.0, |s| s.chars().count() as f32 * 7.0 + SPACE * 2.0)
            + SPACE * 2.0;
        let full: Vec<f32> = list.iter().map(|b| approx_chip_w(b.label)).collect();
        let (labels, _) = fit(lead_w, &full, ICON_ONLY_W, inner_w);

        let mut btn_row = div().flex().items_center().gap(px(SPACE));
        let mut x_acc = band_rect.right() - INSET;
        let widths: Vec<f32> = full
            .iter()
            .zip(&labels)
            .map(|(w, &on)| if on { *w } else { ICON_ONLY_W })
            .collect();
        let total_bw: f32 = widths.iter().sum::<f32>() + SPACE * widths.len().saturating_sub(1) as f32;
        x_acc = (x_acc - total_bw).max(band_rect.left() + INSET + lead_w + PAD);

        for ((b, w), show_label) in list.into_iter().zip(widths).zip(labels) {
            let anchor = Rect::from_min_size(
                pos2(x_acc, band_rect.top() + (band_rect.height() - 30.0) * 0.5),
                vec2(w, 30.0),
            );
            x_acc += w + SPACE;

            let danger = b.kind == Chip::Danger;
            let bg = if danger && b.enabled { p.danger_bg } else { p.surface0 };
            let fg = if !b.enabled {
                p.muted
            } else if danger {
                p.danger_text
            } else {
                p.text
            };
            let border = if p.high_contrast {
                p.text
            } else if danger && b.enabled {
                p.danger
            } else {
                p.border
            };

            let mut chip = div()
                .id(SharedString::from(format!("band-{}", b.label)))
                .h(px(30.0))
                .px(px(if show_label { 11.0 } else { 10.0 }))
                .rounded(px(8.0))
                .bg(bg)
                .border_1()
                .border_color(border)
                .opacity(if b.enabled { 1.0 } else { 0.4 })
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .font_family("Segoe Fluent Icons")
                        .text_size(px(12.5))
                        .text_color(if danger || !b.enabled { fg } else { p.accent_text })
                        .child(b.icon.to_string()),
                );
            if show_label {
                chip = chip.child(div().text_size(px(12.5)).text_color(fg).child(b.label));
            }
            if b.enabled {
                let does = b.does;
                chip = chip
                    .cursor_pointer()
                    .hover(|s| s.bg(if danger { p.danger_bg } else { p.surface1 }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        match &does {
                            Does::Sort => this.app.open_sort_menu(Anchor::over(anchor)),
                            Does::Act(a) => this.queue_action(a.clone()),
                            Does::Dest(op) => this.app.open_dest(*op, anchor),
                        }
                    }));
            }
            btn_row = btn_row.child(chip);
        }

        let mut left = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .text_size(px(if lead_bold { 13.0 } else { 12.5 }))
                    .font_weight(if lead_bold { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::NORMAL })
                    .text_color(lead_color)
                    .child(lead_text),
            );
        if let Some(s) = size {
            left = left.child(div().text_size(px(12.5)).text_color(p.muted).child(s));
        }

        let mut row = div()
            .h(px(super::plan::BAND_H))
            .w_full()
            .border_t_1()
            .border_color(if p.high_contrast { p.text } else { p.border })
            .px(px(INSET))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(left);

        if let Some(t) = toast {
            row = row.child(
                div()
                    .flex_1()
                    .flex()
                    .justify_end()
                    .pr(px(6.0))
                    .child(div().text_size(px(12.5)).text_color(p.accent_text).child(t)),
            );
        } else {
            row = row.child(div().flex_1());
        }
        row.child(btn_row).into_any_element()
    }

    fn muted_band(&self, text: String, toast: Option<String>, p: &Palette) -> AnyElement {
        let mut row = div()
            .h(px(super::plan::BAND_H))
            .w_full()
            .border_t_1()
            .border_color(if p.high_contrast { p.text } else { p.border })
            .px(px(INSET))
            .flex()
            .items_center()
            .justify_between()
            .child(div().text_size(px(12.5)).text_color(p.muted).child(text));
        if let Some(t) = toast {
            row = row.child(div().text_size(px(12.5)).text_color(p.accent_text).child(t));
        }
        row.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(place: Place, count: usize) -> Vec<&'static str> {
        buttons(place, count, false, ViewMode::Grid)
            .iter()
            .map(|b| b.label)
            .collect()
    }

    #[test]
    fn a_selection_offers_what_can_be_done_to_it() {
        assert_eq!(
            labels(Place::Folder, 1),
            ["Open", "Copy", "Cut", "Rename", "Move to…", "Copy to…", "Delete", "Properties"]
        );
        assert!(!labels(Place::Folder, 3).contains(&"Rename"));
        assert_eq!(labels(Place::Bin, 2), ["Restore", "Delete for good"]);
        assert!(labels(Place::Bin, 0).is_empty());
        let delete = buttons(Place::Folder, 2, false, ViewMode::Grid);
        assert!(delete.iter().any(|b| b.label == "Delete" && b.kind == Chip::Danger));
    }

    #[test]
    fn nothing_selected_offers_what_can_be_done_in_the_folder() {
        assert_eq!(labels(Place::Folder, 0), ["New folder", "Paste", "Select all", "Sort", "List"]);
        let off = buttons(Place::Folder, 0, false, ViewMode::Grid);
        assert!(!off.iter().find(|b| b.label == "Paste").unwrap().enabled);
        let on = buttons(Place::Folder, 0, true, ViewMode::List);
        assert!(on.iter().find(|b| b.label == "Paste").unwrap().enabled);
        assert_eq!(on.last().unwrap().label, "Cards");
        assert_eq!(labels(Place::Tag, 0), ["Select all", "Sort", "List"]);
    }

    #[test]
    fn labels_drop_from_the_end_when_narrow() {
        let full = [60.0, 70.0, 80.0];
        let (all, w) = fit(100.0, &full, ICON_ONLY_W, 1000.0);
        assert_eq!(all, [true, true, true]);
        assert!(w <= 1000.0);
        let (some, _w) = fit(100.0, &full, ICON_ONLY_W, w - 1.0);
        assert_eq!(some, [true, true, false]);
        let (none, _) = fit(100.0, &full, ICON_ONLY_W, 10.0);
        assert_eq!(none, [false, false, false]);
        let (first_only, w2) = fit(100.0, &full, ICON_ONLY_W, 100.0 + PAD + 2.0 * SPACE + 60.0 + 2.0 * ICON_ONLY_W);
        assert_eq!(first_only, [true, false, false]);
        assert!(w2 <= 100.0 + PAD + 2.0 * SPACE + 60.0 + 2.0 * ICON_ONLY_W + 0.01);
    }

    #[test]
    fn a_message_never_covers_the_bar() {
        let band = Rect::from_min_size(pos2(80.0, 600.0), vec2(1000.0, 44.0));
        let top = Rect::from_min_size(pos2(500.0, 12.0), vec2(300.0, 40.0));
        let free = Rect::from_min_max(pos2(200.0, band.top()), pos2(700.0, band.bottom()));
        let r = toast_slot(free, top, 200.0);
        assert!(free.contains_rect(r) && band.contains_rect(r));
        assert_eq!(r.right(), free.right() - TOAST_GAP);
        let tight = Rect::from_min_max(pos2(200.0, band.top()), pos2(260.0, band.bottom()));
        let r = toast_slot(tight, top, 200.0);
        assert!(top.contains_rect(r));
        let r = toast_slot(free, top, 5000.0);
        assert!(free.contains_rect(r));
    }
}
