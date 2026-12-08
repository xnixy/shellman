//! Live state behind Settings > Fonts: owns the worker, handles font preview building,
//! tile requests, file picker, and confirmation actions.

use super::fonts_load::FontStore;
use super::fonts_logic::{self, Tab};
use super::fonts_worker::{Ask, Change, FontsWorker, Page};
use crate::app::SettingsView;
use gpui::{AppContext, Context, Entity};
use shellman_gpui::theme::Palette;
use shellman_gpui::TextField;
use shellman_sysfont::fonts::catalog::{Family, Origin};
use shellman_sysfont::plan::FaceChoice;
use shellman_sysfont::settings::{self, Settings};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

const PREVIEW_AFTER: Duration = Duration::from_millis(280);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    Apply,
    Restore,
}

#[derive(Clone, Default)]
pub struct Faces {
    pub light: Option<String>,
    pub semilight: Option<String>,
    pub regular: Option<String>,
    pub semibold: Option<String>,
    pub bold: Option<String>,
    pub black: Option<String>,
    pub italic: Option<String>,
    pub display: Option<String>,
    pub text: Option<String>,
    pub small: Option<String>,
}

impl Faces {
    pub fn is_ready(&self) -> bool {
        self.regular.is_some()
    }

    pub fn family_or<'a>(&'a self, slot: &'a Option<String>) -> &'a str {
        slot.as_deref()
            .or(self.regular.as_deref())
            .unwrap_or("Segoe UI")
    }
}

pub struct FontsView {
    worker: Option<FontsWorker>,
    pub page: Page,
    pub settings: Settings,
    pub fonts: FontStore,
    pub tab: Tab,
    pub query: String,
    pub search_field: Option<Entity<TextField>>,
    pub selected: Option<(String, Origin)>,
    pub confirm: Option<Confirm>,
    pub message: Option<Result<String, String>>,
    seen_outcome: u64,
    pub compare: bool,
    preview_built: Option<String>,
    preview_due: Option<(String, Instant)>,
    preview_running: bool,
    preview_n: u64,
    preview_keys: Vec<(String, String)>,
    pub preview_problems: Vec<String>,
    picking: Option<Receiver<Result<Option<PathBuf>, String>>>,
    pending_tiles: bool,
}

impl Default for FontsView {
    fn default() -> Self {
        Self {
            worker: None,
            page: Page::default(),
            settings: Settings::default(),
            fonts: FontStore::default(),
            tab: Tab::Fonts,
            query: String::new(),
            search_field: None,
            selected: None,
            confirm: None,
            message: None,
            seen_outcome: 0,
            compare: false,
            preview_built: None,
            preview_due: None,
            preview_running: false,
            preview_n: 0,
            preview_keys: Vec::new(),
            preview_problems: Vec::new(),
            picking: None,
            pending_tiles: false,
        }
    }
}

impl FontsView {
    pub fn stop(&mut self) {
        if self.worker.take().is_some() {
            *self = Self {
                tab: self.tab,
                query: std::mem::take(&mut self.query),
                search_field: self.search_field.take(),
                ..Self::default()
            };
        }
    }

    pub(super) fn start(&mut self, cx: &mut Context<SettingsView>, palette: Palette) {
        if self.worker.is_none() {
            self.worker = Some(FontsWorker::start(Arc::new(|| {})));
            self.settings = settings::load();
            if let Some(family) = std::env::var("SHELLMAN_SYSFONT_SELECT")
                .ok()
                .filter(|f| !f.is_empty())
            {
                self.settings.family = Some(family);
            }
        }
        if self.search_field.is_none() {
            let init = self.query.clone();
            self.search_field = Some(cx.new(|cx| TextField::new(init, "Search fonts", palette, cx)));
        }
    }

    pub fn poll(&mut self, cx: &mut Context<SettingsView>) -> bool {
        let Some(worker) = &self.worker else { return false };
        let page = worker.read();
        let mut changed = false;

        if !page.tiles.is_empty() && page.tiles.len() != self.page.tiles.len() {
            changed = true;
        }
        for (key, bytes, index) in &page.tiles {
            if self.fonts.family(key).is_none() {
                self.fonts.insert(cx, key.clone(), bytes, *index);
                changed = true;
            }
        }
        if let Some((key, faces, problems)) = &page.preview {
            if self.preview_built.as_deref() != Some(key.as_str()) {
                for (k, bytes, index) in faces {
                    self.fonts.insert(cx, k.clone(), bytes, *index);
                }
                self.preview_keys = faces
                    .iter()
                    .map(|(k, _, _)| (k.clone(), role_of(k).to_string()))
                    .collect();
                self.preview_problems = problems.clone();
                self.preview_built = Some(key.clone());
                self.preview_running = false;
                changed = true;
            }
        }
        if let Some(name) = &page.added {
            if self.settings.family.as_deref() != Some(name.as_str()) {
                self.settings.family = Some(name.clone());
                self.selected = Some((name.clone(), Origin::Added));
                changed = true;
            }
        }
        if page.outcome_id != self.seen_outcome {
            self.seen_outcome = page.outcome_id;
            self.message = page.outcome.clone();
            self.settings = settings::load();
            changed = true;
        }
        if page.catalog.is_some() != self.page.catalog.is_some() || page.job.is_some() {
            changed = true;
        }
        self.page = page;
        self.pick_selection();
        self.auto_run();
        if self.poll_picker() {
            changed = true;
        }
        if self.preview_tick() {
            changed = true;
        }
        changed || self.preview_busy() || self.pending_tiles
    }

    fn pick_selection(&mut self) {
        if self.selected.is_some() {
            return;
        }
        let Some(catalog) = &self.page.catalog else { return };
        let wanted = self
            .settings
            .family
            .clone()
            .or_else(|| self.page.status.current.as_ref().map(|c| c.family.clone()));
        if let Some(found) = wanted.and_then(|w| shellman_sysfont::actions::find_family(&catalog.families, &w)) {
            self.selected = Some((found.name.clone(), found.origin));
        }
    }

    fn auto_run(&mut self) {
        static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !settings::dry_run()
            || DONE.load(std::sync::atomic::Ordering::Relaxed)
            || self.busy()
            || self.page.catalog.is_none()
        {
            return;
        }
        let asked = std::env::var("SHELLMAN_SYSFONT_AUTO").unwrap_or_default();
        let what = match asked.as_str() {
            "apply" if self.family().is_some() => Some(Confirm::Apply),
            "restore" => Some(Confirm::Restore),
            word if word.starts_with("reuse:") => None,
            _ => return,
        };
        DONE.store(true, std::sync::atomic::Ordering::Relaxed);
        match what {
            Some(what) => self.run(what),
            None => self.reuse(asked.trim_start_matches("reuse:")),
        }
    }

    pub(super) fn family(&self) -> Option<&Family> {
        let (name, origin) = self.selected.as_ref()?;
        self.page
            .catalog
            .as_ref()?
            .families
            .iter()
            .find(|f| &f.name == name && f.origin == *origin)
    }

    pub(super) fn in_use(&self) -> Option<&str> {
        self.page.status.current.as_ref().map(|c| c.family.as_str())
    }

    pub(super) fn select(&mut self, family: &Family) {
        let key = (family.name.clone(), family.origin);
        if self.selected.as_ref() == Some(&key) {
            return;
        }
        if self.settings.family.as_deref() != Some(family.name.as_str()) {
            self.settings.overrides.clear();
        }
        self.selected = Some(key);
        self.settings.family = Some(family.name.clone());
        self.save();
    }

    pub(super) fn save(&mut self) {
        if let Some(w) = &self.worker {
            w.change(Change::Save(Box::new(self.settings.clone())));
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.page.job.is_some()
    }

    pub(super) fn want_tiles(&mut self, families: &[&Family]) {
        let Some(w) = &self.worker else { return };
        let wanted: Vec<(String, PathBuf, u32)> = families
            .iter()
            .filter_map(|f| {
                let key = fonts_logic::tile_key(f);
                if self.fonts.known(&key) {
                    return None;
                }
                let face = f.regular()?;
                Some((key, face.path.clone(), face.index))
            })
            .collect();
        if wanted.is_empty() {
            return;
        }
        for (key, _, _) in &wanted {
            self.fonts.mark_asked(key);
        }
        self.pending_tiles = true;
        w.ask(Ask::Tiles(wanted));
    }

    pub(super) fn preview_tick(&mut self) -> bool {
        if self.tab != Tab::Preview && self.tab != Tab::Weights && self.tab != Tab::Tune {
            return false;
        }
        let Some(family) = self.family() else { return false };
        let key = fonts_logic::preview_key(family, &self.settings.tune, &self.settings.overrides);
        let (name, origin) = (family.name.clone(), family.origin);
        if self.preview_built.as_deref() == Some(key.as_str()) {
            self.preview_due = None;
            return false;
        }
        let due = match &self.preview_due {
            Some((k, at)) if *k == key => *at,
            _ => {
                let at = if self.preview_built.is_none() {
                    Instant::now()
                } else {
                    Instant::now() + PREVIEW_AFTER
                };
                self.preview_due = Some((key.clone(), at));
                at
            }
        };
        if self.preview_running || Instant::now() < due {
            return false;
        }
        self.preview_due = None;
        self.preview_running = true;
        self.preview_n += 1;
        if let Some(w) = &self.worker {
            w.ask(Ask::Preview {
                key,
                family: name,
                origin,
                overrides: self.settings.overrides.clone(),
                tune: self.settings.tune,
                n: self.preview_n,
            });
        }
        true
    }

    pub(super) fn preview_ready(&self) -> bool {
        self.family().is_some_and(|f| {
            self.preview_built.as_deref()
                == Some(fonts_logic::preview_key(f, &self.settings.tune, &self.settings.overrides).as_str())
        })
    }

    pub(super) fn preview_busy(&self) -> bool {
        self.preview_running || self.preview_due.is_some()
    }

    pub(super) fn faces(&self, segoe: bool) -> Faces {
        let get = |role: &str| {
            self.preview_keys
                .iter()
                .find(|(k, r)| r == role && (k.starts_with("seg:") == segoe))
                .and_then(|(k, _)| self.fonts.family(k))
        };
        Faces {
            light: get("light"),
            semilight: get("semilight"),
            regular: get("regular"),
            semibold: get("semibold"),
            bold: get("bold"),
            black: get("black"),
            italic: get("italic"),
            display: get("display"),
            text: get("text"),
            small: get("small"),
        }
    }

    pub(super) fn pick_font_file(&mut self) {
        if self.picking.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("font picker".into())
            .spawn(move || {
                let _ = tx.send(pick_font());
            });
        self.picking = Some(rx);
    }

    pub(super) fn picking(&self) -> bool {
        self.picking.is_some()
    }

    fn poll_picker(&mut self) -> bool {
        let Some(rx) = &self.picking else { return false };
        let Ok(answer) = rx.try_recv() else { return false };
        self.picking = None;
        match answer {
            Ok(Some(path)) => {
                if let Some(w) = &self.worker {
                    w.change(Change::AddFile(path));
                }
            }
            Ok(None) => {}
            Err(err) => self.message = Some(Err(err)),
        }
        true
    }

    pub(super) fn run(&mut self, what: Confirm) {
        self.confirm = None;
        self.message = None;
        let Some(w) = &self.worker else { return };
        match what {
            Confirm::Restore => w.change(Change::Restore),
            Confirm::Apply => {
                let (Some(catalog), Some((family, origin))) = (self.page.catalog.clone(), self.selected.clone())
                else {
                    return;
                };
                w.change(Change::Apply {
                    catalog,
                    family,
                    origin,
                    overrides: self.settings.overrides.clone(),
                    tune: self.settings.tune,
                    layers: self.settings.layers,
                    text_sizes: self.settings.text_sizes,
                });
            }
        }
    }

    pub(super) fn apply_again(&mut self) {
        self.message = None;
        let generation = self.page.status.current.as_ref().map(|c| c.generation.clone());
        match (generation, &self.worker) {
            (Some(g), Some(w)) if shellman_sysfont::machine::history_plan(&g).is_some() => {
                w.change(Change::Reuse(g));
            }
            _ => self.run(Confirm::Apply),
        }
    }

    pub(super) fn reuse(&mut self, generation: &str) {
        self.message = None;
        if let Some(w) = &self.worker {
            w.change(Change::Reuse(generation.to_string()));
        }
    }

    pub(super) fn set_check(&mut self, on: bool) {
        if let Some(w) = &self.worker {
            w.change(Change::SetCheck(on));
        }
    }
}

fn role_of(key: &str) -> &str {
    key.rsplit(':').next().unwrap_or(key)
}

fn pick_font() -> Result<Option<PathBuf>, String> {
    use shellman_pick::{FileType, Mode, Request};
    let exe = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("shellman-files.exe")))
        .filter(|p| p.is_file())
        .ok_or("The file picker (shellman-files.exe) was not found beside Settings.")?;
    let req = Request {
        mode: Mode::Open,
        title: "Add a font file".into(),
        ok_label: "Add".into(),
        types: vec![FileType::parse(
            "Font files (*.ttf; *.otf; *.ttc; *.otc)",
            "*.ttf;*.otf;*.ttc;*.otc",
        )],
        must_exist: true,
        client: "shellman-settings.exe".into(),
        host_pid: std::process::id(),
        ..Default::default()
    };
    let path = shellman_pick::new_request_path(&std::env::temp_dir(), std::process::id(), 1);
    shellman_pick::write_json(&path, &req).map_err(|e| format!("The picker could not be asked: {e}"))?;
    let response = shellman_pick::response_path(&path);
    let _ = std::fs::remove_file(&response);
    let status = std::process::Command::new(exe).arg("--pick").arg(&path).status();
    let answer = shellman_pick::read_response(&response);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&response);
    match status {
        Err(e) => Err(format!("The file picker did not start: {e}")),
        Ok(_) => Ok(answer.filter(|r| r.ok).and_then(|r| r.paths.into_iter().next())),
    }
}

#[allow(dead_code)]
fn _keep_overrides_type(_: &BTreeMap<String, FaceChoice>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_keys_name_their_role() {
        assert_eq!(role_of("new:3:semibold"), "semibold");
        assert_eq!(role_of("seg:display"), "display");
    }
}
