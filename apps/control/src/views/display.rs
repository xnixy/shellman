//! Display: a brightness slider for each screen that answers, named when there are several.

use super::kit::{self, text, Target, Ui, LABEL, LABEL_H, SMALL, SMALL_H};
use crate::app::Control;
use gpui::Context;
use shellman_core::system::brightness::{BrightnessWatch, Kind, Screen};
use shellman_ui::theme::glyph;

/// The last known screens, kept while the panel is hidden, and the one being dragged.
#[derive(Default)]
pub struct DisplayView {
    pub screens: Vec<Screen>,
    dragging: Option<(String, u8)>,
}

impl DisplayView {
    pub fn take(&mut self, watch: &BrightnessWatch) {
        if let Some(screens) = watch.take() {
            self.screens = screens;
        }
    }

    /// The level screen `i`'s slider shows: the one being dragged to, else its reading.
    pub fn shown(&self, i: usize) -> f32 {
        let Some(screen) = self.screens.get(i) else {
            return 0.0;
        };
        let dragged = self.dragging.as_ref().filter(|(id, _)| *id == screen.id).map(|(_, p)| *p);
        dragged.unwrap_or(screen.percent) as f32 / 100.0
    }

    /// Screen `i`'s slider moved to `v`.
    pub fn slide(&mut self, i: usize, v: f32, watch: Option<&BrightnessWatch>) {
        let Some(screen) = self.screens.get(i) else {
            return;
        };
        let percent = (v * 100.0).round() as u8;
        let dragged = self.dragging.as_ref().filter(|(id, _)| *id == screen.id).map(|(_, p)| *p);
        if dragged != Some(percent) {
            self.dragging = Some((screen.id.clone(), percent));
            if let Some(w) = watch {
                w.set(&screen.id, percent);
            }
        }
    }

    /// The slider was let go: its screen keeps the level until the next reading. True when one
    /// had been moved.
    pub fn release(&mut self) -> bool {
        let Some((id, percent)) = self.dragging.take() else {
            return false;
        };
        if let Some(screen) = self.screens.iter_mut().find(|s| s.id == id) {
            screen.percent = percent;
        }
        true
    }

    /// A brightness slider for each screen, named when there are several, and the "Display
    /// settings" link.
    pub fn show(&self, ui: &mut Ui, cx: &mut Context<Control>) {
        if self.screens.is_empty() {
            return;
        }
        let p = ui.p;
        let names = labels(&self.screens);
        let scope = ui.scope(8.0);
        let r = ui.alloc(LABEL_H);
        ui.add(text(r, "Display", LABEL, p.text));
        for (i, name) in names.iter().enumerate() {
            if let Some(name) = name {
                ui.space(-2.0);
                let r = ui.alloc(SMALL_H);
                ui.add(text(r, name.clone(), SMALL, p.muted));
            }
            let label = name.as_ref().map_or_else(|| "Brightness".to_owned(), |n| format!("Brightness, {n}"));
            kit::slider(ui, cx, Target::Brightness(i), self.shown(i), glyph::BRIGHTNESS, &label, None);
        }
        ui.space(2.0);
        kit::link(ui, cx, Target::DisplayLink, "Display settings");
        ui.end(scope);
    }
}

/// Each screen's label: none when there is only one; its name otherwise, with its display
/// number when two share a name (two of the same model). A screen running HDR says so, since its
/// slider then sets how bright everyday content looks rather than the monitor itself.
pub fn labels(screens: &[Screen]) -> Vec<Option<String>> {
    let several = screens.len() > 1;
    screens
        .iter()
        .map(|s| {
            let twins = screens.iter().filter(|o| o.name == s.name).count() > 1;
            let number = s.id.trim_start_matches(|c: char| !c.is_ascii_digit());
            let name = several.then(|| if twins && !number.is_empty() { format!("{} · {number}", s.name) } else { s.name.clone() });
            match (name, s.kind) {
                (Some(n), Kind::Hdr) => Some(format!("{n} (HDR)")),
                (None, Kind::Hdr) => Some(s.label().to_string()),
                (n, _) => n,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(id: &str, name: &str) -> Screen {
        Screen { id: id.into(), name: name.into(), percent: 50, kind: Kind::Monitor }
    }

    #[test]
    fn hdr_screens_say_so() {
        let one = Screen { kind: Kind::Hdr, ..screen(r"\\.\DISPLAY1", "XG32") };
        assert_eq!(labels(std::slice::from_ref(&one)), vec![Some("Brightness (HDR)".into())]);
        let s = [one, screen(r"\\.\DISPLAY2", "XG32")];
        assert_eq!(labels(&s), vec![Some("XG32 · 1 (HDR)".into()), Some("XG32 · 2".into())]);
    }

    #[test]
    fn a_drag_holds_its_level_until_released() {
        let mut v = DisplayView { screens: vec![screen("a", "A"), screen("b", "B")], ..Default::default() };
        v.slide(1, 0.8, None);
        assert_eq!(v.shown(1), 0.8);
        assert_eq!(v.shown(0), 0.5);
        assert!(v.release());
        assert_eq!(v.screens[1].percent, 80);
        assert!(!v.release());
    }

    #[test]
    fn one_screen_needs_no_name() {
        assert_eq!(labels(&[screen(r"\\.\DISPLAY1", "Dell")]), vec![None]);
    }

    #[test]
    fn twins_get_their_display_numbers() {
        let s = [screen(r"\\.\DISPLAY1", "XG32"), screen(r"\\.\DISPLAY2", "XG32"), screen("builtin", "Built-in display")];
        assert_eq!(
            labels(&s),
            vec![Some("XG32 · 1".into()), Some("XG32 · 2".into()), Some("Built-in display".into())]
        );
    }
}
