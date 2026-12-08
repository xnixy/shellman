//! The Services page in GPUI: sortable table, selected service details card, and bottom bar.

mod list;
mod pill;

use crate::app::{State, TasksView};
use gpui::{div, px, AnyElement, Context, IntoElement, ParentElement, Styled};
use shellman_core::services::logic::{self, SortBy};
use shellman_core::services::reader::Reader;
use shellman_core::services::Service;
use std::time::{Duration, Instant};

const SLOWEST: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Page {
    reader: Reader,
    pub all: Vec<Service>,
    pub rows: Vec<usize>,
    pub sort: SortBy,
    pub selected: Option<String>,
    pub loaded: bool,
    last_read: Option<Instant>,
    shown_query: String,
    shown_sort: Option<SortBy>,
    stale: bool,
}

impl Page {
    /// Refreshes services from SCM when due (unless minimised). Returns true if display state changed.
    pub fn tick(&mut self, query: &str, interval: Duration, minimised: bool) -> bool {
        let mut changed = false;
        if let Some(all) = self.reader.take() {
            self.all = all;
            self.loaded = true;
            self.stale = true;
            changed = true;
        }
        if self.stale || self.shown_query != query || self.shown_sort != Some(self.sort) {
            self.rows = logic::shown(&self.all, query, self.sort);
            query.clone_into(&mut self.shown_query);
            self.shown_sort = Some(self.sort);
            self.stale = false;
            changed = true;
        }
        if minimised {
            return changed;
        }
        let every = interval.max(SLOWEST);
        let due = self.last_read.is_none_or(|t| t.elapsed() >= every);
        if due && self.reader.request(|| {}) {
            self.last_read = Some(Instant::now());
        }
        changed
    }

    pub fn current(&self) -> Option<&Service> {
        let name = self.selected.as_deref()?;
        self.all.iter().find(|s| s.name == name)
    }
}

pub fn render(st: &mut State, cx: &mut Context<TasksView>) -> AnyElement {
    let mut root = div()
        .flex_1()
        .min_h(px(0.))
        .w_full()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(list::render(st, cx));

    if let Some(detail_card) = list::detail_card(st) {
        root = root.child(detail_card);
    }
    root.child(pill::render(st, cx)).into_any_element()
}
