//! The library page: the sidebar of folders, and every photo in a grid by month. Only the rows
//! on screen (and a screenful either side) are built, so a library of any size scrolls smoothly.

use crate::app::{Line, PhotosView};
use crate::ui::{self, button_item, tracked};
use gpui::{
    div, img, list, px, AnyElement, App, Context, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ObjectFit, ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window,
};
use shellman_gpui::access::{id_of, Item, Role};
use shellman_gpui::sidebar::{self, SidebarHead};
use shellman_gpui::theme::Palette;
use shellman_gpui::titlebar::{caption_buttons, main_bar, page_title};
use std::rc::Rc;

const TILE_MIN: f32 = 150.0;
const GAP: f32 = 6.0;
const PAD: f32 = 20.0;
const HEADING_H: f32 = 52.0;

pub fn render(v: &mut PhotosView, window: &mut Window, cx: &mut Context<PhotosView>) -> impl IntoElement {
    let p = v.p;
    let width = f32::from(window.viewport_size().width);
    let narrow = width < shellman_ui::rail::NARROW_BELOW;
    let collapsed = narrow || v.settings.rail_folded;
    let side_w = if collapsed { sidebar::COLLAPSED_W } else { sidebar::EXPANDED_W };

    // Columns for the width the grid has.
    let avail = (width - side_w - PAD * 2.0).max(TILE_MIN);
    let cols = (((avail + GAP) / (TILE_MIN + GAP)) as usize).max(1);
    let tile = ((avail - GAP * (cols - 1) as f32) / cols as f32).floor();
    if cols != v.lib.cols || (v.lib.lines.is_empty() && !v.lib.groups.is_empty()) {
        v.relayout(cols);
    }
    v.lib.frame += 1;

    let title = match v.lib.filter.and_then(|f| v.lib.roots.get(f)) {
        Some(root) => root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| root.display().to_string()),
        None => "All photos".to_owned(),
    };
    let count = v.lib.order.len();
    let status = if v.lib.scanning {
        format!("{count} photos, looking for more\u{2026}")
    } else if count == 1 {
        "1 photo".to_owned()
    } else {
        format!("{count} photos")
    };
    let right = div().text_size(px(12.5)).text_color(p.muted).child(SharedString::from(status));
    let bar = main_bar(
        Some(page_title(SharedString::from(title), &p).into_any_element()),
        Some(right.into_any_element()),
        caption_buttons(true, window.is_maximized(), true, &p),
        &p,
    );

    let content: AnyElement = if v.lib.order.is_empty() {
        empty_state(v, cx).into_any_element()
    } else {
        let entity = cx.entity();
        list(v.lib.rows.clone(), move |ix, window, cx| line(&entity, ix, tile, window, cx))
            .size_full()
            .into_any_element()
    };

    div()
        .size_full()
        .flex()
        .child(side(v, collapsed, narrow, cx))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .bg(p.bg)
                .flex()
                .flex_col()
                .child(bar)
                .child(div().flex_1().min_h(px(0.)).px(px(PAD)).child(content)),
        )
}

/// One line of the grid, built when it comes on screen.
fn line(entity: &Entity<PhotosView>, ix: usize, tile: f32, _: &mut Window, cx: &mut App) -> AnyElement {
    entity.update(cx, |v, cx| {
        let p = v.p;
        match v.lib.lines.get(ix).copied() {
            Some(Line::Heading { group }) => {
                let g = &v.lib.groups[group];
                let n = g.items.len();
                div()
                    .h(px(HEADING_H))
                    .pt(px(18.))
                    .flex()
                    .items_baseline()
                    .gap(px(10.))
                    .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(SharedString::from(g.title())))
                    .child(div().text_size(px(12.5)).text_color(p.muted).child(SharedString::from(if n == 1 {
                        "1 photo".to_owned()
                    } else {
                        format!("{n} photos")
                    })))
                    .into_any_element()
            }
            Some(Line::Row { start, end }) => {
                let mut row = div().h(px(tile + GAP)).flex().gap(px(GAP));
                let sink = v.listening().cloned();
                for pos in start..end {
                    let photo = &v.lib.photos[v.lib.order[pos]];
                    let path = photo.path.clone();
                    let thumb = v.lib.thumbs.get(&path);
                    if thumb.is_none() {
                        v.lib.thumbs.request(v.lib.frame, &path);
                    }
                    let selected = v.lib.selected == Some(pos);
                    let mut t = div()
                        .id(("tile", pos))
                        .w(px(tile))
                        .h(px(tile))
                        .rounded(px(6.))
                        .overflow_hidden()
                        .bg(p.surface0)
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            window.focus(&this.focus, cx);
                            this.open_from_library(pos, window, cx);
                        }));
                    if let Some(image) = thumb {
                        // Sized exactly: a picture sized by percentages inside a list's row is not painted.
                        t = t.child(img(image).absolute().top_0().left_0().w(px(tile)).h(px(tile)).rounded(px(6.)).object_fit(ObjectFit::Cover));
                    }
                    if selected {
                        t = t.child(div().absolute().size_full().rounded(px(6.)).border_2().border_color(p.accent));
                    } else {
                        let wash = p.row_hover;
                        t = t.child(div().absolute().size_full().hover(move |s| s.bg(wash)));
                    }
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let item = Item::new(id_of(("photos-tile", &path)), [0.0; 4], Role::ListItem, format!("{name}, {}", crate::group::long_date(photo.date)))
                        .selected(selected)
                        .focused(selected);
                    row = row.child(tracked(t.relative(), sink.as_ref(), item));
                }
                row.into_any_element()
            }
            None => div().into_any_element(),
        }
    })
}

fn empty_state(v: &mut PhotosView, cx: &mut Context<PhotosView>) -> impl IntoElement {
    let p = v.p;
    let (glyph, head, body) = if v.lib.scanning {
        ("\u{E721}", "Looking for photos\u{2026}", "Photos is going through your Pictures folder.")
    } else {
        ("\u{E91B}", "No photos yet", "Photos shows the pictures in your Pictures folder. Add another folder to see the photos kept there too.")
    };
    let mut col = div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .child(div().font_family(ui::ICON_FONT).text_size(px(40.)).text_color(p.muted).child(glyph))
        .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(head))
        .child(div().max_w(px(380.)).text_center().text_size(px(13.)).text_color(p.subtext).child(body));
    if !v.lib.scanning {
        let view = cx.entity();
        col = col.child(shellman_gpui::components::primary_button("empty-add", "Add a folder", false, &p, move |_, _, cx| {
            view.update(cx, |this, _| this.add_folder());
        }));
    }
    col
}

/// The sidebar: all photos, each folder of the library, and adding one.
fn side(v: &mut PhotosView, collapsed: bool, narrow: bool, cx: &mut Context<PhotosView>) -> impl IntoElement {
    let p = v.p;
    let on_toggle: Option<Rc<dyn Fn(&mut Window, &mut App)>> = (!narrow).then(|| {
        let view = cx.entity();
        Rc::new(move |_: &mut Window, cx: &mut App| {
            view.update(cx, |this, cx| {
                this.settings.rail_folded = !this.settings.rail_folded;
                crate::settings::save(&this.settings);
                cx.notify();
            });
        }) as Rc<dyn Fn(&mut Window, &mut App)>
    });
    let sink = v.listening().cloned();
    let mut items = sidebar::list("photos-side", collapsed).child(sidebar::heading("Library", collapsed, &p));
    let all = v.lib.filter.is_none();
    items = items.child(tracked(
        sidebar::row("side-all", sidebar::glyph_tile("\u{E91B}", all, &p), "All photos", all, collapsed, &p)
            .on_click(cx.listener(|this, _, _, cx| {
                this.set_filter(None);
                cx.notify();
            })),
        sink.as_ref(),
        Item::new(id_of("photos-side-all"), [0.0; 4], Role::Tab, "All photos").selected(all),
    ));
    items = items.child(sidebar::heading("Folders", collapsed, &p));
    let defaults = crate::library::default_roots().len();
    for (i, root) in v.lib.roots.iter().enumerate() {
        let on = v.lib.filter == Some(i);
        let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| root.display().to_string());
        let glyph = if i < defaults { "\u{EB9F}" } else { "\u{E8B7}" };
        let mut row = sidebar::row(("side-root", i), sidebar::glyph_tile(glyph, on, &p), SharedString::from(name.clone()), on, collapsed, &p)
            .tooltip(ui::tip(root.display().to_string(), p))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_filter(Some(i));
                cx.notify();
            }));
        if i >= defaults && !collapsed {
            row = row.group("side-row").child(remove_button(i, &p, cx));
        }
        items = items.child(tracked(row, sink.as_ref(), Item::new(id_of(("photos-side-root", i)), [0.0; 4], Role::Tab, name).selected(on)));
    }
    items = items.child(tracked(
        sidebar::row("side-add", sidebar::glyph_tile("\u{E710}", false, &p), "Add a folder", false, collapsed, &p)
            .on_click(cx.listener(|this, _, _, _| this.add_folder())),
        sink.as_ref(),
        button_item("add-folder", "Add a folder"),
    ));
    sidebar::column(collapsed, &p).child(sidebar::header(SidebarHead { title: "Photos", on_toggle }, collapsed, &p)).child(items)
}

/// The small cross on an added folder's row that takes it out of the library (its files stay).
fn remove_button(i: usize, p: &Palette, cx: &mut Context<PhotosView>) -> impl IntoElement {
    let hover = shellman_gpui::theme::field(p, true);
    div()
        .id(("side-remove", i))
        .w(px(22.))
        .h(px(22.))
        .mr(px(4.))
        .flex_shrink_0()
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .font_family(ui::ICON_FONT)
        .text_size(px(10.))
        .text_color(p.muted)
        .opacity(0.0)
        .group_hover("side-row", |s| s.opacity(1.0))
        .hover(move |s| s.bg(hover).opacity(1.0))
        .tooltip(ui::tip("Take this folder out of Photos (its files stay)", *p))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.remove_folder(i);
            cx.notify();
        }))
        .child("\u{E711}")
}
