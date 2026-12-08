//! The left sidebar every shellman window with places or pages shares, in Guesthouse GPUI's look:
//! a `244 px` column (`56 px` folded to icons) on the mantle, its top strip level with the title
//! bar (the fold button and the app's name), small uppercase group headings, and `9 px` rows with a
//! `26 px` icon tile, the current one lit with the accent fill and border.
//!
//! [`render_sidebar`] builds a whole sidebar from items; apps whose rows do more (Files' rows take
//! drops and have menus) build theirs from [`column`], [`header`], [`heading`], [`row`] and
//! [`footer`] so they look the same.

use crate::theme::Palette;
use crate::titlebar::TITLEBAR_H;
use gpui::{
    div, px, AnyElement, App, Div, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
    WindowControlArea,
};
use std::rc::Rc;

pub const EXPANDED_W: f32 = 244.0;
pub const COLLAPSED_W: f32 = 56.0;
/// The icon font the sidebar's glyphs are drawn in.
pub const ICON_FONT: &str = "Segoe Fluent Icons";
const FOLD_GLYPH: &str = "\u{E700}";

/// One page or place in a sidebar.
pub struct SidebarItem<'a> {
    pub id: &'a str,
    pub glyph: &'a str,
    pub label: &'a str,
    pub active: bool,
}

/// A group of items under an optional heading.
pub struct SidebarSection<'a> {
    pub title: Option<&'a str>,
    pub items: Vec<SidebarItem<'a>>,
}

/// What the sidebar's top strip shows: the app's name, and the fold button when the window is wide
/// enough to unfold.
pub struct SidebarHead<'a> {
    pub title: &'a str,
    pub on_toggle: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

/// The sidebar's column: the mantle, its right hairline, its rows from the top.
pub fn column(collapsed: bool, p: &Palette) -> Div {
    div()
        .w(px(if collapsed { COLLAPSED_W } else { EXPANDED_W }))
        .h_full()
        .flex_shrink_0()
        .bg(p.mantle)
        .border_r_1()
        .border_color(p.border)
        .flex()
        .flex_col()
}

/// The strip at the top of the sidebar, level with the title bar beside it: the fold button and the
/// app's name, the rest of it moving the window.
pub fn header(head: SidebarHead<'_>, collapsed: bool, p: &Palette) -> Div {
    let mut strip = div()
        .w_full()
        .h(px(TITLEBAR_H))
        .flex_shrink_0()
        .border_b_1()
        .border_color(p.border)
        .flex()
        .items_center();
    if collapsed {
        strip = strip.justify_center();
    } else {
        strip = strip.pl(px(12.)).gap(px(8.));
    }

    if let Some(toggle) = head.on_toggle {
        let hover_bg = p.row_hover;
        let hover_fg = p.text;
        strip = strip.child(
            div()
                .id("sidebar-fold")
                .w(px(28.))
                .h(px(28.))
                .flex_shrink_0()
                .rounded(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .font_family(ICON_FONT)
                .text_size(px(13.))
                .text_color(p.subtext)
                .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
                .on_click(move |_, window, cx| toggle(window, cx))
                .child(FOLD_GLYPH),
        );
    }

    if !collapsed {
        strip = strip.child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .window_control_area(WindowControlArea::Drag)
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .child(SharedString::from(head.title.to_owned())),
        );
    }
    strip
}

/// The scrolling list the rows sit in.
pub fn list(id: impl Into<ElementId>, collapsed: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_h(px(0.))
        .w_full()
        .overflow_y_scroll()
        .px(px(if collapsed { 8. } else { 10. }))
        .pt(px(4.))
        .pb(px(10.))
        .flex()
        .flex_col()
        .gap(px(2.))
}

/// A group's heading: small, uppercase and muted; a thin line when folded to icons.
pub fn heading(title: &str, collapsed: bool, p: &Palette) -> Div {
    if collapsed {
        return div().mt(px(6.)).mb(px(4.)).mx(px(8.)).h(px(1.)).flex_shrink_0().bg(p.border);
    }
    div()
        .flex_shrink_0()
        .px(px(4.))
        .pt(px(10.))
        .pb(px(4.))
        .text_size(px(10.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.muted)
        .child(SharedString::from(title.to_uppercase()))
}

/// The `26 px` tile a row's icon sits on.
pub fn tile(content: impl IntoElement, p: &Palette) -> Div {
    div()
        .w(px(26.))
        .h(px(26.))
        .flex_shrink_0()
        .rounded(px(7.))
        .bg(p.surface0)
        .border_1()
        .border_color(p.border)
        .flex()
        .items_center()
        .justify_center()
        .child(content)
}

/// A tile with a glyph from [`ICON_FONT`], lit with the accent text colour when `active`.
pub fn glyph_tile(glyph: &str, active: bool, p: &Palette) -> Div {
    tile(
        div()
            .font_family(ICON_FONT)
            .text_size(px(13.))
            .text_color(if active { p.accent_text } else { p.subtext })
            .child(SharedString::from(glyph.to_owned())),
        p,
    )
}

/// One row: its icon tile and, unfolded, its name. The current one has the accent fill and border.
/// Add `on_click` and anything else the row does.
pub fn row(
    id: impl Into<ElementId>,
    icon: impl IntoElement,
    label: impl Into<SharedString>,
    active: bool,
    collapsed: bool,
    p: &Palette,
) -> Stateful<Div> {
    let mut r = div()
        .id(id)
        .relative()
        .flex_shrink_0()
        .w_full()
        .h(px(38.))
        .rounded(px(9.))
        .border_1()
        .flex()
        .items_center()
        .gap(px(10.))
        .cursor_pointer();
    r = if collapsed { r.justify_center() } else { r.px(px(5.)) };
    r = if active {
        r.bg(p.accent_bg).border_color(p.accent_border)
    } else {
        let hover_bg = p.row_hover;
        r.border_color(gpui::transparent_black()).hover(move |s| s.bg(hover_bg))
    };
    r = r.child(icon);
    if !collapsed {
        r = r.child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(13.))
                .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                .text_color(if active { p.text } else { p.subtext })
                .child(label.into()),
        );
    }
    r
}

/// The sidebar's foot, under a hairline.
pub fn footer(content: impl IntoElement, p: &Palette) -> Div {
    div()
        .w_full()
        .flex_shrink_0()
        .p(px(10.))
        .border_t_1()
        .border_color(p.border)
        .child(content)
}

/// A whole sidebar: the header strip, each section's heading and rows, and an optional foot.
/// `on_select` gets the item's index counted across all the sections.
pub fn render_sidebar(
    head: SidebarHead<'_>,
    sections: &[SidebarSection<'_>],
    collapsed: bool,
    p: &Palette,
    on_select: impl Fn(usize, &mut Window, &mut App) + Clone + 'static,
    foot: Option<AnyElement>,
) -> Div {
    let mut items = list("sidebar-nav-list", collapsed);
    let mut idx = 0usize;
    for (n, section) in sections.iter().enumerate() {
        if let Some(title) = section.title {
            items = items.child(heading(title, collapsed, p));
        } else if n > 0 && collapsed {
            items = items.child(heading("", true, p));
        }
        for item in &section.items {
            let cb = on_select.clone();
            let at = idx;
            items = items.child(
                row(
                    ("sidebar-item", idx),
                    glyph_tile(item.glyph, item.active, p),
                    SharedString::from(item.label.to_owned()),
                    item.active,
                    collapsed,
                    p,
                )
                .on_click(move |_, window, cx| cb(at, window, cx)),
            );
            idx += 1;
        }
    }

    let mut aside = column(collapsed, p).child(header(head, collapsed, p)).child(items);
    if let Some(f) = foot {
        aside = aside.child(footer(f, p));
    }
    aside
}
