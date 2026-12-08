//! The Processes page in GPUI: top summary tiles, sortable process table with inline
//! details, and bottom command bar.

mod details;
mod list;
mod pill;
mod row;
mod summary;

#[allow(unused_imports)]
pub use list::header_name;

use crate::app::{State, TasksView};
use gpui::{div, px, AnyElement, Context, IntoElement, ParentElement, Styled};

pub fn render(st: &mut State, cx: &mut Context<TasksView>) -> AnyElement {
    div()
        .flex_1()
        .min_h(px(0.))
        .w_full()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(summary::render(st, cx))
        .child(list::render(st, cx))
        .child(pill::render(st, cx))
        .into_any_element()
}
