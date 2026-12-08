//! The widgets' small pictures, drawn from the design's own SVG paths (weather, and the media
//! buttons). They are served to GPUI as assets (`Assets`, under `widget/`) and drawn with its
//! `svg()` element, which takes only their shape and paints it in any colour; GPUI keeps each
//! one rasterised per pixel size.

use gpui::{AssetSource, SharedString};
use shellman_core::weather::Sky;
use std::borrow::Cow;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Pic {
    Sky(SkyPic),
    Play,
    Pause,
    Next,
    Previous,
}

/// `Sky`, hashable.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SkyPic {
    Sun,
    Moon,
    SunCloud,
    MoonCloud,
    Cloud,
    Fog,
    Drizzle,
    Rain,
    Sleet,
    Snow,
    Thunder,
}

impl From<Sky> for SkyPic {
    fn from(s: Sky) -> Self {
        match s {
            Sky::Clear => SkyPic::Sun,
            Sky::ClearNight => SkyPic::Moon,
            Sky::PartlyCloudy => SkyPic::SunCloud,
            Sky::PartlyCloudyNight => SkyPic::MoonCloud,
            Sky::Cloudy => SkyPic::Cloud,
            Sky::Fog => SkyPic::Fog,
            Sky::Drizzle => SkyPic::Drizzle,
            Sky::Rain => SkyPic::Rain,
            Sky::Sleet => SkyPic::Sleet,
            Sky::Snow => SkyPic::Snow,
            Sky::Thunder => SkyPic::Thunder,
        }
    }
}

const CLOUD: &str = "M7 18a4.5 4.5 0 0 1 .3-9 5.5 5.5 0 0 1 10.5 1.8A3.6 3.6 0 0 1 17.5 18z";
const RAIN_CLOUD: &str = "M7 15.5a4 4 0 0 1 .3-8 5.2 5.2 0 0 1 9.9 1.6A3.3 3.3 0 0 1 17 15.5z";

/// The SVG body (inside a 24 x 24 view box) of a picture.
fn body(p: Pic) -> String {
    let stroke = |d: &str| format!(r#"<g fill="none" stroke="white" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">{d}</g>"#);
    let path = |d: &str| format!(r#"<path d="{d}"/>"#);
    match p {
        Pic::Sky(s) => stroke(&match s {
            SkyPic::Sun => r#"<circle cx="12" cy="12" r="4"/><path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4"/>"#.to_owned(),
            SkyPic::Moon => path("M19.5 14.2A7.8 7.8 0 1 1 9.8 4.5a6.2 6.2 0 0 0 9.7 9.7z"),
            SkyPic::SunCloud => r#"<path d="M9.2 4.6v-1.4M3.6 10.2H2.2M5.2 6.2l-1-1M13.2 6.2l1-1"/><path d="M5.6 12.4a3.6 3.6 0 0 1 6.6-3.6"/><path d="M8.5 20a3.8 3.8 0 0 1 .3-7.6 4.7 4.7 0 0 1 9 1.5A3.1 3.1 0 0 1 17.5 20z"/>"#.to_owned(),
            SkyPic::MoonCloud => r#"<path d="M12.6 8.4A4.9 4.9 0 0 1 6.4 2.8a5.6 5.6 0 0 0-1.2 9.6"/><path d="M8.5 20a3.8 3.8 0 0 1 .3-7.6 4.7 4.7 0 0 1 9 1.5A3.1 3.1 0 0 1 17.5 20z"/>"#.to_owned(),
            SkyPic::Cloud => path(CLOUD),
            SkyPic::Fog => format!(r#"{}<path d="M4 20.5h8M15 20.5h5"/>"#, path("M7 15a4 4 0 0 1 .3-8 5.2 5.2 0 0 1 9.9 1.6A3.3 3.3 0 0 1 17 15z")),
            SkyPic::Drizzle => format!(r#"{}<path d="M9 19v.6M13 19v.6M17 19v.6"/>"#, path(RAIN_CLOUD)),
            SkyPic::Rain => format!(r#"{}<path d="M8.5 18.5l-.8 1.8M12.5 18.5l-.8 1.8M16.5 18.5l-.8 1.8"/>"#, path(RAIN_CLOUD)),
            SkyPic::Sleet => format!(r#"{}<path d="M8.5 18.5l-.8 1.8M16.5 18.5l-.8 1.8"/><circle cx="12.2" cy="19.6" r=".6"/>"#, path(RAIN_CLOUD)),
            SkyPic::Snow => format!(r#"{}<path d="M8.5 18.3v2.4M7.3 19.5h2.4M15.5 18.3v2.4M14.3 19.5h2.4"/>"#, path(RAIN_CLOUD)),
            SkyPic::Thunder => format!(r#"{}<path d="M12.5 15.5l-2 3.2h3l-2 3.3"/>"#, path(RAIN_CLOUD)),
        }),
        Pic::Play => r#"<path fill="white" d="M8 5.5v13l10.5-6.5z"/>"#.to_owned(),
        Pic::Pause => r#"<g fill="white"><rect x="6.5" y="5" width="4" height="14" rx="1.3"/><rect x="13.5" y="5" width="4" height="14" rx="1.3"/></g>"#.to_owned(),
        Pic::Next => r#"<g fill="white"><path d="M5 5.5v13l10-6.5z"/><rect x="16" y="5.5" width="3" height="13" rx="1"/></g>"#.to_owned(),
        Pic::Previous => r#"<g fill="white" transform="translate(24 0) scale(-1 1)"><path d="M5 5.5v13l10-6.5z"/><rect x="16" y="5.5" width="3" height="13" rx="1"/></g>"#.to_owned(),
    }
}

/// Every picture, for serving them by name.
const ALL: [Pic; 15] = [
    Pic::Sky(SkyPic::Sun),
    Pic::Sky(SkyPic::Moon),
    Pic::Sky(SkyPic::SunCloud),
    Pic::Sky(SkyPic::MoonCloud),
    Pic::Sky(SkyPic::Cloud),
    Pic::Sky(SkyPic::Fog),
    Pic::Sky(SkyPic::Drizzle),
    Pic::Sky(SkyPic::Rain),
    Pic::Sky(SkyPic::Sleet),
    Pic::Sky(SkyPic::Snow),
    Pic::Sky(SkyPic::Thunder),
    Pic::Play,
    Pic::Pause,
    Pic::Next,
    Pic::Previous,
];

/// Where GPUI finds a picture among the assets.
pub fn path(p: Pic) -> SharedString {
    format!("widget/{p:?}.svg").replace(['(', ')'], "").into()
}

/// The whole SVG file of a picture.
fn svg(p: Pic) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">{}</svg>"#, body(p))
}

/// The pictures as GPUI assets.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, at: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(ALL.into_iter().find(|p| path(*p) == at).map(|p| Cow::Owned(svg(p).into_bytes())))
    }

    fn list(&self, at: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(ALL.into_iter().map(path).filter(|p| p.starts_with(at)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_draws() {
        use resvg::{tiny_skia, usvg};
        for p in ALL {
            let bytes = Assets.load(&path(p)).unwrap().unwrap_or_else(|| panic!("{p:?} not served"));
            let tree = usvg::Tree::from_data(&bytes, &usvg::Options::default()).unwrap_or_else(|e| panic!("{p:?}: {e}"));
            let mut pixmap = tiny_skia::Pixmap::new(48, 48).unwrap();
            resvg::render(&tree, tiny_skia::Transform::from_scale(2.0, 2.0), &mut pixmap.as_mut());
            assert!(pixmap.pixels().iter().any(|c| c.alpha() > 0), "{p:?} is empty");
        }
        let paths: std::collections::HashSet<_> = ALL.into_iter().map(path).collect();
        assert_eq!(paths.len(), ALL.len());
        assert!(path(Pic::Sky(SkyPic::Sun)).ends_with("SkySun.svg"));
        assert_eq!(Assets.list("widget/").unwrap().len(), ALL.len());
    }
}
