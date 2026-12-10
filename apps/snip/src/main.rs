#![windows_subsystem = "windows"]
//! Shellman's snipping tool: Win+Shift+S (and Print Screen, when Windows is set to snip with it)
//! freezes every monitor; a rectangle, a window, a whole screen or a free-form shape is chosen on
//! the frozen picture; the snip goes to the clipboard, and a toast offers the editor.
//!
//! It stays resident (see `summon`): the session starts it with `--background`, and the
//! switcher's keyboard hook signals it. Run without `--background`, it snips at once (starting
//! resident first if it was not running). `SHELLMAN_TIMING=1` logs, among the rest, how long a
//! summon takes to show the overlay (`timing-snip.log`).

mod app;
mod bitmap;
mod capture;
mod editor;
mod freeze;
mod geom;
mod naming;
mod output;
mod overlay;
mod summon;
mod targets;
mod toast;
mod toolbar;

use gpui::{App, AppContext, Entity, Global};
use std::sync::Arc;

/// What the process keeps for as long as it lives.
struct Root {
    _snip: Entity<app::Snip>,
    _instance: summon::Instance,
}

impl Global for Root {}

fn main() {
    if shellman_core::warm::asked() {
        return;
    }
    shellman_core::timing::init("snip");
    let background = std::env::args().any(|a| a == "--background");
    let instance = match summon::claim(background) {
        summon::Claim::Signalled => return,
        summon::Claim::Resident(instance) => instance,
    };
    let look = shellman_gpui::init_theme();
    let freezer = Arc::new(freeze::Freezer::default());
    {
        // The capture devices take about 170 ms to make: made now, not at the first snip.
        let freezer = freezer.clone();
        std::thread::spawn(move || freezer.warm_up());
    }
    let mut slot = Some(instance);
    shellman_gpui::application().run(move |cx: &mut App| {
        let Some(instance) = slot.take() else { return };
        shellman_gpui::surface::init_later(cx);
        let snip = cx.new(|cx| app::Snip::new(freezer.clone(), look, cx));
        snip.update(cx, |s, cx| s.prepare(cx));
        let waker = snip.read(cx).waker();
        instance.serve(move || {
            let asked = shellman_core::timing::now();
            shellman_core::timing::mark("summoned");
            if freezer.freeze(asked) {
                waker.wake();
            }
        });
        if !background {
            instance.summon();
        }
        cx.set_global(Root { _snip: snip, _instance: instance });
    });
}
