//! Icon packs (Appearance): choose Windows icons, built-in Islands, or an imported pack,
//! import a pack from a folder, or remove an imported pack.

use crate::app::SettingsView;
use crate::page;
use crate::pick::Pick;
use crate::state::State;
use gpui::{div, img, px, AnyElement, Context, Entity, IntoElement, ParentElement, StatefulInteractiveElement, Styled};
use shellman_core::icon_pack::{self, builtin, import, IconSettings, PackIndex};
use shellman_pick::Mode;
use shellman_ui::theme::glyph;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const ICON: f32 = 28.0;
const PREVIEW: usize = 8;

const SHOWCASE: &[&str] = &[
    "firefox",
    "chrome",
    "code",
    "discord",
    "spotify",
    "steam",
    "vlc",
    "obs",
    "terminal",
    "explorer",
    "settings",
    "notepad",
];

#[derive(Clone)]
struct PackInfo {
    name: String,
    icons: usize,
    matched: usize,
    total: usize,
    preview: Vec<PathBuf>,
}

type Slot<T> = Arc<Mutex<Option<T>>>;

enum Work {
    Choosing(Pick),
    Importing {
        count: Arc<AtomicUsize>,
        done: Slot<Result<Vec<String>, String>>,
    },
}

#[derive(Default)]
pub struct IconsView {
    settings: IconSettings,
    generation: u64,
    listed: Vec<String>,
    packs: Vec<PackInfo>,
    scanned_once: bool,
    scanning: bool,
    scan_rx: Option<Receiver<Vec<PackInfo>>>,
    work: Option<Work>,
    confirm_remove: Option<String>,
    note: Option<String>,
    last_check: Option<Instant>,
}

impl IconsView {
    fn follow_settings(&mut self) {
        let g = icon_pack::generation();
        if g != self.generation || self.generation == 0 {
            self.generation = g;
            self.settings = icon_pack::current_settings();
        }
    }

    fn save(&self) {
        self.settings.save();
    }

    fn start_scan(&mut self, names: Vec<String>) {
        self.listed = names.clone();
        self.scanning = true;
        let (tx, rx) = channel();
        self.scan_rx = Some(rx);
        std::thread::spawn(move || {
            let root = import::packs_dir();
            let mut out = Vec::with_capacity(names.len());
            for name in names {
                let idx = if builtin::is_builtin(&name) {
                    builtin::index()
                } else if let Some(r) = &root {
                    PackIndex::build(&r.join(&name), Some(r))
                } else {
                    PackIndex::default()
                };
                let samples = idx.sample(SHOWCASE);
                let matched = samples.len();
                let preview: Vec<PathBuf> = samples.into_iter().take(PREVIEW).map(|(_, p)| p).collect();
                out.push(PackInfo {
                    name,
                    icons: idx.len(),
                    matched,
                    total: SHOWCASE.len(),
                    preview,
                });
            }
            let _ = tx.send(out);
        });
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.scan_rx {
            if let Ok(packs) = rx.try_recv() {
                self.packs = packs;
                self.scanning = false;
                self.scanned_once = true;
                self.scan_rx = None;
                changed = true;
            }
        }

        let mut finished = None;
        match &mut self.work {
            Some(Work::Choosing(pick)) => {
                if let Some(choice) = pick.poll() {
                    finished = Some(Ok(choice));
                }
            }
            Some(Work::Importing { done, .. }) => {
                if let Some(result) = done.lock().unwrap().take() {
                    finished = Some(Err(result));
                }
            }
            None => {}
        }

        match finished {
            Some(Ok(Some(folder))) => {
                self.begin_import(folder);
                changed = true;
            }
            Some(Ok(None)) => {
                self.work = None;
                changed = true;
            }
            Some(Err(Ok(added))) => {
                self.work = None;
                self.note = None;
                if self.settings.pack.as_deref().is_none_or(builtin::is_builtin) {
                    if let Some(first) = added.first() {
                        self.settings.pack = Some(first.clone());
                        self.save();
                    }
                }
                self.listed.clear();
                changed = true;
            }
            Some(Err(Err(message))) => {
                self.work = None;
                self.note = Some(message);
                changed = true;
            }
            None => {}
        }

        let due = self
            .last_check
            .is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(1));
        if !self.scanning && due {
            self.last_check = Some(Instant::now());
            let mut names = vec![builtin::NAME.to_string()];
            names.extend(import::list());
            if names != self.listed || !self.scanned_once {
                self.start_scan(names);
                changed = true;
            }
        }

        changed || self.scanning || self.work.is_some()
    }

    fn begin_import(&mut self, folder: PathBuf) {
        let count = Arc::new(AtomicUsize::new(0));
        let done: Slot<Result<Vec<String>, String>> = Arc::default();
        let (c, d) = (count.clone(), done.clone());
        std::thread::spawn(move || {
            let result = import::add_from_folder(&folder, &c).map_err(|e| match e.kind() {
                std::io::ErrorKind::InvalidInput => {
                    "That folder holds no icons: expected an icon theme, or images named by app."
                        .to_string()
                }
                _ => format!("Could not add the pack: {e}"),
            });
            *d.lock().unwrap() = Some(result);
        });
        self.work = Some(Work::Importing { count, done });
    }
}

pub fn group(
    st: &mut State,
    view: Entity<SettingsView>,
    _cx: &mut Context<SettingsView>,
) -> gpui::Div {
    let p = st.palette;
    st.icons.follow_settings();
    st.icons.poll();

    let mut rows: Vec<AnyElement> = Vec::new();
    let none_sel = st.icons.settings.pack.is_none();

    let v_none = view.clone();
    let mut none_inner = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(13.5)).text_color(p.text).child("Windows icons"))
                .child(div().text_size(px(12.)).text_color(p.muted).child("Every app keeps its own icon")),
        );
    if none_sel {
        none_inner = none_inner.child(page::icon_glyph(glyph::CHECK, 13.0, p.accent_text));
    }
    rows.push(
        page::item("icons-none", none_sel, none_inner, &p)
            .on_click(move |_, _, cx| {
                v_none.update(cx, |this, cx| {
                    this.st.icons.settings.pack = None;
                    this.st.icons.save();
                    cx.notify();
                });
            })
            .into_any_element(),
    );

    let packs = st.icons.packs.clone();
    let cur_pack = st.icons.settings.pack.clone();
    let confirm_rem = st.icons.confirm_remove.clone();

    if packs.is_empty() {
        let msg = if st.icons.scanned_once {
            "No icon packs. Add a folder with an icon theme (Papirus, Tela, WhiteSur...) or with images named by app."
        } else {
            "Reading the icon packs..."
        };
        rows.push(page::muted_row(msg, &p));
    } else {
        for (idx, info) in packs.iter().enumerate() {
            let selected = cur_pack.as_deref() == Some(info.name.as_str());
            let asking = confirm_rem.as_deref() == Some(info.name.as_str());
            let built_in = builtin::is_builtin(&info.name);
            let mut sub = if info.total > 0 {
                format!("{} of {} apps matched  \u{b7}  {} icons", info.matched, info.total, info.icons)
            } else {
                format!("{} icons", info.icons)
            };
            if built_in {
                sub = format!("Built in, the default  \u{b7}  {sub}");
            }

            let mut right = div().flex().items_center().gap(px(8.));
            if selected {
                right = right.child(page::icon_glyph(glyph::CHECK, 13.0, p.accent_text));
            }
            if !built_in {
                if asking {
                    let rm_name = info.name.clone();
                    let v_keep = view.clone();
                    let v_rm = view.clone();
                    right = right
                        .child(page::action_button(
                            ("pack-keep", idx),
                            "Keep",
                            false,
                            false,
                            true,
                            &p,
                            move |_, cx| {
                                v_keep.update(cx, |this, cx| {
                                    this.st.icons.confirm_remove = None;
                                    cx.notify();
                                });
                            },
                        ))
                        .child(page::action_button(
                            ("pack-rem-go", idx),
                            "Remove",
                            false,
                            true,
                            true,
                            &p,
                            move |_, cx| {
                                let nm = rm_name.clone();
                                v_rm.update(cx, |this, cx| {
                                    this.st.icons.confirm_remove = None;
                                    if this.st.icons.settings.pack.as_deref() == Some(nm.as_str()) {
                                        this.st.icons.settings.pack = Some(builtin::NAME.to_string());
                                        this.st.icons.save();
                                    }
                                    if let Err(e) = import::remove(&nm) {
                                        this.st.icons.note = Some(format!("Could not remove {nm}: {e}"));
                                    }
                                    this.st.icons.listed.clear();
                                    cx.notify();
                                });
                            },
                        ));
                } else {
                    let ask_name = info.name.clone();
                    let v_ask = view.clone();
                    right = right.child(page::action_button(
                        ("pack-rem-ask", idx),
                        "Remove",
                        false,
                        false,
                        true,
                        &p,
                        move |_, cx| {
                            let nm = ask_name.clone();
                            v_ask.update(cx, |this, cx| {
                                this.st.icons.confirm_remove = Some(nm);
                                cx.notify();
                            });
                        },
                    ));
                }
            }

            let mut strip = div().flex().items_center().gap(px(8.)).pt(px(6.));
            if info.preview.is_empty() {
                strip = strip.child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .child("No icons for popular apps in this pack"),
                );
            } else {
                for path in &info.preview {
                    if let Some(image) = st.thumbs.get(path, false) {
                        strip = strip.child(img(image).w(px(ICON)).h(px(ICON)));
                    } else {
                        strip = strip.child(
                            div()
                                .w(px(ICON))
                                .h(px(ICON))
                                .rounded(px(6.))
                                .bg(p.surface0),
                        );
                    }
                }
            }

            let choose_name = info.name.clone();
            let v_choose = view.clone();
            let card_body = div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(div().text_size(px(13.5)).text_color(p.text).child(info.name.clone()))
                                .child(div().text_size(px(12.)).text_color(p.muted).child(sub)),
                        )
                        .child(right),
                )
                .child(strip);

            rows.push(
                page::item(("pack-row", idx), selected, card_body, &p)
                    .on_click(move |_, _, cx| {
                        let nm = choose_name.clone();
                        v_choose.update(cx, |this, cx| {
                            this.st.icons.settings.pack = Some(nm);
                            this.st.icons.save();
                            cx.notify();
                        });
                    })
                    .into_any_element(),
            );
        }
    }

    let status = match &st.icons.work {
        Some(Work::Importing { count, .. }) => format!("Copying icons... {}", count.load(Ordering::Relaxed)),
        Some(Work::Choosing(_)) => "Choose a folder in the window that opened.".to_string(),
        None => st.icons.note.clone().unwrap_or_else(|| {
            "Icon themes (Papirus, Tela, WhiteSur, Fluent...) and plain folders of images named by app both work."
                .to_string()
        }),
    };
    let busy = st.icons.work.is_some();
    let v_add = view;
    rows.push(
        page::row(
            "Add a pack",
            &status,
            page::action_button(
                "icons-add-pack",
                "Add pack from folder...",
                false,
                false,
                !busy,
                &p,
                move |_, cx| {
                    v_add.update(cx, |this, cx| {
                        match Pick::start(Mode::Folder, "Choose a folder with an icon pack", Vec::new()) {
                            Ok(pick) => {
                                this.st.icons.note = None;
                                this.st.icons.work = Some(Work::Choosing(pick));
                            }
                            Err(e) => this.st.icons.note = Some(e),
                        }
                        cx.notify();
                    });
                },
            ),
            &p,
        )
        .into_any_element(),
    );
    rows.push(page::muted_row(
        "Islands comes with shellman. Apps the pack has no icon for keep their own.",
        &p,
    ));

    page::group("Icon packs", rows, &p)
}
