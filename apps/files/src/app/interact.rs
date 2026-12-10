//! What the list and the grid share: the folder's empty area and its menu, the error and empty
//! states, clicks on items, the inline rename box geometry, and rubber-band / scroll helpers.

use super::geom::{pos2, Pos2, Rect};
use super::select;
use super::tab::{Band, Tab};
use gpui::{div, px, AnyElement, IntoElement, ParentElement, Styled};
use shellman_gpui::Palette;
use shellman_ui::theme::glyph;

/// The keys held for a click, combining modifier hints from GPUI with Windows key state so a
/// modifier pressed before focus or released during the click is never missed.
pub(super) fn click_mods(modifiers: gpui::Modifiers) -> select::Mods {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_SHIFT};
    let down = |vk: u16| unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8000 != 0;
    mods_of(
        modifiers.control || modifiers.platform,
        modifiers.shift,
        down(VK_CONTROL.0),
        down(VK_SHIFT.0),
    )
}

/// GPUI's modifiers and the keys Windows says are down, as one.
fn mods_of(mod_ctrl: bool, mod_shift: bool, ctrl_down: bool, shift_down: bool) -> select::Mods {
    select::Mods {
        ctrl: mod_ctrl || ctrl_down,
        shift: mod_shift || shift_down,
    }
}

/// A state in place of the items: a large faint glyph, a title line, and a muted note under it.
pub(super) fn state_message(g: char, title: &str, note: &str, p: &Palette) -> AnyElement {
    let mut icon_col = p.muted;
    icon_col.a *= 0.58;
    let mut box_ = div()
        .flex_1()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .pb(px(36.0))
        .child(
            div()
                .font_family("Segoe Fluent Icons")
                .text_size(px(34.0))
                .text_color(icon_col)
                .child(g.to_string()),
        )
        .child(
            div()
                .text_size(px(15.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(p.text)
                .child(title.to_owned()),
        );
    if !note.is_empty() {
        box_ = box_.child(
            div()
                .max_w(px(496.0))
                .text_size(px(12.5))
                .text_color(p.muted)
                .child(note.to_owned()),
        );
    }
    box_.into_any_element()
}

/// Shows why a folder can't be listed.
pub(super) fn error_state(tab: &Tab, p: &Palette) -> Option<AnyElement> {
    let err = tab.error.as_ref()?;
    let denied = err.contains("os error 5") || err.to_lowercase().contains("access is denied");
    let (title, note) = if denied {
        (
            "You don't have access to this folder",
            "Windows refused to list it (access is denied).".to_owned(),
        )
    } else {
        ("Can't open this folder", err.clone())
    };
    Some(state_message(
        if denied { glyph::LOCK } else { glyph::INFO },
        title,
        &note,
        p,
    ))
}

/// While a folder is first being listed: a quiet note.
pub(super) fn loading_state(tab: &Tab, p: &Palette) -> Option<AnyElement> {
    if !(tab.loading && tab.view.is_empty() && tab.entries.is_empty()) {
        return None;
    }
    Some(state_message(glyph::REFRESH, "Loading…", "", p))
}

/// Shows that a folder, or a search in it, has nothing.
pub(super) fn empty_state(tab: &Tab, p: &Palette) -> Option<AnyElement> {
    if !tab.view.is_empty() || tab.loading {
        return None;
    }
    let bin = tab.loc == super::tab::Loc::Bin;
    let server = tab.loc.dir().is_some_and(|d| crate::net::server_root(d).is_some());
    let el = match (bin, tab.filter.is_empty()) {
        (_, true) if tab.loc == super::tab::Loc::Net => state_message(
            super::rail::net_glyph::NETWORK,
            "No computers found",
            "Network discovery finds them on a private network. To go to one, type \\\\ and its name in the address bar.",
            p,
        ),
        (_, true) if server => state_message(
            super::rail::net_glyph::COMPUTER,
            "No shared folders",
            "This computer shares no folders you can see.",
            p,
        ),
        (true, true) => state_message(
            glyph::DELETE,
            "Recycle Bin is empty",
            "Deleted files show up here until you empty it.",
            p,
        ),
        (_, true) => state_message(
            glyph::FOLDER,
            "This folder is empty",
            "Paste or drop files here.",
            p,
        ),
        _ => state_message(
            glyph::SEARCH,
            "Nothing matches",
            &format!("Nothing here has \"{}\" in its name.", tab.filter.trim()),
            p,
        ),
    };
    Some(el)
}

/// A point on screen in the scrolled content's coordinates (`select::Layout`), by where the view
/// was last drawn.
pub(super) fn to_content(tab: &Tab, p: Pos2) -> Pos2 {
    pos2(
        p.x - tab.view_rect.left(),
        p.y - tab.view_rect.top() + tab.list_offset,
    )
}

/// Begin rubber-band selection on backdrop drag start.
pub(super) fn begin_band(tab: &mut Tab, at: Pos2, modifiers: gpui::Modifiers) {
    let add = click_mods(modifiers).ctrl;
    let before = if add { tab.sel().rows } else { Default::default() };
    if !add {
        tab.selected.clear();
    }
    tab.band = Some(Band {
        from: to_content(tab, at),
        before,
        add,
    });
}

/// Update rubber-band selection and return the window-space rectangle to paint (clipped to `view`).
pub(super) fn update_band(
    tab: &mut Tab,
    layout: select::Layout,
    pointer_pos: Option<Pos2>,
    dt: f32,
) -> Option<Rect> {
    let band = tab.band.clone()?;
    let at = pointer_pos?;
    let now = to_content(tab, at);
    let rect = select::band(band.from, now);
    let hits = layout.hits(rect);
    let rows = select::with_band(&band.before, &hits, band.add);
    let cursor = hits.last().copied().or(tab.cursor);
    tab.set_sel(select::Sel {
        rows,
        anchor: hits.first().copied().or(tab.anchor),
        cursor,
    });
    let view = tab.view_rect;
    let screen = Rect::from_two_pos(
        pos2(band.from.x + view.left(), band.from.y - tab.list_offset + view.top()),
        at,
    )
    .intersect(view);
    let step = select::edge_scroll(at.y, view.top(), view.bottom(), dt);
    if step != 0.0 {
        let lines = layout.count.div_ceil(layout.cols.max(1)) as f32;
        let max = (lines * layout.step.y - view.height()).max(0.0);
        let to = (tab.list_offset + step).clamp(0.0, max);
        if to != tab.list_offset {
            tab.scroll_to = Some(to);
        }
    }
    Some(screen)
}

/// Where the folder's scrolled view is to be drawn, and how tall it is: `(offset, height)`. The
/// offset is clamped to `content_h` and written back to `handle`, the tab's `list_offset` and
/// `list_height` are brought up to date, and a scroll the tab asked for (`step`: line height and
/// items per line) is applied. `guess_h` stands in for the height before the view is laid out.
///
/// GPUI 0.3 adds each wheel or touchpad step to the offset as it comes and only clamps it while
/// laying the view out, which is after the list and the grid have picked the rows to build from
/// it. Built from the unclamped offset, a step down in a folder that fits, or past the end of one
/// that does not, leaves the rows at the top unbuilt, and they show as a blank gap.
pub(super) fn settle_scroll(
    handle: &gpui::ScrollHandle,
    tab: &mut Tab,
    step: (f32, usize),
    content_h: f32,
    guess_h: f32,
) -> (f32, f32) {
    let bounds = handle.bounds();
    let laid_out = f32::from(bounds.size.height);
    let view_h = if laid_out > 0.0 { laid_out } else { guess_h };
    if laid_out > 0.0 {
        // The rubber band and the menu key measure from where the items start: the scrolled
        // view itself, inside the folder's margins and under the list's column titles.
        tab.view_rect = Rect::from_min_size(
            pos2(f32::from(bounds.origin.x), f32::from(bounds.origin.y)),
            super::geom::vec2(f32::from(bounds.size.width), laid_out),
        );
    }
    tab.list_height = view_h;
    if let Some(off) = next_scroll_offset(tab, step.0, step.1) {
        handle.set_offset(gpui::point(gpui::px(0.0), gpui::px(-off)));
    }
    let asked = -f32::from(handle.offset().y);
    let offset = clamp_scroll(asked, content_h, (laid_out > 0.0).then_some(view_h));
    if offset != asked {
        handle.set_offset(gpui::point(gpui::px(0.0), gpui::px(-offset)));
    }
    tab.list_offset = offset;
    (offset, view_h)
}

/// A scroll offset held between the top and the end of `content_h` in a view `view_h` tall
/// (unknown before the view is laid out, when only the top is certain).
pub(super) fn clamp_scroll(offset: f32, content_h: f32, view_h: Option<f32>) -> f32 {
    if offset.is_nan() {
        return 0.0;
    }
    let max = view_h.map_or(f32::MAX, |h| (content_h - h).max(0.0));
    offset.clamp(0.0, max)
}

/// An empty element, put first among the scrolled rows, that asks for one more frame when the
/// offset GPUI ends up drawing at is not `drawn_at`, the one the rows were picked for. That
/// happens when the view's height changes (a resize) and GPUI clamps the offset to the new end.
///
/// The frame is asked for through `on_next_frame`: GPUI does not redraw for a view notified while
/// a frame is being laid out.
pub(super) fn scroll_watch(
    handle: gpui::ScrollHandle,
    drawn_at: f32,
    view: gpui::Entity<super::FilesView>,
) -> impl IntoElement {
    gpui::canvas(
        move |_, window, _| {
            let now = -f32::from(handle.offset().y);
            if (now - drawn_at).abs() > 0.5 {
                let view = view.clone();
                window.on_next_frame(move |_, cx| view.update(cx, |_, cx| cx.notify()));
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_0()
}

/// Scroll offset that brings the cursor's line into view when requested.
pub(super) fn next_scroll_offset(tab: &mut Tab, line_h: f32, per_line: usize) -> Option<f32> {
    if let Some(off) = tab.scroll_to.take() {
        return Some(off);
    }
    if std::mem::take(&mut tab.scroll_to_cursor) {
        if let Some(cur) = tab.cursor {
            let y = (cur / per_line.max(1)) as f32 * line_h;
            let mut off = tab.list_offset;
            if y < off {
                off = y;
            } else if y + line_h > off + tab.list_height {
                off = y + line_h - tab.list_height;
            }
            return Some(off.max(0.0));
        }
    }
    None
}

/// Alpha multiplier for hidden and cut items.
pub(super) fn fade_opacity(hidden: bool, cut: bool) -> f32 {
    let mut a = 1.0f32;
    if hidden {
        a *= 0.55;
    }
    if cut {
        a *= 0.5;
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scroll_offset_stays_between_the_top_and_the_end() {
        // A folder that fits: a step down stays at the top.
        assert_eq!(clamp_scroll(40.0, 300.0, Some(500.0)), 0.0);
        // A step up at the top.
        assert_eq!(clamp_scroll(-40.0, 3000.0, Some(500.0)), 0.0);
        // Past the end.
        assert_eq!(clamp_scroll(2600.0, 3000.0, Some(500.0)), 2500.0);
        assert_eq!(clamp_scroll(1200.0, 3000.0, Some(500.0)), 1200.0);
        // Before the first layout only the top is known.
        assert_eq!(clamp_scroll(1200.0, 3000.0, None), 1200.0);
        assert_eq!(clamp_scroll(-5.0, 3000.0, None), 0.0);
        assert_eq!(clamp_scroll(f32::NAN, 3000.0, Some(500.0)), 0.0);
    }

    #[test]
    fn a_key_held_counts_from_either_source() {
        assert_eq!(mods_of(false, false, false, false), select::Mods::default());
        assert!(mods_of(true, false, false, false).ctrl);
        let m = mods_of(false, false, true, true);
        assert!(m.ctrl && m.shift);
    }
}
