//! Display: monitor arrangement, resolution, refresh rate, orientation, scale, HDR,
//! brightness, and Keep/Revert confirmation countdown.

use super::display_map::{self, Drag};
use super::sound_rows::{level_slider, link_row};
use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, px, AnyElement, Context, Entity, IntoElement, ParentElement, Styled, Window};
use shellman_core::system::brightness::{BrightnessWatch, Screen};
use shellman_core::system::display::identify;
use shellman_core::system::display::modes::{self, Group};
use shellman_core::system::display::page::{self as model, Change, Monitor, Orientation, Page, Topology};
use shellman_core::system::display::{revert, DisplayPage};
use shellman_gpui::theme::Palette;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

const PICKER_W: f32 = 260.0;

#[derive(Default)]
pub struct DisplayView {
    handle: Option<Arc<DisplayPage>>,
    brightness: Option<BrightnessWatch>,
    screens: Vec<Screen>,
    page: Page,
    loaded: bool,
    pub selected: String,
    pub staged: Vec<Change>,
    primary: String,
    scale: HashMap<String, u32>,
    hdr: HashMap<String, bool>,
    pub drag: Option<Drag>,
}

impl DisplayView {
    pub fn stop(&mut self) {
        if self.handle.take().is_some() {
            *self = Self::default();
        }
    }

    pub fn has_pending(&self) -> bool {
        self.page.pending.is_some()
    }

    fn start(&mut self) {
        if self.handle.is_none() {
            self.handle = Some(Arc::new(DisplayPage::start(Arc::new(|| {}))));
            self.brightness = Some(BrightnessWatch::start(Arc::new(|| {})));
        }
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(screens) = self.brightness.as_ref().and_then(BrightnessWatch::take) {
            self.screens = screens;
            changed = true;
        }
        let Some(page) = self.handle.as_ref().and_then(|h| h.take()) else {
            return changed;
        };
        if !self.loaded || page.monitors != self.page.monitors {
            self.reset_to(&page.monitors);
        }
        self.page = page;
        self.loaded = true;
        true
    }

    fn reset_to(&mut self, monitors: &[Monitor]) {
        self.staged = monitors.iter().map(Change::of).collect();
        self.primary = monitors
            .iter()
            .find(|m| m.primary)
            .map(|m| m.id.clone())
            .unwrap_or_default();
        self.scale.clear();
        self.hdr.clear();
        self.drag = None;
        if !monitors.iter().any(|m| m.id == self.selected) {
            self.selected = self.primary.clone();
        }
    }

    fn plan(&self) -> Vec<Change> {
        model::plan(&self.page.monitors, &self.staged, &self.primary)
    }

    pub fn settle_positions(&mut self) {
        let plan = self.plan();
        for (s, p) in self.staged.iter_mut().zip(&plan) {
            s.x = p.x;
            s.y = p.y;
        }
    }

    fn dirty(&self) -> bool {
        let plan = self.plan();
        self.mode_dirty(&plan)
            || self
                .page
                .monitors
                .iter()
                .any(|m| self.scale_wanted(m).is_some() || self.hdr_wanted(m).is_some())
    }

    fn mode_dirty(&self, plan: &[Change]) -> bool {
        plan.iter().zip(&self.page.monitors).any(|(c, m)| c.differs_from(m))
    }

    fn scale_wanted(&self, m: &Monitor) -> Option<u32> {
        let want = *self.scale.get(&m.id)?;
        (m.scale.and_then(|s| s.current()) != Some(want)).then_some(want)
    }

    fn hdr_wanted(&self, m: &Monitor) -> Option<bool> {
        let want = *self.hdr.get(&m.id)?;
        (m.hdr.map(|h| h.enabled) != Some(want)).then_some(want)
    }
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    _cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;
    st.display.start();
    st.display.poll();

    if !st.display.loaded {
        return page::group("", vec![page::muted_row("Reading the displays...", &p)], &p)
            .into_any_element();
    }
    if st.display.page.monitors.is_empty() {
        return page::group(
            "",
            vec![page::muted_row("Windows reports no active display.", &p)],
            &p,
        )
        .into_any_element();
    }

    let mut groups: Vec<AnyElement> = Vec::new();
    let v = &st.display;

    if let Some(deadline) = v.page.pending {
        let left = revert::seconds_left(deadline, Instant::now());
        let detail = format!("The previous settings come back in {left} s if you do nothing.");
        let v_keep = view.clone();
        let v_rev = view.clone();
        let row = page::row(
            "Keep these display settings?",
            &detail,
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(page::action_button("disp-keep", "Keep changes", true, false, true, &p, move |_, cx| {
                    v_keep.update(cx, |this, cx| {
                        if let Some(h) = &this.st.display.handle {
                            h.keep();
                        }
                        cx.notify();
                    });
                }))
                .child(page::action_button("disp-revert", "Revert", false, false, true, &p, move |_, cx| {
                    v_rev.update(cx, |this, cx| {
                        if let Some(h) = &this.st.display.handle {
                            h.revert();
                        }
                        cx.notify();
                    });
                })),
            &p,
        )
        .into_any_element();
        groups.push(page::group("Keep these display settings?", vec![row], &p).into_any_element());
    }

    // Arrangement group
    let duplicated = v.page.topology == Some(Topology::Duplicate);
    let mut arr_rows: Vec<AnyElement> = Vec::new();
    if duplicated {
        arr_rows.push(page::muted_row(
            "The screens show the same picture, so there is nothing to arrange.",
            &p,
        ));
    } else {
        let plan = v.plan();
        let sel = v
            .page
            .monitors
            .iter()
            .position(|m| m.id == v.selected)
            .unwrap_or(0);
        arr_rows.push(
            page::row_with(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(display_map::show(
                        &plan,
                        &v.page.monitors,
                        sel,
                        &v.primary,
                        &v.drag,
                        &p,
                        view.clone(),
                    ))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .child("Drag a screen to move it. Screens snap to each other's edges."),
                    ),
            )
            .into_any_element(),
        );
    }

    let id_rects: Vec<_> = v.page.monitors.iter().map(|m| (m.rect, m.number)).collect();
    arr_rows.push(
        page::row(
            "Identify",
            "Show each screen's number for a few seconds.",
            page::action_button("disp-identify", "Identify", false, false, true, &p, move |_, _| {
                identify::show(id_rects.clone());
            }),
            &p,
        )
        .into_any_element(),
    );

    if v.page.monitors.len() > 1 {
        let layout = v.page.topology.unwrap_or(Topology::Other);
        let busy = v.page.pending.is_some();
        let opts = [(Topology::Extend, "Extend"), (Topology::Duplicate, "Duplicate")];
        let v_topo = view.clone();
        arr_rows.push(
            page::row(
                "Multiple displays",
                "",
                page::segmented("disp-topology", layout, &opts, &p, move |next, _, cx| {
                    if next == layout || busy {
                        return;
                    }
                    v_topo.update(cx, |this, cx| {
                        if let Some(h) = &this.st.display.handle {
                            h.set_topology(next);
                        }
                        cx.notify();
                    });
                }),
                &p,
            )
            .into_any_element(),
        );
    }
    groups.push(page::group("Arrangement", arr_rows, &p).into_any_element());

    // Selected monitor section
    if let Some((idx, m)) = v
        .page
        .monitors
        .iter()
        .enumerate()
        .find(|(_, m)| m.id == v.selected)
    {
        let main = v.primary == m.id;
        let title = format!(
            "{} \u{b7} {}{}",
            m.number,
            m.name.trim(),
            if main { " \u{b7} main display" } else { "" }
        );
        let m_rows = monitor_rows(st, idx, m, &p, view.clone());
        groups.push(page::group(&title, m_rows, &p).into_any_element());
    }

    // Apply row
    groups.push(apply_group(st, &p, view));

    // Links group
    let link_rows = vec![
        link_row("disp-color-cpl", "Colour management", &p, |_, _| {
            let _ = std::process::Command::new("colorcpl.exe").spawn();
        }),
        link_row("disp-cleartype", "Adjust ClearType text", &p, |_, _| {
            let _ = std::process::Command::new("cttune.exe").spawn();
        }),
        page::muted_row(
            "Night light is kept by Windows in a private format, so it cannot be set from here.",
            &p,
        ),
    ];
    groups.push(page::group("More display settings", link_rows, &p).into_any_element());

    let mut col = div().w_full().flex().flex_col();
    for g in groups {
        col = col.child(g);
    }
    col.into_any_element()
}

fn monitor_rows(
    st: &State,
    idx: usize,
    m: &Monitor,
    p: &Palette,
    view: Entity<SettingsView>,
) -> Vec<AnyElement> {
    let v = &st.display;
    let staged = v.staged[idx].clone();
    let open_dd = st.open_dropdown.as_deref();
    let mut rows: Vec<AnyElement> = Vec::new();

    // Resolution
    let find_group = |c: &Change| m.groups.iter().find(|g| g.w == c.w && g.h == c.h);
    let label_fn = |g: &Group| {
        format!(
            "{}{}",
            g.label(),
            if g.recommended { " (recommended)" } else { "" }
        )
    };
    let shown_res = find_group(&staged)
        .map(label_fn)
        .unwrap_or_else(|| format!("{} \u{d7} {}", staged.w, staged.h));
    let res_items: Vec<(String, bool)> = m
        .groups
        .iter()
        .map(|g| (label_fn(g), g.w == staged.w && g.h == staged.h))
        .collect();
    let groups_c = m.groups.clone();
    let v_res = view.clone();
    rows.push(
        page::row(
            "Resolution",
            "",
            page::dropdown(
                gpui::SharedString::from(format!("disp-res-dd-{}", m.id)),
                &format!("disp-res-{}", m.id),
                open_dd,
                300.0,
                &shown_res,
                res_items,
                p,
                v_res.clone(),
                move |k, _, cx| {
                    let g = &groups_c[k];
                    let w = g.w;
                    let h = g.h;
                    let hz = modes::rate_for(g, staged.hz);
                    v_res.update(cx, |this, cx| {
                        if let Some(s) = this.st.display.staged.get_mut(idx) {
                            s.w = w;
                            s.h = h;
                            s.hz = hz;
                        }
                        cx.notify();
                    });
                },
            ),
            p,
        )
        .into_any_element(),
    );

    // Refresh rate
    let rates: Vec<u32> = find_group(&staged).map(|g| g.rates.clone()).unwrap_or_default();
    let hz_items: Vec<(String, bool)> = rates
        .iter()
        .map(|&r| (format!("{r} Hz"), r == staged.hz))
        .collect();
    let rates_c = rates.clone();
    let v_hz = view.clone();
    rows.push(
        page::row(
            "Refresh rate",
            "",
            page::dropdown(
                gpui::SharedString::from(format!("disp-hz-dd-{}", m.id)),
                &format!("disp-hz-{}", m.id),
                open_dd,
                PICKER_W,
                &format!("{} Hz", staged.hz),
                hz_items,
                p,
                v_hz.clone(),
                move |k, _, cx| {
                    let r = rates_c[k];
                    v_hz.update(cx, |this, cx| {
                        if let Some(s) = this.st.display.staged.get_mut(idx) {
                            s.hz = r;
                        }
                        cx.notify();
                    });
                },
            ),
            p,
        )
        .into_any_element(),
    );

    // Orientation
    let o = staged.orientation;
    let orient_items: Vec<(String, bool)> = Orientation::ALL
        .iter()
        .map(|opt| (opt.label().to_owned(), *opt == o))
        .collect();
    let v_or = view.clone();
    rows.push(
        page::row(
            "Orientation",
            "",
            page::dropdown(
                gpui::SharedString::from(format!("disp-or-dd-{}", m.id)),
                &format!("disp-or-{}", m.id),
                open_dd,
                PICKER_W,
                o.label(),
                orient_items,
                p,
                v_or.clone(),
                move |k, _, cx| {
                    let next_o = Orientation::ALL[k];
                    v_or.update(cx, |this, cx| {
                        if let Some(s) = this.st.display.staged.get_mut(idx) {
                            s.orientation = next_o;
                        }
                        cx.notify();
                    });
                },
            ),
            p,
        )
        .into_any_element(),
    );

    // Scale
    if let Some(sc) = m.scale {
        let now = v.scale.get(&m.id).copied().or(sc.current()).unwrap_or(100);
        let opts = sc.options().to_vec();
        let sc_items: Vec<(String, bool)> = opts
            .iter()
            .map(|&pct| {
                let tag = if Some(pct) == sc.recommended() {
                    " (recommended)"
                } else {
                    ""
                };
                (format!("{pct}%{tag}"), pct == now)
            })
            .collect();
        let mon_id = m.id.clone();
        let v_sc = view.clone();
        rows.push(
            page::row(
                "Scale",
                "",
                page::dropdown(
                    gpui::SharedString::from(format!("disp-scale-dd-{}", m.id)),
                    &format!("disp-scale-{}", m.id),
                    open_dd,
                    PICKER_W,
                    &format!("{now}%"),
                    sc_items,
                    p,
                    v_sc.clone(),
                    move |k, _, cx| {
                        let pct = opts[k];
                        let id = mon_id.clone();
                        v_sc.update(cx, |this, cx| {
                            this.st.display.scale.insert(id, pct);
                            cx.notify();
                        });
                    },
                ),
                p,
            )
            .into_any_element(),
        );
    }

    // HDR
    if let Some(hdr) = m.hdr {
        let on = v.hdr.get(&m.id).copied().unwrap_or(hdr.enabled);
        let mon_id = m.id.clone();
        let v_hdr = view.clone();
        rows.push(
            page::row(
                "HDR",
                "",
                page::toggle(
                    gpui::SharedString::from(format!("disp-hdr-{}", m.id)),
                    on,
                    false,
                    p,
                    move |next_on, _, cx| {
                        let id = mon_id.clone();
                        v_hdr.update(cx, |this, cx| {
                            this.st.display.hdr.insert(id, next_on);
                            cx.notify();
                        });
                    },
                ),
                p,
            )
            .into_any_element(),
        );
    }

    // Brightness
    if let Some(screen) = v.screens.iter().find(|s| s.id == m.id) {
        let mon_id = m.id.clone();
        let v_br = view.clone();
        rows.push(
            page::stacked(
                screen.label(),
                screen.hint().unwrap_or(""),
                div().w_full().flex().child(level_slider(
                    gpui::SharedString::from(format!("disp-br-{}", m.id)),
                    500 + idx as u64,
                    screen.percent as f32 / 100.0,
                    false,
                    p,
                    move |lvl, _, cx| {
                        let pct = (lvl * 100.0).round() as u8;
                        let id = mon_id.clone();
                        v_br.update(cx, |this, cx| {
                            if let Some(b) = &this.st.display.brightness {
                                b.set(&id, pct);
                            }
                            if let Some(s) = this.st.display.screens.iter_mut().find(|s| s.id == id) {
                                s.percent = pct;
                            }
                            cx.notify();
                        });
                    },
                )),
                p,
            )
            .into_any_element(),
        );
    }

    // Main display button
    if v.primary != m.id {
        let mon_id = m.id.clone();
        let v_main = view;
        rows.push(
            page::row(
                "Main display",
                "Where the taskbar and new windows start.",
                page::action_button(
                    gpui::SharedString::from(format!("disp-main-{}", m.id)),
                    "Make this my main display",
                    false,
                    false,
                    true,
                    p,
                    move |_, cx| {
                        let id = mon_id.clone();
                        v_main.update(cx, |this, cx| {
                            this.st.display.primary = id;
                            this.st.display.settle_positions();
                            cx.notify();
                        });
                    },
                ),
                p,
            )
            .into_any_element(),
        );
    }

    rows
}

fn apply_group(st: &State, p: &Palette, view: Entity<SettingsView>) -> AnyElement {
    let v = &st.display;
    let plan = v.plan();
    let fits = model::plan_valid(&plan);
    let busy = v.page.pending.is_some();
    let dirty = v.dirty();
    let mut detail = String::new();
    if dirty && !fits {
        detail.push_str("The screens must touch along an edge without overlapping.");
    }
    if let Some(n) = &v.page.notice {
        if !detail.is_empty() {
            detail.push('\n');
        }
        detail.push_str(n);
    }

    let v_reset = view.clone();
    let v_apply = view;
    let row = page::row(
        "Apply changes",
        &detail,
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(page::action_button("disp-apply", "Apply", true, false, dirty && fits && !busy, p, move |_, cx| {
                v_apply.update(cx, |this, cx| {
                    let dv = &mut this.st.display;
                    let Some(h) = dv.handle.clone() else { return };
                    let plan = dv.plan();
                    for m in &dv.page.monitors {
                        if let Some(sc) = dv.scale_wanted(m) {
                            h.set_scale(&m.id, sc);
                        }
                        if let Some(on) = dv.hdr_wanted(m) {
                            h.set_hdr(&m.id, on);
                        }
                    }
                    if dv.mode_dirty(&plan) {
                        h.apply(dv.staged.clone(), &dv.primary);
                    } else {
                        dv.scale.clear();
                        dv.hdr.clear();
                        h.refresh();
                    }
                    cx.notify();
                });
            }))
            .child(page::action_button("disp-reset", "Reset", false, false, dirty, p, move |_, cx| {
                v_reset.update(cx, |this, cx| {
                    let mons = this.st.display.page.monitors.clone();
                    this.st.display.reset_to(&mons);
                    cx.notify();
                });
            })),
        p,
    )
    .into_any_element();

    page::group("Apply", vec![row], p).into_any_element()
}
