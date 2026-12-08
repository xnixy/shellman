//! Header tab strip: scrollable Guesthouse/Glasshouse tabs, `+` new tab button, `▾` profile
//! menu popover, draggable spacer (`WindowControlArea::Drag`), and flush Windows 11 caption buttons.

use super::{TABS_GAP, TABS_H, TerminalView};
use gpui::{
    transparent_black, Context, Div, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, WindowControlArea,
    deferred, div, px, rgb,
};
use shellman_gpui::Palette;

/// The terminal glyph (Segoe MDL2 / Fluent command prompt).
const TERMINAL_GLYPH: &str = "\u{E756}";
const ADD_GLYPH: &str = "\u{E710}";
const CHEVRON_DOWN_GLYPH: &str = "\u{E70D}";
const CLOSE_GLYPH: &str = "\u{E8BB}";
const CAPTION_W: f32 = 36.0;
const MENU_W: f32 = 264.0;

#[derive(Default)]
pub struct StripState {
    /// Tab id currently being dragged to reorder.
    pub dragging: Option<u64>,
    /// Whether the profile dropdown menu is open.
    pub menu_open: bool,
}

impl StripState {
    pub fn close_menu(&mut self) {
        self.menu_open = false;
    }
}

/// Renders the header tab strip row and Windows 11 caption controls.
pub(super) fn render_strip(
    view: &mut TerminalView,
    is_maximized: bool,
    p: &Palette,
    cx: &mut Context<TerminalView>,
) -> Div {
    let n = view.app.tabs.len();
    let active = view.app.tabs.active();

    let mut tabs_row = div()
        .id("terminal-tabs-scroll")
        .flex()
        .items_center()
        .gap(px(4.))
        .overflow_x_scroll()
        .max_w(px(720.));

    for i in 0..n {
        let Some(tab) = view.app.tabs.get(i) else { continue };
        let tab_id = tab.id;
        let shown = i == active;
        let title = tab_title(&tab.pane().session);
        let (activity, bell) = if shown {
            (false, false)
        } else {
            tab.panes
                .iter()
                .map(|pane| pane.session.marks())
                .fold((false, false), |acc, m| (acc.0 || m.0, acc.1 || m.1))
        };

        let bg = if shown { p.surface0 } else { transparent_black().into() };
        let fg = if shown { p.text } else { p.subtext };
        let border = if shown { p.border } else { transparent_black().into() };

        let mut tab_el = div()
            .id(("term-tab", tab_id as usize))
            .h(px(30.))
            .min_w(px(110.))
            .max_w(px(210.))
            .px(px(10.))
            .rounded(px(9.))
            .bg(bg)
            .border_1()
            .border_color(border)
            .flex()
            .items_center()
            .gap(px(7.))
            .cursor_pointer()
            .hover(|s| if shown { s } else { s.bg(p.row_hover) })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _window, cx| {
                    this.app.strip.dragging = Some(tab_id);
                    this.app.select_tab(i);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| {
                    this.app.close_tab(i);
                    if this.app.should_close {
                        window.remove_window();
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |this, _, _window, cx| {
                if let Some(dragged_id) = this.app.strip.dragging {
                    let from = this.app.tabs.iter().position(|t| t.id == dragged_id);
                    if let Some(from) = from {
                        if from != i {
                            this.app.tabs.move_tab(from, i);
                            cx.notify();
                        }
                    }
                }
            }))
            .child(
                div()
                    .font_family("Segoe MDL2 Assets")
                    .text_size(px(12.))
                    .text_color(if shown { p.accent } else { p.muted })
                    .flex_shrink_0()
                    .child(TERMINAL_GLYPH),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_x_hidden()
                    .whitespace_nowrap()
                    .text_size(px(12.))
                    .font_weight(if shown { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .text_color(fg)
                    .child(SharedString::from(title)),
            );

        if bell || activity {
            tab_el = tab_el.child(
                div()
                    .w(px(6.))
                    .h(px(6.))
                    .rounded(px(999.))
                    .bg(if bell { p.warn } else { p.accent })
                    .flex_shrink_0(),
            );
        }

        tab_el = tab_el.child(
            div()
                .id(("term-tab-close", tab_id as usize))
                .w(px(18.))
                .h(px(18.))
                .rounded(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .font_family("Segoe MDL2 Assets")
                .text_size(px(9.))
                .text_color(p.muted)
                .hover(|s| s.bg(p.row_hover).text_color(p.text))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.app.close_tab(i);
                    if this.app.should_close {
                        window.remove_window();
                    }
                    cx.notify();
                }))
                .child(CLOSE_GLYPH),
        );

        tabs_row = tabs_row.child(tab_el);
    }

    let plus_btn = div()
        .id("terminal-new-tab")
        .w(px(28.))
        .h(px(28.))
        .rounded(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .cursor_pointer()
        .font_family("Segoe MDL2 Assets")
        .text_size(px(11.))
        .text_color(p.subtext)
        .hover(|s| s.bg(p.row_hover).text_color(p.text))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|this, _, _window, cx| {
            this.app.strip.close_menu();
            this.app.new_tab(None);
            cx.notify();
        }))
        .child(ADD_GLYPH);

    let profiles_btn = div()
        .id("terminal-profiles-btn")
        .w(px(28.))
        .h(px(28.))
        .rounded(px(8.))
        .bg(if view.app.strip.menu_open {
            p.row_hover
        } else {
            transparent_black().into()
        })
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .cursor_pointer()
        .font_family("Segoe MDL2 Assets")
        .text_size(px(10.))
        .text_color(p.subtext)
        .hover(|s| s.bg(p.row_hover).text_color(p.text))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|this, _, _window, cx| {
            this.app.strip.menu_open = !this.app.strip.menu_open;
            cx.notify();
        }))
        .child(CHEVRON_DOWN_GLYPH);

    let drag_spacer = div()
        .flex_1()
        .min_w(px(32.))
        .h_full()
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |ev, window, cx| {
            cx.stop_propagation();
            if let Some(hwnd) = shellman_gpui::window::win32_hwnd(window) {
                if ev.click_count == 2 {
                    shellman_gpui::window::toggle_maximize(hwnd);
                } else {
                    shellman_gpui::window::begin_window_drag(hwnd);
                }
            }
        });

    let max_glyph = if is_maximized { "\u{E923}" } else { "\u{E922}" };
    let controls = div()
        .h_full()
        .flex()
        .items_center()
        .flex_shrink_0()
        .child(
            div()
                .id("term-win-min")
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
                .child("\u{E921}"),
        )
        .child(
            div()
                .id("term-win-max")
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
                .child(max_glyph),
        )
        .child(
            div()
                .id("term-win-close")
                .w(px(CAPTION_W))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .font_family("Segoe MDL2 Assets")
                .text_size(px(10.))
                .text_color(p.subtext)
                .window_control_area(WindowControlArea::Close)
                .hover(|s| s.bg(rgb(0xc42b1c)).text_color(rgb(0xffffff)))
                .child(CLOSE_GLYPH),
        );

    div()
        .h(px(TABS_H))
        .w_full()
        .pl(px(TABS_GAP))
        .bg(p.mantle)
        .border_b_1()
        .border_color(p.border)
        .flex()
        .items_center()
        .gap(px(4.))
        .child(tabs_row)
        .child(plus_btn)
        .child(profiles_btn)
        .child(drag_spacer)
        .child(controls)
}

/// Renders the floating profile switcher popover when `StripState::menu_open` is true.
pub(super) fn render_profile_menu(
    view: &mut TerminalView,
    window: &Window,
    p: &Palette,
    cx: &mut Context<TerminalView>,
) -> Option<impl IntoElement> {
    if !view.app.strip.menu_open {
        return None;
    }
    let default_name =
        crate::profiles::pick(&view.app.profiles, &view.app.config.default_profile)
            .name
            .clone();

    let mut list = div()
        .w(px(MENU_W))
        .p(px(6.))
        .rounded(px(10.))
        .bg(gpui::Rgba { a: 0.98, ..p.crust })
        .border_1()
        .border_color(p.border)
        .shadow_md()
        .flex()
        .flex_col()
        .gap(px(2.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

    for (i, prof) in view.app.profiles.iter().enumerate() {
        let is_default = prof.name == default_name;
        let keys = if i < 9 {
            format!("Ctrl+Shift+{}", i + 1)
        } else {
            String::new()
        };
        let row = div()
            .id(("term-profile-item", i))
            .h(px(30.))
            .px(px(10.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(p.row_hover))
            .on_click(cx.listener(move |this, _, _window, cx| {
                this.app.strip.close_menu();
                this.app.new_tab(Some(i));
                cx.notify();
            }))
            .child(
                div()
                    .w(px(14.))
                    .font_family("Segoe MDL2 Assets")
                    .text_size(px(12.))
                    .text_color(if is_default { p.accent } else { p.subtext })
                    .child(TERMINAL_GLYPH),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .font_weight(if is_default {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(p.text)
                    .child(SharedString::from(prof.name.clone())),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(p.muted)
                    .child(SharedString::from(keys)),
            );
        list = list.child(row);
    }

    let left = (f32::from(window.viewport_size().width) * 0.4).min(240.0);
    Some(deferred(
        div()
            .id("term-profile-backdrop")
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _window, cx| {
                    this.app.strip.close_menu();
                    cx.notify();
                }),
            )
            .child(
                div()
                    .absolute()
                    .top(px(TABS_H + 6.))
                    .left(px(left.max(12.)))
                    .child(list),
            ),
    ))
}

/// A tab's title: what the program set (an exe's path, as ConPTY reports a console program's
/// title, shortened to its name), else the shell's name and the folder it is in.
pub fn tab_title(s: &crate::session::Session) -> String {
    let title = s.title();
    if title != s.program {
        return title;
    }
    match s.cwd() {
        Some(dir) => {
            let leaf = dir
                .trim_end_matches(['\\', '/'])
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or(&dir);
            if leaf.is_empty() {
                format!("{title} {dir}")
            } else {
                format!("{title} · {leaf}")
            }
        }
        None => title,
    }
}
