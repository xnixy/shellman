//! The Fonts tab: search box, "Add font file..." button, and searchable list of installed
//! and added font families with "Aa" preview tiles.

use super::fonts_logic;
use super::fonts_view::FontsView;
use crate::app::SettingsView;
use crate::page;
use gpui::{div, px, AnyElement, Context, Entity, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled};
use shellman_gpui::components::pill_badge;
use shellman_gpui::theme::{Palette, Tone};
use shellman_sysfont::fonts::catalog::{Family, Origin};
use shellman_ui::theme::glyph;

pub fn show(
    v: &mut FontsView,
    p: &Palette,
    view: Entity<SettingsView>,
    _cx: &mut Context<SettingsView>,
) -> gpui::Div {
    let mut rows: Vec<AnyElement> = Vec::new();

    if let Some(sf) = v.search_field.clone() {
        let v_add = view.clone();
        let busy_add = v.picking() || v.busy();
        let label_add = if v.picking() {
            "Choosing a file..."
        } else {
            "Add font file..."
        };
        let search_row = div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(34.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .bg(p.surface0)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(page::icon_glyph(glyph::SEARCH, 14.0, p.muted))
                    .child(div().flex_1().min_w_0().child(sf)),
            )
            .child(page::action_button(
                "fonts-add-file",
                label_add,
                false,
                false,
                !busy_add,
                p,
                move |_, cx| {
                    v_add.update(cx, |this, cx| {
                        this.st.fonts.pick_font_file();
                        cx.notify();
                    });
                },
            ));
        rows.push(page::row_with(search_row).into_any_element());
    }

    let Some(catalog) = v.page.catalog.clone() else {
        rows.push(page::muted_row("Reading the installed fonts...", p));
        return page::group("", rows, p);
    };

    rows.push(page::muted_row(
        &format!(
            "{} fonts. Icons, emoji and symbols always keep Windows' own fonts.",
            catalog.families.len()
        ),
        p,
    ));

    let shown = fonts_logic::order(&catalog.families, &v.query, v.in_use());
    if shown.is_empty() {
        rows.push(page::muted_row("No font matches the search.", p));
        return page::group("", rows, p);
    }

    // Request tile fonts for visible batch
    let batch: Vec<&Family> = shown.iter().take(60).map(|&i| &catalog.families[i]).collect();
    v.want_tiles(&batch);

    let in_use_name = v.in_use().map(str::to_owned);
    for (pos, &idx) in shown.iter().enumerate() {
        let family = &catalog.families[idx];
        let selected = v
            .selected
            .as_ref()
            .is_some_and(|(n, o)| *n == family.name && *o == family.origin);
        let tile_key = fonts_logic::tile_key(family);
        let fam_name: SharedString = v
            .fonts
            .family(&tile_key)
            .unwrap_or_else(|| {
                if family.origin == Origin::Installed {
                    family.name.clone()
                } else {
                    "Segoe UI".to_owned()
                }
            })
            .into();

        let using = in_use_name
            .as_deref()
            .is_some_and(|n| n.eq_ignore_ascii_case(&family.name))
            && family.origin == Origin::Installed;

        let mut badges = div().flex().items_center().gap(px(6.));
        if using {
            badges = badges.child(pill_badge("In use", Tone::Accent, p));
        }
        if family.origin == Origin::Added {
            badges = badges.child(pill_badge("Added", Tone::Neutral, p));
        }
        if family.restricted() {
            badges = badges.child(pill_badge("License limits copies", Tone::Warn, p));
        }

        let tile = div()
            .w(px(40.))
            .h(px(40.))
            .rounded(px(10.))
            .bg(p.surface0)
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .font_family(fam_name.clone())
            .text_size(px(18.))
            .text_color(p.text)
            .child("Aa");

        let line = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(tile)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .font_family(fam_name)
                                    .text_size(px(14.5))
                                    .text_color(p.text)
                                    .overflow_x_hidden()
                                    .whitespace_nowrap()
                                    .child(family.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(p.muted)
                                    .overflow_x_hidden()
                                    .whitespace_nowrap()
                                    .child(family.summary()),
                            ),
                    ),
            )
            .child(div().flex_shrink_0().child(badges));

        let fam_c = family.clone();
        let v_sel = view.clone();
        rows.push(
            page::item(("font-fam-row", pos), selected, line, p)
                .on_click(move |_, _, cx| {
                    let f = fam_c.clone();
                    v_sel.update(cx, |this, cx| {
                        this.st.fonts.select(&f);
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
    }

    page::group("", rows, p)
}
