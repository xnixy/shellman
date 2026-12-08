//! The list item the Storage page is made of: a name, detail, usage bar, and "Open in Files".

use crate::page;
use gpui::{div, px, AnyElement, App, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use shellman_gpui::theme::Palette;

/// What the bar shows.
pub struct Usage {
    /// 0 to 1.
    pub fraction: f32,
    /// Drawn in the warning colour (a nearly full drive).
    pub warn: bool,
}

/// One storage row inside a group. Clicking "Open in Files" invokes `on_open`.
pub fn row(
    idx: usize,
    name: &str,
    detail: &str,
    usage: Option<Usage>,
    can_open: bool,
    p: &Palette,
    on_open: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let (fraction, fill) = usage.map_or((0.0, p.accent), |u| {
        (u.fraction, if u.warn { p.danger } else { p.accent })
    });

    let header = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.5))
                .text_color(p.text)
                .child(name.to_owned()),
        )
        .child(
            div()
                .text_size(px(12.5))
                .text_color(p.muted)
                .child(detail.to_owned()),
        );

    let left_col = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(header)
        .child(page::thin_bar(fraction, fill, p));

    let mut content = div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(left_col);

    if can_open {
        let open_btn = div()
            .id(("storage-open", idx))
            .w(px(30.))
            .h(px(30.))
            .rounded(px(15.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(p.surface1))
            .on_click(move |_, window, cx| on_open(window, cx))
            .child(page::icon_glyph('\u{E8A7}', 13.0, p.subtext));
        content = content.child(open_btn);
    }

    page::item(("storage-item", idx), false, content, p).into_any_element()
}
