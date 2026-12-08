//! Sound: the output volume (its glyph mutes), the outputs with the default one checked (a
//! click makes another the default), and the microphone's mute. What a click does is the
//! panel's (`Control::click`), which calls back here.

use super::kit::{self, at, glyph_at, text, Target, Ui, CARD_RADIUS, CHIP, LABEL, LABEL_H, R, ROW_RADIUS, SMALL, SMALL_H};
use crate::app::Control;
use gpui::{px, Context, InteractiveElement, StatefulInteractiveElement, Styled};
use shellman_core::system::audio::{Output, Sound, Volume};
use shellman_core::system::audio_watch::SoundWatch;
use shellman_gpui::access::Role;
use shellman_ui::theme::glyph;

const ROW: f32 = 28.0;

/// The last known sound state, kept while the panel is hidden, and a drag in progress.
#[derive(Default)]
pub struct SoundView {
    pub sound: Sound,
    /// The level being dragged to; readings do not move the slider meanwhile.
    dragging: Option<f32>,
    /// Whether every output is listed, or only the default one.
    expanded: bool,
}

impl SoundView {
    /// Back to listing only the default output (on hiding).
    pub fn collapse(&mut self) {
        self.expanded = false;
    }

    /// Open the list of outputs (`--gpui-preview`).
    pub fn expand(&mut self) {
        self.expanded = true;
    }

    pub fn take(&mut self, watch: &SoundWatch) {
        if let Some(sound) = watch.take() {
            self.sound = sound;
        }
    }

    /// The level the slider shows: the one being dragged to, else none while muted.
    pub fn shown(&self) -> f32 {
        match (self.dragging, self.sound.volume) {
            (Some(level), _) => level,
            (None, Some(v)) if !v.muted => v.level,
            _ => 0.0,
        }
    }

    /// The slider moved to `level`.
    pub fn slide(&mut self, level: f32, watch: Option<&SoundWatch>) {
        let Some(volume) = self.sound.volume else {
            return;
        };
        if self.dragging != Some(level) {
            self.dragging = Some(level);
            if let Some(w) = watch {
                if volume.muted {
                    w.set_muted(false);
                }
                w.set_volume(level);
            }
        }
    }

    /// The slider was let go. True when it had been moved.
    pub fn release(&mut self) -> bool {
        let Some(level) = self.dragging.take() else {
            return false;
        };
        // Shown until the next reading, which follows the write.
        self.sound.volume = Some(Volume { level, muted: false });
        true
    }

    /// The glyph before the slider: mute, or unmute.
    pub fn toggle_mute(&mut self, watch: Option<&SoundWatch>) {
        let Some(v) = self.sound.volume.as_mut() else {
            return;
        };
        if let Some(w) = watch {
            w.set_muted(!v.muted);
        }
        v.muted = !v.muted;
    }

    /// The outputs as listed: folded, only the default one; unfolded, every one, the default
    /// first.
    fn listed(&self) -> Vec<&Output> {
        let default = self.sound.default_output.as_deref();
        let mut shown: Vec<_> = self.sound.outputs.iter().filter(|o| self.expanded || default == Some(o.id.as_str())).collect();
        shown.sort_by_key(|o| default != Some(o.id.as_str()));
        shown
    }

    /// The output row `i` (as listed) was clicked: the default one folds or unfolds the list;
    /// another becomes the default, and the list folds again.
    pub fn pick_output(&mut self, i: usize, watch: Option<&SoundWatch>) {
        let default = self.sound.default_output.clone();
        let Some(id) = self.listed().get(i).map(|o| o.id.clone()) else {
            return;
        };
        if default.as_deref() == Some(id.as_str()) {
            self.expanded = !self.expanded;
            return;
        }
        self.sound.default_output = Some(id.clone());
        self.expanded = false;
        if let Some(w) = watch {
            w.set_default_output(id);
        }
    }

    /// The microphone's chip: mute it, or turn it on.
    pub fn toggle_mic(&mut self, watch: Option<&SoundWatch>) {
        let Some(muted) = self.sound.mic_muted else {
            return;
        };
        self.sound.mic_muted = Some(!muted);
        if let Some(w) = watch {
            w.set_mic_muted(!muted);
        }
    }

    /// The volume (its glyph mutes), the outputs, the microphone and the "Sound settings" link.
    pub fn show(&self, ui: &mut Ui, cx: &mut Context<Control>) {
        let Some(volume) = self.sound.volume else {
            return;
        };
        let p = ui.p;
        let scope = ui.scope(8.0);
        let r = ui.alloc(LABEL_H);
        ui.add(text(r, "Sound", LABEL, p.text));
        let g = if volume.muted { glyph::MUTED } else { glyph::VOLUME };
        let glyph_name = if volume.muted { "Unmute" } else { "Mute" };
        kit::slider(ui, cx, Target::Volume, self.shown(), g, "Volume", Some(glyph_name));
        if self.sound.outputs.len() > 1 {
            ui.space(2.0);
            self.outputs(ui, cx);
        }
        if let Some(muted) = self.sound.mic_muted {
            ui.space(2.0);
            microphone(ui, cx, muted);
        }
        ui.space(2.0);
        kit::link(ui, cx, Target::SoundLink, "Sound settings");
        ui.end(scope);
    }

    /// The outputs. Folded, only the default one shows, with a chevron; unfolded, every one,
    /// the default checked, on a card of their own.
    fn outputs(&self, ui: &mut Ui, cx: &mut Context<Control>) {
        let p = ui.p;
        let default = self.sound.default_output.as_deref();
        let card = self.expanded && !p.high_contrast;
        let (mx, my) = if card { (6.0, 4.0) } else { (0.0, 0.0) };
        let under = ui.mark();
        let top = ui.y;
        let (left, width) = (ui.left, ui.width);
        ui.left += mx;
        ui.width -= 2.0 * mx;
        ui.space(my);
        for (i, o) in self.listed().into_iter().enumerate() {
            let rect = ui.alloc(ROW);
            let is_default = default == Some(o.id.as_str());
            let t = Target::Output(i);
            let back = rect.expand(4.0, 0.0);
            let (hover_fill, text_c, hc) = (p.row_hover, p.text, p.high_contrast);
            let row = at(back)
                .id(("output", i))
                .rounded(px(ROW_RADIUS))
                .hover(move |s| if hc { s.border_1().border_color(text_c) } else { s.bg(hover_fill) })
                .on_click(kit::click(cx, t));
            ui.add(row);
            if is_default && self.expanded {
                ui.add(glyph_at(R::centered(rect.x + 8.0, rect.cy(), 16.0, 16.0), glyph::CHECK, 12.0, p.text));
            }
            if i == 0 {
                let g = if self.expanded { glyph::SORT_UP } else { glyph::SORT_DOWN };
                ui.add(glyph_at(R::centered(rect.right() - 8.0, rect.cy(), 16.0, 16.0), g, 10.0, p.muted));
            }
            let color = if is_default { p.text } else { p.muted };
            let name_left = rect.x + if self.expanded { 24.0 } else { 0.0 };
            ui.add(text(R::new(name_left, rect.y, (rect.right() - 24.0 - name_left).max(1.0), rect.h), o.name.clone(), LABEL, color));
            ui.focusable(t, back, ROW_RADIUS);
            let expanded = self.expanded;
            ui.speak(t, back, Role::ListItem, || output_name(&o.name, i == 0, expanded), |item| item.selected(is_default));
        }
        let bottom = ui.last_bottom + my;
        ui.left = left;
        ui.width = width;
        ui.last_bottom = bottom;
        ui.y = bottom + ui.spacing;
        if card {
            let r = R::new(left, top, width, bottom - top);
            ui.add_under(under, at(r).rounded(px(CARD_RADIUS)).bg(p.surface0).border_1().border_color(p.border));
        }
    }
}

/// The microphone: a chip that mutes it, and its state.
fn microphone(ui: &mut Ui, cx: &mut Context<Control>, muted: bool) {
    let p = ui.p;
    let rect = ui.alloc(CHIP);
    let chip_r = R::new(rect.x, rect.y, CHIP, CHIP);
    let g = if muted { glyph::MICROPHONE_OFF } else { glyph::MICROPHONE };
    ui.add(kit::chip(&p, chip_r, g, !muted).id("mic").on_click(kit::click(cx, Target::Mic)));
    ui.focusable(Target::Mic, chip_r, kit::CONTROL_RADIUS);
    // A switch (a checkbox stands in): checked while the microphone is on.
    ui.speak(Target::Mic, chip_r, Role::CheckBox, || "Microphone".to_owned(), |i| i.selected(!muted));
    let left = rect.x + CHIP + 10.0;
    let width = rect.right() - left;
    ui.add(text(R::new(left, rect.cy() - 1.0 - LABEL_H, width, LABEL_H), "Microphone", LABEL, p.text));
    let state = if muted { "Muted" } else { "On" };
    ui.add(text(R::new(left, rect.cy() + 1.0, width, SMALL_H), state, SMALL, p.muted));
}

/// What a screen reader reads for an output row: its name, and for the first row (which folds
/// and unfolds the list) what a click does.
pub fn output_name(name: &str, first: bool, expanded: bool) -> String {
    match (first, expanded) {
        (true, false) => format!("{name}, show other outputs"),
        (true, true) => format!("{name}, hide other outputs"),
        _ => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(id: &str) -> Output {
        Output { id: id.into(), name: id.to_uppercase() }
    }

    #[test]
    fn picking_outputs_folds_and_switches() {
        let mut v = SoundView::default();
        v.sound.outputs = vec![output("a"), output("b"), output("c")];
        v.sound.default_output = Some("b".into());
        // Folded: only the default shows; its row unfolds the list, the default first.
        assert_eq!(v.listed().iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["b"]);
        v.pick_output(0, None);
        assert_eq!(v.listed().iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["b", "a", "c"]);
        // Another row becomes the default and folds the list.
        v.pick_output(2, None);
        assert_eq!(v.sound.default_output.as_deref(), Some("c"));
        assert_eq!(v.listed().len(), 1);
    }

    #[test]
    fn a_drag_shows_its_level_and_unmutes_on_release() {
        let mut v = SoundView::default();
        v.sound.volume = Some(Volume { level: 0.3, muted: true });
        assert_eq!(v.shown(), 0.0);
        v.slide(0.6, None);
        assert_eq!(v.shown(), 0.6);
        assert!(v.release());
        assert_eq!(v.sound.volume, Some(Volume { level: 0.6, muted: false }));
        assert!(!v.release());
    }

    #[test]
    fn the_first_output_says_it_folds_the_list() {
        assert_eq!(output_name("Speakers", true, false), "Speakers, show other outputs");
        assert_eq!(output_name("Speakers", true, true), "Speakers, hide other outputs");
        assert_eq!(output_name("Headphones", false, true), "Headphones");
    }
}
