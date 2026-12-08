//! The installer's window in GPUI (`shellman-gpui`): a frameless window matching Guesthouse's
//! setup layout — `43 px` titlebar ("shellman / Install"), boxed Install/Options sections, pinned
//! footer actions, live progress bar + monospace log, and final outcome screen.

use crate::payload::Payload;
use crate::winsys;
use crate::work::{self, Choice, Current, Msg, Outcome};
use gpui::{
    div, px, AnyElement, App, AppContext, Context, Entity, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
};
use shellman_gpui::components::{
    card, danger_button, divider, notice_banner, primary_button, progress_bar, secondary_button,
    section_heading, setting_row, toggle_switch,
};
use shellman_gpui::setup;
use shellman_gpui::text_field::TextField;
use shellman_gpui::theme::{Palette, Tone};
use shellman_gpui::titlebar::TitlebarConfig;
use shellman_setup::ops::UninstallPlan;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const WIN_W: f32 = 540.0;
const WIN_H: f32 = 620.0;

pub enum Mode {
    Install(Payload),
    Uninstall,
}

/// How the window ended, for `main`.
#[derive(Clone, Copy, Default)]
pub struct Ended {
    pub ok: bool,
    pub deferred: bool,
}

enum Page {
    Choose,
    Working,
    Done(Result<Outcome, String>),
}

struct InstallerView {
    mode: Mode,
    page: Page,
    prefix: String,
    prefix_field: Entity<TextField>,
    was: Current,
    choice: Choice,
    wt: bool,
    plan: Option<UninstallPlan>,
    purge: bool,
    firefox_here: bool,
    ff_profiles: Vec<PathBuf>,
    remove_firefox: bool,
    ff_open: bool,
    blurman_here: bool,
    remove_blurman: bool,
    log: Vec<String>,
    progress: Option<f32>,
    rx: Option<Receiver<Msg>>,
    show_log: bool,
    ended: Arc<Mutex<Ended>>,
    working_flag: Arc<AtomicBool>,
    autostart: bool,
    palette: Palette,
}

impl InstallerView {
    fn new(
        mode: Mode,
        prefix: PathBuf,
        ended: Arc<Mutex<Ended>>,
        working_flag: Arc<AtomicBool>,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> Self {
        let was = work::current(&prefix);
        let plan = match &mode {
            Mode::Uninstall => work::env_for(&prefix).ok().map(|env| shellman_setup::ops::plan_uninstall(&env)),
            Mode::Install(_) => None,
        };
        let blurman_here = crate::blurman::installed();
        let choice = Choice {
            prefix: prefix.clone(),
            shortcuts: !was.installed || was.shortcuts,
            shell: was.shell,
            terminal: was.terminal,
            hook: was.hook,
            firefox: false,
            blurman: matches!(mode, Mode::Install(_)) && !blurman_here,
        };
        let (firefox_here, ff_profiles) = match &mode {
            Mode::Install(_) => (work::firefox_installed(), Vec::new()),
            Mode::Uninstall => (false, work::firefox_profiles_with_look()),
        };
        let prefix_str = prefix.display().to_string();
        let prefix_field = cx.new(|cx| {
            let mut f = TextField::new(prefix_str.clone(), "Install folder", palette, cx);
            f.set_disabled(was.installed, cx);
            f
        });
        Self {
            mode,
            page: Page::Choose,
            prefix: prefix_str,
            prefix_field,
            was,
            choice,
            wt: work::windows_terminal_installed(),
            plan,
            purge: false,
            firefox_here,
            remove_firefox: !ff_profiles.is_empty(),
            ff_profiles,
            ff_open: false,
            blurman_here,
            remove_blurman: false,
            log: Vec::new(),
            progress: None,
            rx: None,
            show_log: false,
            ended,
            working_flag,
            autostart: std::env::var_os("SHELLMAN_INSTALLER_TEST_START").is_some(),
            palette,
        }
    }

    fn installing(&self) -> bool {
        matches!(self.mode, Mode::Install(_))
    }

    fn page_name(&self) -> &'static str {
        match (&self.mode, &self.page) {
            (Mode::Install(_), Page::Done(_)) => "Done",
            (Mode::Install(_), _) if self.was.installed => "Update",
            (Mode::Install(_), _) => "Install",
            (Mode::Uninstall, Page::Done(_)) => "Done",
            (Mode::Uninstall, _) => "Uninstall",
        }
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (tx, rx) = channel();
        let wake = || {};
        match &self.mode {
            Mode::Install(p) => {
                let text = self.prefix_field.read(cx).text().to_owned();
                self.prefix = text.clone();
                self.choice.prefix = PathBuf::from(text.trim());
                work::install(p.clone(), self.choice.clone(), self.was.clone(), tx, wake);
            }
            Mode::Uninstall => {
                let firefox = if self.remove_firefox { self.ff_profiles.clone() } else { Vec::new() };
                self.ff_open = work::firefox_open(&firefox);
                if self.ff_open {
                    cx.notify();
                    return;
                }
                work::uninstall(PathBuf::from(&self.prefix), self.purge, firefox, self.remove_blurman, tx, wake);
            }
        }
        self.rx = Some(rx);
        self.page = Page::Working;
        self.working_flag.store(true, Ordering::Relaxed);
        cx.notify();

        let entity = cx.entity().downgrade();
        window
            .spawn(cx, async move |cx| loop {
                cx.background_executor().timer(Duration::from_millis(30)).await;
                let mut keep_polling = false;
                let _ = cx.update(|_, app| {
                    if let Some(view) = entity.upgrade() {
                        keep_polling = view.update(app, |this, cx| this.poll(cx));
                    }
                });
                if !keep_polling {
                    break;
                }
            })
            .detach();
    }

    fn poll(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(rx) = self.rx.take() else {
            return false;
        };
        let mut changed = false;
        let mut finished = false;
        loop {
            match rx.try_recv() {
                Ok(Msg::Line(l)) => {
                    self.log.push(l);
                    changed = true;
                }
                Ok(Msg::Progress(p)) => {
                    self.progress = p;
                    changed = true;
                }
                Ok(Msg::Done(r)) => {
                    if let Ok(mut e) = self.ended.lock() {
                        *e = Ended { ok: r.is_ok(), deferred: r.as_ref().is_ok_and(|o| o.deferred) };
                    }
                    self.show_log = r.is_err();
                    self.page = Page::Done(r);
                    self.working_flag.store(false, Ordering::Relaxed);
                    finished = true;
                    changed = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.working_flag.store(false, Ordering::Relaxed);
                    finished = true;
                    break;
                }
            }
        }
        if !finished {
            self.rx = Some(rx);
        }
        if changed {
            cx.notify();
        }
        !finished
    }

    fn render_choose_install(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.palette;
        let version = shellman_setup::integrate::display_version(shellman_buildinfo::STAMP);
        let note = if self.was.installed {
            let old = self.was.stamp.as_deref().map(shellman_setup::integrate::display_version).unwrap_or_else(|| "?".into());
            format!("Installed: {old}. This installer: {version}. Updating keeps the folder.")
        } else {
            format!("Version {version}. For you only; no administrator rights needed.")
        };

        let folder_card = div()
            .flex()
            .flex_col()
            .child(section_heading("Install folder", p))
            .child(
                card(p)
                    .child(div().p(px(14.)).child(self.prefix_field.clone()))
                    .child(divider(p))
                    .child(div().px(px(14.)).py(px(10.)).text_size(px(12.)).text_color(p.muted).child(note)),
            );

        let shortcuts = self.choice.shortcuts;
        let hook = self.choice.hook;
        let terminal = self.choice.terminal;
        let terminal_enabled = self.wt || terminal;
        let term_detail = if self.wt { "Console programs open in shellman Terminal." } else { "Needs Windows Terminal, which isn't installed." };
        let shell = self.choice.shell;
        let firefox = self.choice.firefox;
        let blurman = self.choice.blurman;

        let mut opts = card(p)
            .child(setting_row(
                "Start menu shortcuts",
                "Files, Settings, Task Manager and Terminal.",
                toggle_switch("opt-shortcuts", shortcuts, false, p, cx.listener(|this, _, _, cx| {
                    this.choice.shortcuts = !this.choice.shortcuts;
                    cx.notify();
                })),
                p,
            ))
            .child(divider(p))
            .child(setting_row(
                "Open and Save dialogs use shellman Files",
                "In other apps, from their next start.",
                toggle_switch("opt-hook", hook, false, p, cx.listener(|this, _, _, cx| {
                    this.choice.hook = !this.choice.hook;
                    cx.notify();
                })),
                p,
            ))
            .child(divider(p))
            .child(setting_row(
                "shellman Terminal is the default terminal",
                term_detail,
                toggle_switch("opt-terminal", terminal, !terminal_enabled, p, cx.listener(|this, _, _, cx| {
                    this.choice.terminal = !this.choice.terminal;
                    cx.notify();
                })),
                p,
            ))
            .child(divider(p))
            .child(setting_row(
                "Make shellman my Windows shell",
                "From the next sign-in, instead of Explorer. Hold Shift while signing in to get Explorer.",
                toggle_switch("opt-shell", shell, false, p, cx.listener(|this, _, _, cx| {
                    this.choice.shell = !this.choice.shell;
                    cx.notify();
                })),
                p,
            ));

        if self.firefox_here {
            opts = opts.child(divider(p)).child(setting_row(
                "Also style Firefox",
                "Glasshouse chrome in Firefox's default profile, with live-look scripts (loader asks for administrator rights once). Settings > Appearance > Firefox changes it.",
                toggle_switch("opt-firefox", firefox, false, p, cx.listener(|this, _, _, cx| {
                    this.choice.firefox = !this.choice.firefox;
                    cx.notify();
                })),
                p,
            ));
        }

        if self.blurman_here {
            opts = opts.child(divider(p)).child(
                div().px(px(14.)).py(px(11.)).text_size(px(12.5)).text_color(p.muted).child("Blurman is already installed."),
            );
        } else {
            opts = opts.child(divider(p)).child(setting_row(
                "Also install Blurman",
                "Blur behind other apps' windows, from the Microsoft Store. An app of its own: uninstalling shellman keeps it.",
                toggle_switch("opt-blurman", blurman, false, p, cx.listener(|this, _, _, cx| {
                    this.choice.blurman = !this.choice.blurman;
                    cx.notify();
                })),
                p,
            ));
        }

        let options_section = div().flex().flex_col().child(section_heading("Options", p)).child(opts);

        div().flex().flex_col().gap(px(14.)).child(folder_card).child(options_section).into_any_element()
    }

    fn render_choose_uninstall(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.palette;
        let Some(plan) = &self.plan else {
            return div()
                .flex()
                .flex_col()
                .child(section_heading("Something went wrong", p))
                .child(card(p).child(div().p(px(14.)).text_size(px(13.)).text_color(p.muted).child("The install couldn't be read.")))
                .into_any_element();
        };
        if plan.files.is_empty() && !plan.listed {
            return div()
                .flex()
                .flex_col()
                .child(section_heading("Nothing to remove", p))
                .child(card(p).child(div().p(px(14.)).text_size(px(13.)).text_color(p.text).child(format!("shellman isn't installed in {}.", self.prefix))))
                .into_any_element();
        }

        let mut items: Vec<String> = Vec::new();
        if plan.shell {
            items.push("Explorer becomes your shell again, from the next sign-in.".into());
        }
        if plan.terminal {
            items.push("The default terminal goes back to what it was.".into());
        }
        if plan.hook {
            items.push("Apps get Windows' own Open and Save dialogs back.".into());
        }
        if plan.live_shell {
            items.push("shellman keeps running until you sign out; its files are removed when you sign in again.".into());
        } else if !plan.running.is_empty() {
            items.push(format!("{} running shellman app(s) are closed.", plan.running.len()));
        }
        items.push(format!("{} files, the Start menu shortcuts and the Apps & features entry are removed.", plan.files.len()));

        let mut what_card = card(p);
        for (idx, item) in items.into_iter().enumerate() {
            if idx > 0 {
                what_card = what_card.child(divider(p));
            }
            what_card = what_card.child(div().px(px(14.)).py(px(10.)).text_size(px(13.)).text_color(p.text).child(item));
        }
        what_card = what_card.child(divider(p)).child(
            div().px(px(14.)).py(px(10.)).text_size(px(12.)).text_color(p.muted).child(format!("From {}", self.prefix)),
        );

        let mut also_card = card(p).child(setting_row(
            "Also remove my settings",
            "Your pins, look and app settings. Kept otherwise, for a later install.",
            toggle_switch("un-purge", self.purge, false, p, cx.listener(|this, _, _, cx| {
                this.purge = !this.purge;
                cx.notify();
            })),
            p,
        ));

        if !self.ff_profiles.is_empty() {
            let n = self.ff_profiles.len();
            let detail = if n == 1 {
                "From your Firefox profile; what it replaced is put back.".to_string()
            } else {
                format!("From {n} Firefox profiles; what it replaced is put back.")
            };
            also_card = also_card.child(divider(p)).child(setting_row(
                "Also remove the look from Firefox",
                detail,
                toggle_switch("un-ff", self.remove_firefox, false, p, cx.listener(|this, _, _, cx| {
                    this.remove_firefox = !this.remove_firefox;
                    this.ff_open = false;
                    cx.notify();
                })),
                p,
            ));
            if self.ff_open {
                also_card = also_card.child(divider(p)).child(
                    div().p(px(12.)).child(notice_banner("Firefox is open. Close it, then press Uninstall again.", Tone::Danger, p)),
                );
            }
        }

        if self.blurman_here {
            also_card = also_card.child(divider(p)).child(setting_row(
                "Also remove Blurman",
                "It is an app of its own, kept otherwise.",
                toggle_switch("un-blurman", self.remove_blurman, false, p, cx.listener(|this, _, _, cx| {
                    this.remove_blurman = !this.remove_blurman;
                    cx.notify();
                })),
                p,
            ));
        }

        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(div().flex().flex_col().child(section_heading("What happens", p)).child(what_card))
            .child(div().flex().flex_col().child(section_heading("Also", p)).child(also_card))
            .into_any_element()
    }

    fn render_log(&self) -> AnyElement {
        let p = &self.palette;
        let mut box_el = div()
            .id("installer-log")
            .w_full()
            .h(px(280.))
            .overflow_y_scroll()
            .rounded(px(7.))
            .bg(p.surface0)
            .border_1()
            .border_color(p.border)
            .p(px(10.))
            .flex()
            .flex_col()
            .gap(px(3.));

        for line in &self.log {
            box_el = box_el.child(
                div()
                    .font_family("Consolas")
                    .text_size(px(11.5))
                    .text_color(p.muted)
                    .child(SharedString::from(line.clone())),
            );
        }
        box_el.into_any_element()
    }

    fn render_working(&self) -> AnyElement {
        let p = &self.palette;
        let what = if self.installing() {
            if self.was.installed { "Updating shellman…" } else { "Installing shellman…" }
        } else {
            "Removing shellman…"
        };
        card(p)
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().text_size(px(15.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(p.text).child(what))
            .child(progress_bar(self.progress, p))
            .child(self.render_log())
            .into_any_element()
    }

    fn render_done(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.palette;
        let installing = self.installing();
        let (ok, title, text) = match &self.page {
            Page::Done(Ok(o)) if !installing && o.deferred => (true, "Almost done", "Sign out and back in: Explorer starts, and shellman's files are removed then.".to_string()),
            Page::Done(Ok(_)) if !installing => (true, "shellman is removed", "Thanks for trying it.".to_string()),
            Page::Done(Ok(o)) if o.sign_out && self.choice.shell => (true, "shellman is installed", "It becomes your shell when you sign in again.".to_string()),
            Page::Done(Ok(o)) if o.sign_out => (true, "shellman is updated", "Explorer is your shell again when you sign in again.".to_string()),
            Page::Done(Ok(_)) if self.was.installed => (true, "shellman is updated", "Your apps were restarted where they could be.".to_string()),
            Page::Done(Ok(_)) => (true, "shellman is installed", "Find Files, Settings, Task Manager and Terminal in the Start menu.".to_string()),
            Page::Done(Err(e)) => (false, "Something went wrong", e.clone()),
            _ => return div().into_any_element(),
        };

        let mut content = card(p)
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .font_family("Segoe MDL2 Assets")
                            .text_size(px(16.))
                            .text_color(if ok { p.accent_text } else { p.danger_text })
                            .child(if ok { "\u{E73E}" } else { "\u{E8BB}" }),
                    )
                    .child(div().text_size(px(17.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(p.text).child(title)),
            )
            .child(div().text_size(px(13.)).text_color(p.muted).child(text))
            .child(
                div().pt(px(4.)).flex().child(secondary_button(
                    "done-toggle-log",
                    if self.show_log { "Hide details" } else { "Show details" },
                    false,
                    p,
                    cx.listener(|this, _, _, cx| {
                        this.show_log = !this.show_log;
                        cx.notify();
                    }),
                )),
            );

        if self.show_log {
            content = content.child(self.render_log());
        }
        content.into_any_element()
    }

    fn render_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.palette;
        match &self.page {
            Page::Choose => {
                let can = match &self.mode {
                    Mode::Install(_) => !self.prefix_field.read(cx).text().trim().is_empty(),
                    Mode::Uninstall => self.plan.as_ref().is_some_and(|pl| !pl.files.is_empty() || pl.listed),
                };
                let cancel = secondary_button("btn-cancel", "Cancel", false, p, |_, window, _| window.remove_window());
                let go = match &self.mode {
                    Mode::Install(_) => {
                        let label = if self.was.installed { "Update" } else { "Install" };
                        primary_button("btn-go", label, !can, p, cx.listener(|this, _, window, cx| this.start(window, cx)))
                    }
                    Mode::Uninstall => danger_button("btn-go", "Uninstall", !can, p, cx.listener(|this, _, window, cx| this.start(window, cx))),
                };
                div().flex().items_center().gap(px(8.)).child(cancel).child(go).into_any_element()
            }
            Page::Working => div().text_size(px(12.5)).text_color(p.muted).child("This takes a few seconds.").into_any_element(),
            Page::Done(r) => {
                let sign_out = r.as_ref().is_ok_and(|o| o.sign_out || o.deferred);
                if sign_out {
                    let later = secondary_button("btn-later", "Later", false, p, |_, window, _| window.remove_window());
                    let out = primary_button("btn-signout", "Sign out now", false, p, |_, window, _| {
                        winsys::sign_out();
                        window.remove_window();
                    });
                    div().flex().items_center().gap(px(8.)).child(later).child(out).into_any_element()
                } else {
                    primary_button("btn-close", "Close", false, p, |_, window, _| window.remove_window()).into_any_element()
                }
            }
        }
    }
}

impl Render for InstallerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.autostart) && matches!(self.page, Page::Choose) {
            self.start(window, cx);
        }
        let body = match &self.page {
            Page::Choose if self.installing() => self.render_choose_install(cx),
            Page::Choose => self.render_choose_uninstall(cx),
            Page::Working => self.render_working(),
            Page::Done(_) => self.render_done(cx),
        };
        let footer = self.render_footer(cx);
        let close_enabled = !matches!(self.page, Page::Working);
        if let Some(hwnd) = shellman_gpui::window::win32_hwnd(window) {
            shellman_gpui::window::set_close_enabled(hwnd, close_enabled);
        }
        let cfg = TitlebarConfig {
            title: "shellman",
            subtitle: Some(self.page_name()),
            allow_maximize: false,
            close_enabled,
        };
        setup::page(cfg, window.is_maximized(), body, footer, &self.palette)
    }
}

/// Open the window on this thread and wait until the user closes it.
pub fn run(mode: Mode, prefix: PathBuf) -> Ended {
    let _ = shellman_gpui::init_theme();
    let palette = Palette::current();
    let ended = Arc::new(Mutex::new(Ended::default()));
    let working_flag = Arc::new(AtomicBool::new(false));
    let ended_out = ended.clone();
    let mut mode_slot = Some(mode);

    gpui::Application::new().run(move |cx: &mut App| {
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let mode = mode_slot.take().expect("installer mode already taken");
        let ended_view = ended.clone();
        let working_guard = working_flag.clone();
        let handle = shellman_gpui::window::open_window(
            cx,
            WIN_W,
            WIN_H,
            None,
            false,
            "shellman Installer",
            &palette,
            move |window, cx| {
                let guard = working_guard.clone();
                window.on_window_should_close(cx, move |_, _| !guard.load(Ordering::Relaxed));
                InstallerView::new(mode, prefix, ended_view, working_guard, palette, cx)
            },
        );
        if handle.is_err() {
            cx.quit();
        }
    });

    ended_out.lock().map(|g| *g).unwrap_or_default()
}
