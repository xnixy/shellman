//! Sound: outputs and microphones, per-device volume, mute, balance, format, spatial sound,
//! live input meter, volume mixer, and link to classic Sound applet.

use super::sound_mixer;
use super::sound_rows::{device_row, disabled_row, link_row, meter_bar, volume_row};
use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, px, AnyElement, Context, Entity, IntoElement, ParentElement, Styled, Window};
use shellman_core::system::sound_choices::{self, FormatControl};
use shellman_core::system::sound_dev::{self, Device, Flow};
use shellman_core::system::sound_page::{Detail, Page, Role, Section, SoundPage};
use shellman_gpui::slider;
use shellman_gpui::theme::Palette;
use std::sync::Arc;

#[derive(Default)]
pub struct SoundView {
    handle: Option<SoundPage>,
    page: Page,
    loaded: bool,
    meter: Option<String>,
}

impl SoundView {
    pub fn stop(&mut self) {
        if self.handle.take().is_some() {
            *self = Self::default();
        }
    }

    fn start(&mut self) {
        if self.handle.is_none() {
            self.handle = Some(SoundPage::start(Arc::new(|| {})));
        }
    }

    pub fn poll(&mut self) -> bool {
        if let Some(page) = self.handle.as_ref().and_then(SoundPage::take) {
            self.page = page;
            self.loaded = true;
            return true;
        }
        false
    }

    pub fn with_handle(&self, f: impl FnOnce(&SoundPage)) {
        if let Some(h) = &self.handle {
            f(h);
        }
    }
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    window: &mut Window,
    _cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;
    st.sound.start();
    st.sound.poll();

    if !st.sound.loaded {
        return page::group("", vec![page::muted_row("Reading the audio devices...", &p)], &p)
            .into_any_element();
    }

    let page_data = st.sound.page.clone();
    let watching = window.is_window_active();
    let want_meter = watching
        .then(|| page_data.input.selected_device().map(|d| d.id.clone()))
        .flatten();
    if st.sound.meter != want_meter {
        if let Some(h) = &st.sound.handle {
            h.meter(want_meter.as_deref());
        }
        st.sound.meter = want_meter;
    }

    let peak = st
        .sound
        .handle
        .as_ref()
        .map(|h| h.peak())
        .unwrap_or(0.0);

    let out_rows = device_rows(
        "out",
        Flow::Output,
        &page_data.output,
        st.open_dropdown.as_deref(),
        &p,
        view.clone(),
        None,
    );
    let in_rows = device_rows(
        "in",
        Flow::Input,
        &page_data.input,
        st.open_dropdown.as_deref(),
        &p,
        view.clone(),
        if st.sound.meter.is_some() { Some(peak) } else { None },
    );
    let mixer_rows = sound_mixer::rows(st, &page_data.sessions, view);

    let mut extra_rows: Vec<AnyElement> = Vec::new();
    if let Some(why) = &page_data.notice {
        extra_rows.push(page::muted_row(why, &p));
    }
    extra_rows.push(link_row("sound-classic-link", "More sound settings", &p, |_, _| {
        sound_dev::open_classic(0);
    }));

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("Output", out_rows, &p))
        .child(page::group("Input", in_rows, &p))
        .child(page::group("Volume mixer", mixer_rows, &p))
        .child(page::group("", extra_rows, &p))
        .into_any_element()
}

fn device_rows(
    tag: &'static str,
    flow: Flow,
    section: &Section,
    open_dropdown: Option<&str>,
    p: &Palette,
    view: Entity<SettingsView>,
    meter_peak: Option<f32>,
) -> Vec<AnyElement> {
    let mut rows: Vec<AnyElement> = Vec::new();
    if section.devices.is_empty() {
        rows.push(page::muted_row(
            if flow == Flow::Output {
                "No output device is connected."
            } else {
                "No microphone is connected."
            },
            p,
        ));
        push_disabled(&mut rows, tag, &section.disabled, p, view);
        return rows;
    }

    for (idx, d) in section.devices.iter().enumerate() {
        let selected = section.selected.as_deref() == Some(d.id.as_str());
        let id_owned = d.id.clone();
        let v = view.clone();
        let row_id = gpui::SharedString::from(format!("sound-dev-{tag}-{idx}"));
        rows.push(device_row(row_id, d, selected, p, move |_, cx| {
            let id_sel = id_owned.clone();
            v.update(cx, |this, cx| {
                this.st.sound.with_handle(|h| h.select(flow, &id_sel));
                cx.notify();
            });
        }));
    }

    if let Some(dev) = section.selected_device() {
        let dev_id = dev.id.clone();
        let key_base: u64 = if flow == Flow::Output { 10 } else { 50 };
        let muted = dev.muted;

        let id_m = dev_id.clone();
        let v_m = view.clone();
        let id_v = dev_id.clone();
        let v_v = view.clone();
        rows.push(
            page::stacked(
                "Volume",
                "",
                volume_row(
                    if flow == Flow::Output { "vol-out" } else { "vol-in" },
                    key_base,
                    dev.volume,
                    muted,
                    p,
                    move |_, cx| {
                        let id = id_m.clone();
                        v_m.update(cx, |this, cx| {
                            this.st.sound.with_handle(|h| h.set_muted(&id, !muted));
                            cx.notify();
                        });
                    },
                    move |lvl, _, cx| {
                        let id = id_v.clone();
                        v_v.update(cx, |this, cx| {
                            this.st.sound.with_handle(|h| h.set_volume(&id, lvl));
                            cx.notify();
                        });
                    },
                ),
                p,
            )
            .into_any_element(),
        );

        if !dev.default {
            let id_d = dev_id.clone();
            let v_d = view.clone();
            rows.push(
                page::row(
                    "Use as default",
                    "",
                    page::action_button(
                        gpui::SharedString::from(format!("sound-default-{tag}")),
                        "Use as default",
                        false,
                        false,
                        true,
                        p,
                        move |_, cx| {
                            let id = id_d.clone();
                            v_d.update(cx, |this, cx| {
                                this.st.sound.with_handle(|h| h.set_default(&id, flow, Role::Everything));
                                cx.notify();
                            });
                        },
                    ),
                    p,
                )
                .into_any_element(),
            );
        }

        let default_fallback = section.devices.iter().find(|d| d.default).map(|d| d.id.clone());
        let id_c = dev_id.clone();
        let v_c = view.clone();
        rows.push(
            page::row(
                "Also use for calls",
                "",
                page::toggle(
                    gpui::SharedString::from(format!("sound-calls-{tag}")),
                    dev.default_comm,
                    false,
                    p,
                    move |calls, _, cx| {
                        let target = if calls {
                            Some(id_c.clone())
                        } else {
                            default_fallback.clone()
                        };
                        if let Some(target_id) = target {
                            v_c.update(cx, |this, cx| {
                                this.st.sound.with_handle(|h| h.set_default(&target_id, flow, Role::Calls));
                                cx.notify();
                            });
                        }
                    },
                ),
                p,
            )
            .into_any_element(),
        );

        let id_off = dev_id.clone();
        let v_off = view.clone();
        rows.push(
            page::row(
                "Disable",
                "Turn this device off. It stays listed below, to turn on again.",
                page::action_button(
                    gpui::SharedString::from(format!("sound-disable-{tag}")),
                    "Disable",
                    false,
                    false,
                    true,
                    p,
                    move |_, cx| {
                        let id = id_off.clone();
                        v_off.update(cx, |this, cx| {
                            this.st.sound.with_handle(|h| h.set_enabled(&id, false));
                            cx.notify();
                        });
                    },
                ),
                p,
            )
            .into_any_element(),
        );

        if let Some(detail) = &section.detail {
            push_detail_rows(&mut rows, tag, flow, dev, detail, open_dropdown, p, view.clone());
        }
    }

    push_disabled(&mut rows, tag, &section.disabled, p, view);

    if let Some(peak) = meter_peak {
        rows.push(page::stacked("Input level", "", meter_bar(peak, p), p).into_any_element());
    }

    rows
}

fn push_detail_rows(
    rows: &mut Vec<AnyElement>,
    tag: &'static str,
    flow: Flow,
    dev: &Device,
    detail: &Detail,
    open_dropdown: Option<&str>,
    p: &Palette,
    view: Entity<SettingsView>,
) {
    let output = flow == Flow::Output;
    if output {
        let why = detail
            .tone_error
            .as_deref()
            .unwrap_or("A short, quiet tone on this device.");
        let dev_id = dev.id.clone();
        let v_t = view.clone();
        rows.push(
            page::row(
                "Play a test sound",
                why,
                page::action_button("sound-test-tone", "Play", false, false, true, p, move |_, cx| {
                    let id = dev_id.clone();
                    v_t.update(cx, |this, _| {
                        this.st.sound.with_handle(|h| h.play_tone(&id));
                    });
                }),
                p,
            )
            .into_any_element(),
        );

        if let Some(b) = detail.balance {
            let dev_id = dev.id.clone();
            let v_b = view.clone();
            let bal_bar = div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().text_size(px(12.)).text_color(p.muted).child("Left"))
                .child(div().flex_1().child(slider::slider(
                    "sound-balance",
                    77,
                    ((b + 1.0) / 2.0).clamp(0.0, 1.0),
                    false,
                    p.accent,
                    p,
                    move |f, _, cx| {
                        let raw = f * 2.0 - 1.0;
                        let bal = if raw.abs() < 0.04 { 0.0 } else { raw };
                        let id = dev_id.clone();
                        v_b.update(cx, |this, cx| {
                            this.st.sound.with_handle(|h| h.set_balance(&id, bal));
                            cx.notify();
                        });
                    },
                )))
                .child(div().text_size(px(12.)).text_color(p.muted).child("Right"));
            rows.push(page::stacked("Balance", "", bal_bar, p).into_any_element());
        }
    }

    let choices = sound_choices::decide(detail.format.as_ref(), detail.spatial.as_ref());

    // Format picker
    if let Some(now) = detail.format {
        let layouts = detail.supported.iter().any(|f| f.channels != now.channels);
        let label_fn = |f: &shellman_core::system::sound_format::FormatSpec| {
            if layouts || f.encoded {
                f.full_label()
            } else {
                f.label()
            }
        };
        if let FormatControl::Locked { by } = &choices.format {
            rows.push(
                page::row(
                    "Format",
                    &sound_choices::locked_note(by),
                    div().text_size(px(12.5)).text_color(p.muted).child(label_fn(&now)),
                    p,
                )
                .into_any_element(),
            );
        } else if detail.supported.is_empty() {
            rows.push(
                page::row(
                    "Format",
                    &format!("{} (this device offers no other formats)", label_fn(&now)),
                    div(),
                    p,
                )
                .into_any_element(),
            );
        } else {
            let fmt_items: Vec<(String, bool)> = detail
                .supported
                .iter()
                .map(|f| (label_fn(f), *f == now))
                .collect();
            let specs = detail.supported.clone();
            let dev_id = dev.id.clone();
            let v_fmt = view.clone();
            let dd = page::dropdown(
                gpui::SharedString::from(format!("sound-fmt-dd-{tag}")),
                &format!("sound-fmt-{tag}"),
                open_dropdown,
                250.0,
                &label_fn(&now),
                fmt_items,
                p,
                v_fmt.clone(),
                move |k, _, cx| {
                    let f = specs[k];
                    if f == now {
                        return;
                    }
                    let id = dev_id.clone();
                    v_fmt.update(cx, |this, cx| {
                        this.st.sound.with_handle(|h| h.set_format(&id, f));
                        cx.notify();
                    });
                },
            );
            let mut right = div().flex().items_center().gap(px(8.)).child(dd);
            if detail.can_undo {
                let dev_undo = dev.id.clone();
                let v_undo = view.clone();
                right = right.child(page::action_button(
                    gpui::SharedString::from(format!("sound-fmt-undo-{tag}")),
                    "Undo",
                    false,
                    false,
                    true,
                    p,
                    move |_, cx| {
                        let id = dev_undo.clone();
                        v_undo.update(cx, |this, cx| {
                            this.st.sound.with_handle(|h| h.undo_format(&id));
                            cx.notify();
                        });
                    },
                ));
            }
            rows.push(page::row("Format", "", right, p).into_any_element());
        }
    } else {
        rows.push(
            page::row("Format", "Windows does not report this device's format.", div(), p)
                .into_any_element(),
        );
    }

    // Spatial picker (outputs only)
    if output {
        if let Some(sp) = detail.spatial.as_ref().filter(|s| s.supported) {
            let off = sp.is_off();
            let mut sp_items: Vec<(String, bool)> = vec![("Off".to_owned(), off)];
            sp_items.extend(
                sp.formats
                    .iter()
                    .map(|(id, name)| (name.clone(), id.eq_ignore_ascii_case(&sp.active))),
            );
            let formats = sp.formats.clone();
            let dev_id = dev.id.clone();
            let v_sp = view;
            let mut notes: Vec<&str> = Vec::new();
            notes.extend(choices.spatial_hint.as_deref());
            notes.extend(detail.spatial_error.as_deref());
            rows.push(
                page::row(
                    "Spatial sound",
                    &notes.join("\n"),
                    page::dropdown(
                        "sound-spatial-dd",
                        "sound-spatial",
                        open_dropdown,
                        250.0,
                        &sp.active_name(),
                        sp_items,
                        p,
                        v_sp.clone(),
                        move |k, _, cx| {
                            let id = dev_id.clone();
                            let arg = if k == 0 {
                                if off {
                                    return;
                                }
                                String::new()
                            } else {
                                formats[k - 1].0.clone()
                            };
                            v_sp.update(cx, |this, cx| {
                                this.st.sound.with_handle(|h| h.set_spatial(&id, &arg));
                                cx.notify();
                            });
                        },
                    ),
                    p,
                )
                .into_any_element(),
            );
        } else {
            let why = if detail.spatial.is_some() {
                "This device does not offer spatial sound."
            } else {
                "Windows does not report this device's spatial sound."
            };
            rows.push(page::row("Spatial sound", why, div(), p).into_any_element());
        }
    }
}

fn push_disabled(
    rows: &mut Vec<AnyElement>,
    tag: &'static str,
    disabled: &[Device],
    p: &Palette,
    view: Entity<SettingsView>,
) {
    if disabled.is_empty() {
        return;
    }
    rows.push(page::muted_row("Disabled", p));
    for (idx, d) in disabled.iter().enumerate() {
        let id_owned = d.id.clone();
        let v = view.clone();
        rows.push(disabled_row(
            gpui::SharedString::from(format!("sound-dis-{tag}-{idx}")),
            d,
            p,
            move |_, cx| {
                let id = id_owned.clone();
                v.update(cx, |this, cx| {
                    this.st.sound.with_handle(|h| h.set_enabled(&id, true));
                    cx.notify();
                });
            },
        ));
    }
}
