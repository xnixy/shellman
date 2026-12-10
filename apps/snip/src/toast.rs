//! The note a snip leaves: a glass card in the shell's notification style, at the top right of
//! the monitor the snip came from, with the snip's thumbnail. Clicking it opens the editor; its
//! buttons mark up, or snip again after 3, 5 or 10 seconds. It goes after a few seconds unless
//! the pointer is on it. It never takes the focus. One window, kept and reused.

use crate::app::Snip;
use crate::bitmap::Bitmap;
use crate::geom::Screen;
use gpui::{
    div, img, px, Context, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement, Render,
    RenderImage, SharedString, StatefulInteractiveElement, Styled, Task, Window,
};
use shellman_gpui::access::{self, Access, Item, Role};
use shellman_gpui::surface::{self, glass_style, GlassPanel, Island};
use shellman_gpui::Palette;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub const WIDTH: f32 = 360.0;
pub const PAD: f32 = 16.0;
const HEADER_H: f32 = 18.0;
const THUMB_BOX_H: f32 = 160.0;
const TITLE_H: f32 = 19.0;
const BODY_H: f32 = 18.0;
const BUTTON_H: f32 = 28.0;
pub const HEIGHT: f32 = PAD + HEADER_H + 10.0 + THUMB_BOX_H + 10.0 + TITLE_H + 2.0 + BODY_H + 12.0 + BUTTON_H + PAD;
/// The thumbnail's most pixels: twice the box, for monitors up to 200%.
pub const THUMB_W: u32 = ((WIDTH - 2.0 * PAD) * 2.0) as u32;
pub const THUMB_H: u32 = (THUMB_BOX_H * 2.0) as u32;
/// How long the toast stays when the pointer is not on it.
const STAY: Duration = Duration::from_secs(7);
const RADIUS: f32 = shellman_ui::theme::shape::SHELL_POPOVER;
/// From the work area's top and right edges, in points.
const MARGIN: f32 = 12.0;

/// What the toast says about one snip.
#[derive(Clone)]
pub struct Note {
    pub thumb: Option<Arc<RenderImage>>,
    pub thumb_size: (f32, f32),
    pub copy_error: Option<String>,
    pub saved: Result<Option<PathBuf>, String>,
    pub screen: Option<Screen>,
}

impl Note {
    pub fn new(thumb: &Bitmap, copy_error: Option<String>, saved: Result<Option<PathBuf>, String>, screen: Option<Screen>) -> Self {
        let image = image::RgbaImage::from_raw(thumb.width, thumb.height, thumb.bgra.clone())
            .map(|b| Arc::new(RenderImage::new(vec![image::Frame::new(b)])));
        let (w, h) = crate::geom::fit(thumb.width as f32, thumb.height as f32, WIDTH - 2.0 * PAD, THUMB_BOX_H);
        Self { thumb: image, thumb_size: (w, h), copy_error, saved, screen }
    }

    /// The headline and the line under it.
    pub fn lines(&self) -> (String, String) {
        let title = match &self.copy_error {
            None => "Snip copied to the clipboard".to_owned(),
            Some(_) => "Snip taken, not copied".to_owned(),
        };
        let body = match (&self.saved, &self.copy_error) {
            (Err(e), _) => format!("Not saved: {e}"),
            (Ok(Some(p)), _) => format!("Saved as {}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
            (Ok(None), Some(e)) => format!("The clipboard said: {e}"),
            (Ok(None), None) => "Select to mark up, save or share".to_owned(),
        };
        (title, body)
    }
}

/// Where the toast goes, in physical pixels: the top right of the work area of the snip's
/// monitor (or the primary).
pub fn place(screen: Option<&Screen>) -> [i32; 4] {
    let monitors = shellman_core::monitors::all();
    let m = screen
        .and_then(|s| monitors.iter().find(|m| m.device == s.device))
        .or_else(|| monitors.iter().find(|m| m.primary))
        .or(monitors.first());
    let Some(m) = m else { return [0, 0, WIDTH as i32, HEIGHT as i32] };
    place_in([m.work.left, m.work.top, m.work.right, m.work.bottom], m.scale)
}

/// The toast's rectangle in a work area `[left, top, right, bottom]` of scale `scale`.
pub fn place_in([_, top, right, _]: [i32; 4], scale: f32) -> [i32; 4] {
    let (w, h) = ((WIDTH * scale).round() as i32, (HEIGHT * scale).round() as i32);
    let m = (MARGIN * scale).round() as i32;
    [right - m - w, top + m, w, h]
}

/// Shows the kept toast window at `rect` without taking the focus. Out of GPUI's updates.
pub fn show(hwnd: isize, rect: [i32; 4]) {
    surface::place(hwnd, rect);
    surface::show(hwnd, surface::Layer::Top);
}

pub struct ToastView {
    snip: Entity<Snip>,
    current: Arc<Bitmap>,
    note: Note,
    hwnd: isize,
    panel: Option<GlassPanel>,
    access: Access,
    hovered: bool,
    /// Hides the toast when it runs out (replaced at each new snip and when the pointer leaves).
    timer: Option<Task<()>>,
}

impl ToastView {
    pub fn new(snip: Entity<Snip>, current: Arc<Bitmap>, note: Note, hwnd: isize, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let waker = shellman_gpui::wake::waker(cx, |_, cx| cx.notify());
        let panel = (hwnd != 0).then(|| GlassPanel::attach(hwnd, glass_style(RADIUS)));
        let mut view = Self { snip, current, note, hwnd, panel, access: Access::attach(hwnd, "Snip", waker), hovered: false, timer: None };
        view.arm(cx);
        view
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    /// A new snip: show it, and start the time again.
    pub fn set(&mut self, current: Arc<Bitmap>, note: Note, cx: &mut Context<Self>) {
        self.current = current;
        self.note = note;
        self.arm(cx);
        cx.notify();
    }

    fn arm(&mut self, cx: &mut Context<Self>) {
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(STAY).await;
            let _ = this.update(cx, |t, cx| {
                if !t.hovered {
                    t.hide(cx);
                }
            });
        }));
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        let hwnd = self.hwnd;
        surface::later(cx, move || surface::hide(hwnd));
    }

    fn open_editor(&mut self, cx: &mut Context<Self>) {
        let snip = self.current.clone();
        self.hide(cx);
        self.snip.update(cx, |s, cx| s.edit(snip, cx));
    }

    fn again(&mut self, secs: u64, cx: &mut Context<Self>) {
        self.hide(cx);
        self.snip.update(cx, |s, cx| s.snip_after_ms(secs * 1000, cx));
    }
}

/// The buttons along the bottom: (id, label, what a screen reader says).
const BUTTONS: [(&str, &str, &str); 5] = [
    ("mark-up", "Mark up", "Mark up the snip"),
    ("again-label", "Snip again in", ""),
    ("again-3", "3 s", "Snip again in 3 seconds"),
    ("again-5", "5 s", "Snip again in 5 seconds"),
    ("again-10", "10 s", "Snip again in 10 seconds"),
];

impl Render for ToastView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::current();
        let composed = self.panel.as_ref().is_some_and(GlassPanel::composed);
        if let Some(panel) = &self.panel {
            panel.set_style(glass_style(RADIUS));
        }
        let scale = window.scale_factor();
        let card = [0.0, 0.0, WIDTH, HEIGHT];
        let solid = if composed { Vec::new() } else { surface::solid_islands(&[Island::at(card, RADIUS)], &glass_style(RADIUS)) };
        let (title, body) = self.note.lines();
        let (tw, th) = self.note.thumb_size;
        let thumb_top = PAD + HEADER_H + 10.0;
        let text_top = thumb_top + THUMB_BOX_H + 10.0;
        let buttons_top = text_top + TITLE_H + 2.0 + BODY_H + 12.0;

        let header = div()
            .absolute()
            .left(px(PAD))
            .top(px(PAD))
            .w(px(WIDTH - 2.0 * PAD))
            .h(px(HEADER_H))
            .flex()
            .items_center()
            .gap(px(8.0))
            .text_size(px(12.0))
            .text_color(p.subtext)
            .child(div().font_family("Segoe Fluent Icons").text_size(px(14.0)).text_color(p.accent_text).child("\u{F407}"))
            .child(div().flex_1().child("Snip"))
            .child(
                div()
                    .id("toast-close")
                    .w(px(24.0))
                    .h(px(24.0))
                    .rounded(px(12.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family("Segoe Fluent Icons")
                    .text_size(px(10.0))
                    .hover(move |s| s.bg(shellman_gpui::theme::field(&p, true)))
                    .on_click(cx.listener(|t, _, _, cx| {
                        cx.stop_propagation();
                        t.hide(cx);
                    }))
                    .child("\u{E711}"),
            );
        let thumb_box = div()
            .absolute()
            .left(px(PAD))
            .top(px(thumb_top))
            .w(px(WIDTH - 2.0 * PAD))
            .h(px(THUMB_BOX_H))
            .rounded(px(10.0))
            .bg(shellman_gpui::theme::field(&p, false))
            .flex()
            .items_center()
            .justify_center()
            .children(self.note.thumb.clone().map(|t| img(t).w(px(tw)).h(px(th)).rounded(px(4.0))));
        let text = div()
            .absolute()
            .left(px(PAD))
            .top(px(text_top))
            .w(px(WIDTH - 2.0 * PAD))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(div().h(px(TITLE_H)).text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).child(SharedString::from(title.clone())))
            .child(div().h(px(BODY_H)).text_size(px(12.5)).text_color(p.subtext).truncate().child(SharedString::from(body.clone())));
        let mut row = div().absolute().left(px(PAD)).top(px(buttons_top)).h(px(BUTTON_H)).flex().items_center().gap(px(6.0));
        for (id, label, _) in BUTTONS {
            if id == "again-label" {
                row = row.child(div().pl(px(8.0)).text_size(px(12.0)).text_color(p.subtext).child(label));
                continue;
            }
            let primary = id == "mark-up";
            let fill = if primary { p.accent } else { shellman_gpui::theme::field(&p, false) };
            let hover = if primary { p.accent } else { shellman_gpui::theme::field(&p, true) };
            let el = div()
                .id(id)
                .h(px(BUTTON_H))
                .px(px(if primary { 14.0 } else { 10.0 }))
                .rounded(px(BUTTON_H / 2.0))
                .bg(fill)
                .hover(move |s| s.bg(hover).opacity(0.92))
                .flex()
                .items_center()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if primary { p.on_accent } else { p.text })
                .child(label)
                .on_click(cx.listener(move |t, _, _, cx| {
                    cx.stop_propagation();
                    match id {
                        "mark-up" => t.open_editor(cx),
                        "again-3" => t.again(3, cx),
                        "again-5" => t.again(5, cx),
                        _ => t.again(10, cx),
                    }
                }));
            row = row.child(el);
        }

        if self.access.listening() {
            self.access.item(Item::new(access::id_of("toast-text"), [PAD, text_top, WIDTH - 2.0 * PAD, TITLE_H + BODY_H], Role::Label, format!("{title}. {body}")));
            self.access.item(Item::new(access::id_of("toast-thumb"), [PAD, thumb_top, WIDTH - 2.0 * PAD, THUMB_BOX_H], Role::Button, "Open the snip in the editor"));
            self.access.item(Item::new(access::id_of("toast-close"), [WIDTH - PAD - 24.0, PAD - 3.0, 24.0, 24.0], Role::Button, "Dismiss"));
            // The buttons' places are not laid out here; their row is named in order.
            for (i, (id, _, name)) in BUTTONS.iter().enumerate().filter(|(_, b)| !b.2.is_empty()) {
                let x = PAD + i as f32 * 60.0;
                self.access.item(Item::new(access::id_of(("toast", *id)), [x, buttons_top, 56.0, BUTTON_H], Role::Button, *name));
            }
        }
        self.access.publish((WIDTH, HEIGHT), scale);

        div()
            .id("snip-toast")
            .size_full()
            .relative()
            .font_family("Segoe UI")
            .text_color(p.text)
            .on_hover(cx.listener(|t, on: &bool, _, cx| {
                t.hovered = *on;
                if !*on {
                    t.arm(cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|t, _, _, cx| t.open_editor(cx)))
            .children(solid)
            .child(header)
            .child(thumb_box)
            .child(text)
            .child(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_toast_sits_at_the_top_right_of_the_work_area() {
        // A 4K monitor at 150% with a 48-point top bar reserved.
        let r = place_in([0, 72, 3840, 2160], 1.5);
        assert_eq!(r, [3840 - 18 - 540, 72 + 18, 540, (HEIGHT * 1.5).round() as i32]);
        // A monitor left of the primary.
        let r = place_in([-1920, 0, 0, 1040], 1.0);
        assert_eq!(r[0] + r[2], -12);
    }

    #[test]
    fn the_note_says_what_happened() {
        let thumb = Bitmap::filled(2, 1, [0, 0, 0, 255]);
        let n = Note::new(&thumb, None, Ok(None), None);
        assert_eq!(n.lines(), ("Snip copied to the clipboard".into(), "Select to mark up, save or share".into()));
        assert_eq!(n.thumb_size, (2.0, 1.0));
        let n = Note::new(&thumb, None, Ok(Some(PathBuf::from(r"C:\s\Screenshot 1.png"))), None);
        assert_eq!(n.lines().1, "Saved as Screenshot 1.png");
        let n = Note::new(&thumb, Some("busy".into()), Err("disk full".into()), None);
        assert_eq!(n.lines(), ("Snip taken, not copied".into(), "Not saved: disk full".into()));
        let n = Note::new(&thumb, Some("busy".into()), Ok(None), None);
        assert_eq!(n.lines().1, "The clipboard said: busy");
    }
}
