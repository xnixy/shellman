//! Dock: icon size and pinned apps, reorderable and unpinnable.

use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, img, px, AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use shellman_core::settings::dock::IconSize;
use shellman_ui::theme::glyph;

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    _cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;
    let accent = st.accent_rgb();
    let size_opts = IconSize::ALL.map(|s| (s, s.label()));
    let mut rows: Vec<AnyElement> = Vec::new();

    rows.push(
        page::row(
            "Icon size",
            "The dock grows around its icons.",
            page::segmented("dock-icon-size", st.dock.icon_size, &size_opts, &p, {
                let v = view.clone();
                move |val, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.dock.icon_size = val;
                        this.st.save_dock();
                        cx.notify();
                    });
                }
            }),
            &p,
        )
        .into_any_element(),
    );

    let pin_count = st.dock.pins.len();
    if pin_count == 0 {
        rows.push(page::muted_row("No pinned apps yet. Right-click an icon on the dock to pin it.", &p));
    } else {
        for i in 0..pin_count {
            let name = st.dock_names.get(i).cloned().unwrap_or_else(|| format!("App {}", i + 1));
            let icon_img = st
                .pin_icon(i)
                .and_then(|path| st.thumbs.get_exe(&path, false, accent));

            let icon_el = if let Some(image) = icon_img {
                img(image).w(px(24.)).h(px(24.)).into_any_element()
            } else {
                page::icon_glyph(glyph::APP, 16.0, p.muted).w(px(24.)).h(px(24.)).into_any_element()
            };

            let btn = |id: (&'static str, usize), glyph_ch: char, enabled: bool, on_click: Box<dyn Fn(&mut SettingsView, &mut Context<SettingsView>)>| {
                let v = view.clone();
                let mut el = div()
                    .id(id)
                    .w(px(28.))
                    .h(px(28.))
                    .rounded(px(14.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(page::icon_glyph(glyph_ch, 12.0, if enabled { p.text } else { p.muted }));
                if enabled {
                    el = el
                        .cursor_pointer()
                        .hover(|s| s.bg(p.surface1))
                        .on_click(move |_, _, cx| v.update(cx, |this, cx| on_click(this, cx)));
                } else {
                    el = el.opacity(0.4);
                }
                el
            };

            let up_btn = btn(
                ("pin-up", i),
                glyph::UP,
                i > 0,
                Box::new(move |this, cx| {
                    if i > 0 && i < this.st.dock.pins.len() {
                        this.st.dock.pins.swap(i - 1, i);
                        this.st.dock_names.swap(i - 1, i);
                        this.st.save_dock();
                        cx.notify();
                    }
                }),
            );
            let down_btn = btn(
                ("pin-down", i),
                '\u{E74B}',
                i + 1 < pin_count,
                Box::new(move |this, cx| {
                    if i + 1 < this.st.dock.pins.len() {
                        this.st.dock.pins.swap(i, i + 1);
                        this.st.dock_names.swap(i, i + 1);
                        this.st.save_dock();
                        cx.notify();
                    }
                }),
            );
            let remove_btn = btn(
                ("pin-unpin", i),
                glyph::CLOSE,
                true,
                Box::new(move |this, cx| {
                    if i < this.st.dock.pins.len() {
                        this.st.dock.pins.remove(i);
                        if i < this.st.dock_names.len() {
                            this.st.dock_names.remove(i);
                        }
                        this.st.save_dock();
                        cx.notify();
                    }
                }),
            );

            let line = div()
                .w_full()
                .py(px(6.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(icon_el)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_x_hidden()
                                .whitespace_nowrap()
                                .text_size(px(13.5))
                                .text_color(p.text)
                                .child(name),
                        ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(up_btn)
                        .child(down_btn)
                        .child(remove_btn),
                );
            rows.push(page::item(("dock-pin-row", i), false, line, &p).into_any_element());
        }
    }

    page::group("Pinned apps", rows, &p).into_any_element()
}
