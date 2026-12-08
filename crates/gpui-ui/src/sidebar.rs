//! Left navigation sidebar (`240 px` expanded, `56 px` collapsed) matching Guesthouse GPUI.

use crate::theme::Palette;
use gpui::{
    div, px, AnyElement, App, Div, FontWeight, InteractiveElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

pub const EXPANDED_W: f32 = 240.0;
pub const COLLAPSED_W: f32 = 56.0;

pub struct SidebarItem<'a> {
    pub id: &'a str,
    pub glyph: &'a str,
    pub label: &'a str,
    pub active: bool,
}

/// Renders the sidebar rail with active `9 px` accent-bordered nav rows and an optional bottom footer.
pub fn render_sidebar(
    items: &[SidebarItem<'_>],
    collapsed: bool,
    p: &Palette,
    on_select: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    footer: Option<AnyElement>,
) -> Div {
    let width = if collapsed { COLLAPSED_W } else { EXPANDED_W };
    let mut list = div()
        .id("sidebar-nav-list")
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .px(px(8.))
        .py(px(10.))
        .flex()
        .flex_col()
        .gap(px(4.));

    for (idx, item) in items.iter().enumerate() {
        let cb = on_select.clone();
        let mut row = div()
            .id(("sidebar-item", idx))
            .w_full()
            .h(px(36.))
            .px(px(if collapsed { 0. } else { 10. }))
            .rounded(px(9.))
            .flex()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .on_click(move |_, window, cx| cb(idx, window, cx));

        if collapsed {
            row = row.justify_center();
        }

        if item.active {
            row = row
                .bg(p.accent_bg)
                .border_1()
                .border_color(p.accent_border);
        } else {
            let hover_bg = p.row_hover;
            row = row.hover(move |s| s.bg(hover_bg));
        }

        let icon_color = if item.active { p.accent_text } else { p.subtext };
        let text_color = if item.active { p.text } else { p.subtext };

        row = row.child(
            div()
                .font_family("Segoe MDL2 Assets")
                .text_size(px(14.))
                .text_color(icon_color)
                .child(SharedString::from(item.glyph.to_owned())),
        );
        if !collapsed {
            row = row.child(
                div()
                    .text_size(px(13.))
                    .font_weight(if item.active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .text_color(text_color)
                    .child(SharedString::from(item.label.to_owned())),
            );
        }
        list = list.child(row);
    }

    let mut aside = div()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .bg(p.mantle)
        .border_r_1()
        .border_color(p.border)
        .flex()
        .flex_col()
        .justify_between()
        .child(list);

    if let Some(foot) = footer {
        aside = aside.child(
            div()
                .w_full()
                .p(px(8.))
                .border_t_1()
                .border_color(p.border)
                .child(foot),
        );
    }
    aside
}
