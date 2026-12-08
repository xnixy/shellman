//! Now playing: the art, title and artist, and previous / play-pause / next. Hidden when no app
//! is playing anything.

use super::kit::{self, alpha, at, glyph, glyph_at, text, Target, Ui, CARD_RADIUS, LABEL, LABEL_H, R, SMALL, SMALL_H};
use crate::app::Control;
use gpui::{img, px, Context, Image, InteractiveElement, ObjectFit, ParentElement, StatefulInteractiveElement, Styled, StyledImage};
use shellman_core::system::media::{Action, MediaWatch, NowPlaying};
use shellman_core::system::media_art::Art;
use shellman_gpui::access::Role;
use shellman_ui::theme::glyph;
use std::sync::Arc;

const ART: f32 = 48.0;
/// The art's corners, as round as a field's: a small picture, not a tile.
const ART_RADIUS: f32 = 7.0;
/// The play controls, from the right edge: next, play-pause, previous.
const BUTTON: f32 = 30.0;

#[derive(Default)]
pub struct MediaView {
    pub now: Option<NowPlaying>,
    /// The art as an image, with the pixels it was made from.
    image: Option<(Arc<Art>, Arc<Image>)>,
}

impl MediaView {
    pub fn take(&mut self, watch: &MediaWatch) {
        if let Some(now) = watch.take() {
            self.set(now);
        }
    }

    /// What plays now (None: nothing), and its art as an image, made once per picture.
    pub fn set(&mut self, now: Option<NowPlaying>) {
        let art = now.as_ref().and_then(|n| n.art.clone());
        match art {
            Some(art) if self.image.as_ref().is_none_or(|(had, _)| !Arc::ptr_eq(had, &art)) => {
                self.image = shellman_gpui::icons::image_from_rgba(art.side, art.side, &art.rgba).map(|image| (art, image));
            }
            Some(_) => {}
            None => self.image = None,
        }
        self.now = now;
    }

    /// Whether a control does anything now.
    pub fn can(&self, action: Action) -> bool {
        self.now.as_ref().is_some_and(|n| match action {
            Action::Next => n.can_next,
            Action::Previous => n.can_previous,
            Action::PlayPause => n.can_toggle,
        })
    }

    /// A control was clicked.
    pub fn act(&mut self, action: Action, watch: Option<&MediaWatch>) {
        if !self.can(action) {
            return;
        }
        if let Some(w) = watch {
            w.act(action);
        }
        if action == Action::PlayPause {
            if let Some(n) = self.now.as_mut() {
                n.playing = !n.playing;
            }
        }
    }

    pub fn show(&self, ui: &mut Ui, cx: &mut Context<Control>) {
        let Some(now) = &self.now else {
            return;
        };
        let p = ui.p;
        // A card of its own; in high contrast only its padding.
        let pad = if p.high_contrast { 8.0 } else { 10.0 };
        let under = ui.mark();
        let top = ui.y;
        let (left, width) = (ui.left, ui.width);
        let rect = R::new(left + pad, top + pad, width - 2.0 * pad, ART);
        let art = R::new(rect.x, rect.y, ART, ART);
        match &self.image {
            Some((_, image)) => ui.add(at(art).child(img(image.clone()).size_full().rounded(px(ART_RADIUS)).object_fit(ObjectFit::Cover))),
            None => {
                ui.add(at(art).rounded(px(ART_RADIUS)).bg(kit::field(&p, false)));
                ui.add(glyph_at(art, glyph::MUSIC, 20.0, p.muted));
            }
        }
        // Controls from the right edge: next, play-pause, previous.
        let mut x = rect.right();
        for (g, action, enabled) in [
            (glyph::NEXT, Action::Next, now.can_next),
            (if now.playing { glyph::PAUSE } else { glyph::PLAY }, Action::PlayPause, now.can_toggle),
            (glyph::PREVIOUS, Action::Previous, now.can_previous),
        ] {
            let r = R::centered(x - BUTTON / 2.0, rect.cy(), BUTTON, BUTTON);
            x -= BUTTON + 2.0;
            let t = Target::Media(action);
            let fg = if enabled { p.text } else { alpha(p.muted, 110) };
            let mut el = at(r)
                .id(("media", r.x as usize))
                .rounded(px(kit::CONTROL_RADIUS))
                .flex()
                .items_center()
                .justify_center()
                .text_color(fg)
                .child(glyph(g, 14.0));
            if enabled {
                let (fill, text_c, hc) = (kit::field(&p, false), p.text, p.high_contrast);
                el = el
                    .hover(move |s| if hc { s.border_1().border_color(text_c) } else { s.bg(fill) })
                    .on_click(kit::click(cx, t));
            }
            ui.add(el);
            if enabled {
                ui.focusable(t, r, kit::CONTROL_RADIUS);
            }
            let name = match action {
                Action::Next => "Next",
                Action::Previous => "Previous",
                _ if now.playing => "Pause",
                _ => "Play",
            };
            ui.speak(t, r, Role::Button, || name.to_owned(), |i| i.enabled(enabled));
        }
        let text_left = art.right() + 12.0;
        let text_w = (x - 6.0 - text_left).max(1.0);
        let mid = rect.cy();
        let title = if now.title.is_empty() { "Playing" } else { now.title.as_str() };
        ui.add(text(R::new(text_left, mid - 1.0 - LABEL_H, text_w, LABEL_H), title.to_owned(), LABEL, p.text));
        ui.add(text(R::new(text_left, mid + 1.0, text_w, SMALL_H), now.artist.clone(), SMALL, p.muted));
        ui.speak_label("media text", R::new(text_left, rect.y, text_w, rect.h), || {
            if now.artist.is_empty() {
                format!("Now playing, {title}")
            } else {
                format!("Now playing, {title}, {}", now.artist)
            }
        });
        let card = R::new(left, top, width, ART + 2.0 * pad);
        if !p.high_contrast {
            ui.add_under(under, at(card).rounded(px(CARD_RADIUS)).bg(p.surface0).border_1().border_color(p.border));
        }
        ui.y = card.bottom() + ui.spacing;
        ui.last_bottom = card.bottom();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(art: Option<Arc<Art>>) -> NowPlaying {
        NowPlaying { title: "Song".into(), can_toggle: true, art, ..Default::default() }
    }

    #[test]
    fn art_becomes_an_image_once_per_picture() {
        let art = Arc::new(Art { side: 2, rgba: vec![255; 16] });
        let mut v = MediaView::default();
        v.set(Some(playing(Some(art.clone()))));
        let first = v.image.as_ref().map(|(_, i)| i.clone()).expect("an image");
        v.set(Some(playing(Some(art))));
        assert!(Arc::ptr_eq(&first, &v.image.as_ref().unwrap().1));
        v.set(None);
        assert!(v.image.is_none());
    }

    #[test]
    fn play_pause_flips_at_once_and_disabled_controls_do_nothing() {
        let mut v = MediaView::default();
        v.set(Some(playing(None)));
        v.act(Action::PlayPause, None);
        assert!(v.now.as_ref().unwrap().playing);
        assert!(!v.can(Action::Next));
        v.act(Action::Next, None);
    }
}
