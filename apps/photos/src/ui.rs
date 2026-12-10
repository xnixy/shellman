//! Small pieces both pages draw with: icon buttons with tooltips and a keyboard focus ring, and
//! the screen reader's view of what was drawn.

use gpui::{
    canvas, div, px, AnyView, App, AppContext, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};
use shellman_gpui::access::{Item, Role};
use shellman_gpui::theme::{field, Palette};
use std::cell::RefCell;
use std::rc::Rc;

pub const ICON_FONT: &str = "Segoe Fluent Icons";

/// The items drawn this frame, gathered as they are laid out (see [`tracked`]).
pub type Gathered = Rc<RefCell<Vec<Item>>>;

/// A tooltip: a word or two on the popup surface.
pub struct Tip {
    text: SharedString,
    p: Palette,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(6.))
            .bg(self.p.popup)
            .border_1()
            .border_color(self.p.border)
            .text_size(px(12.))
            .text_color(self.p.text)
            .font_family("Segoe UI")
            .child(self.text.clone())
    }
}

/// A tooltip builder for `text`.
pub fn tip(text: impl Into<SharedString>, p: Palette) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip { text: text.clone(), p }).into()
}

/// A `32 px` square button with a glyph, its name as a tooltip, and a ring when the keyboard is
/// on it. Add `on_click`.
pub fn icon_button(id: impl Into<ElementId>, glyph: &'static str, name: &'static str, ring: bool, enabled: bool, p: &Palette) -> Stateful<Div> {
    let hover = field(p, true);
    let mut b = div()
        .id(id)
        .w(px(32.))
        .h(px(32.))
        .flex_shrink_0()
        .rounded(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .font_family(ICON_FONT)
        .text_size(px(15.))
        .text_color(if enabled { p.text } else { p.muted })
        .border_1()
        .border_color(if ring { p.accent } else { gpui::Rgba { a: 0.0, ..p.accent } })
        .child(glyph)
        .tooltip(tip(name, *p));
    if enabled {
        b = b.cursor_pointer().hover(move |s| s.bg(hover));
    } else {
        b = b.opacity(0.5);
    }
    b
}

/// Wraps `el` so that, while a screen reader listens, its bounds after layout are added to
/// `sink` as `item`.
pub fn tracked(el: impl IntoElement, sink: Option<&Gathered>, item: Item) -> impl IntoElement {
    let mut wrap = div().relative().child(el);
    if let Some(sink) = sink {
        let sink = sink.clone();
        wrap = wrap.child(
            canvas(
                move |b, _, _| {
                    let mut item = item.clone();
                    item.bounds = [f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)];
                    sink.borrow_mut().push(item);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );
    }
    wrap
}

/// A button's item for [`tracked`].
pub fn button_item(key: &str, name: &str) -> Item {
    Item::new(shellman_gpui::access::id_of(("photos", key)), [0.0; 4], Role::Button, name)
}
