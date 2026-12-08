//! Accessibility: Windows' vision, hearing and interaction settings.

use super::live::Live;
use super::{slider_row, winlink};
use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, px, AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use shellman_core::system::access::{self as a, Access, Change, Flash, Keys, Program, Touch};
use shellman_gpui::theme::Palette;
use std::time::Duration;

#[derive(Default)]
pub struct AccessView {
    live: Live<Access, Job>,
}

pub enum Job {
    Change(Change),
    Start(Program),
}

impl AccessView {
    pub fn stop(&mut self) {
        *self = Self::default();
    }

    pub fn poll(&mut self) -> bool {
        let changed = self.live.poll();
        self.live.refresh_every(Duration::from_secs(2));
        changed
    }
}

fn run(job: Job) -> Result<(), String> {
    match job {
        Job::Change(c) => a::apply(c)
            .then_some(())
            .ok_or_else(|| "Windows did not take that change.".to_owned()),
        Job::Start(p) => a::start(p)
            .then_some(())
            .ok_or_else(|| format!("{} did not start.", p.exe())),
    }
}

fn send_change(view: &Entity<SettingsView>, c: Change, cx: &mut gpui::App) {
    view.update(cx, |this, cx| {
        this.st.access.live.change(Job::Change(c), |s| a::expect(s, c));
        cx.notify();
    });
}

fn send_start(view: &Entity<SettingsView>, prog: Program, cx: &mut gpui::App) {
    view.update(cx, |this, cx| {
        this.st.access.live.change(Job::Start(prog), |s| s);
        cx.notify();
    });
}

fn on_off(on: bool) -> &'static str {
    if on {
        "On"
    } else {
        "Off"
    }
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    _cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;
    st.access.live.start(Box::new(a::read), Box::new(run));
    st.access.poll();

    let Some(s) = st.access.live.shown.clone() else {
        return page::group(
            "",
            vec![page::muted_row("Reading Windows' accessibility settings...", &p)],
            &p,
        )
        .into_any_element();
    };

    let host = winlink::host();
    let mut col = div().w_full().flex().flex_col();
    if let Some(hg) = winlink::host_group(st, view.clone(), host) {
        col = col.child(hg);
    }
    if let Some(n) = &st.access.live.notice {
        col = col.child(page::group("", vec![page::muted_row(n, &p)], &p));
    }

    col = col
        .child(vision(&s, host, &p, view.clone()))
        .child(hearing(&s, host, &p, view.clone()))
        .child(interaction(&s, host, &p, view));

    col.into_any_element()
}

fn vision(s: &Access, host: bool, p: &Palette, view: Entity<SettingsView>) -> gpui::Div {
    let text_detail = format!("{}%. shellman's own windows follow it too.", s.look.text_scale);
    let filter_val = if s.look.color_filter {
        format!("On: {}", a::filter_label(s.look.color_filter_kind))
    } else {
        "Off".to_owned()
    };
    let filter_detail = format!(
        "{filter_val}. Keyboard shortcut {}",
        if s.look.color_filter_hotkey { "on" } else { "off" }
    );
    let hc_base = match &s.high_contrast {
        Some(h) if h.on && !h.theme.is_empty() => format!("On: {}", h.theme),
        Some(h) if h.on => "On".to_owned(),
        Some(_) => "None".to_owned(),
        None => "Windows did not say".to_owned(),
    };
    let hc_val = match &s.high_contrast {
        Some(h) => format!(
            "{hc_base}. Left Alt + Left Shift + Print Screen {}",
            if h.hotkey { "turns one on" } else { "is off" }
        ),
        None => hc_base,
    };

    let text_colour_rows = vec![
        winlink::row("acc-text-size", "Text size", &text_detail, "ms-settings:easeofaccess-display", host, p),
        winlink::row("acc-color-filter", "Colour filters", &filter_detail, "ms-settings:easeofaccess-colorfilter", host, p),
        winlink::row("acc-hc", "Contrast theme", &hc_val, "ms-settings:easeofaccess-highcontrast", host, p),
    ];

    // Visual effects
    let v_tr = view.clone();
    let mut vis_rows: Vec<AnyElement> = vec![winlink::setting(
        "acc-transp",
        "Transparency effects",
        "Windows and surfaces look see-through.",
        s.transparency,
        None,
        p,
        move |on, _, cx| send_change(&v_tr, Change::Transparency(on), cx),
    )];
    if let Some(anim) = s.animations {
        let v_an = view.clone();
        vis_rows.push(winlink::setting(
            "acc-anim",
            "Animation effects",
            "Windows and controls move when they open and close.",
            anim,
            None,
            p,
            move |on, _, cx| send_change(&v_an, Change::Animations(on), cx),
        ));
    } else {
        vis_rows.push(winlink::row(
            "acc-anim-link",
            "Animation effects",
            "Windows did not say.",
            "ms-settings:easeofaccess-visualeffects",
            host,
            p,
        ));
    }
    vis_rows.push(winlink::row(
        "acc-scrollbars",
        "Always show scroll bars",
        on_off(s.look.scrollbars_always),
        "ms-settings:easeofaccess-visualeffects",
        host,
        p,
    ));

    if let Some(secs) = s.message_seconds {
        let cur = a::nearest_seconds(secs);
        let mut chips = div().flex().flex_wrap().gap(px(8.));
        for (idx, &sec) in a::MESSAGE_SECONDS.iter().enumerate() {
            let active = sec == cur;
            let v_sec = view.clone();
            chips = chips.child(
                div()
                    .id(("acc-msg-sec", idx))
                    .px(px(12.))
                    .py(px(6.))
                    .rounded(px(999.))
                    .cursor_pointer()
                    .bg(if active { p.accent_bg } else { p.surface0 })
                    .border_1()
                    .border_color(if active { p.accent_border } else { p.border })
                    .text_size(px(12.5))
                    .text_color(if active { p.accent_text } else { p.text })
                    .on_click(move |_, _, cx| send_change(&v_sec, Change::MessageSeconds(sec), cx))
                    .child(a::seconds_label(sec)),
            );
        }
        vis_rows.push(
            page::stacked(
                "Dismiss notifications after this amount of time",
                "",
                chips,
                p,
            )
            .into_any_element(),
        );
    }

    // Mouse pointer and touch
    let ptr_detail = format!(
        "{}, size {} of 15",
        a::pointer_style_label(s.look.pointer_style),
        s.look.pointer_size
    );
    let mut ptr_rows: Vec<AnyElement> = vec![winlink::row(
        "acc-pointer",
        "Mouse pointer style and size",
        &ptr_detail,
        "ms-settings:easeofaccess-mousepointer",
        host,
        p,
    )];
    if let Some(raw) = s.touch {
        let t = Touch::from_raw(raw);
        let v_to = view.clone();
        ptr_rows.push(winlink::setting(
            "acc-touch",
            "Touch indicator",
            "Show a circle where the screen is touched.",
            t != Touch::Off,
            None,
            p,
            move |on, _, cx| {
                send_change(&v_to, Change::Touch(if on { Touch::On } else { Touch::Off }), cx);
            },
        ));
        if t != Touch::Off {
            let larger = t == Touch::Larger;
            let v_tl = view.clone();
            ptr_rows.push(
                page::row(
                    "Make the circle darker and larger",
                    "",
                    page::toggle("acc-touch-large", larger, false, p, move |next_on, _, cx| {
                        send_change(
                            &v_tl,
                            Change::Touch(if next_on { Touch::Larger } else { Touch::On }),
                            cx,
                        );
                    }),
                    p,
                )
                .into_any_element(),
            );
        }
    }

    // Text cursor
    let mut caret_rows: Vec<AnyElement> = Vec::new();
    if let Some(w) = s.caret_width {
        let range = a::CARET_RANGE;
        let v_car = view.clone();
        caret_rows.push(slider_row::show(
            "acc-caret-sl",
            80,
            "Text cursor thickness",
            fraction(w, range),
            &format!("{w} px"),
            p,
            move |f, _, cx| {
                let nw = value_at(f, range);
                if nw != w {
                    send_change(&v_car, Change::CaretWidth(nw), cx);
                }
            },
        ));
        caret_rows.push(
            page::row(
                "Preview",
                "",
                div()
                    .w(px(28.))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .child(div().w(px(w as f32)).h(px(22.)).bg(p.text)),
                p,
            )
            .into_any_element(),
        );
    }
    caret_rows.push(winlink::row(
        "acc-caret-ind",
        "Text cursor indicator",
        "A coloured marker on the text cursor.",
        "ms-settings:easeofaccess-cursor",
        host,
        p,
    ));

    // Narrator & Magnifier
    let nar_rows = vec![
        program_row(
            "acc-narrator",
            Program::Narrator,
            s.narrator,
            "Reads the screen aloud. Windows + Ctrl + Enter turns it on and off; so does Caps Lock + Esc while it runs.",
            p,
            view.clone(),
        ),
        winlink::row(
            "acc-nar-link",
            "Narrator's voice, verbosity and shortcuts",
            "",
            "ms-settings:easeofaccess-narrator",
            host,
            p,
        ),
        program_row(
            "acc-magnifier",
            Program::Magnifier,
            s.magnifier,
            "Zooms in on part of the screen. Windows + Plus turns it on, Windows + Esc turns it off.",
            p,
            view,
        ),
        winlink::row(
            "acc-mag-link",
            "Magnifier's zoom, views and shortcuts",
            "",
            "ms-settings:easeofaccess-magnifier",
            host,
            p,
        ),
    ];

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("Text and colour", text_colour_rows, p))
        .child(page::group("Visual effects", vis_rows, p))
        .child(page::group("Mouse pointer and touch", ptr_rows, p))
        .child(page::group("Text cursor", caret_rows, p))
        .child(page::group("Narrator and Magnifier", nar_rows, p))
}

fn hearing(s: &Access, host: bool, p: &Palette, view: Entity<SettingsView>) -> gpui::Div {
    let mut audio_rows = vec![winlink::row(
        "acc-mono",
        "Mono audio",
        on_off(s.look.mono_audio),
        "ms-settings:easeofaccess-audio",
        host,
        p,
    )];
    if s.sound_sentry.is_some() {
        let opts = Flash::ALL.map(|f| (f, f.label()));
        let flash = s.flash();
        let v_fl = view.clone();
        audio_rows.push(
            page::row(
                "Flash during audio notifications",
                "",
                page::segmented("acc-flash", flash, &opts, p, move |next, _, cx| {
                    send_change(&v_fl, Change::Flash(next), cx);
                }),
                p,
            )
            .into_any_element(),
        );
    }

    let mut cap_rows: Vec<AnyElement> = Vec::new();
    if s.has_live_captions {
        cap_rows.push(program_row(
            "acc-captions",
            Program::LiveCaptions,
            s.live_captions,
            "Captions of what any app plays. Windows + Ctrl + L turns them on.",
            p,
            view,
        ));
    }
    cap_rows.push(winlink::row(
        "acc-cap-style",
        "Caption style",
        "",
        "ms-settings:easeofaccess-closedcaptioning",
        host,
        p,
    ));

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("Audio", audio_rows, p))
        .child(page::group("Captions", cap_rows, p))
}

fn interaction(s: &Access, host: bool, p: &Palette, view: Entity<SettingsView>) -> gpui::Div {
    let mut kb_rows: Vec<AnyElement> = Vec::new();
    let aids = [
        (
            "sticky",
            Keys::Sticky,
            "Sticky keys",
            "Press Shift, Ctrl, Alt or Windows one at a time for a shortcut.",
            "Keyboard shortcut: press Shift five times",
        ),
        (
            "filter",
            Keys::Filter,
            "Filter keys",
            "Ignore brief or repeated keystrokes.",
            "Keyboard shortcut: hold the right Shift for eight seconds",
        ),
        (
            "toggle",
            Keys::Toggle,
            "Toggle keys",
            "Play a sound when Caps Lock, Num Lock or Scroll Lock is pressed.",
            "Keyboard shortcut: hold Num Lock for five seconds",
        ),
    ];
    for (tag, k, title, detail, shortcut) in aids {
        let Some(flags) = s.keys(k) else { continue };
        push_keys_rows(&mut kb_rows, tag, k, flags, title, detail, shortcut, p, view.clone());
    }
    if let Some(cues) = s.keyboard_cues {
        let v_c = view.clone();
        kb_rows.push(winlink::setting(
            "acc-kbcues",
            "Underline access keys",
            "Underline the letter that picks a menu item or button with Alt.",
            cues,
            None,
            p,
            move |on, _, cx| send_change(&v_c, Change::KeyboardCues(on), cx),
        ));
    }
    kb_rows.push(program_row(
        "acc-osk",
        Program::Keyboard,
        s.keyboard,
        "A keyboard on the screen, for a mouse, pen or touch.",
        p,
        view.clone(),
    ));
    kb_rows.push(winlink::row(
        "acc-kb-link",
        "More keyboard settings",
        "",
        "ms-settings:easeofaccess-keyboard",
        host,
        p,
    ));

    let mut mouse_rows: Vec<AnyElement> = Vec::new();
    if let Some(flags) = s.mouse_keys {
        push_keys_rows(
            &mut mouse_rows,
            "mousekeys",
            Keys::Mouse,
            flags,
            "Mouse keys",
            "Move the pointer with the number pad.",
            "Keyboard shortcut: Left Alt + Left Shift + Num Lock",
            p,
            view,
        );
    }
    mouse_rows.push(winlink::row(
        "acc-mouse-speed",
        "Mouse keys speed",
        "",
        "ms-settings:easeofaccess-mouse",
        host,
        p,
    ));

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("Keyboard", kb_rows, p))
        .child(page::group("Mouse", mouse_rows, p))
}

fn push_keys_rows(
    out: &mut Vec<AnyElement>,
    tag: &'static str,
    k: Keys,
    flags: u32,
    title: &str,
    detail: &str,
    shortcut: &str,
    p: &Palette,
    view: Entity<SettingsView>,
) {
    let v1 = view.clone();
    out.push(winlink::setting(
        gpui::SharedString::from(format!("acc-keys-on-{tag}")),
        title,
        detail,
        flags & a::ON != 0,
        None,
        p,
        move |on, _, cx| send_change(&v1, Change::KeysOn(k, on), cx),
    ));
    let hot = flags & a::HOTKEY != 0;
    out.push(
        page::row(
            shortcut,
            "",
            page::toggle(
                gpui::SharedString::from(format!("acc-keys-hot-{tag}")),
                hot,
                false,
                p,
                move |next_hot, _, cx| send_change(&view, Change::KeysHotkey(k, next_hot), cx),
            ),
            p,
        )
        .into_any_element(),
    );
}

fn program_row(
    id: &'static str,
    prog: Program,
    running: bool,
    detail: &str,
    p: &Palette,
    view: Entity<SettingsView>,
) -> AnyElement {
    let name = match prog {
        Program::Narrator => "Narrator",
        Program::Magnifier => "Magnifier",
        Program::Keyboard => "On-screen keyboard",
        Program::LiveCaptions => "Live captions",
    };
    let right = if running {
        div().text_size(px(12.5)).text_color(p.muted).child("Running").into_any_element()
    } else {
        page::action_button(
            id,
            &format!("Start {}", name.to_lowercase()),
            false,
            false,
            true,
            p,
            move |_, cx| send_start(&view, prog, cx),
        )
    };
    page::row(name, detail, right, p).into_any_element()
}

fn fraction(v: u32, (lo, hi): (u32, u32)) -> f32 {
    (v.clamp(lo, hi) - lo) as f32 / (hi - lo).max(1) as f32
}

fn value_at(f: f32, (lo, hi): (u32, u32)) -> u32 {
    lo + (f.clamp(0.0, 1.0) * (hi - lo) as f32).round() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_slider_round_trips() {
        for w in 1..=20 {
            assert_eq!(value_at(fraction(w, a::CARET_RANGE), a::CARET_RANGE), w);
        }
        assert_eq!(value_at(2.0, a::CARET_RANGE), 20);
    }
}
