//! A window to look at shellman's popup menu: right-click anywhere in it (or press the Menu key
//! or Shift+F10) for a menu with every kind of row and submenus three levels deep, one of them
//! filled on demand. At start it opens the menu by itself with its first submenu open, for a
//! screenshot. Picks are printed.
//!
//! `cargo run -p shellman-gpui --example menu_preview` (`SHELLMAN_FORCE_LIGHT=1` for the light
//! palette; `--no-auto` to open nothing by itself).

use gpui::prelude::*;
use gpui::{div, px, App, Context, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Window};
use shellman_gpui::menu::{self, Anchor, Entry, Menu};
use shellman_gpui::theme::Palette;
use shellman_ui::theme::glyph;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Debug)]
enum Act {
    Named(&'static str),
    Recent,
    Window(u32),
}

impl Act {
    fn describe(&self) -> String {
        match self {
            Act::Named(n) => (*n).to_owned(),
            Act::Recent => "recent files".to_owned(),
            Act::Window(n) => format!("window {n}"),
        }
    }
}

struct Preview {
    focus: FocusHandle,
    last: String,
    picture: Option<Arc<gpui::Image>>,
    swatch: Option<Arc<gpui::Image>>,
    menu: Option<Menu<Act>>,
}

/// A small image filled with a horizontal gradient.
fn gradient(w: u32, h: u32, from: [u8; 3], to: [u8; 3]) -> Option<Arc<gpui::Image>> {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for _y in 0..h {
        for x in 0..w {
            let t = x as f32 / (w.max(2) - 1) as f32;
            for k in 0..3 {
                rgba.push((from[k] as f32 + (to[k] as f32 - from[k] as f32) * t) as u8);
            }
            rgba.push(255);
        }
    }
    shellman_gpui::icons::image_from_rgba(w, h, &rgba)
}

/// Every kind of row; `recent` fills the submenu that is filled on demand.
fn entries(picture: Option<&Arc<gpui::Image>>, swatch: Option<&Arc<gpui::Image>>, recent: bool) -> Vec<Entry<Act>> {
    let recent_rows = if recent {
        (1..=4)
            .map(|i| Entry::item(Act::Named("recent"), format!("Report {i}.docx")).icon(glyph::DOC).hint(format!("{i} h ago")))
            .collect()
    } else {
        vec![Entry::note("Loading…")]
    };
    let mut v = vec![
        Entry::heading("Edit"),
        Entry::item(Act::Named("cut"), "Cu&t").icon(glyph::CUT).hint("Ctrl+X"),
        Entry::item(Act::Named("copy"), "&Copy").icon(glyph::COPY).hint("Ctrl+C"),
        Entry::item(Act::Named("paste"), "&Paste").icon(glyph::PASTE).hint("Ctrl+V").enabled(false),
        Entry::separator(),
        Entry::submenu(
            "&New",
            vec![
                Entry::item(Act::Named("folder"), "&Folder").icon(glyph::NEW_FOLDER),
                Entry::item(Act::Named("text"), "&Text document").icon(glyph::FILE),
                Entry::separator(),
                Entry::submenu(
                    "&More",
                    vec![
                        Entry::item(Act::Named("shortcut"), "Shortcut"),
                        Entry::submenu("Deeper", vec![Entry::item(Act::Named("deepest"), "The deepest row")]),
                    ],
                ),
            ],
        )
        .icon(glyph::ADD),
        Entry::submenu("&Recent files", recent_rows).icon(glyph::DOCUMENTS).on_open(Act::Recent),
        Entry::separator(),
        Entry::item(Act::Named("grid"), "&Grid view").checked(true),
        Entry::item(Act::Named("list"), "&List view"),
        Entry::item(Act::Named("pin"), "P&inned").icon(glyph::PIN).checked(true),
    ];
    if let Some(sw) = swatch {
        v.push(Entry::item(Act::Named("app"), "An app with its own &icon").image(sw.clone()));
    }
    if let Some(pic) = picture {
        v.push(Entry::separator());
        v.push(Entry::heading("Windows"));
        v.push(Entry::picture(Act::Window(1), pic.clone(), (180.0, 44.0)));
    }
    v.push(Entry::note("A quiet note: nothing to pick here"));
    v.push(Entry::separator());
    v.push(Entry::item(Act::Named("delete"), "&Delete").icon(glyph::DELETE).hint("Del").danger());
    v
}

impl Preview {
    fn open_at(&mut self, at: Anchor, keyboard: bool, cx: &mut Context<Self>) {
        let me = cx.entity();
        let on_pick = move |act: Act, cx: &mut App| {
            println!("picked {}", act.describe());
            me.update(cx, |v, cx| {
                v.last = format!("Picked {}", act.describe());
                cx.notify();
            });
        };
        let rows = entries(self.picture.as_ref(), self.swatch.as_ref(), false);
        let (picture, swatch) = (self.picture.clone(), self.swatch.clone());
        let menu = if keyboard {
            menu::open_from_keyboard(cx, at, rows, on_pick)
        } else {
            menu::open(cx, at, rows, on_pick)
        };
        // The recent files arrive a moment after their submenu opens.
        let filled = menu.clone();
        let menu = menu.on_submenu(move |act, cx| {
            println!("submenu opened: {}", act.describe());
            let (filled, picture, swatch) = (filled.clone(), picture.clone(), swatch.clone());
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_millis(400)).await;
                let _ = cx.update(|cx| filled.update(cx, entries(picture.as_ref(), swatch.as_ref(), true)));
            })
            .detach();
        });
        self.menu = Some(menu);
    }
}

impl Render for Preview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::current();
        div()
            .id("preview")
            .track_focus(&self.focus)
            .size_full()
            .bg(p.bg)
            .text_color(p.text)
            .font_family("Segoe UI")
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .child(div().text_size(px(15.)).child("Right-click anywhere for the menu"))
            .child(div().text_size(px(12.)).text_color(p.muted).child(if self.last.is_empty() { "Nothing picked yet".to_owned() } else { self.last.clone() }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    let at = Anchor::in_window(window, f32::from(ev.position.x), f32::from(ev.position.y));
                    this.open_at(at, false, cx);
                }),
            )
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                if k.key == "menu" || (k.key == "f10" && k.modifiers.shift) {
                    let at = Anchor::in_window(window, 40.0, 60.0);
                    this.open_at(at, true, cx);
                }
            }))
    }
}

fn main() {
    shellman_gpui::init_theme();
    let auto = !std::env::args().any(|a| a == "--no-auto");
    shellman_gpui::application().run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let palette = Palette::current();
        let build = |window: &mut gpui::Window, cx: &mut gpui::Context<Preview>| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            Preview {
                focus,
                last: String::new(),
                picture: gradient(180, 44, [0x3a, 0x6e, 0xd8], [0xc0, 0x4f, 0xa8]),
                swatch: gradient(16, 16, [0x2e, 0xb8, 0x72], [0x1e, 0x88, 0xe5]),
                menu: None,
            }
        };
        shellman_gpui::window::open_window(cx, 640.0, 420.0, None, true, "Menu preview", &palette, build, move |handle, cx| {
            let Ok(handle) = handle else {
                cx.quit();
                return;
            };
            if auto {
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(Duration::from_millis(800)).await;
                    let _ = handle.update(cx, |view, window, cx| {
                        let at = Anchor::in_window(window, 60.0, 50.0);
                        view.open_at(at, false, cx);
                    });
                    cx.background_executor().timer(Duration::from_millis(300)).await;
                    // The "New" submenu, then its "More".
                    let _ = cx.update(|cx| menu::debug_open_path(cx, &[5, 3]));
                })
                .detach();
            }
        });
    });
}
