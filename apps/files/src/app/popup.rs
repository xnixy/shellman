//! GPUI floating popup menu (`Anchor`, `Entry`, `Item`, `PopupMenu`) replacing `shellman_ui::menu::popup`
//! inside Files with `deferred(anchored()...)` Glasshouse menus and cascading submenus.

#![allow(dead_code)]

use super::geom::{Pos2, Rect, Vec2};
use gpui::{
    anchored, deferred, div, img, point, px, AnyElement, Anchor as Corner, Image, InteractiveElement,
    IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled,
};
use shellman_gpui::theme::Palette;
use shellman_ui::theme::glyph;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub x: f32,
    pub y: f32,
    pub up: bool,
    pub flip: Option<f32>,
}

impl Anchor {
    pub fn at(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            up: false,
            flip: None,
        }
    }

    pub fn above(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            up: true,
            flip: None,
        }
    }

    pub fn in_window(p: Pos2) -> Self {
        Self::at(p.x, p.y)
    }

    pub fn under(rect: Rect) -> Self {
        Self {
            x: rect.left(),
            y: rect.bottom() + 4.0,
            up: false,
            flip: Some(rect.top() - 4.0),
        }
    }

    pub fn over(rect: Rect) -> Self {
        Self {
            x: rect.left(),
            y: rect.top() - 4.0,
            up: true,
            flip: Some(rect.bottom() + 4.0),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Entry<T> {
    Item(Item<T>),
    Submenu {
        label: String,
        icon: Option<char>,
        image: Option<Arc<Image>>,
        enabled: bool,
        entries: Vec<Entry<T>>,
        on_open: Option<T>,
    },
    Separator,
    Heading(String),
    Note(String),
    Picture {
        id: T,
        image: Arc<Image>,
        size: Vec2,
        enabled: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Item<T> {
    pub id: T,
    pub label: String,
    pub icon: Option<char>,
    pub image: Option<Arc<Image>>,
    pub hint: String,
    pub enabled: bool,
    pub checked: bool,
    pub danger: bool,
}

impl<T> Entry<T> {
    pub fn item(id: T, label: impl Into<String>) -> Self {
        Entry::Item(Item {
            id,
            label: label.into(),
            icon: None,
            image: None,
            hint: String::new(),
            enabled: true,
            checked: false,
            danger: false,
        })
    }

    pub fn submenu(label: impl Into<String>, entries: Vec<Entry<T>>) -> Self {
        Entry::Submenu {
            label: label.into(),
            icon: None,
            image: None,
            enabled: true,
            entries,
            on_open: None,
        }
    }

    pub fn separator() -> Self {
        Entry::Separator
    }

    pub fn heading(text: impl Into<String>) -> Self {
        Entry::Heading(text.into())
    }

    pub fn note(text: impl Into<String>) -> Self {
        Entry::Note(text.into())
    }

    pub fn picture(id: T, image: Arc<Image>, size: Vec2) -> Self {
        Entry::Picture {
            id,
            image,
            size,
            enabled: true,
        }
    }

    pub fn icon(mut self, glyph: char) -> Self {
        match &mut self {
            Entry::Item(i) => i.icon = Some(glyph),
            Entry::Submenu { icon, .. } => *icon = Some(glyph),
            _ => {}
        }
        self
    }

    pub fn image(mut self, tex: Arc<Image>) -> Self {
        match &mut self {
            Entry::Item(i) => i.image = Some(tex),
            Entry::Submenu { image, .. } => *image = Some(tex),
            _ => {}
        }
        self
    }

    pub fn hint(mut self, text: impl Into<String>) -> Self {
        if let Entry::Item(i) = &mut self {
            i.hint = text.into();
        }
        self
    }

    pub fn enabled(mut self, on: bool) -> Self {
        match &mut self {
            Entry::Item(i) => i.enabled = on,
            Entry::Submenu { enabled, .. } | Entry::Picture { enabled, .. } => *enabled = on,
            _ => {}
        }
        self
    }

    pub fn checked(mut self, on: bool) -> Self {
        if let Entry::Item(i) = &mut self {
            i.checked = on;
        }
        self
    }

    pub fn danger(mut self) -> Self {
        if let Entry::Item(i) = &mut self {
            i.danger = true;
        }
        self
    }

    pub fn on_open(mut self, value: T) -> Self {
        if let Entry::Submenu { on_open, .. } = &mut self {
            *on_open = Some(value);
        }
        self
    }
}

/// Strip Windows `&` mnemonic markers (`&&` -> `&`) for clean GPUI labels.
fn display_label(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '&' {
            if let Some(n) = chars.next() {
                out.push(n);
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub struct PopupMenu<T: Clone + 'static> {
    anchor: Option<Anchor>,
    entries: Vec<Entry<T>>,
    picked: Option<T>,
    opened: Option<T>,
    /// Indices of currently hovered submenus, up to 3 levels.
    sub_path: Vec<usize>,
}

impl<T: Clone + 'static> PopupMenu<T> {
    pub fn new() -> Self {
        Self {
            anchor: None,
            entries: Vec::new(),
            picked: None,
            opened: None,
            sub_path: Vec::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.anchor.is_some()
    }

    pub fn open(&mut self, anchor: Anchor, entries: Vec<Entry<T>>) {
        self.anchor = Some(anchor);
        self.entries = entries;
        self.picked = None;
        self.opened = None;
        self.sub_path.clear();
    }

    pub fn update(&mut self, entries: Vec<Entry<T>>) {
        if self.anchor.is_some() {
            self.entries = entries;
        }
    }

    pub fn close(&mut self) {
        self.anchor = None;
        self.entries.clear();
        self.sub_path.clear();
    }

    pub fn take_pick(&mut self) -> Option<T> {
        self.picked.take()
    }

    pub fn take_opened(&mut self) -> Option<T> {
        self.opened.take()
    }

    pub fn entries(&self) -> &[Entry<T>] {
        &self.entries
    }

    pub fn anchor(&self) -> Option<Anchor> {
        self.anchor
    }

    pub fn sub_path(&self) -> &[usize] {
        &self.sub_path
    }

    pub fn set_sub_path(&mut self, depth: usize, idx: Option<usize>, on_open: Option<T>) {
        self.sub_path.truncate(depth);
        if let Some(i) = idx {
            self.sub_path.push(i);
            if let Some(val) = on_open {
                self.opened = Some(val);
            }
        }
    }

    pub fn pick(&mut self, value: T) {
        self.picked = Some(value);
        self.close();
    }
}

/// Renders the open popup menu (plus any active submenus) as a GPUI deferred anchored overlay.
pub fn render_popup<T: Clone + 'static>(
    menu: &PopupMenu<T>,
    p: &Palette,
    on_pick: impl Fn(T, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
    on_sub: impl Fn(usize, Option<usize>, Option<T>, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
    on_close: impl Fn(&mut gpui::Window, &mut gpui::App) + Clone + 'static,
) -> Option<AnyElement> {
    let anchor = menu.anchor?;
    let sub_path = menu.sub_path.clone();

    let level0 = build_panel(
        0,
        menu.entries(),
        sub_path.first().copied(),
        p,
        on_pick.clone(),
        on_sub.clone(),
    );

    let mut row = div().flex().items_start().gap(px(4.)).child(level0);

    // Build up to 3 cascaded submenu levels when open.
    let mut cur_entries = menu.entries();
    for depth in 0..3 {
        let Some(&idx) = sub_path.get(depth) else {
            break;
        };
        let Some(Entry::Submenu { entries, enabled: true, .. }) = cur_entries.get(idx) else {
            break;
        };
        cur_entries = entries.as_slice();
        let panel = build_panel(
            depth + 1,
            cur_entries,
            sub_path.get(depth + 1).copied(),
            p,
            on_pick.clone(),
            on_sub.clone(),
        );
        row = row.child(panel);
    }

    let corner = if anchor.up {
        Corner::BottomLeft
    } else {
        Corner::TopLeft
    };

    let overlay = row.on_mouse_down_out(move |_, window, cx| on_close(window, cx));

    Some(
        deferred(
            anchored()
                .anchor(corner)
                .position(point(px(anchor.x.max(4.0)), px(anchor.y.max(4.0))))
                .child(overlay),
        )
        .with_priority(10)
        .into_any_element(),
    )
}

fn build_panel<T: Clone + 'static>(
    depth: usize,
    entries: &[Entry<T>],
    open_idx: Option<usize>,
    p: &Palette,
    on_pick: impl Fn(T, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
    on_sub: impl Fn(usize, Option<usize>, Option<T>, &mut gpui::Window, &mut gpui::App) + Clone + 'static,
) -> gpui::Stateful<gpui::Div> {
    let mut list = div()
        .id(SharedString::from(format!("popup-lvl-{depth}")))
        .min_w(px(210.))
        .max_w(px(340.))
        .max_h(px(460.))
        .overflow_y_scroll()
        .rounded(px(14.))
        .p(px(6.))
        .bg(p.mantle)
        .border_1()
        .border_color(p.border_strong)
        .shadow_lg()
        .flex()
        .flex_col()
        .gap(px(2.));

    for (idx, entry) in entries.iter().enumerate() {
        let el: AnyElement = match entry {
            Entry::Separator => div()
                .w_full()
                .my(px(3.))
                .h(px(1.))
                .bg(p.border)
                .into_any_element(),
            Entry::Heading(t) => div()
                .px(px(10.))
                .py(px(4.))
                .text_size(px(11.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(p.muted)
                .child(t.clone())
                .into_any_element(),
            Entry::Note(t) => div()
                .px(px(10.))
                .py(px(5.))
                .text_size(px(12.5))
                .text_color(p.muted)
                .child(t.clone())
                .into_any_element(),
            Entry::Picture {
                id,
                image,
                size,
                enabled,
            } => {
                let id_c = id.clone();
                let pick = on_pick.clone();
                let mut row = div()
                    .id(SharedString::from(format!("pop-{depth}-pic-{idx}")))
                    .w_full()
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(7.))
                    .child(img(image.clone()).w(px(size.x)).h(px(size.y)));
                if *enabled {
                    row = row
                        .cursor_pointer()
                        .hover(|s| s.bg(p.row_hover))
                        .on_click(move |_, window, cx| pick(id_c.clone(), window, cx));
                } else {
                    row = row.opacity(0.45);
                }
                row.into_any_element()
            }
            Entry::Item(it) => {
                let ink = if !it.enabled {
                    p.muted
                } else if it.danger {
                    p.danger_text
                } else {
                    p.text
                };
                let left_icon = if let Some(image) = &it.image {
                    img(image.clone()).w(px(16.)).h(px(16.)).into_any_element()
                } else if let Some(g) = it.icon {
                    div()
                        .font_family("Segoe Fluent Icons")
                        .text_size(px(13.))
                        .text_color(ink)
                        .child(g.to_string())
                        .into_any_element()
                } else if it.checked {
                    div()
                        .font_family("Segoe Fluent Icons")
                        .text_size(px(11.))
                        .text_color(p.accent_text)
                        .child(glyph::CHECK.to_string())
                        .into_any_element()
                } else {
                    div().into_any_element()
                };

                let mut row = div()
                    .id(SharedString::from(format!("pop-{depth}-item-{idx}")))
                    .w_full()
                    .h(px(30.))
                    .px(px(8.))
                    .rounded(px(7.))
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
                            .gap(px(8.))
                            .child(
                                div()
                                    .w(px(18.))
                                    .h(px(18.))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(left_icon),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_x_hidden()
                                    .whitespace_nowrap()
                                    .text_size(px(13.))
                                    .text_color(ink)
                                    .child(display_label(&it.label)),
                            ),
                    );
                if !it.hint.is_empty() {
                    row = row.child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(11.5))
                            .text_color(p.muted)
                            .child(it.hint.clone()),
                    );
                }
                let sub_clear = on_sub.clone();
                row = row.on_hover(move |&hovered, window, cx| {
                    if hovered {
                        sub_clear(depth, None, None, window, cx);
                    }
                });
                if it.enabled {
                    let id_c = it.id.clone();
                    let pick = on_pick.clone();
                    row = row
                        .cursor_pointer()
                        .hover(|s| s.bg(p.row_hover))
                        .on_click(move |_, window, cx| pick(id_c.clone(), window, cx));
                } else {
                    row = row.opacity(0.45);
                }
                row.into_any_element()
            }
            Entry::Submenu {
                label,
                icon,
                image,
                enabled,
                on_open,
                ..
            } => {
                let is_sub_open = open_idx == Some(idx);
                let ink = if *enabled { p.text } else { p.muted };
                let left_icon = if let Some(image) = image {
                    img(image.clone()).w(px(16.)).h(px(16.)).into_any_element()
                } else if let Some(g) = icon {
                    div()
                        .font_family("Segoe Fluent Icons")
                        .text_size(px(13.))
                        .text_color(ink)
                        .child(g.to_string())
                        .into_any_element()
                } else {
                    div().into_any_element()
                };

                let mut row = div()
                    .id(SharedString::from(format!("pop-{depth}-sub-{idx}")))
                    .w_full()
                    .h(px(30.))
                    .px(px(8.))
                    .rounded(px(7.))
                    .bg(if is_sub_open {
                        p.accent_bg
                    } else {
                        gpui::rgba(0x00000000)
                    })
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
                            .gap(px(8.))
                            .child(
                                div()
                                    .w(px(18.))
                                    .h(px(18.))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(left_icon),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_x_hidden()
                                    .whitespace_nowrap()
                                    .text_size(px(13.))
                                    .text_color(ink)
                                    .child(display_label(label)),
                            ),
                    )
                    .child(
                        div()
                            .font_family("Segoe Fluent Icons")
                            .text_size(px(10.))
                            .text_color(p.muted)
                            .child(glyph::CHEVRON.to_string()),
                    );
                if *enabled {
                    let sub_open = on_sub.clone();
                    let sub_click = on_sub.clone();
                    let on_open_h = on_open.clone();
                    let on_open_c = on_open.clone();
                    row = row
                        .cursor_pointer()
                        .hover(|s| s.bg(p.row_hover))
                        .on_hover(move |&hovered, window, cx| {
                            if hovered {
                                sub_open(depth, Some(idx), on_open_h.clone(), window, cx);
                            }
                        })
                        .on_click(move |_, window, cx| {
                            sub_click(depth, Some(idx), on_open_c.clone(), window, cx);
                        });
                } else {
                    row = row.opacity(0.45);
                }
                row.into_any_element()
            }
        };
        list = list.child(el);
    }
    list
}
