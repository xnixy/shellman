//! What the window edits: every settings file, held in memory, with the way to save each one.
//! Edits apply by saving the same files the other apps watch.

use crate::saver::Saver;
use crate::sections::{AboutView, AccessView, AppsView, DateTimeView, DefaultAppsView, DisplayView, FontsView, IconsView, MouseView, PowerView, PrivacyView, Section, SoundView, StartupView, StorageView, TerminalView, UpdatesView, WidgetsView};
use gpui::{Entity};
use shellman_core::frames::FramesSettings;
use shellman_core::settings::bar::BarSettings;
use shellman_core::settings::clipboard::ClipboardSettings;
use shellman_core::settings::desktop::DesktopSettings;
use shellman_core::settings::dock::DockSettings;
use shellman_core::settings::launcher::{LauncherSettings, RunHistory};
use shellman_core::settings::shell::ShellSettings;
use shellman_core::settings::snip::SnipSettings;
use shellman_core::system::app_name;
use shellman_gpui::icons::GpuiIcons;
use shellman_gpui::theme::Palette;
use shellman_gpui::TextField;
use shellman_ui::appearance::Appearance;

pub struct State {
    pub look: Appearance,
    pub palette: Palette,
    pub frames: FramesSettings,
    pub desktop: DesktopSettings,
    /// The Desktop page's folder picker for dropped files, while it is open.
    pub desktop_pick: Option<crate::pick::Pick>,
    /// The Desktop page's widget rows: what is typed, and the connection test.
    pub widgets_view: WidgetsView,
    pub dock: DockSettings,
    /// What each pin is called, in the pins' order. Looking a name up touches the shell, so it is
    /// done when the pins change, not on every frame.
    pub dock_names: Vec<String>,
    pub bar: BarSettings,
    pub launcher: LauncherSettings,
    pub clipboard: ClipboardSettings,
    /// The launcher's run mode history (only cleared here).
    pub run_history: RunHistory,
    /// The Launcher page's folder picker for a folder to search, while it is open.
    pub launcher_pick: Option<crate::pick::Pick>,
    pub shell: ShellSettings,
    /// The snipping tool's settings (the Screenshots page).
    pub snip: SnipSettings,
    /// The Screenshots page's folder picker, while it is open.
    pub snip_pick: Option<crate::pick::Pick>,
    pub saver: Saver,
    pub thumbs: GpuiIcons,
    /// Currently open floating dropdown menu id, if any.
    pub open_dropdown: Option<String>,
    /// Persistent text fields for Custom theme hex colors (`bg`, `surface`, `text`, `accent`).
    pub custom_hex_fields: Option<[Entity<TextField>; 4]>,
    /// The Sound page's live state; started when the page is shown.
    pub sound: SoundView,
    /// The Display page's live state; started when the page is shown.
    pub display: DisplayView,
    /// The Mouse & keyboard page's reading; taken when the page is shown.
    pub mouse: MouseView,
    /// The Default apps page's state; started or read when the page is shown.
    pub default_apps: DefaultAppsView,
    /// The Storage page's state; started or read when the page is shown.
    pub storage: StorageView,
    /// The Date, time & region page's state; started or read when the page is shown.
    pub datetime: DateTimeView,
    /// The Power page's state; started or read when the page is shown.
    pub power: PowerView,
    /// The Accessibility page's state; its worker runs while the page is shown.
    pub access: AccessView,
    /// The Privacy & security page's state; its worker runs while the page is shown.
    pub privacy: PrivacyView,
    /// The Windows Update page's state; its worker runs while the page is shown.
    pub updates: UpdatesView,
    /// The Apps page's live state; started when the page is shown.
    pub apps: AppsView,
    /// The Startup apps page's live state; started when the page is shown.
    pub startup: StartupView,
    /// The Fonts page's live state; started when the page is shown.
    pub fonts: FontsView,
    /// A page another page asked to go to (the Fonts page's link to Appearance).
    pub goto: Option<Section>,
    /// The icon pack group's live state (Appearance).
    pub icons: IconsView,
    /// The Terminal page's state; read when the page is shown.
    pub terminal: TerminalView,
    /// About page's live check state.
    pub about: AboutView,
}

impl State {
    pub fn new(look: Appearance) -> Self {
        let mut state = Self {
            look,
            palette: Palette::current(),
            frames: FramesSettings::load(),
            desktop: DesktopSettings::load(),
            desktop_pick: None,
            widgets_view: WidgetsView::default(),
            dock: DockSettings::load(),
            dock_names: Vec::new(),
            bar: BarSettings::load(),
            launcher: LauncherSettings::load(),
            clipboard: ClipboardSettings::load(),
            run_history: RunHistory::load(),
            launcher_pick: None,
            shell: ShellSettings::load(),
            snip: SnipSettings::load(),
            snip_pick: None,
            saver: Saver::new(),
            thumbs: GpuiIcons::new(),
            open_dropdown: None,
            custom_hex_fields: None,
            sound: SoundView::default(),
            display: DisplayView::default(),
            mouse: MouseView::default(),
            default_apps: DefaultAppsView::default(),
            storage: StorageView::default(),
            datetime: DateTimeView::default(),
            power: PowerView::default(),
            access: AccessView::default(),
            privacy: PrivacyView::default(),
            updates: UpdatesView::default(),
            apps: AppsView::default(),
            startup: StartupView::default(),
            fonts: FontsView::default(),
            goto: None,
            icons: IconsView::default(),
            terminal: TerminalView::default(),
            about: AboutView::default(),
        };
        state.apply_look();
        state.rebuild_names();
        state
    }

    /// Accent color RGB bytes for rendering shellman's own vector app icons.
    pub fn accent_rgb(&self) -> [u8; 3] {
        let c = self.look.accent.resolve();
        [c.r(), c.g(), c.b()]
    }

    pub fn rebuild_names(&mut self) {
        self.dock_names = self
            .dock
            .pins
            .iter()
            .map(|p| p.name.clone().unwrap_or_else(|| app_name::display_name(&p.app_id, p.exe.as_deref())))
            .collect();
    }

    /// The icon to show for a pin, if it has a source.
    pub fn pin_icon(&self, index: usize) -> Option<std::path::PathBuf> {
        self.dock.pins.get(index)?.icon_source()
    }

    /// Recomputes headless `shellman-ui` tokens and `Palette` from `self.look`.
    pub fn apply_look(&mut self) {
        shellman_gpui::apply_look(&self.look);
        self.palette = Palette::current();
    }

    pub fn save_look(&self) {
        let look = self.look;
        self.saver.run(move || look.save());
    }

    pub fn save_desktop(&self) {
        let desktop = self.desktop.clone();
        self.saver.run(move || desktop.save());
    }

    pub fn save_dock(&self) {
        let dock = self.dock.clone();
        self.saver.run(move || dock.save());
    }

    pub fn save_bar(&self) {
        let bar = self.bar;
        self.saver.run(move || bar.save());
    }

    pub fn save_launcher(&self) {
        let launcher = self.launcher.clone();
        self.saver.run(move || launcher.save());
    }

    pub fn save_clipboard(&self) {
        let clipboard = self.clipboard.clone();
        self.saver.run(move || clipboard.save());
    }

    pub fn save_run_history(&self) {
        let history = self.run_history.clone();
        self.saver.run(move || history.save());
    }

    pub fn save_shell(&self) {
        let shell = self.shell;
        self.saver.run(move || shell.save());
    }

    pub fn save_snip(&self) {
        let snip = self.snip.clone();
        self.saver.run(move || snip.save());
    }

    /// Read every file again, after something else changed one (the dock pinning an app, say).
    /// True when anything differs. A file that cannot be read (caught half written, or broken)
    /// keeps what is held: it is never replaced by defaults, which the next edit would save.
    pub fn reload(&mut self) -> bool {
        let mut changed = false;
        if let Ok(look) = shellman_core::config::try_load::<Appearance>("appearance") {
            if look != self.look {
                self.look = look;
                self.apply_look();
                changed = true;
            }
        }
        if let Ok(desktop) = DesktopSettings::try_load() {
            if desktop != self.desktop {
                self.desktop = desktop;
                changed = true;
            }
        }
        if let Ok(dock) = DockSettings::try_load() {
            if dock != self.dock {
                self.dock = dock;
                self.rebuild_names();
                changed = true;
            }
        }
        if let Ok(bar) = BarSettings::try_load() {
            if bar != self.bar {
                self.bar = bar;
                changed = true;
            }
        }
        if let Ok(launcher) = LauncherSettings::try_load() {
            if launcher != self.launcher {
                self.launcher = launcher;
                changed = true;
            }
        }
        if let Ok(clipboard) = ClipboardSettings::try_load() {
            if clipboard != self.clipboard {
                self.clipboard = clipboard;
                changed = true;
            }
        }
        if let Ok(history) = shellman_core::config::try_load::<RunHistory>(shellman_core::settings::launcher::RUN_NAME) {
            if history != self.run_history {
                self.run_history = history;
                changed = true;
            }
        }
        if let Ok(shell) = ShellSettings::try_load() {
            if shell != self.shell {
                self.shell = shell;
                changed = true;
            }
        }
        if let Ok(snip) = SnipSettings::try_load() {
            if snip != self.snip {
                self.snip = snip;
                changed = true;
            }
        }
        changed
    }
}
