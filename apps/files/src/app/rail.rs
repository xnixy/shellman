//! The rail: the sidebar's rows in GPUI, with the places, the pinned folders, the tags in use
//! as coloured dots, the apps' places, and This PC with the drives, each group under its heading
//! (a thin line when folded to icons only). The current place is lit. Rows take drops, open in a
//! new tab on a middle click, and pins and apps' places have menus; the rail's empty part moves the
//! window, and its menu brings hidden places back.

use super::actions::Action;
use super::dnd::{self, Dest};
use super::geom::Rect;
use super::menu::item;
use super::places::AppPlaceIcon;
use super::popup::{Anchor, Entry as MenuEntry};
use super::tab::Loc;
use gpui::{
    canvas, div, img, px, AnyElement, Context, Image, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Rgba, SharedString, StatefulInteractiveElement, Styled, Window,
    WindowControlArea,
};
use shellman_gpui::Palette;
use shellman_ui::appearance::RailApp;
use shellman_ui::theme::glyph;
use std::path::PathBuf;
use std::sync::Arc;

/// The places shown on the rail and on This PC.
pub(super) fn quick_places() -> Vec<(char, &'static str, PathBuf)> {
    [
        (glyph::HOME, "Home", dirs::home_dir()),
        (glyph::DESKTOP, "Desktop", dirs::desktop_dir()),
        (glyph::DOWNLOADS, "Downloads", dirs::download_dir()),
        (glyph::DOCUMENTS, "Documents", dirs::document_dir()),
        (glyph::PICTURES, "Pictures", dirs::picture_dir()),
        (glyph::MUSIC, "Music", dirs::audio_dir()),
        (glyph::VIDEOS, "Videos", dirs::video_dir()),
    ]
    .into_iter()
    .filter_map(|(g, n, p)| p.map(|p| (g, n, p)))
    .collect()
}

/// What a row of the rail is, beside where it goes.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Kind {
    Place,
    Bin,
    /// A pinned folder, and whether it is still there.
    Pin { there: bool },
    Tag,
    /// An app's place, by its id.
    App(String),
    Pc,
    Drive,
    /// A Linux distribution of WSL.
    Linux,
}

/// Where a row goes, and what it is.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Spot {
    pub(super) loc: Loc,
    pub(super) kind: Kind,
}

impl Spot {
    /// What dropping files on the row does, if anything.
    fn dest(&self) -> Option<Dest> {
        match (&self.kind, &self.loc) {
            (Kind::Bin, _) => Some(Dest::Bin),
            (Kind::Place | Kind::Drive | Kind::Linux | Kind::Pin { there: true }, Loc::Dir(p)) => Some(Dest::Dir(p.clone())),
            _ => None,
        }
    }

    /// Whether the row can be opened (a pin whose folder is gone cannot).
    fn usable(&self) -> bool {
        self.kind != Kind::Pin { there: false }
    }
}

#[derive(Clone)]
pub(super) enum RailIcon {
    Glyph(char),
    Initial(String),
    Dot(Rgba),
    Image(Arc<Image>),
    Blank,
}

#[derive(Clone)]
pub(super) struct RailRow {
    pub(super) key: String,
    pub(super) icon: RailIcon,
    pub(super) label: String,
    pub(super) tip: Option<String>,
    pub(super) dim: bool,
}

impl RailRow {
    pub(super) fn new(key: String, icon: RailIcon, label: String) -> Self {
        Self {
            key,
            icon,
            label,
            tip: None,
            dim: false,
        }
    }
}

pub(super) enum RailEntry {
    Heading(&'static str),
    Row(RailRow),
}

impl From<RailRow> for RailEntry {
    fn from(r: RailRow) -> Self {
        Self::Row(r)
    }
}

/// The rail's rows, from its groups: each group that has rows under its heading, the empty ones
/// left out. `spots` runs beside the entries (`None` for a heading).
pub(super) struct Rail {
    pub(super) entries: Vec<RailEntry>,
    pub(super) spots: Vec<Option<Spot>>,
}

impl Rail {
    pub(super) fn build(groups: Vec<(&'static str, Vec<(RailRow, Spot)>)>) -> Self {
        let mut entries = Vec::new();
        let mut spots = Vec::new();
        for (heading, rows) in groups.into_iter().filter(|(_, rows)| !rows.is_empty()) {
            entries.push(RailEntry::Heading(heading));
            spots.push(None);
            for (row, spot) in rows {
                entries.push(row.into());
                spots.push(Some(spot));
            }
        }
        Self { entries, spots }
    }

    /// The key of the row to light: the first one for the place that is open.
    pub(super) fn selected(&self, current: &Loc) -> Option<&str> {
        self.spots.iter().zip(&self.entries).find_map(|(spot, entry)| match (spot, entry) {
            (Some(s), RailEntry::Row(row)) if s.loc == *current => Some(row.key.as_str()),
            _ => None,
        })
    }
}

fn glyph_row(key: impl Into<String>, g: char, label: impl Into<String>, loc: Loc, kind: Kind) -> (RailRow, Spot) {
    (RailRow::new(key.into(), RailIcon::Glyph(g), label.into()), Spot { loc, kind })
}

impl super::FileMan {
    /// The rail's rows for this frame.
    pub(super) fn rail_rows(&mut self, now: f64, scale: f32) -> Rail {
        let current = self.tabs[self.active].loc.clone();
        let mut places: Vec<_> = quick_places()
            .into_iter()
            .map(|(g, name, path)| glyph_row(format!("place:{}", path.display()), g, name, Loc::Dir(path), Kind::Place))
            .collect();
        if !self.pick_hides(&Loc::Bin) {
            places.push(glyph_row("bin", glyph::DELETE, "Recycle Bin", Loc::Bin, Kind::Bin));
        }
        let pins: Vec<_> = self
            .rail_pins(now)
            .into_iter()
            .map(|pin| {
                let mut r = RailRow::new(pin.id, RailIcon::Initial(pin.initial), pin.title);
                r.tip = Some(pin.tip);
                r.dim = !pin.there;
                (r, pin.spot)
            })
            .collect();
        let tags: Vec<_> = self
            .rail_tags(&current)
            .into_iter()
            .map(|(id, dot, name, spot)| (RailRow::new(id, RailIcon::Dot(dot), name), spot))
            .collect();
        let apps: Vec<_> = self
            .rail_apps(scale)
            .into_iter()
            .map(|app| {
                let icon = match app.icon {
                    AppPlaceIcon::Image(img) => RailIcon::Image(img),
                    AppPlaceIcon::Blank => RailIcon::Blank,
                    AppPlaceIcon::FolderGlyph => RailIcon::Glyph(glyph::FOLDER_FILL),
                };
                let mut r = RailRow::new(app.id, icon, app.name);
                r.tip = Some(app.tip);
                (r, app.spot)
            })
            .collect();
        let mut drives = vec![glyph_row("pc", glyph::PC, "This PC", Loc::Pc, Kind::Pc)];
        drives.extend(self.drives.iter().map(|d| {
            glyph_row(format!("drive:{}", d.root.display()), glyph::DRIVE, d.title(), Loc::Dir(d.root.clone()), Kind::Drive)
        }));
        let linux = self
            .linux
            .iter()
            .map(|d| glyph_row(format!("linux:{}", d.name), glyph::LINUX, d.name.clone(), Loc::Dir(d.root.clone()), Kind::Linux))
            .collect();
        Rail::build(vec![("Places", places), ("Pinned", pins), ("Tags", tags), ("Apps", apps), ("Drives", drives), ("Linux", linux)])
    }

    pub(super) fn rail_folded(&self, window_width: f32) -> bool {
        window_width < shellman_ui::rail::NARROW_BELOW || self.look.rail_folded(RailApp::Files)
    }

    pub(super) fn sidebar_width(&self, window_width: f32) -> f32 {
        if self.rail_folded(window_width) {
            shellman_ui::rail::FOLDED_W
        } else {
            super::plan::SIDEBAR_MIN
        }
    }
}

impl super::FilesView {
    /// Render the left sidebar (`p.mantle`), its places groups, and the collapse/expand button.
    pub(super) fn render_rail(
        &mut self,
        rows: &Rail,
        folded: bool,
        side_w: f32,
        p: &Palette,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = self.app.tabs[self.app.active].loc.clone();
        let selected_key = rows.selected(&current).map(str::to_owned);
        let narrow = self.viewport_w() < shellman_ui::rail::NARROW_BELOW;

        let mut list = div()
            .id("rail-scroll")
            .flex_1()
            .w_full()
            .overflow_y_scroll()
            .px(px(if folded { 8.0 } else { 10.0 }))
            .flex()
            .flex_col()
            .gap(px(2.0));

        for (idx, (entry, spot)) in rows.entries.iter().zip(&rows.spots).enumerate() {
            match entry {
                RailEntry::Heading(h) => {
                    if folded {
                        list = list.child(div().my(px(4.0)).mx(px(6.0)).h(px(1.0)).bg(p.border));
                    } else {
                        list = list.child(
                            div()
                                .mt(px(if idx == 0 { 2.0 } else { 10.0 }))
                                .mb(px(2.0))
                                .px(px(10.0))
                                .text_size(px(11.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(p.muted)
                                .child(h.to_uppercase()),
                        );
                    }
                }
                RailEntry::Row(row) => {
                    let active = selected_key.as_deref() == Some(row.key.as_str());
                    let spot = spot.clone();
                    let row_icon = match &row.icon {
                        RailIcon::Glyph(g) => div()
                            .w(px(20.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_family("Segoe Fluent Icons")
                            .text_size(px(14.0))
                            .text_color(if active { p.accent_text } else { p.muted })
                            .child(g.to_string())
                            .into_any_element(),
                        RailIcon::Initial(s) => div()
                            .w(px(20.0))
                            .h(px(20.0))
                            .rounded(px(5.0))
                            .bg(p.surface0)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(if active { p.accent_text } else { p.subtext })
                            .child(s.clone())
                            .into_any_element(),
                        RailIcon::Dot(col) => div()
                            .w(px(20.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(div().w(px(8.0)).h(px(8.0)).rounded(px(4.0)).bg(*col))
                            .into_any_element(),
                        RailIcon::Image(i) => div()
                            .w(px(20.0))
                            .h(px(20.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(img(i.clone()).w(px(16.0)).h(px(16.0)))
                            .into_any_element(),
                        RailIcon::Blank => div().w(px(20.0)).h(px(20.0)).into_any_element(),
                    };

                    let mut btn = div()
                        .id(SharedString::from(format!("rail-row-{idx}")))
                        .h(px(34.0))
                        .w_full()
                        .rounded(px(8.0))
                        .px(px(if folded { 0.0 } else { 10.0 }))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .cursor_pointer()
                        .bg(if active { p.surface0 } else { gpui::rgba(0x00000000) })
                        .hover(|s| s.bg(if active { p.surface0 } else { p.row_hover }))
                        .opacity(if row.dim { 0.55 } else { 1.0 });
                    if folded {
                        btn = btn.justify_center().child(row_icon);
                    } else {
                        btn = btn.child(row_icon).child(
                            div()
                                .flex_1()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(13.0))
                                .font_weight(if active { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::NORMAL })
                                .text_color(if active { p.text } else { p.subtext })
                                .child(row.label.clone()),
                        );
                    }

                    if let Some(spot) = spot {
                        if let Some(dest) = spot.dest() {
                            btn = btn.child(
                                canvas(
                                    move |bounds, _, _| {
                                        dnd::zone(
                                            Rect::from_min_size(
                                                super::geom::pos2(f32::from(bounds.origin.x), f32::from(bounds.origin.y)),
                                                super::geom::vec2(f32::from(bounds.size.width), f32::from(bounds.size.height)),
                                            ),
                                            dest.clone(),
                                            10.0,
                                        );
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .inset_0(),
                            );
                        }
                        let s_click = spot.clone();
                        let s_mid = spot.clone();
                        let s_right = spot;
                        btn = btn
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                match &s_click.loc {
                                    Loc::Dir(path) if !s_click.usable() => {
                                        this.app.toast(format!("{} is not there any more", path.display()));
                                    }
                                    loc => this.queue_action(Action::Navigate(loc.clone())),
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Middle,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if s_mid.usable() {
                                        this.queue_action(Action::NewTab(s_mid.loc.clone()));
                                    }
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |_this, ev: &gpui::MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let entries = row_entries(&s_right);
                                    if !entries.is_empty() {
                                        let pos = super::geom::pos2(f32::from(ev.position.x), f32::from(ev.position.y));
                                        super::menu::request(Anchor::in_window(pos), "rail-row", entries);
                                    }
                                }),
                            );
                    }
                    list = list.child(btn);
                }
            }
        }

        // Empty rail space background menu + window drag header
        let header = div()
            .h(px(shellman_ui::sheet::HEADER_H))
            .w_full()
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
            .px(px(if folded { 0.0 } else { 18.0 }))
            .flex()
            .items_center()
            .justify_between()
            .child(if folded {
                div().w_full().flex().justify_center().font_family("Segoe Fluent Icons").text_size(px(16.0)).text_color(p.accent_text).child(glyph::FOLDER_FILL.to_string()).into_any_element()
            } else {
                div()
                    .text_size(px(15.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .child("Files")
                    .into_any_element()
            });

        let mut footer = div()
            .h(px(40.0))
            .w_full()
            .px(px(10.0))
            .flex()
            .items_center()
            .justify_end();
        if !narrow {
            footer = footer.child(
                div()
                    .id("rail-fold-btn")
                    .w(px(28.0))
                    .h(px(28.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(p.row_hover))
                    .font_family("Segoe Fluent Icons")
                    .text_size(px(13.0))
                    .text_color(p.muted)
                    .child(if folded { "\u{E76C}" } else { "\u{E76B}" })
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.app.look = shellman_ui::appearance::Appearance::toggle_rail_saved(RailApp::Files, this.app.look);
                    })),
            );
        }

        div()
            .id("rail-root")
            .w(px(side_w))
            .h_full()
            .flex_shrink_0()
            .bg(p.mantle)
            .border_r_1()
            .border_color(p.border)
            .flex()
            .flex_col()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, ev: &gpui::MouseDownEvent, _, _| {
                    let entries = this.app.rail_background_entries();
                    let pos = super::geom::pos2(f32::from(ev.position.x), f32::from(ev.position.y));
                    super::menu::request(Anchor::in_window(pos), "rail-background", entries);
                }),
            )
            .child(header)
            .child(list)
            .child(footer)
            .into_any_element()
    }
}

/// What a sidebar row's menu offers: a pinned folder or an app's place; nothing for the rest.
fn row_entries(spot: &Spot) -> Vec<MenuEntry<Action>> {
    let (Kind::Pin { .. } | Kind::App(_) | Kind::Linux, Loc::Dir(path)) = (&spot.kind, &spot.loc) else { return Vec::new() };
    let mut e = Vec::new();
    if spot.usable() {
        e.push(item(Action::NewTab(spot.loc.clone()), glyph::ADD, "Open in new tab"));
    }
    match &spot.kind {
        Kind::Pin { .. } => e.push(item(Action::TogglePin(path.clone()), glyph::UNPIN, "Unpin from sidebar")),
        Kind::App(id) => e.push(item(Action::HidePlace(id.clone()), glyph::CLOSE, "Hide from the sidebar")),
        _ => {}
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str, loc: Loc, kind: Kind) -> (RailRow, Spot) {
        glyph_row(key.to_owned(), 'x', key.to_owned(), loc, kind)
    }

    fn dir(p: &str) -> Loc {
        Loc::Dir(PathBuf::from(p))
    }

    #[test]
    fn row_menus() {
        let label = |e: &MenuEntry<Action>| match e {
            MenuEntry::Item(i) => i.label.clone(),
            _ => "-".into(),
        };
        let pin = Spot { loc: dir(r"C:\a"), kind: Kind::Pin { there: true } };
        assert_eq!(row_entries(&pin).iter().map(label).collect::<Vec<_>>(), ["Open in new tab", "Unpin from sidebar"]);
        let gone = Spot { loc: dir(r"C:\gone"), kind: Kind::Pin { there: false } };
        assert_eq!(row_entries(&gone).iter().map(label).collect::<Vec<_>>(), ["Unpin from sidebar"]);
        let app = Spot { loc: dir(r"C:\Dropbox"), kind: Kind::App("dropbox".into()) };
        assert_eq!(row_entries(&app).iter().map(label).collect::<Vec<_>>(), ["Open in new tab", "Hide from the sidebar"]);
        let linux = Spot { loc: dir(r"\\wsl.localhost\Debian"), kind: Kind::Linux };
        assert_eq!(row_entries(&linux).iter().map(label).collect::<Vec<_>>(), ["Open in new tab"]);
        assert!(matches!(linux.dest(), Some(Dest::Dir(_))));
        assert!(row_entries(&Spot { loc: dir(r"C:\"), kind: Kind::Drive }).is_empty());
    }

    #[test]
    fn empty_groups_have_no_heading_and_spots_line_up() {
        let rail = Rail::build(vec![
            ("Places", vec![row("home", dir(r"C:\Users\a"), Kind::Place), row("bin", Loc::Bin, Kind::Bin)]),
            ("Pinned", vec![]),
            ("Tags", vec![row("tag:0", Loc::Tag(0), Kind::Tag)]),
            ("Drives", vec![row("pc", Loc::Pc, Kind::Pc)]),
        ]);
        let headings: Vec<&str> = rail
            .entries
            .iter()
            .filter_map(|e| match e {
                RailEntry::Heading(h) => Some(*h),
                RailEntry::Row(_) => None,
            })
            .collect();
        assert_eq!(headings, ["Places", "Tags", "Drives"]);
        assert_eq!(rail.entries.len(), rail.spots.len());
        for (e, s) in rail.entries.iter().zip(&rail.spots) {
            assert_eq!(matches!(e, RailEntry::Heading(_)), s.is_none());
        }
    }

    #[test]
    fn the_first_row_for_the_open_place_is_lit() {
        let rail = Rail::build(vec![
            ("Places", vec![row("place", dir(r"C:\a"), Kind::Place)]),
            ("Pinned", vec![row("pin", dir(r"C:\a"), Kind::Pin { there: true })]),
        ]);
        assert_eq!(rail.selected(&dir(r"C:\a")), Some("place"));
        assert_eq!(rail.selected(&Loc::Pc), None);
    }

    #[test]
    fn a_gone_pin_takes_no_drops_and_does_not_open() {
        let gone = Spot { loc: dir(r"C:\gone"), kind: Kind::Pin { there: false } };
        assert_eq!(gone.dest(), None);
        assert!(!gone.usable());
        let bin = Spot { loc: Loc::Bin, kind: Kind::Bin };
        assert!(matches!(bin.dest(), Some(Dest::Bin)));
        let tag = Spot { loc: Loc::Tag(1), kind: Kind::Tag };
        assert_eq!(tag.dest(), None);
    }
}
