//! Default apps: which app opens each common file type and link, with an inline chooser.

use super::winlink;
use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, img, px, AnyElement, Context, Entity, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use shellman_core::apps_index::{App, AppIndex};
use shellman_core::system::default_apps::{self as da, Entry};
use shellman_core::system::default_apps_change::{self as dc, Candidate};
use shellman_ui::theme::glyph;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const ICON: f32 = 26.0;

type Shared<T> = Arc<Mutex<Option<T>>>;
type Choices = (Vec<Candidate>, Option<usize>);

struct Chooser {
    item: usize,
    list: Shared<Choices>,
    sent: Option<String>,
}

#[derive(Default)]
pub struct DefaultAppsView {
    entries: Shared<Vec<Entry>>,
    started: bool,
    changed: Arc<AtomicBool>,
    watch: Option<dc::Watch>,
    chooser: Option<Chooser>,
    index: AppIndex,
}

impl DefaultAppsView {
    pub fn stop(&mut self) {
        *self = Self::default();
    }

    fn start(&mut self) {
        if !self.started {
            self.started = true;
            self.index.refresh_if_older(std::time::Duration::from_secs(60), || {});
            self.read();
            if let Ok(key) = std::env::var("SHELLMAN_DEFAULT_APPS_OPEN") {
                if let Some(i) = da::ITEMS.iter().position(|it| it.0 == key) {
                    self.open_chooser(i);
                }
            }
            let flag = self.changed.clone();
            self.watch = Some(dc::Watch::start(move || {
                flag.store(true, Ordering::Relaxed);
            }));
        }
        self.poll();
    }

    pub fn poll(&mut self) -> bool {
        if self.changed.swap(false, Ordering::Relaxed) {
            self.read();
            if let Some(ch) = &self.chooser {
                load_choices(ch.item, &ch.list);
            }
            return true;
        }
        self.entries.lock().ok().and_then(|g| g.as_ref().map(|_| ())).is_some()
    }

    fn read(&self) {
        let shared = self.entries.clone();
        std::thread::spawn(move || {
            let v = da::read();
            if let Ok(mut s) = shared.lock() {
                *s = Some(v);
            }
        });
    }

    fn open_chooser(&mut self, item: usize) {
        let list: Shared<Choices> = Arc::default();
        load_choices(item, &list);
        self.chooser = Some(Chooser {
            item,
            list,
            sent: None,
        });
    }
}

fn load_choices(item: usize, out: &Shared<Choices>) {
    let out = out.clone();
    std::thread::spawn(move || {
        let (key, kind, _) = da::ITEMS[item];
        let list = dc::candidates(key, kind);
        let now = da::read().into_iter().nth(item);
        let current = dc::current_index(
            &list,
            dc::user_choice(key, kind).as_deref(),
            now.as_ref().and_then(|e| e.exe.as_deref()),
            now.as_ref().and_then(|e| e.app.as_deref()),
        );
        if let Ok(mut s) = out.lock() {
            *s = Some((list, current));
        }
    });
}

fn icon_source(apps: &[App], name: Option<&str>, fallback: Option<&Path>) -> Option<PathBuf> {
    let found = name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .and_then(|n| {
            apps.iter()
                .find(|a| !a.direct && a.is_listed() && a.name.trim().eq_ignore_ascii_case(n))
        });
    match found {
        Some(app) => Some(PathBuf::from(app.shell_path())),
        None => fallback.map(Path::to_path_buf),
    }
}

#[allow(dead_code)]
pub fn action_label(host: bool, open: bool) -> Option<&'static str> {
    match (host, open) {
        (false, _) => None,
        (true, false) => Some("Change"),
        (true, true) => Some("Close"),
    }
}

pub fn type_words(key: &str, kind: da::Kind) -> String {
    match kind {
        da::Kind::Extension => format!("{key} files"),
        da::Kind::Protocol => format!("{key} links"),
    }
}

pub fn chooser_note(what: &str, sent: Option<&str>) -> String {
    match sent {
        Some(app) => format!(
            "Windows Settings is open at {app}. Choose it there for {what}; this page shows the change as soon as Windows makes it."
        ),
        None => format!(
            "Windows only takes a new default from its own Settings. Pick an app and Settings opens on its page, where you choose it for {what}."
        ),
    }
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    _cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;
    let accent = st.accent_rgb();
    st.default_apps.start();

    let apps = st.default_apps.index.apps();
    let entries = st
        .default_apps
        .entries
        .lock()
        .ok()
        .and_then(|g| g.clone());

    let Some(entries) = entries else {
        return page::group("", vec![page::muted_row("Asking Windows...", &p)], &p)
            .into_any_element();
    };

    let host = winlink::host();
    if !host {
        st.default_apps.chooser = None;
    }

    let open_at = st.default_apps.chooser.as_ref().map(|c| c.item);
    let mut rows: Vec<AnyElement> = Vec::new();

    for (i, e) in entries.iter().enumerate() {
        let is_open = open_at == Some(i);
        let src = icon_source(&apps, e.app.as_deref(), e.exe.as_deref());
        let img_handle = src.and_then(|path| st.thumbs.get_exe(&path, true, accent));
        let icon_el = match img_handle {
            Some(image) => img(image).w(px(ICON)).h(px(ICON)).into_any_element(),
            None => page::icon_glyph(glyph::APP, 16.0, p.muted)
                .w(px(ICON))
                .h(px(ICON))
                .into_any_element(),
        };

        let (app_text, app_col) = match &e.app {
            Some(a) => (a.as_str(), p.muted),
            None => (da::NO_APP, p.muted),
        };
        let key_text = da::key_label(e.key, e.kind);

        let mut right = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(div().text_size(px(12.)).text_color(p.muted).child(key_text));

        if let Some(btn_label) = action_label(host, is_open) {
            let v_act = view.clone();
            right = right.child(page::action_button(
                ("da-toggle", i),
                btn_label,
                false,
                false,
                true,
                &p,
                move |_, cx| {
                    v_act.update(cx, |this, cx| {
                        if this.st.default_apps.chooser.as_ref().map(|c| c.item) == Some(i) {
                            this.st.default_apps.chooser = None;
                        } else {
                            this.st.default_apps.open_chooser(i);
                        }
                        cx.notify();
                    });
                },
            ));
        }

        let row_line = div()
            .w_full()
            .py(px(4.))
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
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_size(px(13.5)).text_color(p.text).child(e.title))
                            .child(div().text_size(px(12.)).text_color(app_col).child(app_text.to_owned())),
                    ),
            )
            .child(right);

        rows.push(page::item(("da-row", i), is_open, row_line, &p).into_any_element());

        if is_open {
            if let Some(ch) = &st.default_apps.chooser {
                let (key, kind, title) = da::ITEMS[i];
                let typed = type_words(key, kind);
                let sent = ch.sent.clone();
                let loaded = ch.list.lock().ok().and_then(|g| g.clone());
                let mut ch_rows: Vec<AnyElement> = Vec::new();
                if let Some((list, current)) = loaded {
                    ch_rows.push(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child(format!("{title}: choose the app")),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(p.muted)
                                    .child(chooser_note(&typed, sent.as_deref())),
                            )
                            .into_any_element(),
                    );
                    if list.is_empty() {
                        ch_rows.push(
                            div()
                                .text_size(px(12.))
                                .text_color(p.muted)
                                .child("No app says it opens this type. Windows Settings may still offer some.")
                                .into_any_element(),
                        );
                    }
                    for (ci, app) in list.iter().enumerate() {
                        let cur = current == Some(ci);
                        let src_c = icon_source(&apps, Some(&app.name), app.icon.as_deref().or(app.exe.as_deref()));
                        let img_c = src_c.and_then(|path| st.thumbs.get_exe(&path, true, accent));
                        let icon_c = match img_c {
                            Some(image) => img(image).w(px(22.)).h(px(22.)).into_any_element(),
                            None => page::icon_glyph(glyph::APP, 14.0, p.muted)
                                .w(px(22.))
                                .h(px(22.))
                                .into_any_element(),
                        };
                        let tag = if cur { "Current" } else { "Open in Settings" };
                        let tag_col = if cur { p.accent_text } else { p.muted };
                        let link = app.link.clone();
                        let app_name = app.name.clone();
                        let v_pick = view.clone();
                        ch_rows.push(
                            page::item(
                                gpui::SharedString::from(format!("da-cand-{i}-{ci}")),
                                cur,
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(10.))
                                            .child(icon_c)
                                            .child(div().text_size(px(13.)).text_color(p.text).child(app.name.clone())),
                                    )
                                    .child(div().text_size(px(12.)).text_color(tag_col).child(tag)),
                                &p,
                            )
                            .on_click(move |_, _, cx| {
                                winlink::open_link(link.clone());
                                let nm = app_name.clone();
                                v_pick.update(cx, |this, cx| {
                                    if let Some(ch_m) = this.st.default_apps.chooser.as_mut() {
                                        ch_m.sent = Some(nm);
                                    }
                                    cx.notify();
                                });
                            })
                            .into_any_element(),
                        );
                    }
                    let v_close = view.clone();
                    ch_rows.push(
                        div()
                            .pt(px(6.))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(div().text_size(px(12.)).text_color(p.muted).child("More apps"))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(page::action_button("da-all-win", "All default apps in Windows Settings", false, false, true, &p, |_, _| {
                                        winlink::open_link(dc::SETTINGS_PAGE.to_owned());
                                    }))
                                    .child(page::action_button("da-close-ch", "Close", false, false, true, &p, move |_, cx| {
                                        v_close.update(cx, |this, cx| {
                                            this.st.default_apps.chooser = None;
                                            cx.notify();
                                        });
                                    })),
                            )
                            .into_any_element(),
                    );
                } else {
                    ch_rows.push(
                        div()
                            .text_size(px(12.5))
                            .text_color(p.muted)
                            .child("Asking Windows...")
                            .into_any_element(),
                    );
                }
                rows.push(
                    div()
                        .ml(px(28.))
                        .my(px(4.))
                        .p(px(12.))
                        .rounded(px(10.))
                        .bg(p.surface0)
                        .border_1()
                        .border_color(p.border)
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .children(ch_rows)
                        .into_any_element(),
                );
            }
        }
    }

    let mut col = div().w_full().flex().flex_col();
    if !host {
        let host_rows = vec![
            page::muted_row(
                "Windows only takes a new default app from its own Settings, and Settings cannot open while its host is off.",
                &p,
            ),
            winlink::windows_apps_choice(st, view),
        ];
        col = col.child(page::group("To change a default", host_rows, &p));
    }
    col.child(page::group("File types and links", rows, &p))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packaged_app_takes_its_icon_from_its_apps_folder_entry() {
        let apps = vec![
            App::new("Photos", "Microsoft.Windows.Photos_8wekyb3d8bbwe!App"),
            App {
                direct: true,
                ..App::new("Notepad", r"C:\sm\Notepad.lnk")
            },
        ];
        let photos = icon_source(&apps, Some("photos "), None).unwrap();
        assert_eq!(
            photos,
            PathBuf::from(r"shell:AppsFolder\Microsoft.Windows.Photos_8wekyb3d8bbwe!App")
        );
        assert_eq!(
            icon_source(&apps, Some("Photos"), Some(Path::new(r"C:\x\p.exe"))),
            Some(photos)
        );
        assert_eq!(
            icon_source(&apps, Some("Other"), Some(Path::new(r"C:\x\p.exe"))),
            Some(PathBuf::from(r"C:\x\p.exe"))
        );
        assert_eq!(icon_source(&apps, Some("Notepad"), None), None);
        assert_eq!(icon_source(&apps, None, None), None);
    }

    #[test]
    fn rows_offer_change_only_when_settings_can_open() {
        assert_eq!(action_label(false, false), None);
        assert_eq!(action_label(false, true), None);
        assert_eq!(action_label(true, false), Some("Change"));
        assert_eq!(action_label(true, true), Some("Close"));
    }

    #[test]
    fn the_note_says_what_happens_next() {
        assert!(chooser_note(".pdf files", None).contains("Pick an app"));
        let sent = chooser_note("https links", Some("Firefox"));
        assert!(sent.contains("open at Firefox") && sent.contains("https links"));
        assert_eq!(type_words(".pdf", da::Kind::Extension), ".pdf files");
        assert_eq!(type_words("https", da::Kind::Protocol), "https links");
    }
}
