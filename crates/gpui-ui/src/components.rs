//! Reusable Guesthouse GPUI (`573bee7`) UI components matching `shellman-ui`.

use crate::theme::{Palette, Tone};
use gpui::{
    div, px, relative, App, ClickEvent, Div, ElementId, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Rgba, SharedString, Stateful, StatefulInteractiveElement, Styled,
    Window,
};

/// Surface card container (`12 px` radius, `1 px` hairline).
pub fn card(p: &Palette) -> Div {
    div()
        .w_full()
        .rounded(px(12.))
        .bg(p.card)
        .border_1()
        .border_color(p.border)
}

/// Small uppercase section label sitting above a card (`11 px`, semibold, muted).
pub fn section_heading(label: impl Into<SharedString>, p: &Palette) -> impl IntoElement {
    let text = label.into().to_uppercase();
    div()
        .px(px(12.))
        .pb(px(6.))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.muted)
        .child(text)
}

/// 1 px full-width horizontal divider inside cards or panes.
pub fn divider(p: &Palette) -> Div {
    div().w_full().h(px(1.)).bg(p.border)
}

/// Flex row with title + optional muted description on the left, and a right control.
pub fn setting_row(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    right: impl IntoElement,
    p: &Palette,
) -> Div {
    let detail_str: SharedString = detail.into();
    let mut left = div()
        .flex_1()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text)
                .child(title.into()),
        );
    if !detail_str.is_empty() {
        left = left.child(div().text_size(px(12.)).text_color(p.muted).child(detail_str));
    }

    div()
        .w_full()
        .px(px(14.))
        .py(px(11.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(left)
        .child(div().flex_shrink_0().child(right))
}

/// Guesthouse `38x22` pill toggle switch.
pub fn toggle_switch(
    id: impl Into<ElementId>,
    checked: bool,
    disabled: bool,
    p: &Palette,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let track_bg = if checked { p.accent } else { p.surface1 };
    let knob_bg = if checked { p.on_accent } else { p.text };
    let mut el = div()
        .id(id)
        .w(px(38.))
        .h(px(22.))
        .rounded(px(999.))
        .bg(track_bg)
        .flex()
        .items_center()
        .px(px(3.));

    if p.high_contrast {
        el = el.border_1().border_color(if checked { p.on_accent } else { p.text });
    } else if !checked {
        el = el.border_1().border_color(p.border_strong);
    }

    if disabled {
        el = el.opacity(0.45);
    } else {
        el = el.cursor_pointer().on_click(on_toggle);
    }

    let knob = div().w(px(16.)).h(px(16.)).rounded(px(999.)).bg(knob_bg);
    if checked {
        el = el.justify_end();
    } else {
        el = el.justify_start();
    }
    el.child(knob)
}

#[derive(Clone, Copy)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Danger,
}

/// Styled button (`7 px` radius, `32 px` height).
pub fn action_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: ButtonKind,
    disabled: bool,
    p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (bg, fg, border) = match kind {
        ButtonKind::Primary => (p.accent, p.on_accent, p.accent),
        ButtonKind::Secondary => (p.surface0, p.text, p.border_strong),
        ButtonKind::Danger => (p.danger_bg, p.danger_text, p.danger),
    };
    let mut el = div()
        .id(id)
        .h(px(32.))
        .px(px(14.))
        .rounded(px(7.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .child(label.into());

    if disabled {
        el = el.opacity(0.45);
    } else {
        let hover_bg = match kind {
            ButtonKind::Primary => p.accent,
            ButtonKind::Secondary => p.surface1,
            ButtonKind::Danger => p.danger_bg,
        };
        el = el
            .cursor_pointer()
            .hover(move |s| s.bg(hover_bg))
            .on_click(on_click);
    }
    el
}

pub fn primary_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    disabled: bool,
    p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    action_button(id, label, ButtonKind::Primary, disabled, p, on_click)
}

pub fn secondary_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    disabled: bool,
    p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    action_button(id, label, ButtonKind::Secondary, disabled, p, on_click)
}

pub fn danger_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    disabled: bool,
    p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    action_button(id, label, ButtonKind::Danger, disabled, p, on_click)
}

/// Compact pill status badge (`5 px` radius).
pub fn pill_badge(label: impl Into<SharedString>, tone: Tone, p: &Palette) -> Div {
    let (fg, bg, border) = p.tone_colors(tone);
    div()
        .px(px(8.))
        .py(px(2.))
        .rounded(px(5.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .child(label.into())
}

/// Semantic notice / alert banner (`9 px` radius).
pub fn notice_banner(message: impl Into<SharedString>, tone: Tone, p: &Palette) -> Div {
    let (fg, bg, border) = p.tone_colors(tone);
    div()
        .w_full()
        .px(px(12.))
        .py(px(10.))
        .rounded(px(9.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(12.5))
        .text_color(fg)
        .child(message.into())
}

/// Guesthouse `6 px` pill progress bar. When `fraction` is `None`, renders an indeterminate fill.
pub fn progress_bar(fraction: Option<f32>, p: &Palette) -> Div {
    let pct = fraction.unwrap_or(0.45).clamp(0.0, 1.0);
    let mut track = div()
        .w_full()
        .h(px(6.))
        .rounded(px(999.))
        .bg(p.surface1)
        .overflow_hidden()
        .flex()
        .items_center();

    if fraction.is_none() {
        track = track.justify_center();
    } else {
        track = track.justify_start();
    }

    if p.high_contrast {
        track = track.border_1().border_color(p.text);
    }

    let fill = div()
        .w(relative(pct))
        .h_full()
        .rounded(px(999.))
        .bg(p.accent);

    track.child(fill)
}

/// Segmented control (`8 px` outer container, `7 px` active pill).
pub fn segmented_control<T: Copy + PartialEq + 'static>(
    id_prefix: &'static str,
    current: T,
    options: &[(T, &str)],
    p: &Palette,
    on_select: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    segmented(id_prefix, current, options, 26., p, on_select)
}

/// A `30 px` segmented control for the title bar, like Guesthouse's tab strip.
pub fn segmented_compact<T: Copy + PartialEq + 'static>(
    id_prefix: &'static str,
    current: T,
    options: &[(T, &str)],
    p: &Palette,
    on_select: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    segmented(id_prefix, current, options, 22., p, on_select)
}

fn segmented<T: Copy + PartialEq + 'static>(
    id_prefix: &'static str,
    current: T,
    options: &[(T, &str)],
    pill_h: f32,
    p: &Palette,
    on_select: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    let mut wrap = div()
        .p(px(3.))
        .rounded(px(8.))
        .bg(p.surface0)
        .border_1()
        .border_color(p.border)
        .flex()
        .items_center()
        .gap(px(2.));

    for (idx, &(value, label)) in options.iter().enumerate() {
        let active = value == current;
        let cb = on_select.clone();
        let mut pill = div()
            .id((id_prefix, idx))
            .h(px(pill_h))
            .px(px(10.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.))
            .cursor_pointer()
            .on_click(move |_, window, cx| cb(value, window, cx))
            .child(label.to_owned());

        if active {
            pill = pill
                .bg(p.surface1)
                .border_1()
                .border_color(p.border_strong)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text);
        } else {
            let hover_bg = p.row_hover;
            pill = pill
                .text_color(p.muted)
                .hover(move |s| s.bg(hover_bg).text_color(p.text));
        }
        wrap = wrap.child(pill);
    }
    wrap
}

/// Thin horizontal pill meter bar (`6 px` height) for storage/audio levels.
pub fn thin_bar(fraction: f32, fill_color: Rgba, p: &Palette) -> Div {
    let pct = fraction.clamp(0.0, 1.0);
    let mut track = div()
        .w_full()
        .h(px(6.))
        .rounded(px(999.))
        .bg(p.surface1)
        .overflow_hidden()
        .flex()
        .items_center();

    if p.high_contrast {
        track = track.border_1().border_color(p.text);
    }

    if pct > 0.0 {
        track = track.child(div().w(relative(pct)).h_full().rounded(px(999.)).bg(fill_color));
    }
    track
}

/// Circular color swatch (`24x24`) for accent preset selection.
pub fn swatch_button(
    id: impl Into<ElementId>,
    color: Rgba,
    selected: bool,
    p: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let ring = if selected { p.text } else { p.border_strong };
    div()
        .id(id)
        .w(px(26.))
        .h(px(26.))
        .rounded(px(999.))
        .border_2()
        .border_color(if selected { ring } else { gpui::transparent_black().into() })
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(on_click)
        .child(
            div()
                .w(px(18.))
                .h(px(18.))
                .rounded(px(999.))
                .bg(color)
                .border_1()
                .border_color(p.border),
        )
}
