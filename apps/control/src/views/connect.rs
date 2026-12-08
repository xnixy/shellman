//! The connectivity grid: Wi-Fi, Bluetooth, the network, and Focus where Windows offers it, in
//! tiles two to a row. The chip turns a radio on or off; the rest of the tile (or a right click)
//! opens the matching Settings page. What a click does is the panel's (`Control::click`), by the
//! tile's place in `tiles`.

use super::kit::{
    self, alpha, at, glyph_at, mix, text, Target, Ui, CARD_RADIUS, CHIP, GAP, LABEL, LABEL_H, R, SMALL, SMALL_H,
    TILE_INSET,
};
use crate::app::Control;
use gpui::{px, Context, InteractiveElement, MouseButton, ParentElement, StatefulInteractiveElement, Styled};
use shellman_core::system::radios::{Connectivity, Kind, Switch};
use shellman_core::system::status::Network;
use shellman_gpui::access::Role;
use shellman_ui::theme::glyph;

const TILE_HEIGHT: f32 = 58.0;

/// Whether there is any tile to show.
pub fn has_tiles(n: &Connectivity) -> bool {
    !tiles(n).is_empty()
}

/// What a tile's chip does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    Radio(Kind, bool),
    Focus(bool),
}

#[derive(Debug, PartialEq)]
pub struct Tile {
    glyph: char,
    title: &'static str,
    detail: String,
    on: bool,
    /// What the chip does; None when it cannot be switched here.
    pub toggle: Option<Toggle>,
    /// The Settings page the tile opens.
    pub page: &'static str,
}

/// The tiles for what this machine has. A missing radio has no tile.
pub fn tiles(n: &Connectivity) -> Vec<Tile> {
    let mut list = Vec::new();
    if let Some(wifi) = n.wifi {
        let detail = match wifi {
            Switch::On => n.wifi_name.clone().unwrap_or_else(|| "Not connected".into()),
            Switch::Off => "Off".into(),
            Switch::Disabled => "Unavailable".into(),
        };
        list.push(radio_tile(glyph::WIFI, "Wi-Fi", detail, wifi, Kind::WiFi, "ms-settings:network-wifi"));
    }
    if let Some(bt) = n.bluetooth {
        let detail = match bt {
            Switch::On => "On",
            Switch::Off => "Off",
            Switch::Disabled => "Unavailable",
        };
        list.push(radio_tile(glyph::BLUETOOTH, "Bluetooth", detail.into(), bt, Kind::Bluetooth, "ms-settings:bluetooth"));
    }
    if let Some(network) = n.network {
        // Wi-Fi's own tile names its network; this one is about the wired connection then.
        let on_wifi = n.wifi_name.is_some();
        let name = n.network_name.clone().filter(|_| network != Network::Offline);
        let detail = match (network, name) {
            (Network::Offline, _) => "Offline".to_string(),
            (Network::Internet, Some(name)) => name,
            (Network::Internet, None) => "Connected".into(),
            (Network::Local, Some(name)) => format!("{name} · No internet"),
            (Network::Local, None) => "No internet".into(),
        };
        list.push(Tile {
            glyph: if on_wifi || network == Network::Offline { glyph::GLOBE } else { glyph::ETHERNET },
            title: if on_wifi { "Network" } else { "Ethernet" },
            detail,
            on: network != Network::Offline,
            toggle: None,
            page: if on_wifi { "ms-settings:network-status" } else { "ms-settings:network-ethernet" },
        });
    }
    if let Some(focus) = n.focus {
        list.push(Tile {
            glyph: glyph::MOON,
            title: "Focus",
            detail: if focus { "On" } else { "Off" }.into(),
            on: focus,
            toggle: Some(Toggle::Focus(!focus)),
            page: "ms-settings:quiethours",
        });
    }
    list
}

fn radio_tile(g: char, title: &'static str, detail: String, s: Switch, kind: Kind, page: &'static str) -> Tile {
    Tile {
        glyph: g,
        title,
        detail,
        on: s.is_on(),
        toggle: (s != Switch::Disabled).then_some(Toggle::Radio(kind, !s.is_on())),
        page,
    }
}

/// Lay the grid out. `links` is whether Settings can open: without it, a tile whose page has
/// no classic fallback shows no chevron and its body does nothing (the chip still toggles).
pub fn show(ui: &mut Ui, cx: &mut Context<Control>, n: &Connectivity, links: bool) {
    let list = tiles(n);
    let width = ui.width;
    let half = (width - GAP) / 2.0;
    for (row_index, row) in list.chunks(2).enumerate() {
        let rect = ui.alloc(TILE_HEIGHT);
        for (i, t) in row.iter().enumerate() {
            let w = if row.len() == 1 { width } else { half };
            let r = R::new(rect.x + i as f32 * (half + GAP), rect.y, w, TILE_HEIGHT);
            tile(ui, cx, r, t, row_index * 2 + i, links);
        }
    }
}

fn tile(ui: &mut Ui, cx: &mut Context<Control>, rect: R, t: &Tile, index: usize, links: bool) {
    let links = crate::settings_page::can_open(t.page, links);
    let p = ui.p;
    let (body_t, chip_t) = (Target::Tile(index), Target::Chip(index));
    // On: the accent fills the tile. Off: a soft tile with a hairline.
    let (on_fill, on_fg) = kit::on_colors(&p);
    let (fill, hover_fill, ink, detail) = if t.on {
        // Hovered, the accent leans toward the text colour, which keeps its ink readable; high
        // contrast keeps Windows' highlight pair as it is.
        let hover = if p.high_contrast { on_fill } else { mix(on_fill, p.text, 0.08) };
        (on_fill, hover, on_fg, alpha(on_fg, 215))
    } else {
        (kit::field(&p, false), kit::field(&p, true), p.text, p.muted)
    };
    let mut body = at(rect).id(("tile", index)).rounded(px(CARD_RADIUS)).bg(fill);
    if !t.on {
        body = body.border_1().border_color(kit::line(&p));
    }
    if links {
        let text = p.text;
        let hc_off = p.high_contrast && !t.on;
        body = body
            .hover(move |s| if hc_off { s.border_color(text) } else { s.bg(hover_fill) })
            .on_click(kit::click(cx, body_t))
            .on_mouse_down(MouseButton::Right, kit::secondary(cx, body_t));
    }
    ui.add(body);
    ui.focusable(body_t, rect, CARD_RADIUS);
    // The tile opens its Settings page (a link-like button); without a page it is a label.
    let role = if links { Role::Button } else { Role::Label };
    ui.speak(body_t, rect, role, || tile_name(t, links), |i| i);

    let chip_rect = R::centered(rect.x + TILE_INSET + CHIP / 2.0, rect.cy(), CHIP, CHIP);
    let text_left = chip_rect.right() + 10.0;
    let text_right = if links { rect.right() - 28.0 } else { rect.right() - 12.0 };
    let text_width = (text_right - text_left).max(1.0);
    ui.add(text(R::new(text_left, rect.cy() - 1.0 - LABEL_H, text_width, LABEL_H), t.title, LABEL, ink));
    ui.add(text(R::new(text_left, rect.cy() + 1.0, text_width, SMALL_H), t.detail.clone(), SMALL, detail));
    if links {
        if t.toggle.is_some() && !p.high_contrast {
            ui.add(at(R::new(rect.right() - 26.0, rect.y + 12.0, 1.0, rect.h - 24.0)).bg(alpha(ink, 45)));
        }
        ui.add(glyph_at(R::centered(rect.right() - 15.0, rect.cy(), 16.0, 16.0), glyph::CHEVRON, 10.0, alpha(detail, 185)));
    }

    // The chip is a round well in the tile: a veil of the ink colour, stronger when hovered.
    let veil = alpha(ink, if t.on { 40 } else { 22 });
    let veil_hover = alpha(ink, 70);
    let mut chip = at(chip_rect).rounded(px(kit::CONTROL_RADIUS)).text_color(ink).flex().items_center().justify_center();
    chip = if p.high_contrast { chip.border_1().border_color(ink) } else { chip.bg(veil) };
    let chip = chip.child(kit::glyph(t.glyph, kit::GLYPH));
    if t.toggle.is_some() {
        let hc = p.high_contrast;
        let mut chip = chip
            .id(("chip", index))
            .occlude()
            .hover(move |s| if hc { s.border_2() } else { s.bg(veil_hover) })
            .on_click(kit::click(cx, chip_t));
        if links {
            chip = chip.on_mouse_down(MouseButton::Right, kit::secondary(cx, chip_t));
        }
        ui.add(chip);
        ui.focusable(chip_t, chip_rect, kit::CONTROL_RADIUS);
        // A switch: a checkbox stands in.
        let on = t.on;
        ui.speak(chip_t, chip_rect, Role::CheckBox, || t.title.to_owned(), |i| i.selected(on));
    } else {
        ui.add(chip);
    }
}

/// What a screen reader reads for a tile's body: its title and state line, and that it opens
/// Settings when it does.
fn tile_name(t: &Tile, links: bool) -> String {
    let mut s = t.title.to_owned();
    if !t.detail.is_empty() {
        s = format!("{s}, {}", t.detail);
    }
    if links {
        s.push_str(", open settings");
    }
    s
}

/// Show a switch the user flipped at once, before the radio's own event confirms it.
pub fn assume(n: &mut Connectivity, toggle: Toggle) {
    let to = |on: bool| if on { Switch::On } else { Switch::Off };
    match toggle {
        Toggle::Radio(Kind::WiFi, on) => n.wifi = Some(to(on)),
        Toggle::Radio(Kind::Bluetooth, on) => n.bluetooth = Some(to(on)),
        Toggle::Focus(on) => n.focus = Some(on),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_reads_its_title_state_and_link() {
        let n = Connectivity { network: Some(Network::Internet), ..Default::default() };
        let list = tiles(&n);
        let name = tile_name(&list[0], true);
        assert!(name.starts_with("Ethernet"), "{name}");
        assert!(name.ends_with(", open settings"), "{name}");
        assert!(!tile_name(&list[0], false).contains("settings"));
    }

    #[test]
    fn missing_radios_have_no_tiles() {
        let n = Connectivity { network: Some(Network::Internet), ..Default::default() };
        let list = tiles(&n);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "Ethernet");
        assert_eq!(list[0].toggle, None);
    }

    #[test]
    fn a_radio_switched_off_in_hardware_cannot_be_toggled() {
        let n = Connectivity { wifi: Some(Switch::Disabled), bluetooth: Some(Switch::Off), ..Default::default() };
        let list = tiles(&n);
        assert_eq!(list[0].toggle, None);
        assert_eq!(list[0].detail, "Unavailable");
        assert_eq!(list[1].toggle, Some(Toggle::Radio(Kind::Bluetooth, true)));
    }

    #[test]
    fn wifi_names_its_network() {
        let n = Connectivity {
            wifi: Some(Switch::On),
            wifi_name: Some("Home".into()),
            network: Some(Network::Internet),
            network_name: Some("Home".into()),
            ..Default::default()
        };
        let list = tiles(&n);
        assert_eq!(list[0].detail, "Home");
        assert_eq!(list[0].toggle, Some(Toggle::Radio(Kind::WiFi, false)));
        assert_eq!(list[1].title, "Network");
    }

    #[test]
    fn a_flipped_switch_shows_at_once() {
        let mut n = Connectivity { bluetooth: Some(Switch::On), ..Default::default() };
        assume(&mut n, Toggle::Radio(Kind::Bluetooth, false));
        assert_eq!(n.bluetooth, Some(Switch::Off));
    }
}
