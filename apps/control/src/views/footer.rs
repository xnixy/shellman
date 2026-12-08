//! The top row of the panel: Settings and the battery, when the machine has one, at the left;
//! Lock, Sleep and Power at the right. Power opens Restart / Shut down / Sign out inline under
//! the row, each asking for a second click (`power_menu`).

use super::kit::{self, alpha, at, glyph_at, line, Target, Ui, CONTROL_RADIUS, GAP, R, SMALL};
use crate::app::Control;
use crate::power_menu::{self, PowerMenu, CHOICES};
use gpui::{div, px, Context, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled};
use shellman_core::system::power::Action;
use shellman_core::system::status::Battery;
use shellman_gpui::access::Role;
use shellman_ui::theme::glyph;

const UTILITY_BTN: f32 = 34.0;
const UTILITY_GAP: f32 = 8.0;
const CHOICE_HEIGHT: f32 = 32.0;
const BADGE_H: f32 = 28.0;

/// The width of the battery badge, for a percentage `text_w` points wide.
pub fn badge_width(text_w: f32) -> f32 {
    (12.0 + 14.0 + 5.0 + text_w + 12.0).max(56.0)
}

/// `[Settings] [Battery %] ... [Lock] [Sleep] [Power]`, and the power choices under it while
/// they are open. `battery` comes with its percentage's width in points.
pub fn header_row(ui: &mut Ui, cx: &mut Context<Control>, battery: Option<(Battery, f32)>, menu: &PowerMenu, restart_pending: bool) {
    let p = ui.p;
    let row = ui.alloc(UTILITY_BTN);

    let settings = R::new(row.x, row.y, UTILITY_BTN, UTILITY_BTN);
    kit::round_button(ui, cx, Target::Settings, settings, glyph::SETTINGS, false, "shellman Settings");

    // The battery: a pill badge beside Settings.
    if let Some((b, text_w)) = battery {
        let w = badge_width(text_w);
        let pill = R::centered(settings.right() + 8.0 + w / 2.0, row.cy(), w, BADGE_H);
        let g = if b.charging { glyph::CHARGING } else { glyph::BATTERY };
        let g_color = if b.charging && !p.high_contrast { p.accent_text } else { p.text };
        ui.add(at(pill).rounded(px(BADGE_H / 2.0)).bg(kit::field(&p, false)).border_1().border_color(line(&p)));
        ui.add(glyph_at(R::centered(pill.x + 14.0, pill.cy(), 16.0, 16.0), g, 13.0, g_color));
        let label = R::new(pill.x + 26.0, pill.y, (pill.w - 26.0).max(1.0), pill.h);
        ui.add(kit::text(label, format!("{}%", b.percent), SMALL, p.text));
        ui.speak_label("battery", pill, || format!("Battery, {}%{}", b.percent, if b.charging { ", charging" } else { "" }));
    }

    let right: [(Target, char, &'static str); 3] = [
        (Target::Lock, glyph::LOCK, "Lock"),
        (Target::Sleep, glyph::MOON, "Sleep"),
        (Target::Power, glyph::POWER, "Restart, shut down or sign out"),
    ];
    for (idx, (t, g, tip)) in right.into_iter().enumerate() {
        let from_right = (2 - idx) as f32 * (UTILITY_BTN + UTILITY_GAP) + UTILITY_BTN;
        let r = R::new(row.right() - from_right, row.y, UTILITY_BTN, UTILITY_BTN);
        kit::round_button(ui, cx, t, r, g, t == Target::Power && menu.is_open(), tip);
    }

    if menu.is_open() {
        ui.space(GAP - ui.spacing);
        choices(ui, cx, menu, restart_pending);
    }
}

/// Restart, Shut down, Sign out, side by side, with "Update and restart" on a row of its own above
/// them while updates wait for a restart.
fn choices(ui: &mut Ui, cx: &mut Context<Control>, menu: &PowerMenu, restart_pending: bool) {
    if let Some(action) = power_menu::extra_choice(restart_pending) {
        let row = ui.alloc(CHOICE_HEIGHT);
        choice(ui, cx, menu, action, row);
        ui.space(GAP - ui.spacing);
    }
    let row = ui.alloc(CHOICE_HEIGHT);
    let w = (row.w - GAP * 2.0) / 3.0;
    for (i, action) in CHOICES.into_iter().enumerate() {
        let r = R::new(row.x + i as f32 * (w + GAP), row.y, w, CHOICE_HEIGHT);
        choice(ui, cx, menu, action, r);
    }
}

/// One choice in `r`; a click is `PowerMenu::press`, which says whether it confirms.
fn choice(ui: &mut Ui, cx: &mut Context<Control>, menu: &PowerMenu, action: Action, r: R) {
    let p = ui.p;
    let t = Target::Choice(action);
    let armed = menu.armed() == Some(action);
    let label = power_menu::label(action, armed);
    let mut el = at(r)
        .id(("power", t.id() as usize))
        .rounded(px(CONTROL_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(SMALL))
        .on_click(kit::click(cx, t))
        .child(div().truncate().child(label));
    // Armed, it is Glasshouse's destructive action: red text on a faint red wash inside a
    // hairline. High contrast: highlight under highlight text (`danger` is highlight there).
    el = match (armed, p.high_contrast) {
        (true, true) => el.bg(p.danger).text_color(p.on_accent),
        (true, false) => el.bg(alpha(p.danger_text, 46)).text_color(p.danger_text).border_1().border_color(line(&p)),
        (false, true) => el.bg(p.bg).text_color(p.text).border_1().border_color(p.text),
        (false, false) => {
            let hover = kit::field(&p, true);
            el.bg(kit::field(&p, false)).text_color(p.text).hover(move |s| s.bg(hover))
        }
    };
    ui.add(el);
    ui.focusable(t, r, CONTROL_RADIUS);
    // The label says what a click does now ("Restart now" once armed).
    ui.speak(t, r, Role::Button, || label.to_owned(), |i| i);
}
