//! What the editor keeps: the snip as taken, and the steps made on it since (marks and crops),
//! in order, so undo takes the last one off. Marks are kept in the snip's own pixels; a crop only
//! says which part is kept, so undoing it brings back marks drawn outside it.
//!
//! The marks are drawn as one SVG (`svg`) over the snip by resvg (`flatten`): the same picture for
//! the screen, the clipboard and the file.

use crate::bitmap::Bitmap;
use crate::geom::Rect;

/// The editor's tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Highlighter,
    Arrow,
    Rectangle,
    Text,
    Crop,
}

impl Tool {
    pub const ALL: [Tool; 6] = [Tool::Pen, Tool::Highlighter, Tool::Arrow, Tool::Rectangle, Tool::Text, Tool::Crop];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Pen => "Pen",
            Tool::Highlighter => "Highlighter",
            Tool::Arrow => "Arrow",
            Tool::Rectangle => "Rectangle",
            Tool::Text => "Text",
            Tool::Crop => "Crop",
        }
    }

    /// Its Segoe Fluent Icons glyph.
    pub fn glyph(self) -> char {
        match self {
            Tool::Pen => '\u{EDFB}',
            Tool::Highlighter => '\u{E7E6}',
            Tool::Arrow => '\u{E72A}',
            Tool::Rectangle => '\u{E739}',
            Tool::Text => '\u{E8D2}',
            Tool::Crop => '\u{E7A8}',
        }
    }

    /// The key that picks it.
    pub fn key(self) -> &'static str {
        match self {
            Tool::Pen => "p",
            Tool::Highlighter => "h",
            Tool::Arrow => "a",
            Tool::Rectangle => "r",
            Tool::Text => "t",
            Tool::Crop => "c",
        }
    }
}

/// The colours on offer, by name: red first (the usual mark), then the rest.
pub const COLOURS: [([u8; 3], &str); 6] = [
    ([232, 17, 35], "Red"),
    ([255, 185, 0], "Yellow"),
    ([16, 137, 62], "Green"),
    ([0, 120, 212], "Blue"),
    ([0, 0, 0], "Black"),
    ([255, 255, 255], "White"),
];

/// One mark, in the snip's pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Pen { points: Vec<(f32, f32)>, colour: [u8; 3], width: f32 },
    Highlighter { points: Vec<(f32, f32)>, colour: [u8; 3], width: f32 },
    Arrow { from: (f32, f32), to: (f32, f32), colour: [u8; 3], width: f32 },
    Rectangle { a: (f32, f32), b: (f32, f32), colour: [u8; 3], width: f32 },
    /// Text whose first line's top-left corner is `at`.
    Text { at: (f32, f32), text: String, colour: [u8; 3], size: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Mark(Mark),
    /// Keep only this part (the snip's pixels).
    Crop(Rect),
}

/// The snip and what was done to it. Cloning it shares the snip.
#[derive(Clone)]
pub struct Doc {
    pub base: std::sync::Arc<Bitmap>,
    pub steps: Vec<Step>,
}

impl Doc {
    pub fn new(base: impl Into<std::sync::Arc<Bitmap>>) -> Self {
        Self { base: base.into(), steps: Vec::new() }
    }

    /// The part kept: the last crop, or the whole snip.
    pub fn kept(&self) -> Rect {
        self.steps
            .iter()
            .rev()
            .find_map(|s| match s {
                Step::Crop(r) => Some(*r),
                Step::Mark(_) => None,
            })
            .unwrap_or(Rect::new(0, 0, self.base.width as i32, self.base.height as i32))
    }

    pub fn push(&mut self, step: Step) {
        self.steps.push(step);
    }

    /// Takes the last step off. False when there was none.
    pub fn undo(&mut self) -> bool {
        self.steps.pop().is_some()
    }

    pub fn marks(&self) -> impl Iterator<Item = &Mark> {
        self.steps.iter().filter_map(|s| match s {
            Step::Mark(m) => Some(m),
            Step::Crop(_) => None,
        })
    }

    /// Crop to the drag from `a` to `b` (the snip's pixels), cut to what is kept now. None when
    /// that leaves nothing worth keeping (under 4 pixels either way).
    pub fn crop_step(&self, a: (f32, f32), b: (f32, f32)) -> Option<Step> {
        let r = Rect::new(
            a.0.min(b.0).floor() as i32,
            a.1.min(b.1).floor() as i32,
            a.0.max(b.0).ceil() as i32,
            a.1.max(b.1).ceil() as i32,
        );
        let r = r.intersect(&self.kept())?;
        (r.width() >= 4 && r.height() >= 4).then_some(Step::Crop(r))
    }

    /// The finished picture: the snip with every mark, cut to what is kept.
    pub fn flatten(&self, fonts: &std::sync::Arc<resvg::usvg::fontdb::Database>) -> Bitmap {
        let full = draw(&self.base, &svg(self.base.width, self.base.height, self.marks()), fonts);
        full.crop(&self.kept())
    }
}

/// `#rrggbb`.
fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// Text made safe inside an SVG element.
fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn points(p: &[(f32, f32)]) -> String {
    p.iter().map(|(x, y)| format!("{x:.1},{y:.1}")).collect::<Vec<_>>().join(" ")
}

/// The arrow's head: a triangle at `to`, pointing away from `from`, sized for a line `width`
/// wide. The line stops at the head's base, so its end does not poke through the point.
pub fn arrow_head(from: (f32, f32), to: (f32, f32), width: f32) -> ([(f32, f32); 3], (f32, f32)) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let len = (dx * dx + dy * dy).sqrt().max(0.001);
    let (ux, uy) = (dx / len, dy / len);
    let size = (width * 4.0).max(12.0).min(len);
    let base = (to.0 - ux * size, to.1 - uy * size);
    let half = size * 0.55;
    ([to, (base.0 - uy * half, base.1 + ux * half), (base.0 + uy * half, base.1 - ux * half)], base)
}

/// The marks as an SVG `w` x `h`, in the snip's pixels.
pub fn svg<'a>(w: u32, h: u32, marks: impl Iterator<Item = &'a Mark>) -> String {
    let mut s = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">"#);
    for m in marks {
        match m {
            Mark::Pen { points: p, colour, width } if p.len() == 1 => {
                s += &format!(r#"<circle cx="{:.1}" cy="{:.1}" r="{:.1}" fill="{}"/>"#, p[0].0, p[0].1, width / 2.0, hex(*colour));
            }
            Mark::Pen { points: p, colour, width } => {
                s += &format!(
                    r#"<polyline points="{}" fill="none" stroke="{}" stroke-width="{width:.1}" stroke-linecap="round" stroke-linejoin="round"/>"#,
                    points(p),
                    hex(*colour)
                );
            }
            Mark::Highlighter { points: p, colour, width } => {
                // One stroke at partial opacity: where it crosses itself it stays as light.
                let p = if p.len() == 1 { vec![p[0], (p[0].0 + 0.1, p[0].1)] } else { p.clone() };
                s += &format!(
                    r#"<polyline points="{}" fill="none" stroke="{}" stroke-opacity="0.4" stroke-width="{width:.1}" stroke-linecap="square" stroke-linejoin="round"/>"#,
                    points(&p),
                    hex(*colour)
                );
            }
            Mark::Arrow { from, to, colour, width } => {
                let (head, base) = arrow_head(*from, *to, *width);
                let c = hex(*colour);
                s += &format!(
                    r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{c}" stroke-width="{width:.1}" stroke-linecap="round"/><polygon points="{}" fill="{c}" stroke="{c}" stroke-width="1" stroke-linejoin="round"/>"#,
                    from.0, from.1, base.0, base.1,
                    points(&head)
                );
            }
            Mark::Rectangle { a, b, colour, width } => {
                s += &format!(
                    r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="none" stroke="{}" stroke-width="{width:.1}" stroke-linejoin="round"/>"#,
                    a.0.min(b.0),
                    a.1.min(b.1),
                    (a.0 - b.0).abs(),
                    (a.1 - b.1).abs(),
                    hex(*colour)
                );
            }
            Mark::Text { at, text, colour, size } => {
                // Each line its own row, the first's top at `at` (the baseline is about 0.9 of
                // the size below the top in Segoe UI).
                s += &format!(r#"<text font-family="Segoe UI" font-size="{size:.1}" fill="{}">"#, hex(*colour));
                for (i, line) in text.split('\n').enumerate() {
                    let y = at.1 + size * (0.9 + 1.25 * i as f32);
                    s += &format!(r#"<tspan x="{:.1}" y="{y:.1}" xml:space="preserve">{}</tspan>"#, at.0, escape(line));
                }
                s += "</text>";
            }
        }
    }
    s + "</svg>"
}

/// `svg` drawn over a copy of `base`.
pub fn draw(base: &Bitmap, svg: &str, fonts: &std::sync::Arc<resvg::usvg::fontdb::Database>) -> Bitmap {
    use resvg::{tiny_skia, usvg};
    let Some(mut pixmap) = tiny_skia::Pixmap::new(base.width.max(1), base.height.max(1)) else {
        return base.clone();
    };
    // Straight BGRA to premultiplied RGBA.
    for (d, s) in pixmap.data_mut().chunks_exact_mut(4).zip(base.bgra.chunks_exact(4)) {
        let a = s[3] as u32;
        let pre = |c: u8| ((c as u32 * a + 127) / 255) as u8;
        d.copy_from_slice(&[pre(s[2]), pre(s[1]), pre(s[0]), s[3]]);
    }
    let opts = usvg::Options { fontdb: fonts.clone(), ..Default::default() };
    if let Ok(tree) = usvg::Tree::from_str(svg, &opts) {
        resvg::render(&tree, tiny_skia::Transform::identity(), &mut pixmap.as_mut());
    }
    let mut out = Bitmap::new(base.width, base.height);
    for (d, s) in out.bgra.chunks_exact_mut(4).zip(pixmap.data().chunks_exact(4)) {
        let a = s[3] as u32;
        let straight = |c: u8| if a == 0 { 0 } else { ((c as u32 * 255 + a / 2) / a).min(255) as u8 };
        d.copy_from_slice(&[straight(s[2]), straight(s[1]), straight(s[0]), s[3]]);
    }
    out
}

/// The system's fonts, for text marks (a few hundred milliseconds to read: done once, off the
/// UI thread).
pub fn system_fonts() -> std::sync::Arc<resvg::usvg::fontdb::Database> {
    let mut db = resvg::usvg::fontdb::Database::new();
    db.load_system_fonts();
    db.set_sans_serif_family("Segoe UI");
    std::sync::Arc::new(db)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn no_fonts() -> Arc<resvg::usvg::fontdb::Database> {
        Arc::new(resvg::usvg::fontdb::Database::new())
    }

    const RED: [u8; 3] = [255, 0, 0];

    #[test]
    fn undo_takes_steps_off_in_reverse() {
        let mut d = Doc::new(Bitmap::filled(100, 50, [255, 255, 255, 255]));
        assert_eq!(d.kept(), Rect::new(0, 0, 100, 50));
        d.push(Step::Mark(Mark::Rectangle { a: (1.0, 1.0), b: (5.0, 5.0), colour: RED, width: 2.0 }));
        let crop = d.crop_step((10.0, 5.0), (60.5, 40.2)).unwrap();
        assert_eq!(crop, Step::Crop(Rect::new(10, 5, 61, 41)));
        d.push(crop);
        assert_eq!(d.kept(), Rect::new(10, 5, 61, 41));
        // A second crop is cut to the first.
        assert_eq!(d.crop_step((0.0, 0.0), (20.0, 20.0)), Some(Step::Crop(Rect::new(10, 5, 20, 20))));
        assert_eq!(d.crop_step((0.0, 0.0), (11.0, 30.0)), None, "too narrow");
        assert!(d.undo());
        assert_eq!(d.kept(), Rect::new(0, 0, 100, 50));
        assert_eq!(d.marks().count(), 1);
        assert!(d.undo());
        assert!(!d.undo());
    }

    #[test]
    fn marks_become_svg() {
        let marks = [
            Mark::Pen { points: vec![(1.0, 2.0), (3.0, 4.0)], colour: RED, width: 4.0 },
            Mark::Highlighter { points: vec![(0.0, 0.0), (9.0, 0.0)], colour: [255, 255, 0], width: 16.0 },
            Mark::Text { at: (5.0, 6.0), text: "a < b\nnext".into(), colour: [0, 0, 0], size: 20.0 },
        ];
        let s = svg(10, 20, marks.iter());
        assert!(s.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="20""#));
        assert!(s.contains(r##"points="1.0,2.0 3.0,4.0" fill="none" stroke="#ff0000" stroke-width="4.0""##));
        assert!(s.contains(r##"stroke="#ffff00" stroke-opacity="0.4""##));
        assert!(s.contains("a &lt; b"), "{s}");
        assert!(s.contains(r#"y="24.0""#) && s.contains(r#"y="49.0""#), "two lines a line apart: {s}");
        assert!(s.ends_with("</svg>"));
    }

    #[test]
    fn an_arrows_head_points_at_its_end() {
        let (head, base) = arrow_head((0.0, 0.0), (100.0, 0.0), 4.0);
        assert_eq!(head[0], (100.0, 0.0));
        assert_eq!(base, (84.0, 0.0));
        assert!(head[1].1 > 0.0 && head[2].1 < 0.0, "one wing each side");
        // A short arrow's head is never longer than the arrow.
        let (_, base) = arrow_head((0.0, 0.0), (5.0, 0.0), 4.0);
        assert_eq!(base, (0.0, 0.0));
    }

    #[test]
    fn flattening_draws_the_marks_and_crops() {
        let mut d = Doc::new(Bitmap::filled(40, 30, [255, 255, 255, 255]));
        d.push(Step::Mark(Mark::Rectangle { a: (10.0, 10.0), b: (30.0, 20.0), colour: RED, width: 4.0 }));
        let flat = d.flatten(&no_fonts());
        assert_eq!((flat.width, flat.height), (40, 30));
        // On the rectangle's edge: red (BGRA), opaque. Inside and outside: white still.
        assert_eq!(flat.pixel(20, 10), [0, 0, 255, 255]);
        assert_eq!(flat.pixel(20, 15), [255, 255, 255, 255]);
        assert_eq!(flat.pixel(2, 2), [255, 255, 255, 255]);
        d.push(d.crop_step((5.0, 5.0), (25.0, 25.0)).unwrap());
        let cropped = d.flatten(&no_fonts());
        assert_eq!((cropped.width, cropped.height), (20, 20));
        assert_eq!(cropped.pixel(15, 5), [0, 0, 255, 255]);
    }

    #[test]
    fn the_highlighter_lets_the_snip_show_through() {
        let mut d = Doc::new(Bitmap::filled(20, 20, [0, 0, 0, 255]));
        d.push(Step::Mark(Mark::Highlighter { points: vec![(0.0, 10.0), (20.0, 10.0)], colour: [255, 255, 0], width: 8.0 }));
        let p = d.flatten(&no_fonts()).pixel(10, 10);
        // 40% yellow over black.
        assert!(p[2] > 90 && p[2] < 115 && p[0] == 0, "{p:?}");
    }

    #[test]
    fn transparent_parts_stay_transparent() {
        let mut base = Bitmap::filled(4, 4, [10, 20, 30, 255]);
        base.bgra[0..4].copy_from_slice(&[0, 0, 0, 0]);
        let flat = Doc::new(base.clone()).flatten(&no_fonts());
        assert_eq!(flat, base);
    }
}
