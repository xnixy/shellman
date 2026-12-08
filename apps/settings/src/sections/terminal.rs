//! Terminal: default profile, font, 16-colour palette, scrollback, copy-on-select,
//! new-instance behaviour, Open Terminal here target, and Windows Terminal console handoff.

use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, px, AnyElement, AppContext, Context, Entity, IntoElement, ParentElement, Styled, Window};
use shellman_core::terminal::file::{File, COLOR_SCHEMES};
use shellman_core::terminal::{handoff, Choice, Which};
use shellman_gpui::slider;
use shellman_gpui::TextField;
use std::sync::mpsc::{channel, Receiver};

const CONTROL_W: f32 = 260.0;
const SCROLLBACK: [u64; 4] = [2_000, 10_000, 50_000, 100_000];
const FONT_MIN: f32 = 8.0;
const FONT_MAX: f32 = 24.0;

#[derive(Default)]
pub struct TerminalView {
    file: Option<File>,
    profiles: Vec<String>,
    family: String,
    custom: String,
    handoff: Option<handoff::State>,
    wt_installed: bool,
    switching: Option<Receiver<Result<String, String>>>,
    note: Option<String>,
    family_field: Option<Entity<TextField>>,
    custom_field: Option<Entity<TextField>>,
}

impl TerminalView {
    pub fn stop(&mut self) {
        *self = Self::default();
    }

    fn ensure_loaded(&mut self, cx: &mut Context<SettingsView>, palette: shellman_gpui::theme::Palette) {
        if self.file.is_none() {
            let f = File::load();
            self.family = f.font_family().to_owned();
            self.custom = f.choice().custom_terminal;
            self.profiles = shellman_core::terminal::profiles::detect().names();
            self.handoff = Some(handoff::current());
            self.wt_installed = handoff::windows_terminal_installed();
            self.file = Some(f);
        }
        if self.family_field.is_none() {
            let init = self.family.clone();
            self.family_field = Some(cx.new(|cx| TextField::new(init, "Cascadia Mono", palette, cx)));
        }
        if self.custom_field.is_none() {
            let init = self.custom.clone();
            self.custom_field = Some(cx.new(|cx| {
                TextField::new(init, "\"C:\\Tools\\wezterm.exe\" start --cwd {dir}", palette, cx)
            }));
        }
    }

    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.switching else { return false };
        if let Ok(res) = rx.try_recv() {
            self.switching = None;
            self.handoff = Some(handoff::current());
            if let Err(e) = res {
                self.note = Some(e);
            }
            return true;
        }
        false
    }
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;
    st.terminal.ensure_loaded(cx, p);
    st.terminal.poll();

    let Some(f) = st.terminal.file.clone() else {
        return div().into_any_element();
    };

    // Sync edited text fields to settings file on blur/change.
    if let Some(fam_entity) = &st.terminal.family_field {
        let fam_text = fam_entity.read(cx).text().to_owned();
        if fam_text != st.terminal.family {
            st.terminal.family = fam_text.clone();
            let trimmed = fam_text.trim().to_owned();
            if trimmed != f.font_family() {
                if let Some(file_mut) = st.terminal.file.as_mut() {
                    file_mut.set("font_family", trimmed.as_str());
                    let cloned = file_mut.clone();
                    st.saver.run(move || cloned.save());
                }
            }
        }
    }
    if let Some(cust_entity) = &st.terminal.custom_field {
        let cust_text = cust_entity.read(cx).text().to_owned();
        if cust_text != st.terminal.custom {
            st.terminal.custom = cust_text.clone();
            let mut choice: Choice = f.choice();
            let trimmed = cust_text.trim().to_owned();
            if choice.default_terminal == Which::Custom && trimmed != choice.custom_terminal {
                choice.custom_terminal = trimmed;
                if let Some(file_mut) = st.terminal.file.as_mut() {
                    file_mut.set_choice(&choice);
                    let cloned = file_mut.clone();
                    st.saver.run(move || cloned.save());
                }
            }
        }
    }

    let f = st.terminal.file.clone().unwrap();

    // Profile + Font + Colours group
    let current_prof = f.default_profile();
    let prof_items: Vec<(String, bool)> = st
        .terminal
        .profiles
        .iter()
        .map(|name| (name.clone(), name.eq_ignore_ascii_case(&current_prof)))
        .collect();
    let prof_list = st.terminal.profiles.clone();
    let v_prof = view.clone();
    let prof_row = page::row(
        "Default profile",
        "What a new tab runs.",
        page::dropdown(
            "term-profile-dd",
            "term-profile",
            st.open_dropdown.as_deref(),
            CONTROL_W,
            &current_prof,
            prof_items,
            &p,
            v_prof.clone(),
            move |idx, _, cx| {
                if let Some(name) = prof_list.get(idx).cloned() {
                    v_prof.update(cx, |this, cx| {
                        if let Some(fm) = this.st.terminal.file.as_mut() {
                            fm.set("default_profile", name.as_str());
                            let cloned = fm.clone();
                            this.st.saver.run(move || cloned.save());
                        }
                        cx.notify();
                    });
                }
            },
        ),
        &p,
    )
    .into_any_element();

    let fam_field = st.terminal.family_field.clone().unwrap();
    let font_fam_row = page::row(
        "Family",
        "Empty for Cascadia Mono (then Cascadia Code, then Consolas).",
        div().w(px(CONTROL_W)).child(fam_field),
        &p,
    )
    .into_any_element();

    let pt = f.font_size().clamp(FONT_MIN, FONT_MAX);
    let at = (pt - FONT_MIN) / (FONT_MAX - FONT_MIN);
    let view_sz = view.clone();
    let size_row = page::row(
        "Size",
        "",
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div().w(px(180.)).child(slider::slider(
                    "term-font-size",
                    1,
                    at,
                    false,
                    p.accent,
                    &p,
                    move |a, _, cx| {
                        let new_pt = (FONT_MIN + a * (FONT_MAX - FONT_MIN)).round();
                        view_sz.update(cx, |this, cx| {
                            if let Some(fm) = this.st.terminal.file.as_mut() {
                                if (fm.font_size() - new_pt).abs() >= 0.5 {
                                    fm.set("font_size", new_pt);
                                    let cloned = fm.clone();
                                    this.st.saver.run(move || cloned.save());
                                }
                            }
                            cx.notify();
                        });
                    },
                )),
            )
            .child(
                div()
                    .w(px(46.))
                    .text_size(px(12.5))
                    .text_color(p.muted)
                    .child(format!("{pt:.0} pt")),
            ),
        &p,
    )
    .into_any_element();

    let cur_scheme = f.color_scheme();
    let shown_scheme = COLOR_SCHEMES
        .iter()
        .find(|(n, _)| *n == cur_scheme)
        .map_or(COLOR_SCHEMES[0].1, |(_, label)| label);
    let scheme_items: Vec<(String, bool)> = COLOR_SCHEMES
        .iter()
        .map(|(n, label)| ((*label).to_owned(), *n == cur_scheme))
        .collect();
    let view_col = view.clone();
    let colours_row = page::row(
        "Colours",
        "The 16 colours programs use. Text in them is kept readable on the glass.",
        page::dropdown(
            "term-colours-dd",
            "term-colours",
            st.open_dropdown.as_deref(),
            CONTROL_W,
            shown_scheme,
            scheme_items,
            &p,
            view_col.clone(),
            move |idx, _, cx| {
                let name = COLOR_SCHEMES[idx].0;
                view_col.update(cx, |this, cx| {
                    if let Some(fm) = this.st.terminal.file.as_mut() {
                        fm.set("color_scheme", name);
                        let cloned = fm.clone();
                        this.st.saver.run(move || cloned.save());
                    }
                    cx.notify();
                });
            },
        ),
        &p,
    )
    .into_any_element();

    // History + behaviour
    let cur_sb = f.scrollback();
    let mut sb_opts: Vec<(u64, String)> = SCROLLBACK.iter().map(|&n| (n, group_digits(n))).collect();
    if !SCROLLBACK.contains(&cur_sb) {
        sb_opts.push((cur_sb, group_digits(cur_sb)));
        sb_opts.sort_by_key(|o| o.0);
    }
    let sb_refs: Vec<(u64, &str)> = sb_opts.iter().map(|(n, s)| (*n, s.as_str())).collect();
    let view_sb = view.clone();
    let history_row = page::row(
        "Lines of history kept",
        "",
        page::segmented("term-scrollback", cur_sb, &sb_refs, &p, move |lines, _, cx| {
            view_sb.update(cx, |this, cx| {
                if let Some(fm) = this.st.terminal.file.as_mut() {
                    fm.set("scrollback", lines);
                    let cloned = fm.clone();
                    this.st.saver.run(move || cloned.save());
                }
                cx.notify();
            });
        }),
        &p,
    )
    .into_any_element();

    let view_copy = view.clone();
    let copy_row = page::row(
        "Copy text as soon as it is selected",
        "",
        page::toggle(
            "term-copy-on-select",
            f.copy_on_select(),
            false,
            &p,
            move |on, _, cx| {
                view_copy.update(cx, |this, cx| {
                    if let Some(fm) = this.st.terminal.file.as_mut() {
                        fm.set("copy_on_select", on);
                        let cloned = fm.clone();
                        this.st.saver.run(move || cloned.save());
                    }
                    cx.notify();
                });
            },
        ),
        &p,
    )
    .into_any_element();

    let is_tab = f.new_instance() == "tab";
    let view_inst = view.clone();
    let new_inst_row = page::row(
        "New terminal opens in",
        "Starting the terminal while one is open.",
        page::segmented(
            "term-new-instance",
            is_tab,
            &[(false, "A new window"), (true, "A new tab")],
            &p,
            move |tab, _, cx| {
                view_inst.update(cx, |this, cx| {
                    if let Some(fm) = this.st.terminal.file.as_mut() {
                        fm.set("new_instance", if tab { "tab" } else { "window" });
                        let cloned = fm.clone();
                        this.st.saver.run(move || cloned.save());
                    }
                    cx.notify();
                });
            },
        ),
        &p,
    )
    .into_any_element();

    // Open Terminal here + Console handoff
    let choice: Choice = f.choice();
    let mut open_rows: Vec<AnyElement> = Vec::new();
    let view_open = view.clone();
    open_rows.push(
        page::row(
            "Open Terminal here uses",
            "What the desktop's and Files' \u{201C}Open Terminal here\u{201D} start.",
            page::segmented(
                "term-open-with",
                choice.default_terminal,
                &[
                    (Which::Shellman, "shellman Terminal"),
                    (Which::WindowsTerminal, "Windows Terminal"),
                    (Which::Custom, "A command"),
                ],
                &p,
                move |which, _, cx| {
                    view_open.update(cx, |this, cx| {
                        if let Some(fm) = this.st.terminal.file.as_mut() {
                            let mut c = fm.choice();
                            c.default_terminal = which;
                            fm.set_choice(&c);
                            let cloned = fm.clone();
                            this.st.saver.run(move || cloned.save());
                        }
                        cx.notify();
                    });
                },
            ),
            &p,
        )
        .into_any_element(),
    );

    if choice.default_terminal == Which::Custom {
        let cust_field = st.terminal.custom_field.clone().unwrap();
        open_rows.push(
            page::row(
                "Command line",
                "{dir} is the folder.",
                div().w(px(340.)).child(cust_field),
                &p,
            )
            .into_any_element(),
        );
    }

    let state = st.terminal.handoff.clone().unwrap_or(handoff::State::WindowsDecides);
    let busy = st.terminal.switching.is_some();
    let exe = shellman_core::terminal::shellman_exe();
    let handoff_on = state.is_shellman();
    let can = !busy && exe.is_some() && (st.terminal.wt_installed || handoff_on);
    let handoff_line = if busy {
        "Changing it\u{2026}".to_owned()
    } else if exe.is_none() {
        "shellman-terminal.exe is not beside Settings, so this cannot change here.".to_owned()
    } else if !st.terminal.wt_installed && !handoff_on {
        format!("{} Windows Terminal is not installed.", state.describe())
    } else {
        state.describe().to_owned()
    };

    let view_ho = view.clone();
    open_rows.push(
        page::row(
            "Use shellman Terminal for all console programs",
            "Needs Windows Terminal installed: its console host hands each console over.",
            page::toggle(
                "term-console-handoff",
                handoff_on,
                !can,
                &p,
                move |next_on, _, cx| {
                    let Some(exe) = shellman_core::terminal::shellman_exe() else {
                        return;
                    };
                    let (tx, rx) = channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(handoff::switch(&exe, next_on));
                    });
                    view_ho.update(cx, |this, cx| {
                        this.st.terminal.switching = Some(rx);
                        this.st.terminal.note = None;
                        cx.notify();
                    });
                },
            ),
            &p,
        )
        .into_any_element(),
    );
    open_rows.push(page::muted_row(&handoff_line, &p));
    if let Some(note) = &st.terminal.note {
        open_rows.push(page::note_row(note, Some(false), &p));
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("Profile and font", vec![prof_row, font_fam_row, size_row, colours_row], &p))
        .child(page::group("History and behaviour", vec![history_row, copy_row, new_inst_row], &p))
        .child(page::group("Opening Terminal", open_rows, &p))
        .into_any_element()
}

/// 100000 as "100 000".
fn group_digits(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{2009}');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_are_grouped() {
        assert_eq!(group_digits(1_000), "1\u{2009}000");
        assert_eq!(group_digits(100_000), "100\u{2009}000");
        assert_eq!(group_digits(500), "500");
    }

    #[test]
    fn the_size_slider_stays_within_what_the_terminal_takes() {
        use shellman_core::terminal::file;
        assert!(file::MIN_PT <= FONT_MIN && FONT_MAX <= file::MAX_PT);
    }
}
