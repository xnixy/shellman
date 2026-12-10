//! Native GPUI grid painter for [`super::Frame`].
//!
//! Draws backgrounds, fractional/half/full block quads (`U+2580..=U+2593`), shaped monospace
//! text runs and emoji clusters, underlines / strikethroughs, and the overlay cursor directly
//! into a GPUI [`Window`] using row-level hash caching.
//!
//! Shaping is the costliest part of a row, so a row's shaped runs are kept by what decides them
//! (its characters, their colours and styles), not by the row's place or its backgrounds: a
//! selection (a background) shapes nothing again, and rows that move up the screen take their
//! runs along.

use super::{
    BOLD, COLOR, CursorShape, DOUBLE_UNDERLINE, Frame, ITALIC, Metrics, Renderer, STRIKE,
    UNDERLINE, WIDE,
};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use gpui::{
    App, BorderStyle, Bounds, Font, FontStyle, FontWeight, Hsla, Pixels, Rgba, ShapedLine,
    SharedString, TextRun, Window, fill, outline, point, px, size,
};

/// Cached shaped items for one row of cells.
#[derive(Default)]
struct CachedRow {
    /// The whole row's hash (what it shows, backgrounds and the cursor too).
    hash: u64,
    /// The hash of what its text runs are shaped from (see [`text_hash`]).
    text: u64,
    bgs: Vec<BgRun>,
    blocks: Vec<BlockQuad>,
    texts: Rc<[TextBatch]>,
    decos: Vec<DecoRun>,
}

struct BgRun {
    col_start: usize,
    col_end: usize,
    color: [u8; 4],
}

struct BlockQuad {
    x_cols: f32,
    y_rows: f32,
    w_cols: f32,
    h_rows: f32,
    color: [u8; 4],
}

struct TextBatch {
    col: usize,
    shaped: ShapedLine,
}

struct DecoRun {
    col_start: usize,
    col_end: usize,
    color: [u8; 4],
    flags: u8,
}

/// Per-pane GPU/CPU shaping cache across GPUI frames.
#[derive(Default)]
pub struct PaintCache {
    cols: usize,
    rows: Vec<CachedRow>,
    /// The scale, font size and family everything here was shaped at.
    shaped_at: (u32, u32, String),
    /// The last paint's shaped runs by [`text_hash`]: a row whose text was on screen then
    /// (in any row) is not shaped again.
    lines: HashMap<u64, Rc<[TextBatch]>>,
    /// How long the last paint took, and how many rows it shaped again (for the stats).
    pub painted: std::time::Duration,
    pub shaped: usize,
}

impl PaintCache {
    /// Everything is drawn and shaped again (the theme or the font changed).
    pub fn invalidate(&mut self) {
        self.lines.clear();
        for r in &mut self.rows {
            r.hash = 0;
        }
    }
}

#[inline]
fn cell_font(family: &str, weight: FontWeight, style: FontStyle) -> Font {
    let mut f = gpui::font(family.to_owned());
    f.weight = weight;
    f.style = style;
    f
}

#[inline]
fn rgba_u8(c: [u8; 4]) -> Hsla {
    Rgba {
        r: c[0] as f32 / 255.0,
        g: c[1] as f32 / 255.0,
        b: c[2] as f32 / 255.0,
        a: c[3] as f32 / 255.0,
    }
    .into()
}

/// Fractional cell geometry `(rx, ry, rw, rh)` and alpha multiplier for block elements `U+2580..=U+2593`.
fn block_element(ch: char) -> Option<([f32; 4], f32)> {
    let cp = ch as u32;
    match cp {
        0x2580 => Some(([0.0, 0.0, 1.0, 0.5], 1.0)), // ▀ Upper half block
        0x2581..=0x2587 => {
            let frac = (cp - 0x2580) as f32 / 8.0;
            Some(([0.0, 1.0 - frac, 1.0, frac], 1.0))
        }
        0x2588 => Some(([0.0, 0.0, 1.0, 1.0], 1.0)), // █ Full block
        0x2589..=0x258F => {
            let frac = (0x2590 - cp) as f32 / 8.0;
            Some(([0.0, 0.0, frac, 1.0], 1.0))
        }
        0x2590 => Some(([0.5, 0.0, 0.5, 1.0], 1.0)), // ▐ Right half block
        0x2591 => Some(([0.0, 0.0, 1.0, 1.0], 0.25)), // ░ Light shade
        0x2592 => Some(([0.0, 0.0, 1.0, 1.0], 0.50)), // ▒ Medium shade
        0x2593 => Some(([0.0, 0.0, 1.0, 1.0], 0.75)), // ▓ Dark shade
        _ => None,
    }
}

/// The hash of what row `row_idx`'s text runs are shaped from: each cell's character, colour
/// and style (a colour emoji by its text), and nothing else.
fn text_hash(frame: &Frame, row_idx: usize) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    for cell in frame.row(row_idx) {
        cell.ch.hash(&mut h);
        cell.fg.hash(&mut h);
        let flags = cell.flags & (BOLD | ITALIC | WIDE | COLOR);
        flags.hash(&mut h);
        if flags & COLOR != 0 {
            frame.clusters.get(cell.ch).hash(&mut h);
        }
    }
    h.finish()
}

/// Row `row_idx`'s backgrounds, block quads and decorations: everything but its text.
fn build_row(frame: &Frame, row_idx: usize, text: u64, texts: Rc<[TextBatch]>) -> CachedRow {
    let cols = frame.cols;
    let cells = frame.row(row_idx);

    let mut bgs = Vec::new();
    let mut blocks = Vec::new();
    let mut decos = Vec::new();

    // 1. Background runs
    let mut c = 0;
    while c < cols {
        let bg = cells[c].bg;
        if bg[3] == 0 {
            c += 1;
            continue;
        }
        let run_start = c;
        while c < cols && cells[c].bg == bg {
            c += 1;
        }
        bgs.push(BgRun {
            col_start: run_start,
            col_end: c,
            color: bg,
        });
    }

    // 2. Block elements
    for (c, cell) in cells.iter().enumerate() {
        if cell.flags & COLOR != 0 {
            continue;
        }
        if let Some(([rx, ry, rw, rh], alpha_mul)) = block_element(cell.ch) {
            let mut color = cell.fg;
            color[3] = ((color[3] as f32) * alpha_mul).round().clamp(0.0, 255.0) as u8;
            blocks.push(BlockQuad {
                x_cols: c as f32 + rx,
                y_rows: ry,
                w_cols: rw,
                h_rows: rh,
                color,
            });
        }
    }

    // 3. Underline & Strike runs
    const DECO_MASK: u8 = UNDERLINE | DOUBLE_UNDERLINE | STRIKE;
    let mut c = 0;
    while c < cols {
        let flags = cells[c].flags & DECO_MASK;
        if flags == 0 {
            c += 1;
            continue;
        }
        let fg = cells[c].fg;
        let run_start = c;
        while c < cols && (cells[c].flags & DECO_MASK) == flags && cells[c].fg == fg {
            c += 1;
        }
        decos.push(DecoRun {
            col_start: run_start,
            col_end: c,
            color: fg,
            flags,
        });
    }

    CachedRow {
        hash: Renderer::row_hash_of(frame, row_idx),
        text,
        bgs,
        blocks,
        texts,
        decos,
    }
}

/// Row `row_idx`'s text, shaped: runs of plain text at the cell pitch, and single wide or
/// non-ASCII characters and colour emoji on their own.
fn shape_row(frame: &Frame, row_idx: usize, family: &str, font_size: Pixels, cw_px: Pixels, window: &Window) -> Rc<[TextBatch]> {
    let cols = frame.cols;
    let cells = frame.row(row_idx);
    let mut texts = Vec::new();
    let mut c = 0;
    while c < cols {
        let cell = cells[c];
        if cell.ch == ' ' {
            c += 1;
            continue;
        }

        // Color emoji clusters (`COLOR` flag: `ch` is cluster intern id)
        if cell.flags & COLOR != 0 {
            if let Some(cluster) = frame.clusters.get(cell.ch) {
                let s = SharedString::from(cluster.to_owned());
                let run = TextRun {
                    len: s.len(),
                    font: cell_font(family, FontWeight::NORMAL, FontStyle::Normal),
                    color: rgba_u8(cell.fg).into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(s, font_size, &[run], None);
                texts.push(TextBatch { col: c, shaped });
            }
            c += if cell.flags & WIDE != 0 { 2 } else { 1 };
            continue;
        }

        // Block elements are quads (see `build_row`), not text.
        if block_element(cell.ch).is_some() {
            c += if cell.flags & WIDE != 0 { 2 } else { 1 };
            continue;
        }

        let style_bits = cell.flags & (BOLD | ITALIC);
        let weight = if style_bits & BOLD != 0 {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        };
        let style = if style_bits & ITALIC != 0 {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        };

        // Contiguous ASCII printable run: use GPUI's native monospace cell pitch `Some(cw_px)`
        if cell.ch.is_ascii_graphic() && cell.flags & WIDE == 0 {
            let run_start = c;
            let mut buf = String::new();
            while c < cols {
                let next = cells[c];
                if next.ch.is_ascii_graphic()
                    && (next.flags & (BOLD | ITALIC | WIDE | COLOR)) == style_bits
                    && next.fg == cell.fg
                {
                    buf.push(next.ch);
                    c += 1;
                } else {
                    break;
                }
            }
            let s = SharedString::from(buf);
            let run = TextRun {
                len: s.len(),
                font: cell_font(family, weight, style),
                color: rgba_u8(cell.fg).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window
                .text_system()
                .shape_line(s, font_size, &[run], Some(cw_px));
            texts.push(TextBatch {
                col: run_start,
                shaped,
            });
            continue;
        }

        // Single non-ASCII or wide character
        let mut buf = [0u8; 4];
        let s = SharedString::from(cell.ch.encode_utf8(&mut buf).to_owned());
        let run = TextRun {
            len: s.len(),
            font: cell_font(family, weight, style),
            color: rgba_u8(cell.fg).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(s, font_size, &[run], None);
        texts.push(TextBatch { col: c, shaped });
        c += if cell.flags & WIDE != 0 { 2 } else { 1 };
    }
    texts.into()
}

/// Paints `frame` into `bounds` inside the GPUI `window`, reusing row layouts from `cache`.
pub fn paint_frame(
    frame: &Frame,
    metrics: Metrics,
    render_px: f32,
    family: &str,
    blink_on: bool,
    bounds: Bounds<Pixels>,
    cache: &mut PaintCache,
    window: &mut Window,
    cx: &mut App,
) {
    let started = std::time::Instant::now();
    let mut shaped = 0;
    let scale = window.scale_factor().max(1.0);
    let cw = metrics.cell_w as f32 / scale;
    let ch = metrics.cell_h as f32 / scale;
    let cw_px = px(cw);
    let ch_px = px(ch);
    let font_size = px(render_px / scale);

    let scale_bits = scale.to_bits();
    let px_bits = f32::from(font_size).to_bits();

    let shaped_at = (scale_bits, px_bits, family.to_owned());
    if cache.shaped_at != shaped_at {
        cache.shaped_at = shaped_at;
        cache.lines.clear();
        cache.invalidate();
    }
    if cache.cols != frame.cols || cache.rows.len() != frame.rows {
        cache.cols = frame.cols;
        cache.rows = (0..frame.rows).map(|_| CachedRow::default()).collect();
    }
    // This paint's runs by text, which the next one looks in.
    let mut lines = HashMap::with_capacity(frame.rows);

    let ox = ((f32::from(bounds.origin.x) * scale).round()) / scale;
    let oy = ((f32::from(bounds.origin.y) * scale).round()) / scale;

    for r in 0..frame.rows {
        let hash = Renderer::row_hash_of(frame, r);
        let row_cache = &mut cache.rows[r];
        if row_cache.hash != hash || hash == 0 {
            let text = text_hash(frame, r);
            let texts = if row_cache.hash != 0 && row_cache.text == text {
                row_cache.texts.clone()
            } else if let Some(t) = lines.get(&text).or_else(|| cache.lines.get(&text)) {
                Rc::clone(t)
            } else {
                shaped += 1;
                shape_row(frame, r, family, font_size, cw_px, window)
            };
            *row_cache = build_row(frame, r, text, texts);
        }
        lines.entry(row_cache.text).or_insert_with(|| row_cache.texts.clone());

        let ry = oy + r as f32 * ch;

        // Backgrounds
        for bg in &row_cache.bgs {
            let bx = ox + bg.col_start as f32 * cw;
            let bw = (bg.col_end - bg.col_start) as f32 * cw;
            window.paint_quad(fill(
                Bounds::new(point(px(bx), px(ry)), size(px(bw), ch_px)),
                rgba_u8(bg.color),
            ));
        }

        // Block quads
        for bq in &row_cache.blocks {
            let bx = ox + bq.x_cols * cw;
            let by = ry + bq.y_rows * ch;
            window.paint_quad(fill(
                Bounds::new(point(px(bx), px(by)), size(px(bq.w_cols * cw), px(bq.h_rows * ch))),
                rgba_u8(bq.color),
            ));
        }

        // Shaped text runs
        for t in row_cache.texts.iter() {
            let tx = ox + t.col as f32 * cw;
            let _ = t.shaped.paint(point(px(tx), px(ry)), ch_px, gpui::TextAlign::Left, None, window, cx);
        }

        // Underlines & strikethrough
        let stroke_h = (1.0 / scale).max(0.75);
        for d in &row_cache.decos {
            let dx = ox + d.col_start as f32 * cw;
            let dw = (d.col_end - d.col_start) as f32 * cw;
            let col = rgba_u8(d.color);
            if d.flags & DOUBLE_UNDERLINE != 0 {
                window.paint_quad(fill(
                    Bounds::new(point(px(dx), px(ry + ch - stroke_h * 3.0)), size(px(dw), px(stroke_h))),
                    col,
                ));
                window.paint_quad(fill(
                    Bounds::new(point(px(dx), px(ry + ch - stroke_h)), size(px(dw), px(stroke_h))),
                    col,
                ));
            } else if d.flags & UNDERLINE != 0 {
                window.paint_quad(fill(
                    Bounds::new(point(px(dx), px(ry + ch - stroke_h * 1.5)), size(px(dw), px(stroke_h))),
                    col,
                ));
            }
            if d.flags & STRIKE != 0 {
                window.paint_quad(fill(
                    Bounds::new(point(px(dx), px(ry + ch * 0.5)), size(px(dw), px(stroke_h))),
                    col,
                ));
            }
        }
    }

    // Cursor overlay
    if blink_on {
        if let Some(cur) = frame.cursor {
            if cur.row < frame.rows && cur.col < frame.cols {
                let cx0 = ox + cur.col as f32 * cw;
                let cy0 = oy + cur.row as f32 * ch;
                let w = if cur.wide { cw * 2.0 } else { cw };
                let color = rgba_u8(cur.color);
                let thick = (2.0 / scale).max(1.5);
                match cur.shape {
                    CursorShape::Beam => {
                        window.paint_quad(fill(
                            Bounds::new(point(px(cx0), px(cy0)), size(px(thick), ch_px)),
                            color,
                        ));
                    }
                    CursorShape::Underline => {
                        window.paint_quad(fill(
                            Bounds::new(point(px(cx0), px(cy0 + ch - thick)), size(px(w), px(thick))),
                            color,
                        ));
                    }
                    CursorShape::Hollow => {
                        window.paint_quad(outline(
                            Bounds::new(point(px(cx0), px(cy0)), size(px(w), ch_px)),
                            color,
                            BorderStyle::Solid,
                        ));
                    }
                }
            }
        }
    }
    cache.lines = lines;
    cache.painted = started.elapsed();
    cache.shaped = shaped;
}
