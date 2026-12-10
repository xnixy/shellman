//! The This PC page: the drives, as cards laid out in as many columns as fit.

use super::actions::Action;
use super::dnd::{self, Dest};
use super::geom::{pos2, vec2, Rect};
use super::tab::Loc;
use gpui::{
    canvas, div, px, AnyElement, Context, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
};
use shellman_core::fsops;
use shellman_gpui::Palette;
use shellman_ui::theme::{glyph, shape};
use std::path::PathBuf;

const CARD_MIN_W: f32 = 250.0;

/// What a card says under its name: how full the drive is, or a note.
#[derive(Clone, Copy)]
enum Info {
    Space(u64, u64),
    Note(&'static str),
}

impl Info {
    fn space(space: Option<(u64, u64)>) -> Self {
        space.map_or(Info::Note(""), |(free, total)| Info::Space(free, total))
    }
}
const CARD_H: f32 = 76.0;
const GAP: f32 = 12.0;

impl super::FilesView {
    pub(super) fn pc_page(
        &mut self,
        width: f32,
        p: &Palette,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cols = (((width + GAP) / (CARD_MIN_W + GAP)).floor() as usize).max(1);
        let card_w = ((width + GAP) / cols as f32 - GAP).max(160.0);

        let mut content = div()
            .w_full()
            .py(px(8.0))
            .flex()
            .flex_col()
            .gap(px(GAP));

        content = content.child(
            div()
                .text_size(px(12.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(p.muted)
                .child("Drives"),
        );

        for (line, drives) in self.app.drives.chunks(cols).enumerate() {
            let mut row = div().flex().items_center().gap(px(GAP));
            for (col, d) in drives.iter().enumerate() {
                let space = (d.total > 0).then_some((d.free, d.total));
                let offline = self.app.mapped.iter().any(|m| m.root == d.root && !m.connected);
                row = row.child(self.pc_card(
                    format!("drive-{line}-{col}"),
                    super::rail::drive_glyph(&d.root, &self.app.mapped),
                    d.title(),
                    d.root.clone(),
                    if offline { Info::Note("Not connected: open it to connect") } else { Info::space(space) },
                    card_w,
                    p,
                    cx,
                ));
            }
            content = content.child(row);
        }

        if !self.app.net_places.is_empty() {
            content = content.child(
                div()
                    .mt(px(8.0))
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.muted)
                    .child("Network locations"),
            );
            for (line, places) in self.app.net_places.chunks(cols).enumerate() {
                let mut row = div().flex().items_center().gap(px(GAP));
                for (col, l) in places.iter().enumerate() {
                    row = row.child(self.pc_card(
                        format!("netplace-{line}-{col}"),
                        super::rail::net_glyph::LOCATION,
                        l.name.clone(),
                        l.target.clone(),
                        Info::Note(""),
                        card_w,
                        p,
                        cx,
                    ));
                }
                content = content.child(row);
            }
        }

        if !self.app.linux.is_empty() {
            content = content.child(
                div()
                    .mt(px(8.0))
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.muted)
                    .child("Linux"),
            );
            for (line, distros) in self.app.linux.chunks(cols).enumerate() {
                let mut row = div().flex().items_center().gap(px(GAP));
                for (col, d) in distros.iter().enumerate() {
                    row = row.child(self.pc_card(
                        format!("linux-{line}-{col}"),
                        glyph::LINUX,
                        d.name.clone(),
                        d.root.clone(),
                        Info::Note(""),
                        card_w,
                        p,
                        cx,
                    ));
                }
                content = content.child(row);
            }
        }

        div()
            .id("pc-scroll")
            .flex_1()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.pc_scroll)
            .child(content)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn pc_card(
        &self,
        id: String,
        icon: char,
        name: String,
        root: PathBuf,
        info: Info,
        width: f32,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut inner = div()
            .flex_1()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .font_family("Segoe Fluent Icons")
                            .text_size(px(24.0))
                            .text_color(p.accent_text)
                            .child(icon.to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(14.0))
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(p.text)
                            .child(name),
                    ),
            );

        if let Info::Note(note) = info {
            if !note.is_empty() {
                inner = inner.child(div().text_size(px(11.5)).text_color(p.muted).child(note));
            }
        }
        if let Info::Space(free, total) = info {
            let used = (1.0 - free as f32 / total as f32).clamp(0.0, 1.0);
            let bar_col = if used > 0.9 { p.danger } else { p.accent };
            let free_text = format!(
                "{} free of {}",
                fsops::format_size(free),
                fsops::format_size(total)
            );
            inner = inner
                .child(
                    div()
                        .w_full()
                        .h(px(4.0))
                        .rounded(px(2.0))
                        .bg(p.surface0)
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(used))
                                .rounded(px(2.0))
                                .bg(bar_col),
                        ),
                )
                .child(div().text_size(px(11.5)).text_color(p.muted).child(free_text));
        }

        let r_click = root.clone();
        let r_mid = root.clone();
        let mut card = div()
            .id(SharedString::from(id))
            .w(px(width))
            .h(px(CARD_H))
            .rounded(px(shape::TILE))
            .px(px(16.0))
            .bg(p.card)
            .border_1()
            .border_color(if p.high_contrast { p.text } else { p.border })
            .hover(|s| s.bg(p.surface0))
            .cursor_pointer()
            .flex()
            .items_center()
            .child(
                canvas(
                    move |bounds, _, _| {
                        dnd::zone(
                            Rect::from_min_size(
                                pos2(f32::from(bounds.origin.x), f32::from(bounds.origin.y)),
                                vec2(f32::from(bounds.size.width), f32::from(bounds.size.height)),
                            ),
                            Dest::Dir(root.clone()),
                            shape::TILE,
                        );
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(inner)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.queue_action(Action::Navigate(Loc::Dir(r_click.clone())));
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.queue_action(Action::NewTab(Loc::Dir(r_mid.clone())));
                }),
            );
        if p.high_contrast {
            card = card.border_color(p.text);
        }
        card.into_any_element()
    }
}
