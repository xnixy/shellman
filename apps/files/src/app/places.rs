//! The apps' places on the rail: the places other apps registered for Explorer's navigation
//! pane (OneDrive, Dropbox, iCloud, ...), with their own names and icons.

use super::actions::Action;
use super::menu::item;
use super::popup::Entry;
use super::rail::{Kind, Spot};
use super::tab::Loc;
use gpui::Image;
use shellman_core::places::Place;
use shellman_core::places_reg::{self, PlacesWatcher};
use shellman_gpui::icons::image_from_rgba;
use shellman_ui::theme::glyph;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// The icon's size in points; the pixels asked for follow the screen's scale.
const ICON_PT: f32 = 16.0;

enum Slot {
    Pending,
    Ready(Arc<Image>),
    /// The entry's own icon could not be loaded; the folder's shell icon stands in.
    Missing,
}

/// A request: place id, the icon as registered, and the size in pixels.
type Request = (String, String, i32);

pub(super) struct Registered {
    watcher: PlacesWatcher,
    list: Vec<Place>,
    icons: HashMap<(String, i32), Slot>,
    ask: Sender<Request>,
    done: Receiver<(String, i32, Option<(usize, usize, Vec<[u8; 4]>)>)>,
}

impl Registered {
    pub(super) fn new() -> Self {
        let (ask, requests) = channel::<Request>();
        let (reply, done) = channel();
        // One worker: cloud folders' icons can be slow, and the UI must never wait for them.
        std::thread::spawn(move || {
            for (id, spec, px) in requests {
                let image = places_reg::load_icon_rgba(&spec, px);
                if reply.send((id, px, image)).is_err() {
                    return;
                }
            }
        });
        Self {
            watcher: PlacesWatcher::headless(),
            list: Vec::new(),
            icons: HashMap::new(),
            ask,
            done,
        }
    }

    /// Take what the watcher and the icon worker have for us.
    pub(super) fn poll(&mut self) -> bool {
        let mut any = false;
        if let Some(list) = self.watcher.poll() {
            self.list = list;
            self.icons.clear();
            any = true;
        }
        while let Ok((id, px, image)) = self.done.try_recv() {
            any = true;
            let slot = match image {
                Some((width, height, mut pixels)) => {
                    mono(&mut pixels, width);
                    let mut straight = Vec::with_capacity(pixels.len() * 4);
                    for [_, _, _, a] in pixels {
                        if a == 0 {
                            straight.extend_from_slice(&[0, 0, 0, 0]);
                        } else {
                            straight.extend_from_slice(&[255, 255, 255, a]);
                        }
                    }
                    match image_from_rgba(width as u32, height as u32, &straight) {
                        Some(img) => Slot::Ready(img),
                        None => Slot::Missing,
                    }
                }
                None => Slot::Missing,
            };
            self.icons.insert((id, px), slot);
        }
        any
    }

    /// The entry's own icon, once loaded: None while it is loading or when it has none.
    fn icon(&mut self, place: &Place, px: i32) -> Option<Arc<Image>> {
        let key = (place.id.clone(), px);
        if !self.icons.contains_key(&key) {
            match &place.icon {
                Some(spec) => {
                    self.icons.insert(key.clone(), Slot::Pending);
                    let _ = self.ask.send((place.id.clone(), spec.clone(), px));
                }
                None => {
                    self.icons.insert(key.clone(), Slot::Missing);
                }
            }
        }
        match self.icons.get(&key) {
            Some(Slot::Ready(t)) => Some(t.clone()),
            _ => None,
        }
    }

    fn icon_pending(&self, place: &Place, px: i32) -> bool {
        matches!(self.icons.get(&(place.id.clone(), px)), Some(Slot::Pending))
    }
}

/// `ids` with `id` added: the hidden list's only operations, kept apart so they can be tested.
/// Turn an app's coloured icon into a one-colour mark, so it sits with the rail's glyphs: every
/// pixel becomes white, and how solid it is follows how far its colour stands out from the
/// tile's. The tile's colour is the most common one inside it; whatever differs from it is the
/// figure: a white cloud on a blue tile, a blue cloud on a white one (iCloud Drive), a coloured
/// flower on white (iCloud Photos), a dark logo on a light tile. The tile's own rim (a thin dark
/// or light edge) is left out, so it never comes through as an empty square. A flat icon keeps
/// its outline. `width`: pixels per row (the icon is `width` wide).
fn mono(pixels: &mut [[u8; 4]], width: usize) {
    let width = width.max(1);
    let height = pixels.len() / width;
    // Colours are stored premultiplied; undo that so a soft edge is not read as dark.
    let rgb = |c: &[u8; 4]| {
        let a = c[3].max(1) as f32;
        [c[0] as f32 / a, c[1] as f32 / a, c[2] as f32 / a]
    };
    // Within `rim` pixels of the outside (a see-through pixel or the image's edge): the tile's rim.
    let rim = (width / 24).max(1) as isize;
    let near_edge = |i: usize| {
        let (x, y) = ((i % width) as isize, (i / width) as isize);
        (-rim..=rim).any(|dy| {
            (-rim..=rim).any(|dx| {
                let (nx, ny) = (x + dx, y + dy);
                nx < 0 || ny < 0 || nx >= width as isize || ny >= height as isize || pixels[ny as usize * width + nx as usize][3] < 200
            })
        })
    };
    let inner: Vec<usize> = (0..pixels.len()).filter(|&i| pixels[i][3] >= 200 && !near_edge(i)).collect();
    // The tile's colour: the per-channel median of the inside.
    let median = |k: usize| {
        let mut v: Vec<f32> = inner.iter().map(|&i| rgb(&pixels[i])[k]).collect();
        v.sort_by(|a, b| a.total_cmp(b));
        v.get(v.len() / 2).copied().unwrap_or(0.0)
    };
    let tile = [median(0), median(1), median(2)];
    let dist = |c: &[u8; 4]| {
        let p = rgb(c);
        ((p[0] - tile[0]).powi(2) + (p[1] - tile[1]).powi(2) + (p[2] - tile[2]).powi(2)).sqrt() / 3f32.sqrt()
    };
    let most = inner.iter().map(|&i| dist(&pixels[i])).fold(0.0f32, f32::max);
    let flat = inner.is_empty() || most < 0.12;
    let level = |d: f32| {
        let t = ((d / most - 0.25) / 0.4).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let parts: Vec<f32> = (0..pixels.len())
        .map(|i| if flat { 1.0 } else if near_edge(i) { 0.0 } else { level(dist(&pixels[i])) })
        .collect();
    for (c, part) in pixels.iter_mut().zip(parts) {
        let a = (c[3] as f32 * part).round() as u8;
        *c = [a, a, a, a];
    }
}

pub(super) fn hide(hidden: &mut Vec<String>, id: &str) -> bool {
    if hidden.iter().any(|h| h.eq_ignore_ascii_case(id)) {
        return false;
    }
    hidden.push(id.to_string());
    true
}

pub(super) fn show(hidden: &mut Vec<String>, id: &str) -> bool {
    let before = hidden.len();
    hidden.retain(|h| !h.eq_ignore_ascii_case(id));
    hidden.len() != before
}

fn is_hidden(hidden: &[String], id: &str) -> bool {
    hidden.iter().any(|h| h.eq_ignore_ascii_case(id))
}

pub(super) enum AppPlaceIcon {
    Image(Arc<Image>),
    Blank,
    FolderGlyph,
}

pub(super) struct AppRailItem {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) tip: String,
    pub(super) icon: AppPlaceIcon,
    pub(super) spot: Spot,
}

impl super::FileMan {
    /// The apps' places the user has not hidden.
    pub(super) fn shown_apps(&self) -> Vec<Place> {
        self.apps
            .list
            .iter()
            .filter(|p| !is_hidden(&self.settings.hidden_places, &p.id))
            .cloned()
            .collect()
    }

    /// The apps' places' rows on the rail, with their own icons: the app's, else the folder's
    /// shell icon, else a plain folder glyph (nothing while the app's icon is still loading).
    pub(super) fn rail_apps(&mut self, scale: f32) -> Vec<AppRailItem> {
        let px = (ICON_PT * scale).round() as i32;
        let mut rows = Vec::new();
        for place in self.shown_apps() {
            let own = self.apps.icon(&place, px);
            let pending = self.apps.icon_pending(&place, px);
            let shell = if own.is_none() && !pending { self.thumbs.get(&place.target, false) } else { None };
            let icon = match own.or(shell) {
                Some(img) => AppPlaceIcon::Image(img),
                None if pending => AppPlaceIcon::Blank,
                None => AppPlaceIcon::FolderGlyph,
            };
            let tip = format!("{}\n{}", place.name, place.target.display());
            rows.push(AppRailItem {
                id: format!("app:{}", place.id),
                name: place.name.clone(),
                tip,
                icon,
                spot: Spot { loc: Loc::Dir(place.target.clone()), kind: Kind::App(place.id.clone()) },
            });
        }
        rows
    }

    /// Entries for the rail's empty-area context menu: bring hidden places back.
    pub(super) fn rail_background_entries(&self) -> Vec<Entry<Action>> {
        let hidden: Vec<&Place> = self
            .apps
            .list
            .iter()
            .filter(|p| is_hidden(&self.settings.hidden_places, &p.id))
            .collect();
        hidden_entries(&hidden)
    }

    pub(super) fn set_place_hidden(&mut self, id: &str, hidden: bool) {
        let changed = if hidden {
            hide(&mut self.settings.hidden_places, id)
        } else {
            show(&mut self.settings.hidden_places, id)
        };
        if changed {
            self.save_pending = true;
        }
    }
}

/// The rail background's menu: the hidden places, to show again, or a note that there are none.
fn hidden_entries(hidden: &[&Place]) -> Vec<Entry<Action>> {
    if hidden.is_empty() {
        return vec![Entry::item(Action::Refresh, "No hidden places").icon(glyph::INFO).enabled(false)];
    }
    hidden.iter().map(|p| item(Action::ShowPlace(p.id.clone()), glyph::FOLDER, format!("Show {}", p.name))).collect()
}
#[cfg(test)]
mod tests {
    use super::*;

    /// An 8 x 8 icon: a `tile` square with a 1 px `rim`, and a 2 x 2 `figure` in the middle.
    fn icon(tile: [u8; 4], rim: [u8; 4], figure: [u8; 4]) -> Vec<[u8; 4]> {
        (0..64)
            .map(|i| {
                let (x, y) = (i % 8, i / 8);
                if x == 0 || y == 0 || x == 7 || y == 7 {
                    rim
                } else if (3..5).contains(&x) && (3..5).contains(&y) {
                    figure
                } else {
                    tile
                }
            })
            .collect()
    }

    const WHITE: [u8; 4] = [255, 255, 255, 255];

    const fn rgb(r: u8, g: u8, b: u8) -> [u8; 4] {
        [r, g, b, 255]
    }

    #[test]
    fn a_coloured_icon_becomes_a_white_mark_of_its_figure() {
        let (centre, tile) = (3 * 8 + 3, 2 * 8 + 2);
        // A white figure on a blue tile: the figure stays, the tile goes.
        let mut px = icon(rgb(20, 90, 230), rgb(20, 90, 230), WHITE);
        mono(&mut px, 8);
        assert_eq!(px[tile][3], 0);
        assert_eq!(px[centre], WHITE);
        // A dark figure on a light tile.
        let mut px = icon(WHITE, WHITE, rgb(10, 10, 10));
        mono(&mut px, 8);
        assert_eq!(px[tile][3], 0);
        assert_eq!(px[centre], WHITE);
        // One flat colour keeps its shape.
        let mut px = vec![rgb(200, 30, 30); 64];
        mono(&mut px, 8);
        assert!(px.iter().all(|c| *c == WHITE));
    }

    /// iCloud Drive's icon: a blue cloud on a white tile with a thin near-black rim. The rim was
    /// the darkest thing in it and swallowed the cloud: an empty square came out.
    #[test]
    fn a_dark_rim_is_not_the_figure() {
        let mut px = icon(WHITE, rgb(5, 5, 5), rgb(70, 150, 235));
        mono(&mut px, 8);
        assert_eq!(px[3 * 8 + 3], WHITE, "the cloud stays");
        assert_eq!(px[0][3], 0, "the rim goes");
        assert_eq!(px[2 * 8 + 2][3], 0, "the tile goes");
    }

    #[test]
    fn hidden_list_hides_once_and_shows_back() {
        let mut h = Vec::new();
        assert!(hide(&mut h, "{ABC}"));
        assert!(!hide(&mut h, "{abc}"));
        assert!(hide(&mut h, "{DEF}"));
        assert!(is_hidden(&h, "{Abc}"));
        assert!(show(&mut h, "{abc}"));
        assert!(!show(&mut h, "{abc}"));
        assert_eq!(h, ["{DEF}"]);
    }
}
