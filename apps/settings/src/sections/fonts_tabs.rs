//! The Fonts page's other tabs: Preview, Weights, Tune, Coverage, and Backups.

use super::fonts_logic::{self, PARTS, WEIGHT_ROWS};
use super::fonts_preview;
use super::fonts_view::{Confirm, FontsView};
use crate::app::SettingsView;
use crate::page;
use gpui::{div, px, AnyElement, Context, Entity, IntoElement, ParentElement, Styled};
use shellman_gpui::slider;
use shellman_gpui::theme::Palette;
use shellman_sysfont::fonts::catalog::Origin;
use shellman_sysfont::machine;
use shellman_sysfont::plan::{self, FaceChoice};
use shellman_sysfont::{settings, system};

fn need_family(v: &FontsView) -> bool {
    v.family().is_some()
}

fn no_family_group(v: &FontsView, p: &Palette) -> gpui::Div {
    let msg = if v.page.catalog.is_none() {
        "Reading the installed fonts..."
    } else {
        "Choose a font on the Fonts tab first."
    };
    page::group("", vec![page::muted_row(msg, p)], p)
}

pub fn preview(
    v: &mut FontsView,
    p: &Palette,
    view: Entity<SettingsView>,
    _cx: &mut Context<SettingsView>,
) -> gpui::Div {
    if !need_family(v) {
        return no_family_group(v, p);
    }
    let name = v.family().map(|f| f.name.clone()).unwrap_or_default();
    let v_cmp = view;
    let mut rows: Vec<AnyElement> = vec![page::row(
        "Show text in",
        "",
        page::segmented(
            "fonts-preview-cmp",
            v.compare,
            &[(false, name.as_str()), (true, "Segoe UI now")],
            p,
            move |cmp, _, cx| {
                v_cmp.update(cx, |this, cx| {
                    this.st.fonts.compare = cmp;
                    cx.notify();
                });
            },
        ),
        p,
    )
    .into_any_element()];

    let faces = v.faces(v.compare);
    if (!v.preview_ready() && !v.compare) || !faces.is_ready() {
        rows.push(page::muted_row(
            &format!("Building {name} the way Windows would get it..."),
            p,
        ));
        return page::group("Preview", rows, p);
    }

    rows.push(page::row_with(fonts_preview::explorer(&faces, p)).into_any_element());
    rows.push(page::row_with(fonts_preview::settings_page(&faces, p)).into_any_element());
    for problem in &v.preview_problems {
        rows.push(page::note_row(problem, Some(false), p));
    }

    page::group("Preview", rows, p)
}

pub fn weights(
    v: &mut FontsView,
    open_dropdown: Option<&str>,
    p: &Palette,
    view: Entity<SettingsView>,
    _cx: &mut Context<SettingsView>,
) -> gpui::Div {
    if !need_family(v) {
        return no_family_group(v, p);
    }
    let Some(family) = v.family().cloned() else {
        return div();
    };
    let faces = v.faces(false);

    let mut col = div().w_full().flex().flex_col();
    if faces.is_ready() {
        col = col.child(page::group(
            "Preview",
            vec![page::row_with(fonts_preview::weights(&faces, p)).into_any_element()],
            p,
        ));
    }

    let mut rows: Vec<AnyElement> = vec![page::muted_row(
        "Each Segoe UI weight gets the closest face. A variable font is set to the exact weight; a face picked here is used instead.",
        p,
    )];

    for (idx, (label, weight, italic)) in WEIGHT_ROWS.iter().copied().enumerate() {
        let key = plan::override_key(weight, italic);
        let mapped = plan::map(&family, weight, italic, None, &v.settings.overrides, &v.settings.tune);
        let now = mapped.as_ref().map(|m| m.describe()).unwrap_or_else(|| "None".into());
        let by_hand = v.settings.overrides.contains_key(&key);
        let shown = if by_hand {
            now.clone()
        } else {
            format!("Automatic: {now}")
        };

        let mut dd_items: Vec<(String, bool)> = vec![("Automatic".to_string(), !by_hand)];
        dd_items.extend(family.faces.iter().map(|face| {
            let picked = v
                .settings
                .overrides
                .get(&key)
                .is_some_and(|c| c.path == face.path && c.index == face.index);
            let text = if face.is_variable() {
                format!("{} (variable)", face.style)
            } else {
                face.style.clone()
            };
            (text, picked)
        }));

        let fam_faces = family.faces.clone();
        let key_c = key.clone();
        let v_w = view.clone();
        rows.push(
            page::row(
                label,
                "",
                page::dropdown(
                    gpui::SharedString::from(format!("font-w-dd-{idx}")),
                    &format!("font-w-{key}"),
                    open_dropdown,
                    260.0,
                    &shown,
                    dd_items,
                    p,
                    v_w.clone(),
                    move |k, _, cx| {
                        let k_key = key_c.clone();
                        let choice_opt = if k == 0 {
                            None
                        } else {
                            let face = &fam_faces[k - 1];
                            let wt = face.is_variable().then_some(weight as f32);
                            Some(FaceChoice {
                                path: face.path.clone(),
                                index: face.index,
                                weight: wt,
                            })
                        };
                        v_w.update(cx, |this, cx| {
                            if let Some(ch) = choice_opt {
                                this.st.fonts.settings.overrides.insert(k_key, ch);
                            } else {
                                this.st.fonts.settings.overrides.remove(&k_key);
                            }
                            this.st.fonts.save();
                            cx.notify();
                        });
                    },
                ),
                p,
            )
            .into_any_element(),
        );
    }

    col.child(page::group("Weights", rows, p))
}

pub fn tune(
    v: &mut FontsView,
    p: &Palette,
    view: Entity<SettingsView>,
    _cx: &mut Context<SettingsView>,
) -> gpui::Div {
    let size = v.settings.tune.size;
    let v_sz = view.clone();
    let v_lh = view.clone();
    let v_it = view.clone();

    let letter_rows = vec![
        page::row(
            "Glyph size",
            "For fonts that look small next to Segoe UI.",
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().w(px(190.)).child(slider::slider(
                    "fonts-tune-size",
                    201,
                    fonts_logic::slider_from_size(size),
                    false,
                    p.accent,
                    p,
                    move |t, _, cx| {
                        let new = fonts_logic::size_from_slider(t);
                        v_sz.update(cx, |this, cx| {
                            if this.st.fonts.settings.tune.size != new {
                                this.st.fonts.settings.tune.size = new;
                                this.st.fonts.save();
                                cx.notify();
                            }
                        });
                    },
                )))
                .child(div().w(px(48.)).text_size(px(12.5)).text_color(p.muted).child(format!("{size}%"))),
            p,
        )
        .into_any_element(),
        page::row(
            "Match Segoe UI's line height",
            "So text sits right in buttons and menus made for Segoe UI.",
            page::toggle("fonts-tune-lh", v.settings.tune.match_line_height, false, p, move |on, _, cx| {
                v_lh.update(cx, |this, cx| {
                    this.st.fonts.settings.tune.match_line_height = on;
                    this.st.fonts.save();
                    cx.notify();
                });
            }),
            p,
        )
        .into_any_element(),
        page::row(
            "Slant the upright face for missing italics",
            "",
            page::toggle("fonts-tune-it", v.settings.tune.synth_italic, false, p, move |on, _, cx| {
                v_it.update(cx, |this, cx| {
                    this.st.fonts.settings.tune.synth_italic = on;
                    this.st.fonts.save();
                    cx.notify();
                });
            }),
            p,
        )
        .into_any_element(),
    ];

    let sizes = &v.settings.text_sizes;
    let pts = [
        ("title", "Title bars", sizes.title, 0usize),
        ("menu", "Menus", sizes.menu, 1),
        ("message", "Message boxes", sizes.message, 2),
        ("status", "Tooltips and status bars", sizes.status, 3),
        ("icon", "Icon labels", sizes.icon, 4),
    ];
    let mut pt_rows: Vec<AnyElement> = Vec::new();
    for (id_s, label, val, idx) in pts {
        let v_p = view.clone();
        pt_rows.push(
            page::row(
                label,
                "",
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().w(px(190.)).child(slider::slider(
                        gpui::SharedString::from(format!("fonts-pt-{id_s}")),
                        210 + idx as u64,
                        fonts_logic::slider_from_points(val),
                        false,
                        p.accent,
                        p,
                        move |t, _, cx| {
                            let new = fonts_logic::points_from_slider(t);
                            v_p.update(cx, |this, cx| {
                                let ts = &mut this.st.fonts.settings.text_sizes;
                                let slot = match idx {
                                    0 => &mut ts.title,
                                    1 => &mut ts.menu,
                                    2 => &mut ts.message,
                                    3 => &mut ts.status,
                                    _ => &mut ts.icon,
                                };
                                if (*slot - new).abs() > 0.01 {
                                    *slot = new;
                                    this.st.fonts.save();
                                    cx.notify();
                                }
                            });
                        },
                    )))
                    .child(div().w(px(48.)).text_size(px(12.5)).text_color(p.muted).child(format!("{val:.1} pt"))),
                p,
            )
            .into_any_element(),
        );
    }
    pt_rows.push(page::muted_row(
        "Windows 11 has no setting for these; 9 pt is Windows' own size.",
        p,
    ));

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("Letters", letter_rows, p))
        .child(page::group("Window text, in points", pt_rows, p))
}

pub fn coverage(
    v: &mut FontsView,
    p: &Palette,
    view: Entity<SettingsView>,
    _cx: &mut Context<SettingsView>,
) -> gpui::Div {
    let mut part_rows: Vec<AnyElement> = Vec::new();
    for (idx, part) in PARTS.iter().enumerate() {
        let on = (part.get)(&v.settings.layers);
        let detail = format!("{}\nNeeds: {}", part.what, part.needs);
        let v_p = view.clone();
        part_rows.push(
            page::row(
                part.label,
                &detail,
                page::toggle(
                    gpui::SharedString::from(format!("fonts-cov-{idx}")),
                    on,
                    false,
                    p,
                    move |next_on, _, cx| {
                        v_p.update(cx, |this, cx| {
                            (PARTS[idx].set)(&mut this.st.fonts.settings.layers, next_on);
                            this.st.fonts.save();
                            cx.notify();
                        });
                    },
                ),
                p,
            )
            .into_any_element(),
        );
    }
    if let Some(family) = v.family() {
        if family.origin == Origin::Added && v.settings.layers.window_text && !v.settings.layers.segoe {
            part_rows.push(page::note_row(
                &format!(
                    "{} is not installed, so window text can use it only with Apps and File Explorer on.",
                    family.name
                ),
                Some(false),
                p,
            ));
        }
    }

    let kept_rows = vec![
        page::row(
            "Icons, emoji and symbols keep Windows' fonts",
            "Segoe Fluent Icons, Segoe MDL2 Assets, Segoe UI Emoji, Segoe UI Symbol and Segoe UI Historic are left alone, so buttons and emoji never turn into boxes. Letters the new font lacks, like Chinese or Arabic, still come from Windows' own fonts.",
            div(),
            p,
        )
        .into_any_element(),
    ];

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("Parts of Windows", part_rows, p))
        .child(page::group("Kept as they are", kept_rows, p))
}

pub fn backups(
    v: &mut FontsView,
    p: &Palette,
    view: Entity<SettingsView>,
    _cx: &mut Context<SettingsView>,
) -> gpui::Div {
    let s = v.page.status.clone();
    let can = s.current.is_some() || v.page.window_text_ours;
    let detail = if s.backup {
        "Windows' original entries are saved, and are what Restore puts back."
    } else {
        "Saved before the first change to apps or the shell."
    };
    let v_rst = view.clone();
    let win_font_rows = vec![page::row(
        "Restore Segoe UI",
        detail,
        page::action_button(
            "fonts-bk-restore",
            "Restore Segoe UI",
            true,
            false,
            can && !v.busy(),
            p,
            move |_, cx| {
                v_rst.update(cx, |this, cx| {
                    this.st.fonts.confirm = Some(Confirm::Restore);
                    cx.notify();
                });
            },
        ),
        p,
    )
    .into_any_element()];

    let current = s.current.as_ref().map(|a| a.generation.clone());
    let earlier: Vec<_> = s
        .history
        .iter()
        .filter(|a| Some(&a.generation) != current.as_ref())
        .collect();
    let mut again_rows: Vec<AnyElement> = Vec::new();
    if earlier.is_empty() {
        again_rows.push(page::muted_row(
            "Fonts used for apps and the shell show up here, ready to use again.",
            p,
        ));
    } else {
        for (idx, applied) in earlier.iter().enumerate() {
            let det = format!("{}, {}", applied.summary, system::local_stamp(applied.applied_at));
            let saved = v.page.reusable.contains(&applied.generation);
            let gen_id = applied.generation.clone();
            let v_ag = view.clone();
            again_rows.push(
                page::row(
                    &applied.family,
                    &det,
                    page::action_button(
                        ("fonts-reuse", idx),
                        "Use again",
                        false,
                        false,
                        saved && !v.busy(),
                        p,
                        move |_, cx| {
                            let g = gen_id.clone();
                            v_ag.update(cx, |this, cx| {
                                this.st.fonts.reuse(&g);
                                cx.notify();
                            });
                        },
                    ),
                    p,
                )
                .into_any_element(),
            );
        }
    }

    let reg = machine::restore_reg_path();
    let reg_detail = format!(
        "{}\nIf Windows ever looks wrong, double-click it and restart: it puts Windows' fonts back without shellman, even from Safe Mode.",
        reg.display()
    );
    let reg_parent = reg.parent().map(std::path::Path::to_path_buf);
    let reg_ok = reg_parent.as_ref().is_some_and(|d| d.is_dir());
    let reg_rows = vec![page::row(
        "Restore file",
        &reg_detail,
        page::action_button(
            "fonts-reg-open",
            "Open in Files",
            false,
            false,
            reg_ok,
            p,
            move |_, _| {
                if let Some(dir) = &reg_parent {
                    open_in_files(dir);
                }
            },
        ),
        p,
    )
    .into_any_element()];

    let v_chk = view;
    let mut signin_rows = vec![page::row(
        "Check the font when I sign in",
        "Sets window text again if a theme change reset it, and opens this page if a Windows update put Segoe UI back. It runs for a moment and ends.",
        page::toggle("fonts-signin-chk", v.page.check_on, false, p, move |on, _, cx| {
            v_chk.update(cx, |this, cx| {
                this.st.fonts.set_check(on);
                cx.notify();
            });
        }),
        p,
    )
    .into_any_element()];

    if v.page.fontman_check_on {
        signin_rows.push(page::note_row(
            "Fontman's own check is still on (the Fontman value under Run). Once this one is on, it can be turned off in Fontman.",
            Some(false),
            p,
        ));
    }
    if settings::dry_run() {
        signin_rows.push(page::muted_row(
            "Dry run: this switch changes a stand-in, not the Run key.",
            p,
        ));
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("Windows' own font", win_font_rows, p))
        .child(page::group("Use again", again_rows, p))
        .child(page::group("Restore file", reg_rows, p))
        .child(page::group("At sign-in", signin_rows, p))
}

fn open_in_files(dir: &std::path::Path) {
    let files = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("shellman-files.exe")));
    if let Some(files) = files.filter(|f| f.is_file()) {
        let _ = std::process::Command::new(files).arg(dir).spawn();
    }
}
