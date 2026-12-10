//! Puts the apps' glass and the shell's glass side by side over the same known colours, to
//! measure whether they match: a strip of solid swatches (black, greys, white, green, orange,
//! blue) and over it, in rows, an app window's glass (GPUI's acrylic and the palette's `bg`, as
//! Files and Settings draw it) and a shell surface's glass (`GlassPanel` with `glass_style`).
//! Prints where each row is, in physical pixels, for a screen capture to sample. Closes after
//! `--secs N` (default 20); `--at LEFT TOP` puts it elsewhere (default 200 300);
//! `--glass G` uses glass amount G instead of the user's.
//!
//! `cargo run -p shellman-gpui --example glass_match` (`SHELLMAN_FORCE_LIGHT=1` for light).

use gpui::prelude::*;
use gpui::{div, rgb, App, Context, Window};
use shellman_gpui::surface::{self, glass_style, Backdrop, GlassPanel, Layer, SurfaceOptions};
use shellman_gpui::theme::Palette;
use std::time::Duration;

/// The swatches' colours, left to right.
pub const SWATCHES: [u32; 7] = [0x000000, 0x404040, 0x808080, 0xffffff, 0x285a3c, 0xc85a28, 0x2850c8];
const SWATCH_W: i32 = 260;

struct Swatches;
impl Render for Swatches {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().children(SWATCHES.iter().map(|c| div().flex_1().h_full().bg(rgb(*c))))
    }
}

/// An app window's glass: the palette's `bg` over GPUI's acrylic.
struct AppGlass;
impl Render for AppGlass {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(Palette::current().bg)
    }
}

/// A shell surface's glass: nothing drawn, a `GlassPanel` under it.
struct ShellGlass {
    _panel: Option<GlassPanel>,
}
impl Render for ShellGlass {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}

fn main() {
    shellman_gpui::init_theme();
    let secs = std::env::args()
        .skip_while(|a| a != "--secs")
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(20u64);
    // `--at LEFT TOP`: where the swatches go, in physical pixels (a clear part of a screen).
    let at: Vec<i32> = std::env::args().skip_while(|a| a != "--at").skip(1).take(2).filter_map(|s| s.parse().ok()).collect();
    let (left, top) = if at.len() == 2 { (at[0], at[1]) } else { (200, 300) };
    // `--glass G`: the glass amount (0 solid to 1 clear) instead of the user's.
    if let Some(g) = std::env::args().skip_while(|a| a != "--glass").nth(1).and_then(|s| s.parse::<f32>().ok()) {
        shellman_ui::theme::set_glass_amount(g);
    }
    let width = SWATCH_W * SWATCHES.len() as i32;
    shellman_gpui::application().run(move |cx: &mut App| {
        let opts = |title, rect, layer, backdrop| SurfaceOptions { title, rect, layer, no_activate: true, show: true, backdrop };
        surface::open_surface(cx, opts("glass_match swatches", [left, top, width, 900], Layer::Normal, Backdrop::Opaque), |_, _, _| Swatches, |_, _| {});
        let app_rect = [left, top + 100, width, 200];
        let shell_rect = [left, top + 400, width, 200];
        surface::open_surface(cx, opts("glass_match app", app_rect, Layer::Top, Backdrop::Acrylic), |_, _, _| AppGlass, |_, _| {});
        surface::open_surface(cx, opts("glass_match shell", shell_rect, Layer::Top, Backdrop::Transparent), |_, _, hwnd| ShellGlass {
            _panel: (hwnd != 0).then(|| GlassPanel::attach(hwnd, glass_style(0.0))),
        }, |_, _| {});
        println!("swatch {left} {top} {SWATCH_W} {}", SWATCHES.len());
        println!("plain {}", top + 50);
        println!("app {}", app_rect[1] + app_rect[3] / 2);
        println!("shell {}", shell_rect[1] + shell_rect[3] / 2);
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(secs)).await;
            let _ = cx.update(|cx| cx.quit());
        })
        .detach();
    });
}
