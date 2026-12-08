//! `43 px` frameless Windows 11 titlebar with native drag strip (`WindowControlArea::Drag`) and
//! `36x43` flush caption buttons (`WindowControlArea::Max` enables Snap Layouts).

use crate::theme::Palette;
use gpui::{
    div, px, rgb, Div, FontWeight, InteractiveElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, WindowControlArea,
};

pub const TITLEBAR_H: f32 = 43.0;
const CAPTION_W: f32 = 36.0;

/// Titlebar configuration for [`render_titlebar`].
pub struct TitlebarConfig<'a> {
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub allow_maximize: bool,
    pub close_enabled: bool,
}

/// Renders the `43 px` frameless titlebar with draggable chrome and flush Windows 11 caption buttons.
pub fn render_titlebar(cfg: TitlebarConfig<'_>, is_maximized: bool, p: &Palette) -> Div {
    let mut left = div()
        .flex_1()
        .h_full()
        .pl(px(14.))
        .flex()
        .items_center()
        .gap(px(8.))
        .window_control_area(WindowControlArea::Drag)
        .child(
            div()
                .w(px(8.))
                .h(px(8.))
                .rounded(px(999.))
                .bg(p.accent),
        )
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .child(SharedString::from(cfg.title.to_owned())),
        );

    if let Some(sub) = cfg.subtitle {
        if !sub.is_empty() {
            left = left
                .child(div().text_size(px(13.)).text_color(p.muted).child("/"))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(p.subtext)
                        .child(SharedString::from(sub.to_owned())),
                );
        }
    }

    let mut controls = div().h_full().flex().items_center().flex_shrink_0();

    // Minimize
    controls = controls.child(
        div()
            .id("titlebar-min")
            .w(px(CAPTION_W))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .font_family("Segoe MDL2 Assets")
            .text_size(px(10.))
            .text_color(p.subtext)
            .window_control_area(WindowControlArea::Min)
            .hover(|s| s.bg(p.row_hover).text_color(p.text))
            .on_click(|_, window, _| window.minimize_window())
            .child("\u{E921}"),
    );

    // Maximize / Restore (only when resizable; sets WindowControlArea::Max for Snap Layouts)
    if cfg.allow_maximize {
        let max_glyph = if is_maximized { "\u{E923}" } else { "\u{E922}" };
        controls = controls.child(
            div()
                .id("titlebar-max")
                .w(px(CAPTION_W))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .font_family("Segoe MDL2 Assets")
                .text_size(px(10.))
                .text_color(p.subtext)
                .window_control_area(WindowControlArea::Max)
                .hover(|s| s.bg(p.row_hover).text_color(p.text))
                .on_click(|_, window, _| window.zoom_window())
                .child(max_glyph),
        );
    }

    // Close
    let mut close = div()
        .id("titlebar-close")
        .w(px(CAPTION_W))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .font_family("Segoe MDL2 Assets")
        .text_size(px(10.))
        .text_color(if cfg.close_enabled { p.subtext } else { p.muted })
        .child("\u{E8BB}");

    if cfg.close_enabled {
        close = close
            .window_control_area(WindowControlArea::Close)
            .hover(|s| s.bg(rgb(0xc42b1c)).text_color(rgb(0xffffff)))
            .on_click(|_, window, _| window.remove_window());
    } else {
        close = close.opacity(0.35);
    }
    controls = controls.child(close);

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
        .child(controls)
}
