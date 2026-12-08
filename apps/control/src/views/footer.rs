//! The bottom of the panel: the battery, when the machine has one, and a row of round buttons
//! (Settings, Lock, Sleep, Power). Power opens Restart / Shut down / Sign out inline, each asking
//! for a second click.

use super::kit::{self, small_font, GAP};
use crate::power_menu::{self, PowerMenu, CHOICES};
use egui::{Align2, CornerRadius, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use shellman_core::system::power::Action;
use shellman_core::system::status::Battery;
use shellman_ui::chips::soft_colors;
use shellman_ui::glass::islands::shows_as;
use shellman_ui::theme::{colors, glyph, icon_font, with_alpha};
use std::time::Instant;

const UTILITY_BTN: f32 = 34.0;
const UTILITY_GAP: f32 = 8.0;
const CHOICE_HEIGHT: f32 = 32.0;

/// What a footer click asks for.
pub enum Asked {
    Settings,
    Power(Action),
}

/// Compact top utility bar (Glasshouse Quick Settings): `[Settings] [Battery%] ... [Lock] [Sleep] [Power]`,
/// with inline power confirmation pills expanding underneath when Power is toggled.
pub fn header_row(ui: &mut Ui, battery: Option<Battery>, menu: &mut PowerMenu, restart_pending: bool) -> Option<Asked> {
    let mut asked = None;
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, UTILITY_BTN), Sense::hover());

    // Left: Settings round button.
    let settings_r = Rect::from_min_size(row.min, Vec2::splat(UTILITY_BTN));
    if ui.put(settings_r, |ui: &mut Ui| kit::round_button(ui, glyph::SETTINGS, UTILITY_BTN, false, "shellman Settings")).clicked() {
        asked = Some(Asked::Settings);
    }

    // Optional battery pill badge beside Settings.
    if let Some(b) = battery {
        let c = colors();
        let label = format!("{}%", b.percent);
        let font = small_font();
        let galley = ui.painter().layout_no_wrap(label, font, c.text);
        let pill_h = 28.0;
        let pill_w = (12.0 + 14.0 + 5.0 + galley.size().x + 12.0).max(56.0);
        let pill = Rect::from_center_size(Pos2::new(settings_r.right() + 8.0 + pill_w / 2.0, row.center().y), Vec2::new(pill_w, pill_h));
        let (_, _, line) = soft_colors(c.light);
        ui.painter().rect(pill, CornerRadius::same((pill_h / 2.0) as u8), kit::field(false), line, egui::StrokeKind::Inside);
        let g = if b.charging { glyph::CHARGING } else { glyph::BATTERY };
        let g_color = if b.charging && !c.high_contrast { c.accent_text } else { c.text };
        ui.painter().text(Pos2::new(pill.left() + 14.0, pill.center().y), Align2::CENTER_CENTER, g, icon_font(13.0), g_color);
        ui.painter().galley(Pos2::new(pill.left() + 26.0, pill.center().y - galley.size().y / 2.0), galley, c.text);
        let resp = ui.interact(pill, egui::Id::new("battery"), Sense::hover());
        shellman_ui::theme::speak(&resp, egui::WidgetType::Label, || format!("Battery, {}%{}", b.percent, if b.charging { ", charging" } else { "" }));
    }

    // Right: Lock, Sleep, Power buttons.
    let right_buttons: [(char, &str, Option<Asked>); 3] = [
        (glyph::LOCK, "Lock", Some(Asked::Power(Action::Lock))),
        (glyph::MOON, "Sleep", Some(Asked::Power(Action::Sleep))),
        (glyph::POWER, "Restart, shut down or sign out", None),
    ];
    for (idx, (g, tip, what)) in right_buttons.into_iter().enumerate() {
        let from_right = (2 - idx) as f32 * (UTILITY_BTN + UTILITY_GAP) + UTILITY_BTN;
        let r = Rect::from_min_size(Pos2::new(row.right() - from_right, row.top()), Vec2::splat(UTILITY_BTN));
        let power = what.is_none();
        let resp = ui.put(r, |ui: &mut Ui| kit::round_button(ui, g, UTILITY_BTN, power && menu.is_open(), tip));
        if resp.clicked() {
            match what {
                Some(a) => asked = Some(a),
                None => menu.toggle(),
            }
        }
    }

    if menu.is_open() {
        ui.add_space(GAP - ui.spacing().item_spacing.y);
        if let Some(action) = choices(ui, menu, restart_pending) {
            asked = Some(Asked::Power(action));
        }
    }
    asked
}

/// Restart, Shut down, Sign out, side by side, with "Update and restart" on a row of its own above
/// them while updates wait for a restart. Returns a confirmed choice.
fn choices(ui: &mut Ui, menu: &mut PowerMenu, restart_pending: bool) -> Option<Action> {
    let now = Instant::now();
    menu.expire(now);
    if let Some(deadline) = menu.deadline() {
        // One wake-up to disarm on time; no repeating timer.
        ui.ctx().request_repaint_after(deadline.saturating_duration_since(now));
    }
    let width = ui.available_width();
    let mut confirmed = None;
    if let Some(action) = power_menu::extra_choice(restart_pending) {
        let (row, _) = ui.allocate_exact_size(Vec2::new(width, CHOICE_HEIGHT), Sense::hover());
        confirmed = choice(ui, menu, action, row, 0, now);
        ui.add_space(GAP - ui.spacing().item_spacing.y);
    }
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, CHOICE_HEIGHT), Sense::hover());
    let w = (width - GAP * 2.0) / 3.0;
    for (i, action) in CHOICES.into_iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(row.left() + i as f32 * (w + GAP), row.top()), Vec2::new(w, CHOICE_HEIGHT));
        confirmed = choice(ui, menu, action, r, i + 1, now).or(confirmed);
    }
    confirmed
}

/// One pill in `r`; a click is `PowerMenu::press`, which says whether it confirms.
fn choice(ui: &mut Ui, menu: &mut PowerMenu, action: Action, r: Rect, slot: usize, now: Instant) -> Option<Action> {
    let c = colors();
    let resp = ui.interact(r, egui::Id::new(("power", slot)), Sense::click());
    let armed = menu.armed() == Some(action);
    // The label says what a click does now ("Click again to restart" once armed).
    shellman_ui::theme::speak(&resp, egui::WidgetType::Button, || power_menu::label(action, armed).to_string());
    let radius = CHOICE_HEIGHT / 2.0;
    shellman_ui::theme::focus_ring(ui, &resp, r, radius);
    // Armed, it is Glasshouse's destructive action: red text on a faint red wash inside a
    // hairline. High contrast: highlight under highlight text (`danger` is highlight there).
    let (_, _, line) = soft_colors(c.light);
    let (fill, fg, stroke) = match (armed, resp.hovered()) {
        (true, _) if c.high_contrast => (c.danger, c.on_accent, Stroke::NONE),
        (true, _) => (shows_as(with_alpha(c.danger_text, 46)), c.danger_text, line),
        (false, hovered) => (kit::field(hovered), c.text, Stroke::NONE),
    };
    ui.painter().rect(r, CornerRadius::same(radius as u8), fill, stroke, egui::StrokeKind::Inside);
    if !armed {
        shellman_ui::theme::contrast_outline(ui, r, radius, true, false);
        if c.high_contrast && !resp.hovered() {
            ui.painter().rect_stroke(r, radius, egui::Stroke::new(1.0_f32, c.text), egui::StrokeKind::Inside);
        }
    }
    ui.painter().text(r.center(), Align2::CENTER_CENTER, power_menu::label(action, armed), small_font(), fg);
    if resp.clicked() {
        return menu.press(action, now);
    }
    None
}
