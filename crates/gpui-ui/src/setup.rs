//! Centered single-column setup/wizard chrome (`max_w = 560 px`) matching Guesthouse's installer.

use crate::theme::Palette;
use crate::titlebar::{render_titlebar, TitlebarConfig};
use gpui::{div, px, Div, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled};

/// Renders a setup/wizard page with a frameless top titlebar, scrollable centered body,
/// and a pinned footer bar for action buttons.
pub fn page(
    titlebar: TitlebarConfig<'_>,
    is_maximized: bool,
    body: impl IntoElement,
    footer: impl IntoElement,
    p: &Palette,
) -> Div {
    let header = render_titlebar(titlebar, is_maximized, p);

    let scroll_body = div()
        .id("setup-scroll")
        .flex_1()
        .min_h(px(0.))
        .w_full()
        .overflow_y_scroll()
        .child(
            div()
                .w_full()
                .max_w(px(560.))
                .mx_auto()
                .px(px(22.))
                .py(px(14.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(body),
        );

    let footer_bar = div()
        .w_full()
        .h(px(56.))
        .flex_shrink_0()
        .bg(p.mantle)
        .border_t_1()
        .border_color(p.border)
        .px(px(22.))
        .flex()
        .items_center()
        .justify_end()
        .gap(px(8.))
        .child(footer);

    div()
        .w_full()
        .h_full()
        .flex()
        .flex_col()
        .bg(p.bg)
        .font_family("Segoe UI")
        .text_color(p.text)
        .child(header)
        .child(scroll_body)
        .child(footer_bar)
}
