//! Desktop: choose between Shelf + widgets and Clean wallpaper mode, configure the shelf,
//! and configure the Calendar and Weather widgets.

use super::desktop_widgets;
use crate::app::SettingsView;
use crate::page;
use crate::pick::Pick;
use crate::state::State;
use gpui::{div, px, AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use shellman_core::settings::desktop::{DropTo, Edge, ShelfOn, Stack, Style};
use shellman_gpui::theme::Palette;
use shellman_pick::Mode;

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;

    if let Some(choice) = st.desktop_pick.as_mut().and_then(Pick::poll) {
        st.desktop_pick = None;
        if let Some(folder) = choice {
            st.desktop.shelf.drop_to = DropTo::Folder(folder);
            st.save_desktop();
        }
    }

    let clean = st.desktop.style == Style::Clean;

    // Two visual mode cards side by side
    let mut cards_row = div().w_full().flex().gap(px(12.));
    for (idx, style) in Style::ALL.iter().copied().enumerate() {
        let selected = st.desktop.style == style;
        let v = view.clone();
        let preview = mode_preview(style, &p);
        let card = div()
            .id(("desktop-style-card", idx))
            .flex_1()
            .p(px(12.))
            .rounded(px(12.))
            .cursor_pointer()
            .bg(if selected { p.accent_bg } else { p.surface0 })
            .border_1()
            .border_color(if selected { p.accent_border } else { p.border })
            .hover(|s| s.bg(if selected { p.accent_bg } else { p.row_hover }))
            .on_click(move |_, _, cx| {
                v.update(cx, |this, cx| {
                    this.st.desktop.style = style;
                    this.st.save_desktop();
                    cx.notify();
                });
            })
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(preview)
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(if selected { p.accent_text } else { p.text })
                    .child(style.label()),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .child(style.about()),
            );
        cards_row = cards_row.child(card);
    }

    let style_group = page::group(
        "Desktop",
        vec![page::row_with(cards_row).into_any_element()],
        &p,
    );

    // Shelf settings
    let s = &st.desktop.shelf;
    let on_opts = ShelfOn::ALL.map(|o| (o, o.label()));
    let edge_opts = Edge::ALL.map(|e| (e, e.label()));
    let drop_opts = [
        (0u8, "Desktop"),
        (1, "Downloads"),
        (2, "Documents"),
        (3, "Folder..."),
    ];
    let drop_kind = match &s.drop_to {
        DropTo::Desktop => 0u8,
        DropTo::Downloads => 1,
        DropTo::Documents => 2,
        DropTo::Folder(_) => 3,
    };

    let mut shelf_rows: Vec<AnyElement> = Vec::new();
    if clean {
        shelf_rows.push(page::muted_row(
            "Clean shows no shelf. Pick Shelf + widgets above to use it.",
            &p,
        ));
    }
    shelf_rows.push(
        page::row(
            "Show shelf",
            "",
            page::toggle("desktop-shelf-show", s.show, clean, &p, {
                let v = view.clone();
                move |on, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.desktop.shelf.show = on;
                        this.st.save_desktop();
                        cx.notify();
                    });
                }
            }),
            &p,
        )
        .into_any_element(),
    );
    shelf_rows.push(
        page::row(
            "Show shelf on",
            "",
            page::segmented("desktop-shelf-on", s.on, &on_opts, &p, {
                let v = view.clone();
                move |val, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.desktop.shelf.on = val;
                        this.st.save_desktop();
                        cx.notify();
                    });
                }
            }),
            &p,
        )
        .into_any_element(),
    );
    shelf_rows.push(
        page::row(
            "Edge",
            "",
            page::segmented("desktop-shelf-edge", s.edge, &edge_opts, &p, {
                let v = view.clone();
                move |val, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.desktop.shelf.edge = val;
                        this.st.save_desktop();
                        cx.notify();
                    });
                }
            }),
            &p,
        )
        .into_any_element(),
    );

    let mut stacks_pills = div().flex().flex_wrap().gap(px(8.));
    for (idx, stack) in Stack::ALL.iter().copied().enumerate() {
        let on = s.stacks.contains(&stack);
        let v = view.clone();
        stacks_pills = stacks_pills.child(
            div()
                .id(("desktop-stack", idx))
                .px(px(12.))
                .py(px(6.))
                .rounded(px(999.))
                .cursor_pointer()
                .bg(if on { p.accent_bg } else { p.surface0 })
                .border_1()
                .border_color(if on { p.accent_border } else { p.border })
                .text_size(px(12.5))
                .text_color(if on { p.accent_text } else { p.subtext })
                .on_click(move |_, _, cx| {
                    if clean {
                        return;
                    }
                    v.update(cx, |this, cx| {
                        let list = &mut this.st.desktop.shelf.stacks;
                        if let Some(pos) = list.iter().position(|x| *x == stack) {
                            list.remove(pos);
                        } else {
                            list.push(stack);
                            list.sort_by_key(|x| {
                                Stack::ALL.iter().position(|a| a == x).unwrap_or(0)
                            });
                        }
                        this.st.save_desktop();
                        cx.notify();
                    });
                })
                .child(stack.label()),
        );
    }
    shelf_rows.push(page::stacked("Stacks", "Pick which stacks appear on the shelf.", stacks_pills, &p).into_any_element());

    let drop_detail = match &s.drop_to {
        DropTo::Folder(folder) => format!("Files dropped on the shelf go to {}", folder.display()),
        _ => "Where files dropped onto the empty shelf go.".to_owned(),
    };
    shelf_rows.push(
        page::row(
            "Dropped files go to",
            &drop_detail,
            page::segmented("desktop-drop-to", drop_kind, &drop_opts, &p, {
                let v = view.clone();
                move |kind, _, cx| {
                    v.update(cx, |this, cx| {
                        match kind {
                            0 => {
                                this.st.desktop.shelf.drop_to = DropTo::Desktop;
                                this.st.save_desktop();
                            }
                            1 => {
                                this.st.desktop.shelf.drop_to = DropTo::Downloads;
                                this.st.save_desktop();
                            }
                            2 => {
                                this.st.desktop.shelf.drop_to = DropTo::Documents;
                                this.st.save_desktop();
                            }
                            _ => {
                                if let Ok(p) = Pick::start(Mode::Folder, "Choose where dropped files go", Vec::new()) {
                                    this.st.desktop_pick = Some(p);
                                }
                            }
                        }
                        cx.notify();
                    });
                }
            }),
            &p,
        )
        .into_any_element(),
    );

    let shelf_group = page::group("Shelf", shelf_rows, &p);
    let widgets_el = desktop_widgets::show(st, view, clean, cx);

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(style_group)
        .child(shelf_group)
        .child(widgets_el)
        .into_any_element()
}

fn mode_preview(style: Style, p: &Palette) -> gpui::Div {
    let mut canvas = div()
        .w_full()
        .h(px(96.))
        .rounded(px(8.))
        .bg(p.crust)
        .border_1()
        .border_color(p.border)
        .relative()
        .overflow_hidden()
        .child(
            // Mini top bar
            div()
                .absolute()
                .top(px(6.))
                .left(px(8.))
                .right(px(8.))
                .h(px(7.))
                .rounded(px(3.5))
                .bg(p.surface1),
        )
        .child(
            // Mini dock
            div()
                .absolute()
                .bottom(px(6.))
                .left(px(56.))
                .right(px(56.))
                .h(px(12.))
                .rounded(px(6.))
                .bg(p.surface1),
        );

    if style == Style::ShelfWidgets {
        canvas = canvas
            .child(
                // Left shelf stacks
                div()
                    .absolute()
                    .left(px(8.))
                    .top(px(19.))
                    .w(px(22.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().h(px(12.)).rounded(px(3.)).bg(p.accent_bg))
                    .child(div().h(px(12.)).rounded(px(3.)).bg(p.surface1))
                    .child(div().h(px(12.)).rounded(px(3.)).bg(p.surface1)),
            )
            .child(
                // Right widgets
                div()
                    .absolute()
                    .right(px(8.))
                    .top(px(19.))
                    .w(px(48.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().h(px(34.)).rounded(px(5.)).bg(p.surface1))
                    .child(div().h(px(12.)).rounded(px(4.)).bg(p.surface0)),
            );
    }
    canvas
}
