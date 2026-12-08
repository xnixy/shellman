//! Storage: fixed drives with free/used space and largest user-data folders.

use super::storage_rows::{row, Usage};
use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, AnyElement, Context, Entity, IntoElement, ParentElement, Styled, Window};
use shellman_core::fsops::format_size;
use shellman_core::system::storage::{self as sto, Scan, State as Count, Volume};
use std::sync::Arc;

#[derive(Default)]
pub struct StorageView {
    volumes: Vec<Volume>,
    scan: Option<Scan>,
}

impl StorageView {
    pub fn stop(&mut self) {
        if let Some(scan) = self.scan.take() {
            scan.cancel();
        }
        self.volumes.clear();
    }

    fn ensure_started(&mut self) {
        if self.scan.is_some() {
            return;
        }
        self.volumes = sto::fixed_volumes();
        let targets = sto::user_targets();
        self.scan = Some(Scan::start(targets, Arc::new(|| {})));
    }

    pub fn poll(&mut self) -> bool {
        self.scan.as_ref().is_some_and(Scan::running)
    }

    fn rescan(&mut self) {
        self.stop();
        self.ensure_started();
    }
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    _cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;
    st.storage.ensure_started();

    let mut rows: Vec<AnyElement> = Vec::new();
    let v = &st.storage;

    if v.volumes.is_empty() {
        rows.push(page::muted_row("Reading drives...", &p));
    } else {
        for (i, vol) in v.volumes.iter().enumerate() {
            let title = if vol.label.trim().is_empty() {
                format!("Local Disk ({})", vol.root.to_string_lossy().trim_end_matches('\\'))
            } else {
                format!("{} ({})", vol.label, vol.root.to_string_lossy().trim_end_matches('\\'))
            };
            let detail = format!("{} free of {}", format_size(vol.free), format_size(vol.total));
            let usage = Usage {
                fraction: sto::used_fraction(vol.total, vol.free),
                warn: sto::nearly_full(vol.total, vol.free),
            };
            let open_root = vol.root.to_string_lossy().into_owned();
            rows.push(row(
                i,
                &title,
                &detail,
                Some(usage),
                true,
                &p,
                move |_, _| {
                    shellman_core::sibling::start_with("files", &[&open_root]);
                },
            ));
        }
    }

    let drive_count = v.volumes.len();
    let Some(scan) = &v.scan else {
        return page::group("Drives", rows, &p).into_any_element();
    };

    let targets = &scan.targets;
    let states = scan.states();
    let biggest = states.iter().filter_map(Count::bytes).max().unwrap_or(0);
    let running = scan.running();

    let mut folder_rows: Vec<AnyElement> = Vec::new();
    if running {
        let cancel_v = view.clone();
        folder_rows.push(
            page::row(
                "Scanning folders...",
                "",
                page::action_button("storage-stop", "Stop", false, false, true, &p, move |_, cx| {
                    cancel_v.update(cx, |this, cx| {
                        if let Some(scan) = &this.st.storage.scan {
                            scan.cancel();
                        }
                        cx.notify();
                    });
                }),
                &p,
            )
            .into_any_element(),
        );
    } else {
        let sys_line = match v.volumes.first() {
            Some(d) => format!("{} used on {}", format_size(d.used()), d.root.to_string_lossy().trim_end_matches('\\')),
            None => "Counted.".to_owned(),
        };
        let again_v = view.clone();
        folder_rows.push(
            page::row(
                &sys_line,
                "",
                page::action_button("storage-again", "Count again", false, false, true, &p, move |_, cx| {
                    again_v.update(cx, |this, cx| {
                        this.st.storage.rescan();
                        cx.notify();
                    });
                }),
                &p,
            )
            .into_any_element(),
        );
    }

    for (idx, (t, s)) in targets.iter().zip(&states).enumerate() {
        let (detail, bytes) = match s {
            Count::Waiting => ("Waiting".to_owned(), None),
            Count::Counting { bytes, files } => (format!("{} so far, {files} files", format_size(*bytes)), Some(*bytes)),
            Count::Done(b) => (format_size(*b), Some(*b)),
            Count::Cancelled(b) => (format!("{} (stopped)", format_size(*b)), Some(*b)),
            Count::Missing => ("Not found".to_owned(), None),
        };
        let usage = bytes.map(|b| Usage {
            fraction: sto::share(b, biggest),
            warn: false,
        });
        let can_open = *s != Count::Missing;
        let arg = sto::open_arg(t);
        folder_rows.push(row(
            drive_count + idx,
            t.name,
            &detail,
            usage,
            can_open,
            &p,
            move |_, _| {
                shellman_core::sibling::start_with("files", &[&arg]);
            },
        ));
    }

    folder_rows.push(page::muted_row(
        "Sizes are the files' own length. Links and cloud placeholders are not counted.",
        &p,
    ));

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("Drives", rows, &p))
        .child(page::group("Folders", folder_rows, &p))
        .into_any_element()
}
