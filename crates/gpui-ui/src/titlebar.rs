//! The `44 px` frameless Windows 11 title bar in Guesthouse GPUI's look. A window with a sidebar
//! splits it: the sidebar's own top strip (`crate::sidebar::header`) on the left, and [`main_bar`]
//! over the page with the page's controls, a drag strip (`WindowControlArea::Drag`) and the `36 px`
//! caption buttons flush in the corner (`WindowControlArea::Max` gives Snap Layouts). A window
//! without one uses [`render_titlebar`].

use crate::text_field::TextField;
use crate::theme::Palette;
use gpui::{
    div, px, rgb, AnyElement, Div, Entity, FontWeight, InteractiveElement,
    ParentElement, SharedString, Styled, WindowControlArea,
};

pub const TITLEBAR_H: f32 = 44.0;
pub const CAPTION_W: f32 = 36.0;

/// Titlebar configuration for [`render_titlebar`].
pub struct TitlebarConfig<'a> {
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub allow_maximize: bool,
    pub close_enabled: bool,
}

fn caption(id: &'static str, glyph: &'static str, area: Option<WindowControlArea>, p: &Palette) -> gpui::Stateful<Div> {
    let mut b = div()
        .id(id)
        .w(px(CAPTION_W))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .font_family("Segoe MDL2 Assets")
        .text_size(px(10.))
        .text_color(p.subtext)
        .child(glyph);
    if let Some(area) = area {
        b = b.window_control_area(area);
    }
    b
}

/// Minimize, maximize (when the window resizes) and close, `36 px` each and flush in the corner,
/// where the window's frame hit-testing (`crate::window`) expects them.
pub fn caption_buttons(allow_maximize: bool, is_maximized: bool, close_enabled: bool, p: &Palette) -> Div {
    let hover_bg = p.row_hover;
    let hover_fg = p.text;
    let mut caps = div().h_full().flex().items_center().flex_shrink_0().child(
        caption("titlebar-min", "\u{E921}", Some(WindowControlArea::Min), p)
            .hover(move |s| s.bg(hover_bg).text_color(hover_fg)),
    );
    if allow_maximize {
        let glyph = if is_maximized { "\u{E923}" } else { "\u{E922}" };
        caps = caps.child(
            caption("titlebar-max", glyph, Some(WindowControlArea::Max), p)
                .hover(move |s| s.bg(hover_bg).text_color(hover_fg)),
        );
    }
    let close = if close_enabled {
        caption("titlebar-close", "\u{E8BB}", Some(WindowControlArea::Close), p)
            .hover(|s| s.bg(rgb(0xc42b1c)).text_color(rgb(0xffffff)))
    } else {
        caption("titlebar-close", "\u{E8BB}", None, p).text_color(p.muted).opacity(0.35)
    };
    caps.child(close)
}

/// The title bar over a page beside a sidebar: `left` (the page's name or its tools), a strip that
/// moves the window, `right` (search and the page's controls), and the caption buttons.
pub fn main_bar(left: Option<AnyElement>, right: Option<AnyElement>, captions: Div, p: &Palette) -> Div {
    let mut bar = div()
        .w_full()
        .h(px(TITLEBAR_H))
        .flex_shrink_0()
        .border_b_1()
        .border_color(p.border)
        .pl(px(16.))
        .flex()
        .items_center();
    if let Some(l) = left {
        bar = bar.child(div().flex_shrink_0().h_full().flex().items_center().child(l));
    }
    bar = bar.child(
        div()
            .flex_1()
            .min_w(px(24.))
            .h_full()
            .window_control_area(WindowControlArea::Drag),
    );
    if let Some(r) = right {
        bar = bar.child(div().flex_shrink_0().h_full().flex().items_center().gap(px(8.)).pr(px(6.)).child(r));
    }
    bar.child(captions)
}

/// A page's name in [`main_bar`].
pub fn page_title(text: impl Into<SharedString>, p: &Palette) -> Div {
    div()
        .text_size(px(13.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text)
        .whitespace_nowrap()
        .child(text.into())
}

/// A `30 px` search pill for the title bar around a bare [`TextField`] (see
/// [`TextField::set_bare`]), its edge lit with the accent while the field has the focus.
pub fn search_pill(field: Entity<TextField>, width: f32, focused: bool, p: &Palette) -> Div {
    div()
        .w(px(width))
        .h(px(30.))
        .px(px(10.))
        .rounded(px(8.))
        .bg(p.surface0)
        .border_1()
        .border_color(if focused { p.accent } else { p.border })
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .font_family("Segoe Fluent Icons")
                .text_size(px(12.))
                .text_color(p.muted)
                .child("\u{E721}"),
        )
        .child(div().flex_1().min_w_0().h_full().child(field))
}

/// The full-width title bar of a window without a sidebar (the installer, setup): the accent dot,
/// the title and an optional subtitle, which move the window, and the caption buttons.
pub fn render_titlebar(cfg: TitlebarConfig<'_>, is_maximized: bool, p: &Palette) -> Div {
    let mut left = div()
        .flex_1()
        .h_full()
        .pl(px(14.))
        .flex()
        .items_center()
        .gap(px(8.))
        .window_control_area(WindowControlArea::Drag)
        .child(div().w(px(8.)).h(px(8.)).rounded(px(999.)).bg(p.accent))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .child(SharedString::from(cfg.title.to_owned())),
        );

    if let Some(sub) = cfg.subtitle.filter(|s| !s.is_empty()) {
        left = left
            .child(div().text_size(px(13.)).text_color(p.muted).child("/"))
            .child(div().text_size(px(13.)).text_color(p.subtext).child(SharedString::from(sub.to_owned())));
    }

    div()
        .w_full()
        .h(px(TITLEBAR_H))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .border_b_1()
        .border_color(p.border)
        .child(left)
        .child(caption_buttons(cfg.allow_maximize, is_maximized, cfg.close_enabled, p))
}
