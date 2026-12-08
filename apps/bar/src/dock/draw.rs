//! Painting the dock: the icons on its islands with their running marks, the divider, and the
//! name label above. It only reports what the pointer did; `Dock` decides what that means.
//!
//! Motion is short and only runs while something changes: icons slide to their new places and
//! the glass follows when apps come and go, a new icon fades in, and hover and press ease in and
//! out. Each is a window animation (`Ui::animate_value`), which asks for frames only until it is
//! done, so a still dock draws nothing.

use super::items::{Item, Section};
use super::metrics::{self, Metrics};
use crate::geom::{pos2, vec2, Pos2, Rect, Vec2};
use crate::ui::paint::{faded, image_px, lerp, mix, opaque, theme, with_alpha, TRANSPARENT};
use crate::ui::widgets::contrast_outline;
use crate::ui::{id, Font, Sense, Ui};
use gpui::{Image, Rgba};
use shellman_core::taskbar_list::Progress;
use shellman_gpui::access::Role;
use shellman_gpui::icons::GpuiIcons;
use shellman_ui::theme::glyph;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

/// How long icons and the glass take to move, and a new icon to fade in.
pub const MOVE: f32 = 0.16;
/// How long hover and press take to ease in or out.
const EASE: f32 = 0.12;
/// Icons whose longest side is under this many pixels are old small ones (see `paint_icon`).
const SMALL_PX: f32 = 48.0;

/// What the pointer did over the icons this frame; each is an index into the items.
#[derive(Default)]
pub struct Events {
    pub clicked: Option<usize>,
    pub middle: Option<usize>,
    pub menu: Option<usize>,
    /// Scrolled over an icon: its index and the wheel's vertical delta.
    pub scrolled: Option<(usize, f32)>,
    /// The icon under the pointer, and its centre in points from the window's left.
    pub hovered: Option<(usize, f32)>,
    /// The name label, where it was drawn this frame (it fades out after the pointer leaves).
    pub label: Option<Rect>,
    /// The primary button went down on an icon: its index, where, and how far that is from the
    /// icon's left edge.
    pub pressed: Option<(usize, Pos2, f32)>,
}

/// An icon in hand: it follows the pointer along the dock, over its own place.
pub struct Lifted {
    pub app_id: String,
    /// Its left edge, in the window's points.
    pub left: f32,
}

pub struct Scene<'a> {
    pub items: &'a [Item],
    pub front: Option<isize>,
    pub metrics: Metrics,
    /// Each icon's left edge from the glass's left, and the glass's width (not animated).
    pub xs: &'a [f32],
    pub width: f32,
    /// The apps island, in the window's points, as it is drawn this frame.
    pub glass: Rect,
    /// The bin's island, which follows the apps island's right edge.
    pub bin: Option<Rect>,
    /// Keeps this dock window's animations apart from the other monitors'.
    pub salt: &'a str,
    /// The glass's tint, which the marks are drawn from.
    pub tint: Rgba,
    /// The icon being dragged in this dock window, if any. While one is, nothing else reacts to
    /// the pointer (no hover, click or scroll).
    pub lifted: Option<Lifted>,
    /// Files dragged in from another app, over this dock window.
    pub dropping: Option<DropMark>,
    /// What each item's app told the taskbar (badge, progress, attention), by item.
    pub status: &'a [super::status::Shown],
}

/// Where files dragged over the dock would go: an icon (by id), or a boundary between pins (its
/// x in the window's points); `ok` when a drop or a rest there does something.
pub struct DropMark {
    pub key: Option<String>,
    pub gap: Option<f32>,
    pub ok: bool,
}

/// The palette of the dock's marks: the glass's own tint moved towards the text colour, so they
/// show whatever the accent (black included), in light and dark.
///
/// They are nearly opaque on purpose. Windows blends a window over its glass in linear light
/// (measured: a 1 px white line at 16% alpha came out as a 40% grey), so a faint translucent
/// white turns out far brighter than drawn; a solid colour comes out as drawn.
struct Ink {
    text: Rgba,
    /// Behind a hovered icon, and a pressed one.
    hover: Rgba,
    press: Rgba,
    /// A running app's dot, the front app's pill, and the dividers.
    dot: Rgba,
    front: Rgba,
    divider: Rgba,
    /// Behind an old small icon, or one still loading.
    plate: Rgba,
    /// An icon files are dragged over: the glass tinted with the accent, and an accent ring.
    drop_fill: Rgba,
    drop_ring: Rgba,
}

fn ink(tint: Rgba) -> Ink {
    let t = theme();
    if t.high_contrast {
        // Windows' own colours: marks in the text colour, no hover or press wash (hovered icons
        // are outlined instead), a drop target ringed in highlight.
        return Ink {
            text: t.text,
            hover: TRANSPARENT,
            press: TRANSPARENT,
            dot: t.text,
            front: t.text,
            divider: t.text,
            plate: t.bg,
            drop_fill: t.bg,
            drop_ring: t.accent,
        };
    }
    let base = opaque(tint);
    let toward = |k: f32, alpha: u8| with_alpha(mix(base, t.text, k), alpha);
    Ink {
        text: t.text,
        hover: toward(0.11, 190),
        press: toward(0.18, 210),
        dot: toward(0.55, 255),
        front: toward(0.92, 255),
        divider: toward(0.22, 255),
        plate: toward(0.07, 200),
        drop_fill: with_alpha(mix(base, t.accent, 0.35), 220),
        drop_ring: t.accent,
    }
}

pub fn paint(ui: &mut Ui, scene: &Scene, icons: &mut GpuiIcons) -> Events {
    let m = scene.metrics;
    let ink = ink(scene.tint);
    let t = theme();
    let mut events = Events::default();
    let glass = scene.glass;
    // Icons that were not there last frame: they start in their place, faded out.
    let shown_id = id(("dock shown", scene.salt));
    let before: Vec<String> = ui.temp(shown_id).unwrap_or_default();
    let fresh: Vec<bool> = scene.items.iter().map(|i| !before.contains(&i.app_id)).collect();
    ui.set_temp(shown_id, scene.items.iter().map(|i| i.app_id.clone()).collect::<Vec<_>>());
    // Each icon's left edge, eased towards its place, from the glass's centre: when an app comes
    // or goes the others slide over while the glass grows or shrinks around them.
    let lefts: Vec<f32> = scene
        .items
        .iter()
        .zip(scene.xs)
        .zip(&fresh)
        .map(|((item, &x), &fresh)| {
            // The bin rides on its own island, which already moves with the apps island.
            if let Some(bin) = scene.bin.filter(|_| item.section == Section::Bin) {
                return bin.left() + x;
            }
            let key = id(("dock x", scene.salt, &item.app_id));
            let target = x - scene.width / 2.0;
            if fresh {
                // An app that comes back must not slide in from where it was before.
                ui.animate_value(key, target, 0.0);
            }
            glass.center().x + ui.animate_value(key, target, MOVE)
        })
        .collect();
    let top = glass.bottom() - m.pad - m.icon;
    let plate_r = m.icon * 0.22 + 5.0;
    for (i, item) in scene.items.iter().enumerate() {
        if metrics::divider_before(scene.items, i) {
            let x = (lefts[i - 1] + m.icon + lefts[i]) / 2.0;
            let half = m.icon * 0.28;
            let mid = top + m.icon / 2.0;
            ui.segment(pos2(x, mid - half), pos2(x, mid + half), 1.0, ink.divider);
        }
        let icon = Rect::from_min_size(pos2(lefts[i], top), Vec2::splat(m.icon));
        // The cell takes the clicks: the icon and half the space to each side, the glass's full
        // height, so sliding along the dock never falls between two icons.
        let cell = Rect::from_x_y_ranges(icon.x_range().expand(4.0), glass.y_range());
        let resp = ui.interact(cell, ("dock icon", scene.salt, &item.app_id), Sense::Click);
        let front_app = scene.front.is_some_and(|f| item.windows.contains(&f));
        ui.speak_selected(&resp, Role::Button, front_app, || {
            let st = scene.status.get(i);
            spoken(&item.name(), item.section, item.windows.len(), st.is_some_and(|s| s.attention.is_some()), st.and_then(|s| s.progress))
        });
        let appear = appear(ui, resp.with("appear"), fresh[i]);
        // In hand: the icon rides the pointer; its place stays as a faint plate. Let go (or
        // cancelled), it eases back from where it was. Both ride one offset from its place.
        let in_hand = scene.lifted.as_ref().filter(|l| l.app_id == item.app_id);
        let carried = match in_hand {
            Some(l) => ui.animate_value(resp.with("lift"), l.left - icon.left(), 0.0),
            None => ui.animate_value(resp.with("lift"), 0.0, MOVE),
        };
        let calm = scene.lifted.is_none();
        let hover = ui.animate_bool(resp.with("hover"), resp.hovered() && calm, EASE);
        let press = ui.animate_bool(resp.with("press"), resp.is_pointer_button_down_on() && calm, EASE * 0.6);
        if hover > 0.0 {
            let fill = faded(lerp(ink.hover, ink.press, press), hover);
            ui.fill(icon.expand(5.0), plate_r, fill);
        }
        // Files dragged over it: an accent plate and ring when the drop does something, the
        // plain hover plate when it does not.
        let aimed = scene.dropping.as_ref().filter(|d| d.key.as_deref() == Some(item.app_id.as_str()));
        let aimed_t = ui.animate_bool(resp.with("drop"), aimed.is_some(), EASE);
        if aimed_t > 0.0 {
            let ok = aimed.is_none_or(|d| d.ok);
            let (fill, ring) = if ok { (ink.drop_fill, ink.drop_ring) } else { (ink.hover, ink.hover) };
            ui.fill_stroke(icon.expand(5.0), plate_r, faded(fill, aimed_t), 2.0, faded(ring, aimed_t));
        }
        contrast_outline(ui, icon.expand(5.0), plate_r, resp.hovered() && calm);
        let lifted = carried.abs() > 0.5;
        if in_hand.is_some() {
            ui.fill(icon, m.icon * 0.22, ink.plate);
        }
        // Pressed, the icon sinks a little; new, it grows in from 80%; carried, it is a touch
        // larger with a soft shadow, above its neighbours.
        let k = (1.0 - 0.06 * press) * (0.8 + 0.2 * appear) * if lifted { 1.06 } else { 1.0 };
        let at = icon.translate(vec2(carried, 0.0));
        let shown = Rect::from_center_size(at.center(), icon.size() * k);
        let st = scene.status.get(i);
        let attention = st.and_then(|s| s.attention);
        let mut draw = |ui: &mut Ui| {
            if lifted {
                ui.shadow(shown, m.icon * 0.22, 3.0, 12.0, with_alpha(Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }, 70));
            }
            if let Some(since) = attention {
                // A call for attention: the icon glows amber a couple of times, gently.
                let (pulse, _) = super::status::attention(ui.now().saturating_duration_since(since));
                if pulse > 0.0 {
                    ui.fill(icon.expand(5.0), plate_r, with_alpha(t.warn, (120.0 * pulse) as u8));
                }
            }
            paint_icon(ui, item, shown, appear, ink.plate, icons);
            let mark_at = pos2(at.center().x, glass.bottom() - m.pad / 2.0);
            if attention.is_some() {
                // Then a steady amber dot, until the app is brought forward.
                ui.circle(mark_at, 2.5, faded(t.warn, appear));
            } else {
                paint_mark(ui, item, scene.front, mark_at, &ink, appear);
            }
            if let Some(st) = st {
                paint_status(ui, st, shown, &ink);
            }
        };
        if lifted {
            ui.on_top(|ui| draw(ui));
        } else {
            draw(ui);
        }

        if resp.pressed() {
            if let Some(p) = ui.pointer() {
                events.pressed = Some((i, p, p.x - icon.left()));
            }
        }
        if !calm {
            continue;
        }
        if resp.hovered() {
            events.hovered = Some((i, icon.center().x));
            let delta = ui.scroll_delta();
            if delta != 0.0 {
                events.scrolled = Some((i, delta));
            }
        }
        if resp.clicked() {
            events.clicked = Some(i);
        }
        if resp.middle_clicked() {
            events.middle = Some(i);
        }
        if resp.secondary_clicked() {
            events.menu = Some(i);
        }
    }
    // A boundary between pins that a dropped folder or program would be pinned at.
    if let Some(x) = scene.dropping.as_ref().and_then(|d| d.gap) {
        let bar = Rect::from_center_size(pos2(x, top + m.icon / 2.0), vec2(4.0, m.icon + 6.0));
        ui.fill(bar, 2.0, ink.drop_ring);
    }
    // An icon without windows names itself; one with windows shows their previews instead.
    let named = events.hovered.filter(|&(i, _)| scene.items[i].windows.is_empty());
    events.label = paint_label(ui, scene, named.map(|(i, x)| (scene.items[i].name(), x)), &ink);
    events
}

/// What a screen reader reads for a dock icon: the app's name, then whether it is pinned and
/// how many windows it has, then what it asked for (attention, progress).
pub fn spoken(name: &str, section: Section, windows: usize, attention: bool, progress: Option<(Progress, f32)>) -> String {
    let mut s = name.to_owned();
    if section == Section::Pinned {
        s.push_str(", pinned");
    }
    match windows {
        0 => {}
        1 => s.push_str(", 1 window"),
        n => s.push_str(&format!(", {n} windows")),
    }
    if attention {
        s.push_str(", needs attention");
    }
    match progress {
        Some((Progress::Normal, k)) => s.push_str(&format!(", {:.0}% done", (k * 100.0).clamp(0.0, 100.0))),
        Some((Progress::Paused, k)) => s.push_str(&format!(", paused at {:.0}%", (k * 100.0).clamp(0.0, 100.0))),
        Some((Progress::Error, _)) => s.push_str(", stopped with an error"),
        Some((Progress::Indeterminate, _)) => s.push_str(", working"),
        Some((Progress::None, _)) | None => {}
    }
    s
}

/// 0 for an icon that was not there last frame, easing to 1: new icons fade in.
fn appear(ui: &mut Ui, key: u64, fresh: bool) -> f32 {
    if fresh {
        ui.animate_value(key, 0.0, 0.0);
    }
    ui.animate_value(key, 1.0, MOVE)
}

/// The accent shellman's own icons are drawn in.
pub(super) fn accent() -> [u8; 3] {
    let c = shellman_ui::theme::colors().accent;
    [c.r(), c.g(), c.b()]
}

/// The image for an item shown `px` device pixels across: the icon pack's tile where it has one
/// (shellman's own apps and the Recycle Bin included), else shellman's own icons (the Launcher and
/// Files) in the accent, drawn at that size, and everything else from the shell (cropped to what
/// it draws, up to 256 px).
pub(super) fn image(item: &Item, icons: &mut GpuiIcons, px: f32) -> Option<Arc<Image>> {
    if item.section == Section::Launcher {
        return icons.get_exe_px(Path::new("shellman-launcher.exe"), true, accent(), px);
    }
    if item.section == Section::Bin {
        let name = if super::bin::looks_full() { "user-trash-full" } else { "user-trash" };
        if let Some(image) = shellman_core::icon_pack::resolve_named(name) {
            return icons.get(&image, true);
        }
    }
    // The pack's tile for the app itself before the icon the pin saved, which can be a file no
    // pack names (Chrome's per-profile picture). shellman's own apps keep their own icons.
    if item.exe.as_deref().and_then(shellman_gpui::icons::kind_for_exe).is_none() {
        let name = item.pin.name.as_deref().unwrap_or("");
        if let Some(tile) = icons.pack_tile(item.exe.as_deref(), &item.app_id, name, true) {
            return Some(tile);
        }
    }
    let path = item.icon_source()?;
    icons.get_exe_px(&path, true, accent(), px)
}

/// The item's icon filling `rect`, at `alpha`. The shell's images come cropped to what they
/// draw: a real big icon fills the box; an old small one is drawn at a whole-number scale on a
/// faint plate, as the launcher does, rather than blown up and blurred.
fn paint_icon(ui: &mut Ui, item: &Item, rect: Rect, alpha: f32, plate: Rgba, icons: &mut GpuiIcons) {
    let ppp = ui.scale();
    let plate = |ui: &mut Ui| ui.fill(rect, rect.width() * 0.22, faded(plate, alpha));
    let found = image(item, icons, rect.width() * ppp).and_then(|img| image_px(&img).map(|(w, h)| (img, vec2(w as f32, h as f32))));
    let Some((img, px)) = found else {
        plate(ui);
        let muted = faded(theme().muted, alpha);
        ui.glyph(rect.center(), glyph::APP, rect.width() * 0.4, muted);
        return;
    };
    let longest = px.max_elem().max(1.0);
    let shown = if longest < SMALL_PX {
        plate(ui);
        let k = (rect.width() * 0.62 * ppp / longest).floor().max(1.0);
        px * (k / ppp)
    } else {
        px * (rect.width() / longest)
    };
    ui.image_faded(Rect::from_center_size(rect.center(), shown), img, 0.0, alpha);
}

/// Seconds since the dock first drew a sweep, for its phase.
fn seconds() -> f32 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f32()
}

/// An app's badge and progress on its icon (`icon`, as drawn this frame). The badge's glass is
/// an island of the dock window's own (see `Dock::frame`); its picture is drawn on it here.
fn paint_status(ui: &mut Ui, st: &super::status::Shown, icon: Rect, ink: &Ink) {
    use super::status::{bar_of, badge_rect, sweep, Bar, BADGE, SWEEP_W};
    let t = theme();
    if let Some((state, done)) = st.progress {
        if let Some(bar) = bar_of(state) {
            let color = match bar {
                Bar::Accent => t.accent,
                Bar::Amber => t.warn,
                Bar::Red => t.danger,
            };
            let track = Rect::from_center_size(pos2(icon.center().x, icon.bottom() + 2.0), vec2(icon.width() * 0.72, 3.0));
            ui.fill(track, 1.5, ink.divider);
            let (from, len) = if state == Progress::Indeterminate {
                // Still in the middle on the docks of other monitors.
                let at = if st.sweeping { sweep(seconds()) } else { (1.0 - SWEEP_W) / 2.0 };
                (at, SWEEP_W)
            } else {
                (0.0, done.clamp(0.0, 1.0))
            };
            if len > 0.0 {
                let left = track.left() + track.width() * from;
                let fill = Rect::from_min_size(pos2(left, track.top()), vec2((track.width() * len).max(3.0), track.height()));
                ui.fill(fill, 1.5, color);
            }
        }
    }
    if let Some(img) = &st.badge {
        let disc = badge_rect(icon.left(), icon.top(), icon.width());
        // A thin rim so the badge reads on any icon; the glass itself is under the window.
        ui.circle_stroke(disc.center(), BADGE / 2.0 - 0.5, 1.0, ink.divider);
        let inner = Rect::from_center_size(disc.center(), vec2(BADGE - 6.0, BADGE - 6.0));
        ui.image(inner, img.clone(), 0.0);
    }
}

/// A running app's mark under its icon: a soft dot, and a wider, brighter pill for the app in
/// front. Pins that are not running have none.
fn paint_mark(ui: &mut Ui, item: &Item, front: Option<isize>, at: Pos2, ink: &Ink, alpha: f32) {
    if item.windows.is_empty() {
        return;
    }
    if front.is_some_and(|f| item.windows.contains(&f)) {
        let pill = Rect::from_center_size(at, vec2(12.0, 4.0));
        ui.fill(pill, 2.0, faded(ink.front, alpha));
    } else {
        ui.circle(at, 2.0, faded(ink.dot, alpha));
    }
}

/// The name label above the hovered icon, `named` being its text and the icon's centre. It eases
/// in and out; while it fades out it keeps its last text and place. Returns where it was drawn.
fn paint_label(ui: &mut Ui, scene: &Scene, named: Option<(String, f32)>, ink: &Ink) -> Option<Rect> {
    let key = id(("dock label", scene.salt));
    if let Some(named) = &named {
        ui.set_temp(key, named.clone());
    }
    let shown = ui.animate_bool(key, named.is_some(), EASE);
    if shown <= 0.0 {
        return None;
    }
    let (text, center) = ui.temp::<(String, f32)>(key)?;
    let galley = ui.layout(text, Font::new(13.0));
    let window_w = ui.max_rect().width();
    let rect = metrics::label_rect(center, galley.size.x, scene.glass.top(), window_w);
    // Rises a couple of points as it appears.
    let rect = rect.translate(vec2(0.0, 3.0 * (1.0 - shown)));
    // Glasshouse's pill tooltip: popover surface inside a hairline, with a soft shadow.
    let t = theme();
    let radius = rect.height() / 2.0;
    if !t.high_contrast {
        ui.shadow(rect, radius, 1.0, 6.0, faded(t.shadow, shown));
    }
    ui.fill_stroke(rect, radius, faded(t.popup, shown), 1.0, faded(t.border, shown));
    let at = rect.center() - galley.size / 2.0;
    ui.galley(at, &galley, faded(ink.text, shown));
    Some(rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dock_icon_reads_its_app_windows_and_state() {
        assert_eq!(spoken("Files", Section::Files, 0, false, None), "Files");
        assert_eq!(spoken("Notes", Section::Pinned, 2, false, None), "Notes, pinned, 2 windows");
        assert_eq!(spoken("Mail", Section::Running, 1, true, None), "Mail, 1 window, needs attention");
        assert_eq!(spoken("Copy", Section::Running, 1, false, Some((Progress::Normal, 0.427))), "Copy, 1 window, 43% done");
        assert_eq!(spoken("Copy", Section::Running, 1, false, Some((Progress::Error, 0.4))), "Copy, 1 window, stopped with an error");
    }
}
