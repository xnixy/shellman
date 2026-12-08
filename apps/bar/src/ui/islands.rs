//! A bar window's islands: the pieces of glass under its content, laid out in points each frame
//! and handed to the window's glass panel (`shape::surface`). Where Windows composes no glass
//! (Remote Desktop, high contrast, transparency off, `SHELLMAN_SOLID`), the window paints them
//! itself, as nearly solid rounded fills.

use super::paint::{faded, mix, opaque, rgba, theme, with_alpha};
use super::Ui;
use crate::geom::Rect;
use shellman_ui::glass::{Island, Style};

/// One island, in points of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Isle {
    pub rect: Rect,
    pub radius: f32,
    /// How much of it shows, 0 to 1 (a toast sliding away).
    pub opacity: f32,
}

impl Isle {
    pub fn new(rect: Rect, radius: f32) -> Self {
        Self { rect, radius, opacity: 1.0 }
    }

    /// As round as the rectangle allows.
    pub fn pill(rect: Rect) -> Self {
        Self::new(rect, rect.height().min(rect.width()) / 2.0)
    }

    /// The glass panel's island.
    pub fn glass(&self) -> Island {
        Island { opacity: self.opacity, ..Island::at(self.rect.ltwh(), self.radius) }
    }
}

pub fn glass(isles: &[Isle]) -> Vec<Island> {
    isles.iter().map(Isle::glass).collect()
}

/// Paint `isles` as solid fills, for a window without composed glass.
pub fn paint_solid(ui: &mut Ui, isles: &[Isle], style: &Style) {
    use shellman_ui::theme::env;
    use shellman_ui::theme::window_style::{window_look, WindowLook};
    let t = theme();
    let card = rgba(shellman_ui::theme::colors().card);
    let (fill, line) = if t.high_contrast {
        (t.bg, t.text)
    } else if env::solid() || window_look() == WindowLook::Solid {
        (opaque(card), t.border)
    } else if env::remote_session() {
        (with_alpha(card, 242), t.border)
    } else {
        let rim = rgba(style.rim);
        (mix(rgba(style.solid), rgba(style.tint), 0.5), faded(rim, 0.5))
    };
    for i in isles {
        let radius = i.radius.min(i.rect.height().min(i.rect.width()) / 2.0);
        let fill = if t.high_contrast { fill } else { faded(fill, i.opacity) };
        ui.fill_stroke(i.rect, radius, fill, 1.0, line);
    }
}

/// What tops the glass's tint up to at least `COVER` of the backdrop hidden, in the tint's own
/// colour; transparent when the tint already hides that much (up to a glass of about 0.65). At
/// that cover the muted text keeps 3:1 over a white window in dark mode. Light mode needs none:
/// its material never shows darker than a light grey.
pub fn scrim(style: &Style) -> gpui::Rgba {
    const COVER: f32 = 0.55;
    let tint = rgba(style.tint);
    let a = tint.a;
    let extra = (1.0 - (1.0 - COVER) / (1.0 - a).max(0.001)).max(0.0);
    gpui::Rgba { a: extra, ..opaque(tint) }
}

/// Under the islands: solid fills without composed glass; over composed glass in dark mode, the
/// scrim that keeps small text legible at the clearest glass.
pub fn paint_under(ui: &mut Ui, isles: &[Isle], style: &Style, composed: bool) {
    if !composed {
        paint_solid(ui, isles, style);
    } else if !theme().light {
        let fill = scrim(style);
        for i in isles {
            ui.fill(i.rect, i.radius, faded(fill, i.opacity));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{pos2, vec2};

    #[test]
    fn a_clear_tint_gets_a_scrim_and_a_dense_one_none() {
        let mut style = Style::from_theme(20.0);
        style.tint = shellman_ui::theme::Color32::from_rgba_unmultiplied(20, 20, 20, 60);
        assert!(scrim(&style).a > 0.3);
        style.tint = shellman_ui::theme::Color32::from_rgba_unmultiplied(20, 20, 20, 230);
        assert_eq!(scrim(&style).a, 0.0);
        let isle = Isle::pill(Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 40.0)));
        assert_eq!(isle.radius, 20.0);
    }
}
