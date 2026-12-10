//! The viewer page: the title bar with the picture's name and the toolbar, the stage the picture
//! is zoomed and dragged on, the previous and next buttons, and the info panel.

use crate::app::{Cmd, PhotosView};
use crate::ui::{self, button_item, icon_button, tracked};
use crate::zoom::Zoom;
use gpui::{
    canvas, div, img, px, AnyElement, Context, FontWeight, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, ParentElement, ScrollDelta, ScrollEvent, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window,
};
use shellman_gpui::access::{Item, Role};
use shellman_gpui::theme::Palette;
use shellman_gpui::titlebar::{caption_buttons, main_bar};

const INFO_W: f32 = 280.0;

pub fn render(v: &mut PhotosView, window: &mut Window, cx: &mut Context<PhotosView>) -> impl IntoElement {
    let p = v.p;
    let full = window.is_fullscreen();
    let sf = window.scale_factor();
    let stage_b = v.stage.get();
    let viewport = (f32::from(stage_b.size.width), f32::from(stage_b.size.height));
    let key = v.current_key();

    // The zoom follows the picture shown and the stage's size.
    let ready = key.as_ref().and_then(|k| v.loader.get(k)).and_then(|r| r.as_ref().ok());
    if let (Some(k), Some(shown)) = (&key, ready) {
        let size = (shown.size.0 as f32, shown.size.1 as f32);
        match &mut v.zoom {
            Some((zk, z)) if zk == k && z.image == size => {
                z.scale_factor = sf;
                z.set_viewport(viewport);
            }
            _ => v.zoom = Some((k.clone(), Zoom::new(size, viewport, sf))),
        }
        v.last_drawn = Some(k.clone());
    }

    let mut column = div().flex_1().min_w(px(0.)).h_full().flex().flex_col();
    if !full {
        column = column.child(title_bar(v, window, cx));
    }
    let mut body = div().flex_1().min_h(px(0.)).w_full().flex().child(stage(v, full, cx));
    if v.settings.info {
        body = body.child(info_panel(v, &p));
    }
    column.child(body).bg(if full { gpui::black().into() } else { p.bg })
}

fn title_bar(v: &mut PhotosView, window: &mut Window, cx: &mut Context<PhotosView>) -> impl IntoElement {
    let p = v.p;
    let cmds = v.bar_cmds();
    let sink = v.listening().cloned();
    let mut ring_at = 0usize;
    let mut button = |cmd: Cmd, v: &PhotosView, cx: &mut Context<PhotosView>| {
        let ring = v.kb == Some(ring_at);
        ring_at += 1;
        let on = matches!(cmd, Cmd::Info) && v.settings.info;
        let mut b = icon_button(("bar", cmd as usize), cmd.glyph(false), cmd.name(), ring, v.siblings.current().is_some() || cmd == Cmd::Back, &p)
            .on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx)));
        if on {
            b = b.bg(p.accent_bg).text_color(p.accent_text);
        }
        let item = button_item(&format!("{cmd:?}"), cmd.name()).focused(ring);
        let item = if matches!(cmd, Cmd::Info) { Item { role: Role::ToggleButton, ..item }.toggled(on) } else { item };
        tracked(b, sink.as_ref(), item)
    };

    let mut left = div().flex().items_center().gap(px(10.)).min_w(px(0.));
    if cmds.first() == Some(&Cmd::Back) {
        left = left.child(button(Cmd::Back, v, cx));
    }
    let name = v
        .siblings
        .current()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "No picture".into());
    left = left.child(
        div()
            .max_w(px(360.))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(px(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .child(SharedString::from(name)),
    );
    let position = v.siblings.position_label();
    if v.siblings.items.len() > 1 {
        left = left.child(div().text_size(px(12.5)).text_color(p.muted).whitespace_nowrap().child(SharedString::from(position)));
    }

    let mut right = div().flex().items_center().gap(px(2.));
    for cmd in Cmd::BAR {
        if cmd == Cmd::ZoomIn {
            // The zoom between its buttons; a click goes between fitted and 100%.
            let percent = v.zoom.as_ref().map(|(_, z)| format!("{:.0}%", z.percent())).unwrap_or_default();
            right = right.child(
                div()
                    .id("zoom-percent")
                    .w(px(52.))
                    .h(px(32.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.5))
                    .text_color(p.subtext)
                    .cursor_pointer()
                    .hover(|s| s.bg(shellman_gpui::theme::field(&p, true)))
                    .tooltip(ui::tip("Fitted or actual size (double-click the picture)", p))
                    .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Fit, window, cx)))
                    .child(SharedString::from(percent)),
            );
        }
        if matches!(cmd, Cmd::Rotate | Cmd::Info) {
            right = right.child(div().w(px(1.)).h(px(18.)).mx(px(6.)).bg(p.border));
        }
        right = right.child(button(cmd, v, cx));
    }
    main_bar(Some(left.into_any_element()), Some(right.into_any_element()), caption_buttons(true, window.is_maximized(), true, &p), &p)
}

fn stage(v: &mut PhotosView, full: bool, cx: &mut Context<PhotosView>) -> impl IntoElement {
    let p = v.p;
    let bounds_cell = v.stage.clone();
    let key = v.current_key();
    let mut stage = div()
        .id("stage")
        .group("stage")
        .flex_1()
        .min_w(px(0.))
        .h_full()
        .relative()
        .overflow_hidden()
        .child(
            canvas(
                move |b, window, _| {
                    if bounds_cell.get() != b {
                        bounds_cell.set(b);
                        window.refresh();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );

    let result = key.as_ref().and_then(|k| v.loader.get(k));
    match (result, &v.zoom) {
        (Some(Ok(shown)), Some((zk, z))) if Some(zk) == key.as_ref() => {
            let (x, y, w, h) = z.rect();
            let device = z.scale * z.scale_factor * shown.size.0 as f32 / shown.pixels.0.max(1) as f32;
            let level = shown.level_for(device).clone();
            stage = stage.child(
                img(level)
                    .id("picture")
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .h(px(h))
                    .object_fit(ObjectFit::Fill),
            );
            if z.can_pan() {
                stage = stage.cursor(if v.drag.is_some() { gpui::CursorStyle::ClosedHand } else { gpui::CursorStyle::OpenHand });
            }
        }
        (Some(Err(message)), _) => {
            stage = stage.child(message_box("\u{E7BA}", message, &p));
        }
        _ => {
            if let Some(holder) = placeholder(v) {
                stage = stage.child(holder);
            }
        }
    }
    if v.siblings.current().is_none() {
        stage = stage.child(message_box("\u{E91B}", "There are no pictures here.", &p));
    }

    // Moving round the picture.
    stage = stage
        .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
            let notches = match e.delta {
                // Windows gives a wheel's notch as its lines to scroll, three unless changed.
                ScrollDelta::Lines(l) => l.y / 3.0,
                ScrollDelta::Pixels(d) => f32::from(d.y) / 60.0,
            };
            let b = this.stage.get();
            let at = (f32::from(e.position.x - b.origin.x), f32::from(e.position.y - b.origin.y));
            if let Some((_, z)) = &mut this.zoom {
                z.wheel(notches, at);
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, e: &MouseDownEvent, window, cx| {
                window.focus(&this.focus, cx);
                let b = this.stage.get();
                let at = (f32::from(e.position.x - b.origin.x), f32::from(e.position.y - b.origin.y));
                if e.click_count >= 2 {
                    if let Some((_, z)) = &mut this.zoom {
                        z.toggle(at);
                    }
                    this.drag = None;
                } else {
                    this.drag = Some((f32::from(e.position.x), f32::from(e.position.y)));
                }
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
            let Some(from) = this.drag else { return };
            if e.pressed_button != Some(MouseButton::Left) {
                this.drag = None;
                cx.notify();
                return;
            }
            let now = (f32::from(e.position.x), f32::from(e.position.y));
            if let Some((_, z)) = &mut this.zoom {
                z.pan((now.0 - from.0, now.1 - from.1));
            }
            this.drag = Some(now);
            cx.notify();
        }))
        .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.drag = None;
            cx.notify();
        }))
        .on_mouse_down(MouseButton::Navigate(gpui::NavigationDirection::Back), cx.listener(|this, _, window, cx| this.step(-1, window, cx)))
        .on_mouse_down(MouseButton::Navigate(gpui::NavigationDirection::Forward), cx.listener(|this, _, window, cx| this.step(1, window, cx)));

    if v.siblings.items.len() > 1 {
        let sink = v.listening().cloned();
        for (cmd, left) in [(Cmd::Prev, true), (Cmd::Next, false)] {
            let b = div()
                .id(("step", left as usize))
                .w(px(40.))
                .h(px(40.))
                .rounded(px(20.))
                .bg(p.popup)
                .border_1()
                .border_color(p.border)
                .flex()
                .items_center()
                .justify_center()
                .font_family(ui::ICON_FONT)
                .text_size(px(14.))
                .text_color(p.text)
                .cursor_pointer()
                .tooltip(ui::tip(cmd.name(), p))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx)))
                .child(cmd.glyph(false));
            let mut holder = div().absolute().top_0().bottom_0().flex().items_center().px(px(12.)).opacity(0.0).group_hover("stage", |s| s.opacity(1.0));
            holder = if left { holder.left_0() } else { holder.right_0() };
            stage = stage.child(holder.child(tracked(b, sink.as_ref(), button_item(&format!("{cmd:?}"), cmd.name()))));
        }
    }
    if full {
        let b = icon_button("leave-full-screen", Cmd::FullScreen.glyph(true), "Leave full screen (Esc)", false, true, &p)
            .bg(p.popup)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::FullScreen, window, cx)));
        stage = stage.child(div().absolute().top(px(12.)).right(px(12.)).opacity(0.0).group_hover("stage", |s| s.opacity(1.0)).child(b));
    }
    stage
}

/// While a picture decodes: its thumbnail, or the turn of it drawn last, fitted.
fn placeholder(v: &mut PhotosView) -> Option<AnyElement> {
    let b = v.stage.get();
    let (vw, vh) = (f32::from(b.size.width), f32::from(b.size.height));
    let path = v.siblings.current()?.to_path_buf();
    let image = match v.last_drawn.as_ref().filter(|k| k.0 == path).and_then(|k| v.loader.get(k)) {
        Some(Ok(shown)) => shown.levels.last().cloned(),
        _ => v.lib.thumbs.get(&path),
    }?;
    let size = image.size(0);
    let (iw, ih) = (size.width.0.max(1) as f32, size.height.0.max(1) as f32);
    let k = (vw / iw).min(vh / ih);
    let (w, h) = (iw * k, ih * k);
    Some(
        img(image)
            .absolute()
            .left(px((vw - w) / 2.0))
            .top(px((vh - h) / 2.0))
            .w(px(w))
            .h(px(h))
            .opacity(0.85)
            .into_any_element(),
    )
}

fn message_box(glyph: &'static str, text: &str, p: &Palette) -> impl IntoElement {
    div().absolute().size_full().flex().items_center().justify_center().child(
        div()
            .max_w(px(420.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.))
            .child(div().font_family(ui::ICON_FONT).text_size(px(36.)).text_color(p.muted).child(glyph))
            .child(div().text_size(px(13.5)).text_color(p.subtext).text_center().child(SharedString::from(text.to_owned()))),
    )
}

fn info_panel(v: &mut PhotosView, p: &Palette) -> impl IntoElement {
    let path = v.siblings.current().map(|x| x.to_path_buf());
    let meta = v.meta.as_ref().filter(|(m, _)| Some(m) == path.as_ref()).map(|(_, m)| m.clone());
    let dims = v.current_key().and_then(|k| v.loader.get(&k).and_then(|r| r.as_ref().ok()).map(|s| s.size));
    let sink = v.listening().cloned();
    let mut panel = div()
        .id("info")
        .w(px(INFO_W))
        .h_full()
        .flex_shrink_0()
        .border_l_1()
        .border_color(p.border)
        .bg(p.mantle)
        .overflow_y_scroll()
        .p(px(18.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child("Info"));
    let Some(path) = path else { return panel };
    let waiting = || "\u{2026}".to_owned();
    let mut rows: Vec<(&str, String)> = Vec::new();
    rows.push(("Name", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
    let taken = meta.as_ref().map(|m| match m.taken {
        Some(t) => crate::group::long_date(t),
        None => format!("{} (file date)", crate::group::long_date(m.modified)),
    });
    rows.push(("Date taken", taken.unwrap_or_else(waiting)));
    let dims = dims.map(|(w, h)| format!("{w} \u{d7} {h} pixels ({:.1} MP)", w as f64 * h as f64 / 1e6));
    rows.push(("Dimensions", dims.unwrap_or_else(waiting)));
    rows.push(("Size", meta.as_ref().map(|m| crate::meta::size_label(m.bytes)).unwrap_or_else(waiting)));
    if let Some(camera) = meta.as_ref().and_then(|m| m.camera.clone()) {
        rows.push(("Camera", camera));
    }
    rows.push(("Folder", path.parent().map(|d| d.display().to_string()).unwrap_or_default()));
    for (label, value) in rows {
        let el = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(p.muted).child(label.to_uppercase()))
            .child(div().text_size(px(13.)).text_color(p.text).child(SharedString::from(value.clone())));
        let item = Item::new(shellman_gpui::access::id_of(("photos-info", label)), [0.0; 4], Role::Label, format!("{label}: {value}"));
        panel = panel.child(tracked(el, sink.as_ref(), item));
    }
    panel
}
