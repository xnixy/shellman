//! The pieces the Sound page is built from: device row, volume row, input meter and link row.

use crate::page;
use gpui::{div, px, AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use shellman_core::system::sound_dev::{Device, Kind};
use shellman_gpui::slider;
use shellman_gpui::theme::Palette;
use shellman_ui::theme::glyph;

const HEADPHONES: char = '\u{E7F6}';

pub fn kind_glyph(kind: Kind) -> char {
    match kind {
        Kind::Speakers | Kind::Line | Kind::Other => glyph::VOLUME,
        Kind::Headphones | Kind::Headset => HEADPHONES,
        Kind::Microphone => glyph::MICROPHONE,
        Kind::Display => glyph::DESKTOP,
        Kind::Digital => glyph::AUDIO,
    }
}

/// One device: its icon, name, and default role tag.
pub fn device_row(
    id: impl Into<ElementId>,
    d: &Device,
    selected: bool,
    p: &Palette,
    on_select: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let tag = match (d.default, d.default_comm) {
        (true, true) => "Default",
        (true, false) => "Default, not for calls",
        (false, true) => "Default for calls",
        (false, false) => "",
    };

    let mut content = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(page::icon_glyph(kind_glyph(d.kind), 16.0, p.text))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_x_hidden()
                        .whitespace_nowrap()
                        .text_size(px(13.5))
                        .text_color(p.text)
                        .child(d.name.clone()),
                ),
        );

    if !tag.is_empty() {
        content = content.child(
            div()
                .flex_shrink_0()
                .text_size(px(12.))
                .text_color(p.muted)
                .child(tag),
        );
    }

    page::item(id, selected, content, p)
        .on_click(move |_, window, cx| on_select(window, cx))
        .into_any_element()
}

/// Disabled device row; clicking enables it.
pub fn disabled_row(
    id: impl Into<ElementId>,
    d: &Device,
    p: &Palette,
    on_enable: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let content = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(page::icon_glyph(kind_glyph(d.kind), 16.0, p.muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_x_hidden()
                        .whitespace_nowrap()
                        .text_size(px(13.5))
                        .text_color(p.muted)
                        .child(d.name.clone()),
                ),
        )
        .child(div().text_size(px(12.5)).text_color(p.text).child("Enable"));

    page::item(id, false, content, p)
        .on_click(move |_, window, cx| on_enable(window, cx))
        .into_any_element()
}

pub fn mute_button(
    id: impl Into<ElementId>,
    muted: bool,
    p: &Palette,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let ch = if muted { glyph::MUTED } else { glyph::VOLUME };
    div()
        .id(id)
        .w(px(28.))
        .h(px(28.))
        .rounded(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(p.surface1))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(page::icon_glyph(ch, 14.0, if muted { p.muted } else { p.text }))
}

pub fn level_slider(
    id: impl Into<ElementId>,
    key: u64,
    served: f32,
    muted: bool,
    p: &Palette,
    on_change: impl Fn(f32, &mut Window, &mut App) + Clone + 'static,
) -> gpui::Div {
    let shown = if muted { 0 } else { (served * 100.0).round() as u32 };
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(div().flex_1().min_w(px(80.)).child(slider::slider(
            id,
            key,
            served.clamp(0.0, 1.0),
            false,
            if muted { p.muted } else { p.accent },
            p,
            on_change,
        )))
        .child(
            div()
                .w(px(36.))
                .text_size(px(12.))
                .text_color(p.muted)
                .flex()
                .justify_end()
                .child(format!("{shown}%")),
        )
}

pub fn volume_row(
    id_prefix: &'static str,
    key: u64,
    served: f32,
    muted: bool,
    p: &Palette,
    on_mute: impl Fn(&mut Window, &mut App) + 'static,
    on_volume: impl Fn(f32, &mut Window, &mut App) + Clone + 'static,
) -> gpui::Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(mute_button((id_prefix, 1usize), muted, p, on_mute))
        .child(level_slider((id_prefix, 2usize), key, served, muted, p, on_volume))
}

pub fn meter_bar(peak: f32, p: &Palette) -> gpui::Div {
    let fraction = peak.clamp(0.0, 1.0).sqrt();
    page::thin_bar(fraction, p.accent, p)
}

pub fn link_row(
    id: impl Into<ElementId>,
    text: &str,
    p: &Palette,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let content = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .child(div().text_size(px(13.5)).text_color(p.text).child(text.to_owned()))
        .child(page::icon_glyph(glyph::OPEN_EXTERNAL, 13.0, p.muted));

    page::item(id, false, content, p)
        .on_click(move |_, window, cx| on_click(window, cx))
        .into_any_element()
}
