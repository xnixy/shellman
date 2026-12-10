//! Screenshots: which snipping tool Win+Shift+S and Print Screen open, and where snips are saved.

use crate::app::SettingsView;
use crate::page;
use crate::pick::Pick;
use crate::state::State;
use gpui::{div, AnyElement, Context, Entity, IntoElement, ParentElement, Styled, Window};
use shellman_core::settings::snip::Format;
use shellman_pick::Mode;

pub fn show(st: &mut State, view: Entity<SettingsView>, _window: &mut Window, _cx: &mut Context<SettingsView>) -> AnyElement {
    if let Some(choice) = st.snip_pick.as_mut().and_then(Pick::poll) {
        st.snip_pick = None;
        if let Some(folder) = choice {
            st.snip.folder = Some(folder);
            st.save_snip();
        }
    }
    let p = st.palette;
    let s = st.snip.clone();

    let tool = page::row(
        "Use Windows' Snipping Tool",
        "Win+Shift+S and Print Screen open Windows' Snipping Tool instead of shellman's. Print Screen snips only while Windows' \"Use the Print screen key to open screen capture\" is on.",
        page::toggle("snip-windows-tool", s.use_windows_tool, false, &p, {
            let v = view.clone();
            move |on, _, cx| {
                v.update(cx, |this, cx| {
                    this.st.snip.use_windows_tool = on;
                    this.st.save_snip();
                    cx.notify();
                });
            }
        }),
        &p,
    )
    .into_any_element();

    let auto = page::row(
        "Save every snip",
        "Each snip is saved as a file as well as copied to the clipboard.",
        page::toggle("snip-auto-save", s.auto_save, false, &p, {
            let v = view.clone();
            move |on, _, cx| {
                v.update(cx, |this, cx| {
                    this.st.snip.auto_save = on;
                    this.st.save_snip();
                    cx.notify();
                });
            }
        }),
        &p,
    )
    .into_any_element();

    let format = page::row(
        "File format",
        "PNG keeps every pixel; JPEG files are smaller.",
        page::segmented("snip-format", s.format, &[(Format::Png, "PNG"), (Format::Jpeg, "JPEG")], &p, {
            let v = view.clone();
            move |f, _, cx| {
                v.update(cx, |this, cx| {
                    this.st.snip.format = f;
                    this.st.save_snip();
                    cx.notify();
                });
            }
        }),
        &p,
    )
    .into_any_element();

    let folder_detail = match &s.folder {
        Some(f) => f.display().to_string(),
        None => "Pictures\\Screenshots".to_owned(),
    };
    let folder = page::row(
        "Save in",
        &folder_detail,
        page::segmented("snip-folder", s.folder.is_some(), &[(false, "Screenshots"), (true, "Choose…")], &p, {
            let v = view.clone();
            move |custom, _, cx| {
                v.update(cx, |this, cx| {
                    if custom {
                        if let Ok(pick) = Pick::start(Mode::Folder, "Choose where snips are saved", Vec::new()) {
                            this.st.snip_pick = Some(pick);
                        }
                    } else {
                        this.st.snip.folder = None;
                        this.st.save_snip();
                    }
                    cx.notify();
                });
            }
        }),
        &p,
    )
    .into_any_element();

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("Keys", vec![tool], &p))
        .child(page::group("Saving", vec![auto, format, folder], &p))
        .into_any_element()
}
