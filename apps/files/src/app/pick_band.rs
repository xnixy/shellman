//! Picker mode's rows: under the header, the title (where the tabs would be) with New folder; in
//! the bottom bar, in place of the selection's, the name field, the file type, and the main
//! button (accent) with Cancel.

use super::actions::Action;
use super::geom::{pos2, vec2, Rect};
use super::popup::{Anchor, Entry};
use super::tab::Loc;
use crate::pick::button;
use gpui::{
    div, px, AnyElement, Context, Focusable, InteractiveElement, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, Window, WindowControlArea,
};
use shellman_pick::Mode;
use shellman_gpui::components::{danger_button, primary_button, secondary_button};
use shellman_gpui::Palette;
use shellman_ui::theme::{glyph, shape};
use std::path::Path;

const SPACE: f32 = 8.0;
const CHEVRON_DOWN: char = '\u{E70D}';

impl super::FileMan {
    /// The picker's bin: there is none. Places on the rail it leaves out.
    pub(super) fn pick_hides(&self, loc: &Loc) -> bool {
        self.pick.is_some() && *loc == Loc::Bin
    }
}

impl super::FilesView {
    pub(super) fn render_pick_title(
        &self,
        p: &Palette,
        toast: Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(pk) = self.app.picker() else {
            return div().h(px(super::plan::TABS_H)).into_any_element();
        };
        let req = &pk.session.req;
        let title = button::title(req);
        let client = req.client.split('|').next().unwrap_or("").trim().to_owned();
        let g = match req.mode {
            Mode::Save => glyph::FILE,
            Mode::Folder => glyph::FOLDER,
            Mode::Open | Mode::OpenMany => glyph::OPEN_EXTERNAL,
        };
        let can_add = self.app.tabs[self.app.active].loc.dir().is_some();

        let mut title_drag = div()
            .h_full()
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |ev, window, cx| {
                cx.stop_propagation();
                if let Some(hwnd) = shellman_gpui::window::win32_hwnd(window) {
                    if ev.click_count == 2 {
                        shellman_gpui::window::toggle_maximize(hwnd);
                    } else {
                        shellman_gpui::window::begin_window_drag(hwnd);
                    }
                }
            })
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .font_family("Segoe Fluent Icons")
                    .text_size(px(13.0))
                    .text_color(p.accent_text)
                    .child(g.to_string()),
            )
            .child(
                div()
                    .max_w(px(360.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(13.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .child(title),
            );
        if !client.is_empty() {
            title_drag = title_drag.child(
                div()
                    .max_w(px(200.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(12.5))
                    .text_color(p.muted)
                    .child(client),
            );
        }

        let mut row = div()
            .h(px(super::plan::TABS_H))
            .w_full()
            .px(px(super::plan::INSET + 4.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(title_drag);
        if can_add {
            row = row.child(secondary_button(
                "pick-new-folder",
                "New folder",
                false,
                p,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.queue_action(Action::NewFolder);
                }),
            ));
        }
        row = row.child(
            div()
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag)
                .on_mouse_down(MouseButton::Left, |ev, window, cx| {
                    cx.stop_propagation();
                    if let Some(hwnd) = shellman_gpui::window::win32_hwnd(window) {
                        if ev.click_count == 2 {
                            shellman_gpui::window::toggle_maximize(hwnd);
                        } else {
                            shellman_gpui::window::begin_window_drag(hwnd);
                        }
                    }
                }),
        );
        if let Some(t) = toast {
            row = row.child(div().text_size(px(12.5)).text_color(p.accent_text).child(t));
        }
        row.into_any_element()
    }

    pub(super) fn render_pick_band(
        &mut self,
        band_rect: Rect,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(pk) = self.app.pick.as_ref() else {
            return div().into_any_element();
        };
        if pk.waiting.is_some() {
            return div()
                .h(px(super::plan::BAND_H))
                .w_full()
                .border_t_1()
                .border_color(if p.high_contrast { p.text } else { p.border })
                .px(px(super::plan::INSET))
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_size(px(12.5)).text_color(p.muted).child("Checking with the app…"))
                .child(secondary_button(
                    "pick-wait-cancel",
                    "Cancel",
                    false,
                    p,
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.app.pick_cancel();
                    }),
                ))
                .into_any_element();
        }
        if let Some(path) = pk.replace.clone() {
            let name = path
                .file_name()
                .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
            return div()
                .h(px(super::plan::BAND_H))
                .w_full()
                .border_t_1()
                .border_color(if p.high_contrast { p.text } else { p.border })
                .px(px(super::plan::INSET))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .font_family("Segoe Fluent Icons")
                                .text_size(px(13.0))
                                .text_color(p.warn)
                                .child(glyph::INFO.to_string()),
                        )
                        .child(
                            div()
                                .text_size(px(13.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .child(format!("Replace {name}?")),
                        )
                        .child(
                            div()
                                .flex_1()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(12.5))
                                .text_color(p.muted)
                                .child("It's already there; saving will write over it."),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(SPACE))
                        .child(danger_button(
                            "pick-replace-yes",
                            "Replace",
                            false,
                            p,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.app.pick_finish(vec![path.clone()]);
                            }),
                        ))
                        .child(secondary_button(
                            "pick-replace-back",
                            "Back",
                            false,
                            p,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                if let Some(pk) = &mut this.app.pick {
                                    pk.replace = None;
                                    pk.focus_name = true;
                                }
                                cx.notify();
                            }),
                        )),
                )
                .into_any_element();
        }

        let selected = self.app.pick_selection();
        let in_folder = self.app.tabs[self.app.active].loc.dir().is_some();
        let pk = self.app.pick.as_mut().unwrap();
        let req = &pk.session.req;
        let label = button::name_label(req);
        let main = button::main_label(req, &selected, pk.typed_since);
        let enabled = button::main_enabled(req.mode, &pk.name, &selected, pk.typed_since, in_folder);
        let show_types = req.mode != Mode::Folder && !req.types.is_empty();
        let type_name = match &pk.typed_filter {
            Some(f) => f.clone(),
            None => req.types.get(pk.type_index).map_or_else(String::new, |t| t.name.clone()),
        };
        let hint = match req.mode {
            Mode::Save => "Name to save as",
            Mode::Folder => "Folder name or path",
            _ => "Name, path, or *.ext to filter",
        };
        let want_focus = std::mem::take(&mut pk.focus_name);
        let stem = Path::new(&pk.name)
            .file_stem()
            .map_or(0, |s| s.to_string_lossy().chars().count());
        let name_now = pk.name.clone();
        let types_list = req.types.clone();
        let current_type = pk.type_index;

        let pick_field = self.pick_name_input.clone();
        pick_field.update(cx, |tf, cx| {
            tf.set_palette(*p);
            tf.set_placeholder(hint);
            if tf.text() != name_now {
                tf.set_text(name_now, cx);
            }
            if want_focus {
                tf.select_chars(stem, cx);
            }
        });
        if want_focus {
            let handle = pick_field.read(cx).focus_handle(cx);
            window.focus(&handle);
        }
        let field_focused = pick_field.read(cx).focus_handle(cx).is_focused(window);

        let mut row = div()
            .h(px(super::plan::BAND_H))
            .w_full()
            .border_t_1()
            .border_color(if p.high_contrast { p.text } else { p.border })
            .px(px(super::plan::INSET))
            .flex()
            .items_center()
            .gap(px(SPACE))
            .child(div().text_size(px(12.5)).text_color(p.muted).child(label))
            .child(
                div()
                    .id("pick-name-wrap")
                    .flex_1()
                    .h(px(30.0))
                    .rounded(px(shape::FIELD))
                    .bg(p.surface0)
                    .border_1()
                    .border_color(if field_focused { p.accent } else { p.border })
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(div().flex_1().child(pick_field)),
            );

        if show_types {
            let type_anchor = Rect::from_min_size(
                pos2(band_rect.right() - 260.0, band_rect.top() + 7.0),
                vec2(140.0, 30.0),
            );
            row = row.child(
                div()
                    .id("pick-type-btn")
                    .h(px(30.0))
                    .max_w(px(240.0))
                    .px(px(12.0))
                    .rounded(px(15.0))
                    .bg(p.surface0)
                    .border_1()
                    .border_color(p.border)
                    .hover(|s| s.bg(p.surface1))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.5))
                            .text_color(p.text)
                            .child(type_name),
                    )
                    .child(
                        div()
                            .font_family("Segoe Fluent Icons")
                            .text_size(px(9.0))
                            .text_color(p.muted)
                            .child(CHEVRON_DOWN.to_string()),
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        let entries = types_list
                            .iter()
                            .enumerate()
                            .map(|(i, t)| Entry::item(Action::PickType(i), t.name.clone()).checked(i == current_type))
                            .collect();
                        super::menu::request(Anchor::over(type_anchor), "pick-type", entries);
                    })),
            );
        }

        row = row
            .child(primary_button(
                "pick-main-btn",
                main,
                !enabled,
                p,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.app.pick_submit();
                    cx.notify();
                }),
            ))
            .child(secondary_button(
                "pick-cancel-btn",
                "Cancel",
                false,
                p,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.app.pick_cancel();
                }),
            ));

        row.into_any_element()
    }
}
