//! Appearance: theme (Windows / Light / Dark / Custom hex), accent colour, window glass
//! style, glass clarity, default sidebar fold, matching window frames, icon packs, and Firefox.

use super::{firefox, icon_pack};
use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, px, AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Rgba, StatefulInteractiveElement, Styled, Window};
use shellman_gpui::components::swatch_button;
use shellman_gpui::slider;
use shellman_gpui::TextField;
use shellman_ui::appearance::Rails;
use shellman_ui::theme::window_style::{self, Conditions, ThemeChoice, WindowStyle};
use shellman_ui::theme::{self, format_hex_rgb, parse_hex_rgb, AccentChoice, CustomThemeColors, PRESETS};

const STARTERS: [(&str, CustomThemeColors); 4] = [
    ("Mocha", CustomThemeColors::dark_preset()),
    ("Latte", CustomThemeColors::light_preset()),
    (
        "Nord",
        CustomThemeColors {
            bg: [0x2e, 0x34, 0x40],
            surface: [0x3b, 0x42, 0x52],
            text: [0xec, 0xef, 0xf4],
            accent: [0x88, 0xc0, 0xd0],
        },
    ),
    (
        "Tokyo Night",
        CustomThemeColors {
            bg: [0x1a, 0x1b, 0x26],
            surface: [0x24, 0x28, 0x3b],
            text: [0xc0, 0xca, 0xf5],
            accent: [0x7a, 0xa2, 0xf7],
        },
    ),
];

fn rgb_to_rgba(rgb: [u8; 3]) -> Rgba {
    Rgba {
        r: rgb[0] as f32 / 255.0,
        g: rgb[1] as f32 / 255.0,
        b: rgb[2] as f32 / 255.0,
        a: 1.0,
    }
}

fn ensure_hex_fields(st: &mut State, cx: &mut Context<SettingsView>) {
    if st.custom_hex_fields.is_some() {
        return;
    }
    let p = st.palette;
    let c = st.look.custom_theme;
    let f0 = cx.new(|cx| TextField::new(format_hex_rgb(c.bg), "#050507", p, cx));
    let f1 = cx.new(|cx| TextField::new(format_hex_rgb(c.surface), "#111116", p, cx));
    let f2 = cx.new(|cx| TextField::new(format_hex_rgb(c.text), "#f2f4f8", p, cx));
    let f3 = cx.new(|cx| TextField::new(format_hex_rgb(c.accent), "#89b4fa", p, cx));
    st.custom_hex_fields = Some([f0, f1, f2, f3]);
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;

    // 1. Theme & Custom hex editor
    let theme_opts = ThemeChoice::ALL.map(|t| (t, t.label()));
    let mut theme_rows: Vec<AnyElement> = vec![page::row(
        "Theme",
        "Follow Windows light or dark mode, lock one, or enter custom hex tokens.",
        page::segmented("app-theme-choice", st.look.theme, &theme_opts, &p, {
            let v = view.clone();
            move |val, _, cx| {
                v.update(cx, |this, cx| {
                    this.st.look.theme = val;
                    this.st.apply_look();
                    this.st.save_look();
                    cx.notify();
                });
            }
        }),
        &p,
    )
    .into_any_element()];

    if st.look.theme == ThemeChoice::Custom {
        ensure_hex_fields(st, cx);
        let fields = st.custom_hex_fields.clone().unwrap();

        let mut presets_row = div().flex().flex_wrap().gap(px(8.));
        for (idx, (label, colors)) in STARTERS.iter().copied().enumerate() {
            let active = st.look.custom_theme == colors;
            let v = view.clone();
            let f_arr = fields.clone();
            presets_row = presets_row.child(
                div()
                    .id(("custom-starter", idx))
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(999.))
                    .cursor_pointer()
                    .bg(if active { p.accent_bg } else { p.surface0 })
                    .border_1()
                    .border_color(if active { p.accent_border } else { p.border })
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .on_click(move |_, _, cx| {
                        f_arr[0].update(cx, |f, cx| f.set_text(format_hex_rgb(colors.bg), cx));
                        f_arr[1].update(cx, |f, cx| f.set_text(format_hex_rgb(colors.surface), cx));
                        f_arr[2].update(cx, |f, cx| f.set_text(format_hex_rgb(colors.text), cx));
                        f_arr[3].update(cx, |f, cx| f.set_text(format_hex_rgb(colors.accent), cx));
                        v.update(cx, |this, cx| {
                            this.st.look.custom_theme = colors;
                            this.st.apply_look();
                            this.st.save_look();
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .w(px(10.))
                            .h(px(10.))
                            .rounded(px(5.))
                            .bg(rgb_to_rgba(colors.bg))
                            .border_1()
                            .border_color(rgb_to_rgba(colors.accent)),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(if active { p.accent_text } else { p.text })
                            .child(label),
                    ),
            );
        }
        theme_rows.push(page::stacked("Starter palettes", "", presets_row, &p).into_any_element());

        let labels = ["Background", "Surface", "Text", "Accent"];
        let current_rgb = [
            st.look.custom_theme.bg,
            st.look.custom_theme.surface,
            st.look.custom_theme.text,
            st.look.custom_theme.accent,
        ];
        let mut hex_grid = div().w_full().flex().flex_wrap().gap(px(10.));
        for i in 0..4 {
            let typed = fields[i].read(cx).text().to_owned();
            let preview_rgb = parse_hex_rgb(&typed).unwrap_or(current_rgb[i]);
            hex_grid = hex_grid.child(
                div()
                    .w(px(160.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .w(px(12.))
                                    .h(px(12.))
                                    .rounded(px(3.))
                                    .bg(rgb_to_rgba(preview_rgb))
                                    .border_1()
                                    .border_color(p.border_strong),
                            )
                            .child(div().text_size(px(12.)).text_color(p.muted).child(labels[i])),
                    )
                    .child(fields[i].clone()),
            );
        }

        let f_apply = fields.clone();
        let v_apply = view.clone();
        let apply_btn = page::action_button(
            "apply-custom-theme",
            "Apply custom colours",
            true,
            false,
            true,
            &p,
            move |_, cx| {
                let s0 = f_apply[0].read(cx).text().to_owned();
                let s1 = f_apply[1].read(cx).text().to_owned();
                let s2 = f_apply[2].read(cx).text().to_owned();
                let s3 = f_apply[3].read(cx).text().to_owned();
                v_apply.update(cx, |this, cx| {
                    let cur = this.st.look.custom_theme;
                    this.st.look.custom_theme = CustomThemeColors {
                        bg: parse_hex_rgb(&s0).unwrap_or(cur.bg),
                        surface: parse_hex_rgb(&s1).unwrap_or(cur.surface),
                        text: parse_hex_rgb(&s2).unwrap_or(cur.text),
                        accent: parse_hex_rgb(&s3).unwrap_or(cur.accent),
                    };
                    this.st.apply_look();
                    this.st.save_look();
                    cx.notify();
                });
            },
        );
        theme_rows.push(
            page::stacked(
                "Custom hex tokens",
                "Enter #RRGGBB values and click Apply.",
                div().flex().flex_col().gap(px(10.)).child(hex_grid).child(div().flex().child(apply_btn)),
                &p,
            )
            .into_any_element(),
        );
    }

    // 2. Accent colour
    let is_sys = st.look.accent == AccentChoice::System;
    let sys_btn = page::action_button(
        "accent-system",
        "Windows accent",
        is_sys,
        false,
        true,
        &p,
        {
            let v = view.clone();
            move |_, cx| {
                v.update(cx, |this, cx| {
                    this.st.look.accent = AccentChoice::System;
                    this.st.apply_look();
                    this.st.save_look();
                    cx.notify();
                });
            }
        },
    );
    let mut swatches = div().flex().flex_wrap().items_center().gap(px(8.)).child(sys_btn);
    for (idx, (_, rgb)) in PRESETS.iter().enumerate() {
        let sel = st.look.accent == AccentChoice::Preset(idx);
        let v = view.clone();
        swatches = swatches.child(swatch_button(
            ("accent-swatch", idx),
            rgb_to_rgba(*rgb),
            sel,
            &p,
            move |_, _, cx| {
                v.update(cx, |this, cx| {
                    this.st.look.accent = AccentChoice::Preset(idx);
                    this.st.apply_look();
                    this.st.save_look();
                    cx.notify();
                });
            },
        ));
    }
    theme_rows.push(
        page::stacked("Accent colour", "Highlights active controls, nav pills, and shellman icons.", swatches, &p)
            .into_any_element(),
    );

    // 3. Window style & glass amount
    let cond = Conditions {
        high_contrast: theme::env::high_contrast(),
        transparency_off: theme::env::transparency_off(),
        remote: theme::env::remote_session(),
        forced_solid: std::env::var_os("SHELLMAN_SOLID").is_some(),
    };
    let shown = window_style::shown(st.look.window, cond);
    let win_opts = WindowStyle::ALL.map(|s| (s, s.label()));
    let mut window_rows: Vec<AnyElement> = vec![if shown.enabled {
        page::row(
            "Window style",
            shown.detail,
            page::segmented("app-window-style", shown.lit, &win_opts, &p, {
                let v = view.clone();
                move |val, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.look.window = val;
                        this.st.apply_look();
                        this.st.save_look();
                        cx.notify();
                    });
                }
            }),
            &p,
        )
        .into_any_element()
    } else {
        page::row(
            "Window style",
            shown.detail,
            div().text_size(px(12.5)).text_color(p.muted).child(shown.lit.label()),
            &p,
        )
        .into_any_element()
    }];

    if shown.glass_applies {
        let pct = (st.look.glass.clamp(0.0, 1.0) * 100.0).round() as u32;
        let v_glass = view.clone();
        window_rows.push(
            page::row(
                "Glass clarity",
                "How much of the blurred desktop shows through frosted surfaces.",
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().w(px(180.)).child(slider::slider(
                        "app-glass-slider",
                        1,
                        st.look.glass.clamp(0.0, 1.0),
                        false,
                        p.accent,
                        &p,
                        move |val, _, cx| {
                            v_glass.update(cx, |this, cx| {
                                this.st.look.glass = val.clamp(0.0, 1.0);
                                this.st.apply_look();
                                this.st.save_look();
                                cx.notify();
                            });
                        },
                    )))
                    .child(div().w(px(40.)).text_size(px(12.5)).text_color(p.muted).child(format!("{pct}%"))),
                &p,
            )
            .into_any_element(),
        );
    }

    // 4. Sidebars & matching window frames
    let rail_opts = [(false, "Show names"), (true, "Icons only")];
    let mut shell_rows: Vec<AnyElement> = vec![page::row(
        "Sidebars start with",
        "The collapse button at the foot of an app's sidebar changes that app only; choosing here sets every app. Narrow windows show icons only.",
        page::segmented("app-rail-default", st.look.rail_collapsed, &rail_opts, &p, {
            let v = view.clone();
            move |collapsed, _, cx| {
                v.update(cx, |this, cx| {
                    this.st.look.set_rail_default(collapsed);
                    this.st.save_look();
                    cx.notify();
                });
            }
        }),
        &p,
    )
    .into_any_element()];

    if st.look.rails != Rails::default() {
        let cur_default = st.look.rail_collapsed;
        let v_reset = view.clone();
        shell_rows.push(
            page::row(
                "Some apps are set their own way",
                "",
                page::action_button("app-rail-reset", "Set every app to this", false, false, true, &p, move |_, cx| {
                    v_reset.update(cx, |this, cx| {
                        this.st.look.set_rail_default(cur_default);
                        this.st.save_look();
                        cx.notify();
                    });
                }),
                &p,
            )
            .into_any_element(),
        );
    }

    let v_fr1 = view.clone();
    shell_rows.push(
        page::row(
            "Match other apps' window frames",
            "Their title bars and borders in shellman's look.",
            page::toggle("app-frames-on", st.frames.enabled, false, &p, move |on, _, cx| {
                v_fr1.update(cx, |this, cx| {
                    this.st.frames.enabled = on;
                    this.st.frames.save();
                    cx.notify();
                });
            }),
            &p,
        )
        .into_any_element(),
    );
    let v_fr2 = view.clone();
    shell_rows.push(
        page::row(
            "Accent border on the focused window",
            "",
            page::toggle(
                "app-frames-accent",
                st.frames.accent_border,
                !st.frames.enabled,
                &p,
                move |on, _, cx| {
                    v_fr2.update(cx, |this, cx| {
                        this.st.frames.accent_border = on;
                        this.st.frames.save();
                        cx.notify();
                    });
                },
            ),
            &p,
        )
        .into_any_element(),
    );

    let icons_group = icon_pack::group(st, view.clone(), cx);
    let ff_group = firefox::group(st, view, cx);

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("Theme and colour", theme_rows, &p))
        .child(page::group("Window", window_rows, &p))
        .child(page::group("Sidebars and frames", shell_rows, &p))
        .child(icons_group)
        .child(ff_group)
        .into_any_element()
}
