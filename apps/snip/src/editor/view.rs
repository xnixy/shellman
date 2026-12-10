//! The editor's window.

use super::marks::{Doc, Mark, Step, Tool, COLOURS};
use super::Frame;
use crate::app::Snip;
use crate::bitmap::Bitmap;
use gpui::{
    canvas, div, img, point, px, App, Context, CursorStyle, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder,
    Render, RenderImage, Rgba, SharedString, StatefulInteractiveElement, Styled, Window,
};
use shellman_gpui::access::{self, Access, Item, Role};
use shellman_gpui::titlebar::{caption_buttons, main_bar, TITLEBAR_H};
use shellman_gpui::{Appearance, Palette};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

const FOOT_H: f32 = 44.0;
const PAD: f32 = 24.0;
const TOOL: f32 = 32.0;
const TOOL_GAP: f32 = 2.0;
const SWATCH: f32 = 20.0;
const SWATCH_BOX: f32 = 28.0;
const SEP: f32 = 17.0;
/// The action buttons on the right, with their widths (fixed, so they can be named to screen
/// readers where they are).
const ACTIONS: [(&str, &str, f32); 4] = [("copy", "Copy", 64.0), ("save", "Save", 60.0), ("save-as", "Save as", 78.0), ("files", "Show in Files", 108.0)];
const DELAYS: [u64; 4] = [0, 3, 5, 10];

/// The system's fonts for text marks, read once (on first use, off the UI thread).
fn fonts() -> Arc<resvg::usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<resvg::usvg::fontdb::Database>> = OnceLock::new();
    FONTS.get_or_init(super::marks::system_fonts).clone()
}

/// Starts reading the fonts now, so the first text mark does not wait.
pub fn warm_fonts() {
    std::thread::spawn(|| drop(fonts()));
}

/// A mark (or crop) being dragged, in the snip's pixels.
enum Drawing {
    Line(Vec<(f32, f32)>),
    Two((f32, f32), (f32, f32)),
}

/// Text being typed, at a point of the snip.
struct Typing {
    at: (f32, f32),
    text: String,
}

pub struct Editor {
    snip: Entity<Snip>,
    doc: Doc,
    /// The picture shown (the snip with every step), and the crop it was drawn for.
    shown: Option<(Arc<RenderImage>, crate::geom::Rect)>,
    /// Pictures GPUI has, no longer shown: dropped from its atlas at the next frame.
    stale: Vec<Arc<RenderImage>>,
    /// Counts changes, so a slow redraw does not replace a newer one.
    version: u64,
    tool: Tool,
    colour: usize,
    drawing: Option<Drawing>,
    typing: Option<Typing>,
    status: Option<String>,
    saved: Option<PathBuf>,
    hwnd: isize,
    focus: FocusHandle,
    access: Access,
    /// Where the picture was last laid out, for the pointer.
    frame: Option<Frame>,
    /// The window's scale when it was last drawn.
    scale: f32,
}

/// Opens an editor on `snip`.
pub fn open(cx: &mut App, owner: Entity<Snip>, snip: Arc<Bitmap>, palette: Palette, _look: Appearance) {
    let scale = shellman_core::monitors::all().iter().find(|m| m.primary).map(|m| m.scale).unwrap_or(1.0);
    let w = (snip.width as f32 / scale + 2.0 * PAD).clamp(820.0, 1500.0);
    let h = (snip.height as f32 / scale + 2.0 * PAD + TITLEBAR_H + FOOT_H).clamp(520.0, 960.0);
    shellman_gpui::window::open_window(
        cx,
        w,
        h,
        Some((720.0, 420.0)),
        true,
        "Snip",
        &palette,
        move |window, cx| Editor::new(owner, snip, window, cx),
        |opened, cx| {
            if let Ok(handle) = opened {
                let _ = handle.update(cx, |_, window, _| window.activate_window());
            }
        },
    );
}

impl Editor {
    fn new(snip: Entity<Snip>, base: Arc<Bitmap>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hwnd = shellman_gpui::window::win32_hwnd(window).unwrap_or(0);
        let waker = shellman_gpui::wake::waker(cx, |_, cx| cx.notify());
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut e = Self {
            snip,
            doc: Doc::new(base),
            shown: None,
            stale: Vec::new(),
            version: 0,
            tool: Tool::Pen,
            colour: 0,
            drawing: None,
            typing: None,
            status: None,
            saved: None,
            hwnd,
            focus,
            access: Access::attach(hwnd, "Snip", waker),
            frame: None,
            scale: window.scale_factor(),
        };
        e.redraw(cx);
        e
    }

    /// Draws the picture again with every step, off the UI thread.
    fn redraw(&mut self, cx: &mut Context<Self>) {
        self.version += 1;
        let (version, doc) = (self.version, self.doc.clone());
        let work = cx.background_executor().spawn(async move {
            let kept = doc.kept();
            let flat = if doc.steps.is_empty() { (*doc.base).clone() } else { doc.flatten(&fonts()) };
            let image = image::RgbaImage::from_raw(flat.width, flat.height, flat.bgra)
                .map(|b| Arc::new(RenderImage::new(vec![image::Frame::new(b)])));
            (image, kept)
        });
        cx.spawn(async move |this, cx| {
            let (image, kept) = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.version != version {
                    if let Some(i) = image {
                        this.stale.push(i);
                    }
                    return;
                }
                if let Some(i) = image {
                    if let Some((old, _)) = this.shown.replace((i, kept)) {
                        this.stale.push(old);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn push(&mut self, step: Step, cx: &mut Context<Self>) {
        self.doc.push(step);
        self.status = None;
        self.redraw(cx);
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        if self.typing.take().is_some() {
            cx.notify();
            return;
        }
        if self.doc.undo() {
            self.status = None;
            self.redraw(cx);
        }
    }

    fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.commit_text(cx);
        self.tool = tool;
        cx.notify();
    }

    fn colour(&self) -> [u8; 3] {
        COLOURS[self.colour].0
    }

    /// Stroke widths and text size in the snip's pixels: what looks right at the screen's scale
    /// the snip was taken at (taken as the window's).
    fn widths(&self) -> (f32, f32, f32, f32) {
        let s = self.scale;
        (3.0 * s, 16.0 * s, 4.0 * s, 20.0 * s)
    }

    fn commit_text(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.typing.take() else { return };
        let text = t.text.trim_end().to_owned();
        if text.is_empty() {
            cx.notify();
            return;
        }
        let size = self.widths().3;
        let colour = self.colour();
        self.push(Step::Mark(Mark::Text { at: t.at, text, colour, size }), cx);
    }

    fn down(&mut self, p: (f32, f32), cx: &mut Context<Self>) {
        let Some(f) = self.frame else { return };
        if !f.contains(p) {
            return;
        }
        let at = f.clamp(f.to_snip(p));
        match self.tool {
            Tool::Text => {
                self.commit_text(cx);
                self.typing = Some(Typing { at, text: String::new() });
            }
            Tool::Pen | Tool::Highlighter => self.drawing = Some(Drawing::Line(vec![at])),
            _ => self.drawing = Some(Drawing::Two(at, at)),
        }
        cx.notify();
    }

    fn moved(&mut self, p: (f32, f32), cx: &mut Context<Self>) {
        let (Some(f), Some(d)) = (self.frame, &mut self.drawing) else { return };
        let at = f.clamp(f.to_snip(p));
        match d {
            Drawing::Line(points) => {
                if points.last().is_none_or(|l| (l.0 - at.0).abs() + (l.1 - at.1).abs() >= 1.0) {
                    points.push(at);
                }
            }
            Drawing::Two(_, b) => *b = at,
        }
        cx.notify();
    }

    fn up(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.drawing.take() else { return };
        let (pen, highlighter, line, _) = self.widths();
        let colour = self.colour();
        let step = match (self.tool, d) {
            (Tool::Pen, Drawing::Line(points)) => Some(Step::Mark(Mark::Pen { points, colour, width: pen })),
            (Tool::Highlighter, Drawing::Line(points)) => Some(Step::Mark(Mark::Highlighter { points, colour, width: highlighter })),
            (Tool::Arrow, Drawing::Two(from, to)) if dist(from, to) >= 4.0 => Some(Step::Mark(Mark::Arrow { from, to, colour, width: line })),
            (Tool::Rectangle, Drawing::Two(a, b)) if (a.0 - b.0).abs() >= 2.0 && (a.1 - b.1).abs() >= 2.0 => {
                Some(Step::Mark(Mark::Rectangle { a, b, colour, width: line }))
            }
            (Tool::Crop, Drawing::Two(a, b)) => self.doc.crop_step(a, b),
            _ => None,
        };
        match step {
            Some(s) => self.push(s, cx),
            None => cx.notify(),
        }
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        let key = e.keystroke.key.as_str();
        if let Some(t) = &mut self.typing {
            if !m.control && !m.alt {
                match key {
                    "escape" => self.commit_text(cx),
                    "enter" if m.shift => t.text.push('\n'),
                    "enter" => self.commit_text(cx),
                    "backspace" => {
                        t.text.pop();
                    }
                    _ => match &e.keystroke.key_char {
                        Some(c) if !c.chars().any(char::is_control) => t.text.push_str(c),
                        _ => return,
                    },
                }
                cx.stop_propagation();
                cx.notify();
                return;
            }
        }
        if m.control && !m.alt {
            match (key, m.shift) {
                ("z", false) => self.undo(cx),
                ("c", false) => self.copy(cx),
                ("s", false) => self.save(cx),
                ("s", true) => self.save_as(cx),
                ("n", false) => self.new_snip(0, window, cx),
                ("w", false) => window.remove_window(),
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        if m.alt || m.platform {
            return;
        }
        if let Some(tool) = Tool::ALL.iter().find(|t| t.key() == key) {
            self.set_tool(*tool, cx);
        } else if let Some(i) = key.parse::<usize>().ok().filter(|i| (1..=COLOURS.len()).contains(i)) {
            self.colour = i - 1;
            cx.notify();
        } else if key == "escape" && self.drawing.take().is_some() {
            cx.notify();
        }
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        self.commit_text(cx);
        let doc = self.doc.clone();
        self.status = Some("Copying…".into());
        cx.notify();
        let work = cx.background_executor().spawn(async move { crate::output::copy(&doc.flatten(&fonts())) });
        cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |this, cx| {
                this.status = Some(match done {
                    Ok(()) => "Copied to the clipboard".into(),
                    Err(e) => format!("Not copied: {e}"),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Saves a new file in the snips' folder.
    fn save(&mut self, cx: &mut Context<Self>) {
        self.commit_text(cx);
        let doc = self.doc.clone();
        let settings = self.snip.read(cx).settings.clone();
        let work = cx
            .background_executor()
            .spawn(async move { crate::output::save_new(&doc.flatten(&fonts()), settings.folder.as_deref(), settings.format) });
        self.finish_save(work, cx);
    }

    fn save_as(&mut self, cx: &mut Context<Self>) {
        self.commit_text(cx);
        let doc = self.doc.clone();
        let settings = self.snip.read(cx).settings.clone();
        let owner = self.hwnd;
        let work = cx.background_executor().spawn(async move {
            let folder = crate::naming::folder(settings.folder.as_deref());
            let name = crate::naming::file_name(crate::naming::Stamp::now(), settings.format.extension());
            let Some(path) = super::pick::ask(folder.as_deref(), &name, settings.format, owner)? else {
                return Err(String::new());
            };
            crate::output::save_to(&doc.flatten(&fonts()), &path).map(|()| path)
        });
        self.finish_save(work, cx);
    }

    fn finish_save(&mut self, work: gpui::Task<Result<PathBuf, String>>, cx: &mut Context<Self>) {
        self.status = Some("Saving…".into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(path) => {
                        this.status = Some(format!("Saved as {}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
                        this.saved = Some(path);
                    }
                    // Cancelled in the picker.
                    Err(e) if e.is_empty() => this.status = None,
                    Err(e) => this.status = Some(format!("Not saved: {e}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn show_in_files(&mut self, cx: &mut Context<Self>) {
        match &self.saved {
            Some(p) => {
                let p = p.to_string_lossy().into_owned();
                std::thread::spawn(move || shellman_core::sibling::start_with("files", &["--select", &p]));
            }
            None => {
                self.status = Some("Save the snip first".into());
                cx.notify();
            }
        }
    }

    /// A new snip, now (with this window out of the way) or after a few seconds.
    fn new_snip(&mut self, secs: u64, window: &mut Window, cx: &mut Context<Self>) {
        // The editor steps aside so it is not in the picture, as for a snip straight away; the
        // minimising is given a moment to finish before the screen is frozen.
        window.minimize_window();
        self.snip.update(cx, |s, cx| s.snip_after_ms(if secs == 0 { 350 } else { secs * 1000 }, cx));
        cx.notify();
    }
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

fn rgba(c: [u8; 3], a: f32) -> Rgba {
    Rgba { r: c[0] as f32 / 255.0, g: c[1] as f32 / 255.0, b: c[2] as f32 / 255.0, a }
}

/// Where the left of the bar's parts go: tools, then colours, then undo.
fn left_layout() -> ([[f32; 4]; 6], [[f32; 4]; 6], [f32; 4]) {
    let top = (TITLEBAR_H - TOOL) / 2.0;
    let mut x = 16.0;
    let tools = std::array::from_fn(|_| {
        let r = [x, top, TOOL, TOOL];
        x += TOOL + TOOL_GAP;
        r
    });
    x += SEP - TOOL_GAP;
    let st = (TITLEBAR_H - SWATCH_BOX) / 2.0;
    let colours = std::array::from_fn(|_| {
        let r = [x, st, SWATCH_BOX, SWATCH_BOX];
        x += SWATCH_BOX;
        r
    });
    x += SEP;
    (tools, colours, [x, top, TOOL, TOOL])
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for old in self.stale.drain(..) {
            let _ = window.drop_image(old);
        }
        let p = Palette::current();
        let size = window.viewport_size();
        let (vw, vh) = (f32::from(size.width), f32::from(size.height));
        let area = [0.0, TITLEBAR_H, vw, (vh - TITLEBAR_H - FOOT_H).max(1.0)];
        let kept = self.shown.as_ref().map(|s| s.1).unwrap_or(self.doc.kept());
        self.scale = window.scale_factor();
        let frame = Frame::fit(kept, area, PAD, self.scale);
        self.frame = Some(frame);
        let (tools_at, colours_at, undo_at) = left_layout();

        // The bar: tools, colours, undo; and on the right the actions.
        let mut left = div().h_full().flex().items_center().gap(px(TOOL_GAP));
        for (i, t) in Tool::ALL.iter().enumerate() {
            let on = *t == self.tool;
            let hover = shellman_gpui::theme::field(&p, true);
            let tool = *t;
            let mut b = div()
                .id(("tool", i))
                .w(px(TOOL))
                .h(px(TOOL))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .justify_center()
                .font_family("Segoe Fluent Icons")
                .text_size(px(16.0))
                .cursor(CursorStyle::PointingHand)
                .child(t.glyph().to_string())
                .on_click(cx.listener(move |this, _, _, cx| this.set_tool(tool, cx)));
            b = if on { b.bg(p.accent_bg).text_color(p.accent_text) } else { b.text_color(p.text).hover(move |s| s.bg(hover)) };
            left = left.child(b);
        }
        left = left.child(div().w(px(SEP - 2.0 * TOOL_GAP)).h(px(20.0)).flex().justify_center().child(div().w(px(1.0)).h_full().bg(p.border)));
        let mut swatches = div().flex().items_center();
        for (i, (c, _)) in COLOURS.iter().enumerate() {
            let on = i == self.colour;
            swatches = swatches.child(
                div()
                    .id(("colour", i))
                    .w(px(SWATCH_BOX))
                    .h(px(SWATCH_BOX))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.colour = i;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .w(px(SWATCH))
                            .h(px(SWATCH))
                            .rounded(px(SWATCH / 2.0))
                            .bg(rgba(*c, 1.0))
                            .border_2()
                            .border_color(if on { p.accent_text } else { p.border_strong }),
                    ),
            );
        }
        left = left.child(swatches);
        left = left.child(div().w(px(SEP - 2.0 * TOOL_GAP)).h(px(20.0)).flex().justify_center().child(div().w(px(1.0)).h_full().bg(p.border)));
        let can_undo = !self.doc.steps.is_empty() || self.typing.is_some();
        let hover = shellman_gpui::theme::field(&p, true);
        let mut undo = div()
            .id("undo")
            .w(px(TOOL))
            .h(px(TOOL))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_center()
            .font_family("Segoe Fluent Icons")
            .text_size(px(16.0))
            .child("\u{E7A7}");
        undo = if can_undo {
            undo.text_color(p.text).cursor(CursorStyle::PointingHand).hover(move |s| s.bg(hover)).on_click(cx.listener(|this, _, _, cx| this.undo(cx)))
        } else {
            undo.text_color(p.muted)
        };
        left = left.child(undo);

        let mut right = div().h_full().flex().items_center().gap(px(6.0));
        for (id, label, w) in ACTIONS {
            let primary = id == "copy";
            let off = id == "files" && self.saved.is_none();
            let (bg, fg) = if primary { (p.accent, p.on_accent) } else { (shellman_gpui::theme::field(&p, false), p.text) };
            let hover = if primary { p.accent } else { shellman_gpui::theme::field(&p, true) };
            let mut b = div()
                .id(id)
                .w(px(w))
                .h(px(30.0))
                .rounded(px(6.0))
                .bg(bg)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(fg)
                .child(label);
            if off {
                b = b.opacity(0.45);
            } else {
                b = b.cursor(CursorStyle::PointingHand).hover(move |s| s.bg(hover).opacity(0.92)).on_click(cx.listener(move |this, _, _, cx| match id {
                    "copy" => this.copy(cx),
                    "save" => this.save(cx),
                    "save-as" => this.save_as(cx),
                    _ => this.show_in_files(cx),
                }));
            }
            right = right.child(b);
        }
        let bar = main_bar(Some(left.into_any_element()), Some(right.into_any_element()), caption_buttons(true, window.is_maximized(), true, &p), &p);

        // The foot: new snips, and what happened last.
        let mut foot = div()
            .absolute()
            .left_0()
            .bottom_0()
            .w(px(vw))
            .h(px(FOOT_H))
            .border_t_1()
            .border_color(p.border)
            .px(px(16.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_size(px(12.5));
        for (i, secs) in DELAYS.iter().copied().enumerate() {
            let label = if secs == 0 { "New snip".to_owned() } else { format!("In {secs} s") };
            let hover = shellman_gpui::theme::field(&p, true);
            if i == 1 {
                foot = foot.child(div().pl(px(6.0)).text_color(p.subtext).child("or a delayed one:"));
            }
            foot = foot.child(
                div()
                    .id(("delay", i))
                    .h(px(28.0))
                    .px(px(12.0))
                    .rounded(px(6.0))
                    .bg(shellman_gpui::theme::field(&p, false))
                    .hover(move |s| s.bg(hover))
                    .cursor(CursorStyle::PointingHand)
                    .flex()
                    .items_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| this.new_snip(secs, window, cx))),
            );
        }
        let kept_now = self.doc.kept();
        let status = self.status.clone().unwrap_or_else(|| format!("{} × {} pixels", kept_now.width(), kept_now.height()));
        foot = foot.child(div().flex_1()).child(div().text_color(p.subtext).child(SharedString::from(status.clone())));

        // The picture, and what is being drawn on it.
        let (fw, fh) = frame.size();
        let mut stage = div().absolute().left_0().top(px(TITLEBAR_H)).w(px(vw)).h(px(area[3])).bg(p.mantle);
        if let Some((image, _)) = &self.shown {
            stage = stage.child(
                img(image.clone())
                    .absolute()
                    .left(px(frame.origin.0))
                    .top(px(frame.origin.1 - TITLEBAR_H))
                    .w(px(fw))
                    .h(px(fh))
                    .shadow_md(),
            );
        }
        let colour = self.colour();
        let (pen, highlighter, line, text_size) = self.widths();
        let drawing: Option<(Tool, Vec<(f32, f32)>)> = self.drawing.as_ref().map(|d| {
            let pts = match d {
                Drawing::Line(v) => v.iter().map(|p| frame.to_view(*p)).collect(),
                Drawing::Two(a, b) => vec![frame.to_view(*a), frame.to_view(*b)],
            };
            (self.tool, pts)
        });
        let me = cx.entity();
        let accent = p.accent;
        let paint = canvas(|_, _, _| {}, move |_, _, window, _| {
            let k = frame.k;
            if let Some((tool, pts)) = &drawing {
                let stroke = |pts: &[(f32, f32)], w: f32, c: Rgba, window: &mut Window| {
                    if pts.len() < 2 {
                        return;
                    }
                    let mut b = PathBuilder::stroke(px(w.max(1.0)));
                    b.move_to(point(px(pts[0].0), px(pts[0].1)));
                    for q in &pts[1..] {
                        b.line_to(point(px(q.0), px(q.1)));
                    }
                    if let Ok(path) = b.build() {
                        window.paint_path(path, c);
                    }
                };
                match tool {
                    Tool::Pen => stroke(pts, pen * k, rgba(colour, 1.0), window),
                    Tool::Highlighter => stroke(pts, highlighter * k, rgba(colour, 0.4), window),
                    Tool::Arrow => {
                        let (head, base) = super::marks::arrow_head(pts[0], pts[1], line * k);
                        stroke(&[pts[0], base], line * k, rgba(colour, 1.0), window);
                        let mut b = PathBuilder::fill();
                        b.move_to(point(px(head[0].0), px(head[0].1)));
                        b.line_to(point(px(head[1].0), px(head[1].1)));
                        b.line_to(point(px(head[2].0), px(head[2].1)));
                        b.close();
                        if let Ok(path) = b.build() {
                            window.paint_path(path, rgba(colour, 1.0));
                        }
                    }
                    Tool::Rectangle | Tool::Crop => {
                        let (a, b) = (pts[0], pts[1]);
                        let corners = [a, (b.0, a.1), b, (a.0, b.1), a];
                        if *tool == Tool::Crop {
                            stroke(&corners, 2.0, accent, window);
                        } else {
                            stroke(&corners, line * k, rgba(colour, 1.0), window);
                        }
                    }
                    Tool::Text => {}
                }
            }
            let at = |p: gpui::Point<gpui::Pixels>| (f32::from(p.x), f32::from(p.y));
            let m = me.clone();
            window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                if phase == gpui::DispatchPhase::Bubble && e.button == MouseButton::Left {
                    m.update(cx, |this, cx| this.down(at(e.position), cx));
                }
            });
            let m = me.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                if phase == gpui::DispatchPhase::Bubble && e.dragging() {
                    m.update(cx, |this, cx| this.moved(at(e.position), cx));
                }
            });
            let m = me.clone();
            window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                if phase == gpui::DispatchPhase::Bubble && e.button == MouseButton::Left {
                    m.update(cx, |this, cx| this.up(cx));
                }
            });
        })
        .absolute()
        .left_0()
        .top_0()
        .size_full();

        // Text being typed, with a caret.
        let typing = self.typing.as_ref().map(|t| {
            let (x, y) = frame.to_view(t.at);
            let size = text_size * frame.k;
            let mut lines = div().absolute().left(px(x)).top(px(y)).flex().flex_col().font_family("Segoe UI").text_size(px(size)).line_height(px(size * 1.25)).text_color(rgba(colour, 1.0));
            let parts: Vec<&str> = t.text.split('\n').collect();
            for (i, l) in parts.iter().enumerate() {
                let mut row = div().flex().items_center().h(px(size * 1.25)).child(SharedString::from(l.to_string()));
                if i + 1 == parts.len() {
                    row = row.child(div().w(px(1.5)).h(px(size)).bg(p.accent));
                }
                lines = lines.child(row);
            }
            lines
        });

        // A screen reader's view of it.
        if self.access.listening() {
            for (i, (t, r)) in Tool::ALL.iter().zip(tools_at).enumerate() {
                self.access.item(Item::new(access::id_of(("tool", i)), r, Role::RadioButton, format!("{} ({})", t.label(), t.key().to_uppercase())).selected(*t == self.tool));
            }
            for (i, ((_, name), r)) in COLOURS.iter().zip(colours_at).enumerate() {
                self.access.item(Item::new(access::id_of(("colour", i)), r, Role::RadioButton, format!("{name} ({})", i + 1)).selected(i == self.colour));
            }
            self.access.item(Item::new(access::id_of("undo"), undo_at, Role::Button, "Undo (Ctrl+Z)").enabled(can_undo));
            let mut x = vw - 3.0 * shellman_gpui::titlebar::CAPTION_W - 6.0;
            for (id, label, w) in ACTIONS.iter().rev() {
                x -= w;
                let r = [x, (TITLEBAR_H - 30.0) / 2.0, *w, 30.0];
                self.access.item(Item::new(access::id_of(*id), r, Role::Button, *label).enabled(!(*id == "files" && self.saved.is_none())));
                x -= 6.0;
            }
            self.access.item(Item::new(access::id_of("snip-picture"), [frame.origin.0, frame.origin.1, fw, fh], Role::Image, format!("The snip, {} by {} pixels", kept_now.width(), kept_now.height())));
            self.access.item(Item::new(access::id_of("status"), [vw / 2.0, vh - FOOT_H, vw / 2.0 - 16.0, FOOT_H], Role::Label, status));
        }
        self.access.publish((vw, vh), window.scale_factor());

        let cursor = if self.tool == Tool::Text { CursorStyle::IBeam } else { CursorStyle::Crosshair };
        div()
            .id("snip-editor")
            .size_full()
            .relative()
            .bg(p.bg)
            .font_family("Segoe UI")
            .text_color(p.text)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(stage.cursor(cursor))
            .child(paint)
            .children(typing)
            .child(div().absolute().left_0().top_0().w(px(vw)).child(bar))
            .child(foot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_lays_out_left_to_right() {
        let (tools, colours, undo) = left_layout();
        assert_eq!(tools[0][0], 16.0);
        assert_eq!(tools[1][0] - tools[0][0], TOOL + TOOL_GAP);
        assert_eq!(colours[0][0], tools[5][0] + TOOL + SEP);
        assert_eq!(colours[5][0] - colours[0][0], 5.0 * SWATCH_BOX);
        assert_eq!(undo[0], colours[5][0] + SWATCH_BOX + SEP);
        assert_eq!(dist((0.0, 0.0), (3.0, 4.0)), 5.0);
    }
}
