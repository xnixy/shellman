//! The top bar's centre island: the date, then the time, muted beside it (with the weekday and
//! seconds as Settings › Top bar says). A click opens the calendar under it; the hover tip says
//! the full date in the region's long format. Segoe UI's digits are all one width, so the island
//! does not change size as the clock ticks. (Notifications have their own bell in the right
//! island.)

use super::{highlight, layout};
use crate::geom::{pos2, Rect};
use crate::ui::paint::{faded, theme, with_alpha};
use crate::ui::{Font, Sense, Ui};
use shellman_core::settings::bar::BarSettings;
use shellman_gpui::access::Role;
use shellman_core::system::{clock, region};

/// Space inside the island's ends, and between the date and the time.
const PAD: f32 = 18.0;
const GAP: f32 = 10.0;
/// The hover highlight's inset from the island's edge.
const INSET: f32 = 5.0;

/// Draw the clock in `row`, centred on `bar` but clear of the right island (which begins at
/// `right_starts`); `open` marks it while the calendar shows. Returns its island, and whether it
/// was clicked.
pub fn draw(ui: &mut Ui, bar: Rect, row: Rect, right_starts: f32, settings: &BarSettings, open: bool) -> (Rect, bool) {
    let c = theme();
    let (date, time) = clock::parts(&settings.clock);
    let active = open && !c.high_contrast;
    let fg = if active { c.on_primary } else { c.text };
    let sub_fg = if active { with_alpha(c.on_primary, 185) } else { c.muted };
    // With the date, it leads and the time is muted beside it; alone, the time is the main text.
    let parts = if settings.clock.show_date {
        vec![(ui.layout(date.clone(), Font::semibold(14.0)), fg), (ui.layout(time.clone(), Font::new(14.0)), sub_fg)]
    } else {
        vec![(ui.layout(time.clone(), Font::semibold(14.0)), fg)]
    };
    let content = parts.iter().map(|(g, _)| g.size.x).sum::<f32>() + GAP * (parts.len() - 1) as f32;
    let width = content + 2.0 * PAD;
    let left = layout::centre_left(bar, width, right_starts);
    let island = Rect::from_x_y_ranges(left..=left + width, row.y_range());

    let resp = ui.interact(island, "clock calendar", Sense::Click);
    // A button that opens the calendar, read with the full date and the time; "selected" while
    // the calendar is open.
    ui.speak_selected(&resp, Role::Button, open, || format!("Calendar, {}, {time}", region::long_date_now()));
    let radius = (layout::ISLAND_H - 2.0 * INSET) / 2.0;
    if active {
        ui.fill(island, layout::ISLAND_H / 2.0, c.primary);
    } else if open && !resp.hovered() {
        ui.fill(island.shrink(INSET), radius, faded(c.hover_soft, 0.5));
    }
    if !active {
        highlight(ui, island.shrink(INSET), &resp, radius);
    }
    let mut x = island.left() + PAD;
    for (galley, color) in parts {
        let w = galley.size.x;
        let at = pos2(x, row.center().y - galley.size.y / 2.0);
        ui.galley(at, &galley, color);
        x += w + GAP;
    }
    // The full date, read only while hovered.
    ui.tooltip(&resp, region::long_date_now());
    (island, resp.clicked())
}
