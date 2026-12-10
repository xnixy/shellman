//! What a frame paints (`Op`), text measuring, the theme's colours as GPUI colours, and the
//! elements the shapes become.

use crate::geom::{Pos2, Rect, Vec2};
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, img, point, px, AnyElement, BoxShadow, FontWeight, Hsla, Image, IntoElement, ObjectFit, ParentElement,
    PathBuilder, Rgba, SharedString, Styled, StyledImage, TextRun, Window,
};
pub use shellman_gpui::theme::mix;
use shellman_ui::theme::Color32;
use std::sync::Arc;

pub const TEXT_FAMILY: &str = "Segoe UI";
pub const ICON_FAMILY: &str = "Segoe Fluent Icons";

/// A font: Segoe UI (regular or semibold), or the icon font.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    pub size: f32,
    pub semibold: bool,
    pub icons: bool,
}

impl Font {
    pub const fn new(size: f32) -> Self {
        Self { size, semibold: false, icons: false }
    }

    pub const fn semibold(size: f32) -> Self {
        Self { size, semibold: true, icons: false }
    }

    pub const fn icons(size: f32) -> Self {
        Self { size, semibold: false, icons: true }
    }

    /// The height of one line: Segoe UI's ascent and descent; the icon font's glyphs are square.
    pub fn line_h(&self) -> f32 {
        if self.icons {
            self.size.ceil()
        } else {
            (self.size * 1.33).round()
        }
    }

    pub fn gpui(&self) -> gpui::Font {
        let mut f = gpui::font(if self.icons { ICON_FAMILY } else { TEXT_FAMILY });
        if self.semibold {
            f.weight = FontWeight::SEMIBOLD;
        }
        f
    }

    fn run(&self, len: usize) -> TextRun {
        TextRun { len, font: self.gpui(), color: Hsla::default(), background_color: None, underline: None, strikethrough: None }
    }
}

/// A line of text, measured.
#[derive(Clone, Debug)]
pub struct Galley {
    pub text: SharedString,
    pub font: Font,
    pub size: Vec2,
}

/// Where text goes against the point it is placed at: 0 left or top, 0.5 centre, 1 right or
/// bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Align2 {
    pub x: f32,
    pub y: f32,
}

impl Align2 {
    pub const LEFT_TOP: Self = Self { x: 0.0, y: 0.0 };
    pub const LEFT_CENTER: Self = Self { x: 0.0, y: 0.5 };
    pub const CENTER_CENTER: Self = Self { x: 0.5, y: 0.5 };
}

pub fn layout(window: &mut Window, text: String, font: Font) -> Galley {
    let text = if text.contains(['\n', '\r']) { text.replace(['\n', '\r'], " ") } else { text };
    let width = if text.is_empty() {
        0.0
    } else {
        f32::from(window.text_system().layout_line(&text, px(font.size), &[font.run(text.len())], None).width)
    };
    Galley { text: text.into(), size: Vec2::new(width.ceil(), font.line_h()), font }
}

pub fn wrapped_height(window: &mut Window, text: &str, font: Font, width: f32) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let line_h = px(font.line_h());
    match window.text_system().shape_text(text.to_owned().into(), px(font.size), &[font.run(text.len())], Some(px(width.max(1.0))), None) {
        Ok(lines) => lines.iter().map(|l| f32::from(l.size(line_h).height)).sum(),
        Err(_) => font.line_h(),
    }
}

/// One thing painted, in points of the window.
pub enum Op {
    Rect { rect: Rect, radius: f32, fill: Rgba, line: Option<(f32, Rgba)> },
    Shadow { rect: Rect, radius: f32, offset_y: f32, blur: f32, color: Rgba },
    Path { points: Vec<Pos2>, width: f32, color: Rgba },
    /// Text from `at` (its top-left). With `width`, cut there with an ellipsis; with `rows`
    /// too, wrapped at `width` to at most that many lines.
    Text { at: Pos2, galley: Galley, color: Rgba, width: Option<f32>, rows: Option<usize> },
    Image { rect: Rect, image: Arc<Image>, radius: f32, opacity: f32 },
    Element { rect: Rect, element: AnyElement },
    /// Ops shown only inside `rect`.
    Clip { rect: Rect, ops: Vec<Op> },
    /// Ops painted here, filled in later in the frame (what goes under content laid out first).
    Many(Vec<Op>),
}

fn hsla(c: Rgba) -> Hsla {
    c.into()
}

/// The elements for `ops`, inside a parent whose top-left is `origin` (window points).
pub fn elements(ops: Vec<Op>, origin: Pos2) -> Vec<AnyElement> {
    let mut out = Vec::with_capacity(ops.len());
    for op in ops {
        match op {
            Op::Many(ops) => out.extend(elements(ops, origin)),
            op => out.push(element(op, origin)),
        }
    }
    out
}

fn placed(r: Rect, origin: Pos2) -> gpui::Div {
    div().absolute().left(px(r.left() - origin.x)).top(px(r.top() - origin.y)).w(px(r.width().max(0.0))).h(px(r.height().max(0.0)))
}

fn element(op: Op, origin: Pos2) -> AnyElement {
    match op {
        Op::Rect { rect, radius, fill, line } => placed(rect, origin)
            .rounded(px(radius))
            .when(fill.a > 0.0, |d| d.bg(hsla(fill)))
            .when_some(line, |d, (w, c)| d.border(px(w)).border_color(hsla(c)))
            .into_any_element(),
        Op::Shadow { rect, radius, offset_y, blur, color } => placed(rect, origin)
            .rounded(px(radius))
            .shadow(vec![BoxShadow { color: hsla(color), offset: point(px(0.0), px(offset_y)), blur_radius: px(blur), inset: false, spread_radius: px(0.0) }])
            .into_any_element(),
        Op::Path { points, width, color } => {
            let origin_pt = origin;
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let mut b = PathBuilder::stroke(px(width));
                    let at = |p: &Pos2| point(bounds.origin.x + px(p.x - origin_pt.x), bounds.origin.y + px(p.y - origin_pt.y));
                    b.move_to(at(&points[0]));
                    for p in &points[1..] {
                        b.line_to(at(p));
                    }
                    if let Ok(path) = b.build() {
                        window.paint_path(path, hsla(color));
                    }
                },
            )
            .absolute()
            .left_0()
            .top_0()
            .size_full()
            .into_any_element()
        }
        Op::Text { at, galley, color, width, rows } => {
            let f = galley.font;
            let mut d = div()
                .absolute()
                .left(px(at.x - origin.x))
                .top(px(at.y - origin.y))
                .text_size(px(f.size))
                .line_height(px(f.line_h()))
                .font_family(if f.icons { ICON_FAMILY } else { TEXT_FAMILY })
                .text_color(hsla(color));
            if f.semibold {
                d = d.font_weight(FontWeight::SEMIBOLD);
            }
            d = match (width, rows) {
                (Some(w), Some(rows)) => d.w(px(w)).line_clamp(rows).text_ellipsis(),
                (Some(w), None) => d.w(px(w)).h(px(f.line_h())).overflow_hidden().whitespace_nowrap().text_ellipsis(),
                _ => d.whitespace_nowrap(),
            };
            d.child(galley.text).into_any_element()
        }
        Op::Image { rect, image, radius, opacity } => img(image)
            .absolute()
            .left(px(rect.left() - origin.x))
            .top(px(rect.top() - origin.y))
            .w(px(rect.width()))
            .h(px(rect.height()))
            .rounded(px(radius))
            .object_fit(ObjectFit::Contain)
            .opacity(opacity)
            .into_any_element(),
        Op::Element { rect, element } => placed(rect, origin).child(element).into_any_element(),
        Op::Clip { rect, ops } => placed(rect, origin).overflow_hidden().children(elements(ops, rect.min)).into_any_element(),
        Op::Many(ops) => div().children(elements(ops, origin)).into_any_element(),
    }
}

// Colours.

/// A theme colour (straight alpha) as GPUI's.
pub fn rgba(c: Color32) -> Rgba {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: a as f32 / 255.0 }
}

pub fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    Rgba { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

/// `c` with alpha `a` (0 to 255).
pub fn with_alpha(c: Rgba, a: u8) -> Rgba {
    Rgba { a: a as f32 / 255.0, ..c }
}

/// `c` with its alpha multiplied by `k`.
pub fn faded(c: Rgba, k: f32) -> Rgba {
    Rgba { a: c.a * k.clamp(0.0, 1.0), ..c }
}

/// `c` without transparency.
pub fn opaque(c: Rgba) -> Rgba {
    Rgba { a: 1.0, ..c }
}

/// `a` towards `b` by `t`, alpha included.
pub fn lerp(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let l = |x: f32, y: f32| x + (y - x) * t;
    Rgba { r: l(a.r, b.r), g: l(a.g, b.g), b: l(a.b, b.b), a: l(a.a, b.a) }
}

pub const TRANSPARENT: Rgba = Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
pub const WHITE: Rgba = Rgba { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };

/// The theme's colours for the bars, as GPUI colours: the shared `Palette` and the few shell
/// tokens it has no name for (hover and press washes, the popover surface, tracks).
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub light: bool,
    pub high_contrast: bool,
    pub bg: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    /// The accent as a fill (`accent_fill`).
    pub accent: Rgba,
    pub accent_text: Rgba,
    pub on_accent: Rgba,
    pub primary: Rgba,
    pub on_primary: Rgba,
    pub warn: Rgba,
    pub danger: Rgba,
    pub border: Rgba,
    pub surface0: Rgba,
    pub surface1: Rgba,
    pub popup: Rgba,
    pub track: Rgba,
    pub separator: Rgba,
    pub shadow: Rgba,
    pub hover_soft: Rgba,
    pub press_soft: Rgba,
}

pub fn theme() -> Theme {
    let p = shellman_gpui::Palette::current();
    let c = shellman_ui::theme::colors();
    Theme {
        light: p.is_light,
        high_contrast: p.high_contrast,
        bg: rgba(c.bg),
        text: rgba(c.text),
        muted: rgba(c.muted),
        accent: rgba(c.accent_fill),
        accent_text: rgba(c.accent_text),
        on_accent: rgba(c.on_accent),
        primary: rgba(c.primary),
        on_primary: rgba(c.on_primary),
        warn: rgba(c.warn),
        danger: rgba(c.danger),
        border: rgba(c.hairline),
        surface0: rgba(c.surface0),
        surface1: rgba(c.surface1),
        popup: rgba(c.popup),
        track: rgba(c.track),
        separator: rgba(c.separator),
        shadow: rgba(c.shadow),
        hover_soft: rgba(c.hover_soft),
        press_soft: rgba(c.press_soft),
    }
}

/// The pixel size of a PNG image (what `shellman_gpui::icons` hands out), from its header.
pub fn image_px(image: &Image) -> Option<(u32, u32)> {
    let b = image.bytes();
    if b.len() < 24 || &b[1..4] != b"PNG" {
        return None;
    }
    let w = u32::from_be_bytes(b[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(b[20..24].try_into().ok()?);
    Some((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_colours_keep_their_straight_alpha() {
        let c = rgba(shellman_ui::theme::with_alpha(Color32::from_rgb(200, 100, 50), 128));
        assert!((c.r - 200.0 / 255.0).abs() < 0.02 && (c.a - 128.0 / 255.0).abs() < 0.01);
        assert_eq!(mix(WHITE, TRANSPARENT, 0.5).a, 1.0);
        assert_eq!(faded(WHITE, 0.25).a, 0.25);
    }

    #[test]
    fn png_sizes_are_read_from_the_header() {
        let img = shellman_gpui::icons::image_from_rgba(3, 2, &[0; 24]).unwrap();
        assert_eq!(image_px(&img), Some((3, 2)));
        assert_eq!(image_px(&Image::empty()), None);
    }
}
