//! Shared GPUI layout primitives for Settings pages: Guesthouse glass cards, setting rows,
//! toggles, buttons, thin bars, and floating Glasshouse dropdown menus.

use crate::app::SettingsView;
use gpui::{
    anchored, deferred, div, point, px, relative, AnyElement, App, Anchor, Div, ElementId,
    Entity, InteractiveElement, IntoElement, ParentElement, Rgba, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window,
};
use shellman_gpui::components::{
    card, danger_button, divider, primary_button, secondary_button, section_heading,
    segmented_control, toggle_switch,
};
use shellman_gpui::theme::Palette;

pub const GROUP_GAP: f32 = 16.0;

/// Page heading: bold title and muted one-line description.
pub fn heading(title: &str, detail: &str, p: &Palette) -> Div {
    let mut wrap = div().flex().flex_col().gap(px(4.)).mb(px(18.)).child(
        div()
            .text_size(px(22.))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(p.text)
            .child(title.to_owned()),
    );
    if !detail.is_empty() {
        wrap = wrap.child(
            div()
                .text_size(px(13.))
                .text_color(p.muted)
                .child(detail.to_owned()),
        );
    }
    wrap
}

/// A titled card group separating its child rows with subtle hairline dividers.
pub fn group(title: &str, rows: Vec<AnyElement>, p: &Palette) -> Div {
    let mut box_card = card(p).px(px(16.)).py(px(6.));
    let mut first = true;
    for row_el in rows {
        if !first {
            box_card = box_card.child(divider(p));
        }
        first = false;
        box_card = box_card.child(row_el);
    }

    let mut outer = div().w_full().flex().flex_col().gap(px(6.)).mb(px(GROUP_GAP));
    if !title.is_empty() {
        outer = outer.child(section_heading(title.to_owned(), p));
    }
    outer.child(box_card)
}

/// Standard two-column setting row inside a group: title + optional subtitle on the left,
/// control(s) aligned to the right.
pub fn row(title: &str, detail: &str, right: impl IntoElement, p: &Palette) -> Div {
    let mut left = div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(
        div()
            .text_size(px(13.5))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(p.text)
            .child(title.to_owned()),
    );
    if !detail.is_empty() {
        left = left.child(
            div()
                .text_size(px(12.))
                .text_color(p.muted)
                .child(detail.to_owned()),
        );
    }
    div()
        .w_full()
        .py(px(10.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .child(left)
        .child(div().flex_shrink_0().flex().items_center().gap(px(8.)).child(right))
}

/// Title + optional detail above a full-width control block inside a group.
pub fn stacked(title: &str, detail: &str, content: impl IntoElement, p: &Palette) -> Div {
    let mut col = div().w_full().py(px(10.)).flex().flex_col().gap(px(8.)).child(
        div()
            .text_size(px(13.5))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(p.text)
            .child(title.to_owned()),
    );
    if !detail.is_empty() {
        col = col.child(
            div()
                .text_size(px(12.))
                .text_color(p.muted)
                .child(detail.to_owned()),
        );
    }
    col.child(content)
}

/// Arbitrary full-width row inside a group.
pub fn row_with(content: impl IntoElement) -> Div {
    div().w_full().py(px(9.)).flex().flex_col().gap(px(6.)).child(content)
}

/// Muted informational paragraph row.
pub fn muted_row(text: &str, p: &Palette) -> AnyElement {
    row_with(
        div()
            .text_size(px(12.5))
            .text_color(p.muted)
            .child(text.to_owned()),
    )
    .into_any_element()
}

/// Informational or status note colored by optional success/failure tone.
pub fn note_row(text: &str, good: Option<bool>, p: &Palette) -> AnyElement {
    let color = match good {
        Some(true) => p.success,
        Some(false) => p.danger_text,
        None => p.muted,
    };
    row_with(div().text_size(px(12.5)).text_color(color).child(text.to_owned())).into_any_element()
}

/// Selectable/hoverable list item inside a card.
pub fn item(
    id: impl Into<ElementId>,
    selected: bool,
    content: impl IntoElement,
    p: &Palette,
) -> Stateful<Div> {
    let base = div()
        .id(id)
        .w_full()
        .my(px(2.))
        .px(px(10.))
        .py(px(8.))
        .rounded(px(8.))
        .cursor_pointer();
    if selected {
        base.bg(p.accent_bg).border_1().border_color(p.accent_border)
    } else {
        base.border_1()
            .border_color(gpui::rgba(0x00000000))
            .hover(|s| s.bg(p.row_hover))
    }
    .child(content)
}

/// Segmented pill group matching Guesthouse/Glasshouse styling.
pub fn segmented<T: Copy + PartialEq + 'static>(
    id: &'static str,
    value: T,
    options: &[(T, &str)],
    p: &Palette,
    on_select: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> AnyElement {
    segmented_control(id, value, options, p, on_select).into_any_element()
}

/// Clickable pill toggle switch.
pub fn toggle(
    id: impl Into<ElementId>,
    on: bool,
    disabled: bool,
    p: &Palette,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    toggle_switch(id, on, disabled, p, move |_, window, cx| on_toggle(!on, window, cx))
        .into_any_element()
}

/// Styled pill/rounded action button (`primary`, `danger`, or secondary).
pub fn action_button(
    id: impl Into<ElementId>,
    label: &str,
    primary: bool,
    danger: bool,
    enabled: bool,
    p: &Palette,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let label = label.to_owned();
    let cb = move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| on_click(window, cx);
    if danger {
        danger_button(id, label, !enabled, p, cb).into_any_element()
    } else if primary {
        primary_button(id, label, !enabled, p, cb).into_any_element()
    } else {
        secondary_button(id, label, !enabled, p, cb).into_any_element()
    }
}

/// Thin progress / level bar (`0.0..=1.0`).
pub fn thin_bar(fraction: f32, fill: Rgba, p: &Palette) -> Div {
    let pct = (fraction.clamp(0.0, 1.0) * 100.0).round();
    div()
        .w_full()
        .h(px(4.))
        .rounded(px(2.))
        .bg(p.surface0)
        .overflow_hidden()
        .child(div().h_full().w(relative(pct / 100.0)).rounded(px(2.)).bg(fill))
}

/// Windows `Segoe Fluent Icons` glyph centered at `size`.
pub fn icon_glyph(ch: char, size: f32, color: Rgba) -> Div {
    div()
        .font_family("Segoe Fluent Icons")
        .text_size(px(size))
        .text_color(color)
        .flex()
        .items_center()
        .justify_center()
        .child(ch.to_string())
}

/// Floating Glasshouse dropdown selector. Clicking an item calls `on_pick(index, window, cx)`.
pub fn dropdown(
    id: impl Into<ElementId>,
    menu_key: &str,
    open_dropdown: Option<&str>,
    width: f32,
    current_label: &str,
    items: Vec<(String, bool)>,
    p: &Palette,
    view: Entity<SettingsView>,
    on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let id = id.into();
    let is_open = open_dropdown == Some(menu_key);
    let key_owned = menu_key.to_owned();
    let view_toggle = view.clone();

    let trigger = div()
        .id(id.clone())
        .w(px(width))
        .h(px(32.))
        .px(px(12.))
        .rounded(px(8.))
        .bg(p.surface0)
        .border_1()
        .border_color(if is_open { p.accent } else { p.border })
        .hover(|s| s.bg(p.surface1))
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .on_click(move |_, _, cx| {
            view_toggle.update(cx, |this, cx| {
                if this.st.open_dropdown.as_deref() == Some(key_owned.as_str()) {
                    this.st.open_dropdown = None;
                } else {
                    this.st.open_dropdown = Some(key_owned.clone());
                }
                cx.notify();
            });
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_x_hidden()
                .whitespace_nowrap()
                .text_size(px(13.))
                .text_color(p.text)
                .child(current_label.to_owned()),
        )
        .child(icon_glyph('\u{E70D}', 10.0, p.muted));

    let mut container = div().relative().w(px(width)).child(trigger);

    if is_open {
        let on_pick = std::rc::Rc::new(on_pick);
        let view_close = view.clone();
        let mut menu_list = div()
            .id(SharedString::from(format!("{menu_key}-menu")))
            .w(px(width.max(220.)))
            .max_h(px(280.))
            .overflow_y_scroll()
            .rounded(px(12.))
            .p(px(6.))
            .bg(p.mantle)
            .border_1()
            .border_color(p.border_strong)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(2.))
            .on_mouse_down_out(move |_, _, cx| {
                view_close.update(cx, |this, cx| {
                    this.st.open_dropdown = None;
                    cx.notify();
                });
            });

        for (idx, (label, selected)) in items.into_iter().enumerate() {
            let on_pick = on_pick.clone();
            let view_item = view.clone();
            let row_btn = div()
                .id(SharedString::from(format!("{menu_key}-opt-{idx}")))
                .w_full()
                .px(px(10.))
                .py(px(7.))
                .rounded(px(8.))
                .cursor_pointer()
                .bg(if selected { p.accent_bg } else { gpui::rgba(0x00000000) })
                .hover(|s| s.bg(if selected { p.accent_bg } else { p.row_hover }))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .on_click(move |_, window, cx| {
                    on_pick(idx, window, cx);
                    view_item.update(cx, |this, cx| {
                        this.st.open_dropdown = None;
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_x_hidden()
                        .whitespace_nowrap()
                        .text_size(px(13.))
                        .text_color(if selected { p.accent_text } else { p.text })
                        .child(label),
                );
            let row_btn = if selected {
                row_btn.child(icon_glyph('\u{E73E}', 11.0, p.accent_text))
            } else {
                row_btn
            };
            menu_list = menu_list.child(row_btn);
        }

        container = container.child(
            deferred(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .offset(point(px(0.), px(36.)))
                    .child(menu_list),
            )
            .with_priority(1),
        );
    }

    container.into_any_element()
}
