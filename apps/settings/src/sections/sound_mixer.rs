//! The volume mixer: per-app audio sessions on the default output device.

use super::sound_rows::{level_slider, mute_button};
use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, img, px, AnyElement, Entity, IntoElement, ParentElement, Styled};
use shellman_core::system::sound_sessions::AppSession;
use shellman_ui::theme::glyph;

const ICON: f32 = 26.0;

pub fn rows(
    st: &mut State,
    sessions: &[AppSession],
    view: Entity<SettingsView>,
) -> Vec<AnyElement> {
    let p = st.palette;
    if sessions.is_empty() {
        return vec![page::muted_row(
            "Apps appear here once they play sound on the default output.",
            &p,
        )];
    }
    let accent = st.accent_rgb();
    let mut out = Vec::with_capacity(sessions.len());
    for (idx, s) in sessions.iter().enumerate() {
        let icon_img = s
            .exe
            .as_ref()
            .and_then(|path| st.thumbs.get_exe(path, true, accent));
        let icon_el = match icon_img {
            Some(image) => img(image).w(px(ICON)).h(px(ICON)).into_any_element(),
            None => page::icon_glyph(if s.system { glyph::VOLUME } else { glyph::APP }, 16.0, p.muted)
                .w(px(ICON))
                .h(px(ICON))
                .into_any_element(),
        };

        let key_mute = s.key.clone();
        let next_muted = !s.muted;
        let v_mute = view.clone();

        let key_vol = s.key.clone();
        let v_vol = view.clone();

        let line = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(icon_el)
            .child(
                div()
                    .w(px(140.))
                    .flex_shrink_0()
                    .overflow_x_hidden()
                    .whitespace_nowrap()
                    .text_size(px(13.5))
                    .text_color(if s.active { p.text } else { p.muted })
                    .child(s.name.clone()),
            )
            .child(mute_button(("mixer-mute", idx), s.muted, &p, move |_, cx| {
                let k = key_mute.clone();
                v_mute.update(cx, |this, cx| {
                    this.st.sound.with_handle(|h| h.set_session_muted(&k, next_muted));
                    cx.notify();
                });
            }))
            .child(level_slider(
                ("mixer-vol", idx),
                1000 + idx as u64,
                s.volume,
                s.muted,
                &p,
                move |lvl, _, cx| {
                    let k = key_vol.clone();
                    v_vol.update(cx, |this, cx| {
                        this.st.sound.with_handle(|h| h.set_session_volume(&k, lvl));
                        cx.notify();
                    });
                },
            ));

        out.push(page::item(("mixer-row", idx), false, line, &p).into_any_element());
    }
    out
}
