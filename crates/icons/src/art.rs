//! The eleven icons ("Neon"): a graphite plate tinted by the app's hue, a vivid two-hue glyph with a
//! soft glow. Each is an SVG template (`svg/<app>.svg`, and `svg/<app>-small.svg` redrawn chunkier
//! for 16-24 px) whose colours are tokens `@L C H A@`; `render` fills them in from the accent
//! (see `color::token`) and rasterises the result with resvg.

use crate::color;
use resvg::{tiny_skia, usvg};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    /// The shell itself (and any of its exes without an icon of their own): a pane over the bar.
    Shellman,
    Files,
    Settings,
    Tasks,
    Terminal,
    Installer,
    Launcher,
    Control,
    Updater,
    /// The snipping tool: a picture inside crop marks.
    Snip,
    Notepad,
    Photos,
}

impl Kind {
    pub const ALL: [Kind; 12] = [
        Kind::Shellman,
        Kind::Files,
        Kind::Settings,
        Kind::Tasks,
        Kind::Terminal,
        Kind::Installer,
        Kind::Launcher,
        Kind::Control,
        Kind::Updater,
        Kind::Snip,
        Kind::Notepad,
        Kind::Photos,
    ];

    /// The icon's file name stem (`assets/icons/<name>.ico`).
    pub fn name(self) -> &'static str {
        match self {
            Kind::Shellman => "shellman",
            Kind::Files => "files",
            Kind::Settings => "settings",
            Kind::Tasks => "tasks",
            Kind::Terminal => "terminal",
            Kind::Installer => "installer",
            Kind::Launcher => "launcher",
            Kind::Control => "control",
            Kind::Updater => "updater",
            Kind::Snip => "snip",
            Kind::Notepad => "notepad",
            Kind::Photos => "photos",
        }
    }

    /// The SVG template: the small redraw below 32 px.
    fn template(self, small: bool) -> &'static str {
        macro_rules! pick {
            ($($kind:ident => $name:literal),*) => {
                match (self, small) {
                    $(
                        (Kind::$kind, false) => include_str!(concat!("../svg/", $name, ".svg")),
                        (Kind::$kind, true) => include_str!(concat!("../svg/", $name, "-small.svg")),
                    )*
                }
            };
        }
        pick!(
            Shellman => "shellman",
            Files => "files",
            Settings => "settings",
            Tasks => "tasks",
            Terminal => "terminal",
            Installer => "installer",
            Launcher => "launcher",
            Control => "control",
            Updater => "updater",
            Snip => "snip",
            Notepad => "notepad",
            Photos => "photos"
        )
    }
}

/// The template with every colour token replaced by `#rrggbbaa`.
fn fill(template: &str, accent_hue: f32) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('@') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let end = after.find('@').expect("colour token is closed");
        let [r, g, b, a] = color::token(&after[..end], accent_hue).expect("colour token parses");
        out.push_str(&format!("#{r:02x}{g:02x}{b:02x}{a:02x}"));
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// The icon of `icon` in `accent`, `size` x `size` straight (not premultiplied) RGBA.
/// About a millisecond at 32 px and a few at 256 (optimised); callers cache by (kind, size, accent).
pub fn render(icon: Kind, size: u32, accent: [u8; 3]) -> Vec<u8> {
    let Some(mut pixmap) = tiny_skia::Pixmap::new(size, size) else {
        return Vec::new();
    };
    let small = size < 32;
    let svg = fill(icon.template(small), color::hue(accent));
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).expect("built-in icon template parses");
    // The plate is 4..96 of 100. Small icons are drawn with it on whole pixels, 1 px in from each
    // edge, so its outline is crisp; the small templates are laid out for that grid.
    let (k, t) = if small {
        let k = (size as f32 - 2.0) / 92.0;
        (k, 1.0 - 4.0 * k)
    } else {
        (size as f32 / tree.size().width(), 0.0)
    };
    resvg::render(&tree, tiny_skia::Transform::from_row(k, 0.0, 0.0, k, t, t), &mut pixmap.as_mut());
    let mut out = pixmap.take();
    for px in out.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a != 0 && a != 255 {
            for v in &mut px[..3] {
                *v = ((*v as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_is_filled_in() {
        for kind in Kind::ALL {
            for small in [false, true] {
                let svg = fill(kind.template(small), 15.8);
                assert!(!svg.contains('@'), "{kind:?} small={small}");
                assert!(usvg::Tree::from_str(&svg, &usvg::Options::default()).is_ok(), "{kind:?} small={small}");
            }
        }
    }
}
