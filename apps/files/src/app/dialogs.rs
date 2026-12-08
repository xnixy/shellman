//! The modal dialogs: confirm-recycle, the warning before a delete that cannot go to the Recycle
//! Bin, and the Recycle Bin's two confirmations.

use super::actions::Dialog;
use gpui::{
    div, px, AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled,
};
use shellman_core::fsops::Op;
use shellman_core::recycle_bin;
use shellman_gpui::components::{danger_button, secondary_button};
use shellman_gpui::Palette;
use std::path::PathBuf;

/// What the warning before a permanent delete says: its title, its line, and its button.
pub(super) fn permanent_text(paths: &[PathBuf], doomed: &[PathBuf]) -> (String, String, &'static str) {
    let name = |p: &PathBuf| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned();
    let (n, all) = (doomed.len(), paths.len());
    let title = if n == 1 {
        format!("Delete \"{}\" permanently?", name(&doomed[0]))
    } else {
        format!("Delete {n} items permanently?")
    };
    let why = "They can't go to the Recycle Bin: a network or removable drive, a bin that is turned off, or too big for it.";
    let note = if n == all {
        let what = if n == 1 { "It will be deleted permanently" } else { "They will be deleted permanently" };
        let why = if n == 1 { why.replacen("They", "It", 1) } else { why.to_owned() };
        format!("{why} {what}. This can't be undone.")
    } else {
        let rest = all - n;
        let rest = if rest == 1 { "The other item goes".to_owned() } else { format!("The other {rest} go") };
        format!("{n} of the {all} items will be deleted permanently. {why} {rest} to the Recycle Bin. This can't be undone.")
    };
    (title, note, "Delete permanently")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DialogEnter {
    Confirms,
    Cancels,
    Nothing,
}

impl super::FileMan {
    pub(super) fn confirm_dialog_key(&mut self, enter: bool, escape: bool) -> bool {
        let Some(dialog) = &self.dialog else { return false };
        let behavior = match dialog {
            Dialog::Recycle(_) => DialogEnter::Confirms,
            Dialog::Permanent { .. } => DialogEnter::Cancels,
            Dialog::BinDelete(..) | Dialog::BinEmpty(_) => DialogEnter::Nothing,
        };
        if escape {
            self.dialog = None;
            return true;
        }
        if enter {
            match behavior {
                DialogEnter::Confirms => {
                    self.accept_dialog();
                    return true;
                }
                DialogEnter::Cancels => {
                    self.dialog = None;
                    return true;
                }
                DialogEnter::Nothing => {}
            }
        }
        false
    }

    pub(super) fn accept_dialog(&mut self) {
        let Some(dialog) = self.dialog.take() else { return };
        match dialog {
            Dialog::Recycle(paths) => self.run_op(Op::Recycle, "Delete", paths, None),
            Dialog::Permanent { paths, .. } => self.run_op(Op::RecycleOrDelete, "Delete", paths, None),
            Dialog::BinDelete(handles, _) => self.bin_delete(handles),
            Dialog::BinEmpty(_) => self.bin_empty(),
        }
    }
}

impl super::FilesView {
    pub(super) fn render_dialog(&self, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.app.dialog.as_ref()?;
        let (title, note, confirm_label) = match dialog {
            Dialog::Recycle(paths) => {
                let title = if paths.len() == 1 {
                    format!(
                        "Move \"{}\" to the Recycle Bin?",
                        paths[0].file_name().unwrap_or_default().to_string_lossy()
                    )
                } else {
                    format!("Move {} items to the Recycle Bin?", paths.len())
                };
                (title, "You can restore them from the Recycle Bin.".to_owned(), "Move to Recycle Bin")
            }
            Dialog::Permanent { paths, doomed } => permanent_text(paths, doomed),
            Dialog::BinDelete(_, names) => (super::bin::delete_title(names), "This can't be undone.".to_owned(), "Delete permanently"),
            Dialog::BinEmpty(state) => (
                "Empty the Recycle Bin?".to_owned(),
                format!("{}. This can't be undone.", recycle_bin::summary(*state)),
                "Empty Recycle Bin",
            ),
        };

        let confirm_btn = danger_button(
            "dialog-confirm",
            confirm_label,
            false,
            p,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.app.accept_dialog();
                cx.notify();
            }),
        );
        let cancel_btn = secondary_button(
            "dialog-cancel",
            "Cancel",
            false,
            p,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.app.dialog = None;
                cx.notify();
            }),
        );

        let modal = div()
            .id("files-dialog-card")
            .w(px(440.0))
            .rounded(px(shellman_ui::theme::shape::DIALOG))
            .bg(p.card)
            .border_1()
            .border_color(if p.high_contrast { p.text } else { p.border_strong })
            .p(px(22.0))
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .child(title),
            )
            .child(div().text_size(px(13.0)).text_color(p.subtext).child(note))
            .child(
                div()
                    .mt(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(confirm_btn)
                    .child(cancel_btn),
            );

        Some(
            div()
                .id("files-dialog-scrim")
                .absolute()
                .inset_0()
                .bg(p.modal_scrim)
                .flex()
                .items_center()
                .justify_center()
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.app.dialog = None;
                    cx.notify();
                }))
                .child(modal)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn the_permanent_warning_says_what_is_lost() {
        let one = p(&[r"\\nas\s\report.docx"]);
        let (title, note, button) = permanent_text(&one, &one);
        assert_eq!(title, "Delete \"report.docx\" permanently?");
        assert!(note.starts_with("It can't go to the Recycle Bin"), "{note}");
        assert!(note.contains("It will be deleted permanently"), "{note}");
        assert_eq!(button, "Delete permanently");

        let all = p(&[r"E:\a", r"E:\b", r"C:\c"]);
        let (title, note, _) = permanent_text(&all, &all[..2]);
        assert_eq!(title, "Delete 2 items permanently?");
        assert!(note.starts_with("2 of the 3 items will be deleted permanently."), "{note}");
        assert!(note.contains("The other item goes to the Recycle Bin"), "{note}");

        let (_, note, _) = permanent_text(&all, &all);
        assert!(note.contains("They will be deleted permanently"), "{note}");
    }
}
