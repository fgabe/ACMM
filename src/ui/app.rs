use crossbeam_channel::{Receiver, Sender};
use eframe::egui::{self, Align, Color32, Id, Layout, RichText, Sense, Stroke, Vec2};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

use super::theme::{self, ACCENT, ERR, OK};
use crate::core::config::{self, EmulatorTarget, ProfileMod, Profiles, Settings, DEFAULT_PROFILE};
use crate::core::index::GameIndex;
use crate::core::merger::{self, Conflict, ConflictKind, Event, Level, MergeJob, MergeSummary};
use crate::core::mods::{self, InstalledMod, ModMeta, PreparedInstall};

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Mods,
    Conflicts,
    Log,
    Settings,
}

/// Results coming back from worker threads.
enum Msg {
    Prepared { result: Result<PreparedInstall, String>, auto: bool },
    Installed(Result<String, String>),
    Index(Result<GameIndex, String>),
}

struct InstallDialog {
    prepared: PreparedInstall,
    choice: usize,
    meta: ModMeta,
}

enum Confirm {
    Remove(String),
    DeleteProfile(String),
    ClearOutput,
}

struct LogLine {
    level: Level,
    text: String,
}

pub struct App {
    settings: Settings,
    profiles: Profiles,
    library: Vec<InstalledMod>,
    selected: Option<String>,
    tab: Tab,
    filter: String,

    log: Vec<LogLine>,
    merge_rx: Option<Receiver<Event>>,
    progress: Option<(f32, String)>,
    last_summary: Option<MergeSummary>,
    dirty: bool,

    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    busy_installing: usize,
    queue: VecDeque<(PathBuf, bool)>,
    dialog: Option<InstallDialog>,
    confirm: Option<Confirm>,
    editing: Option<ModMeta>,
    new_profile_name: Option<String>,
    rename_profile: Option<(String, String)>,

    index: Option<GameIndex>,
    index_loading: bool,
    emulators: Vec<EmulatorTarget>,
    conflicts: Vec<Conflict>,
    /// id -> (assets it wins, assets it loses)
    conflict_stats: HashMap<String, (usize, usize)>,
    toast: Option<(String, Color32, f64)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let settings = Settings::load();
        theme::apply(&cc.egui_ctx, settings.dark_mode);
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut app = Self {
            settings,
            profiles: Profiles::load(),
            library: Vec::new(),
            selected: None,
            tab: Tab::Mods,
            filter: String::new(),
            log: Vec::new(),
            merge_rx: None,
            progress: None,
            last_summary: None,
            dirty: false,
            tx,
            rx,
            busy_installing: 0,
            queue: VecDeque::new(),
            dialog: None,
            confirm: None,
            editing: None,
            new_profile_name: None,
            rename_profile: None,
            index: None,
            index_loading: false,
            emulators: config::detect_emulators(),
            conflicts: Vec::new(),
            conflict_stats: HashMap::new(),
            toast: None,
        };
        if !app.profiles.profiles.contains_key(&app.settings.current_profile) {
            app.settings.current_profile = DEFAULT_PROFILE.into();
        }
        app.reload_library();
        app.selected = app.order().first().map(|p| p.id.clone());
        app.load_index(false);
        if app.settings.romfs.is_none() {
            app.tab = Tab::Settings;
        }
        app.info(format!("Data folder: {}", config::app_dir().display()));
        app
    }

    // ---------- state helpers ----------

    fn info(&mut self, text: impl Into<String>) {
        self.log.push(LogLine { level: Level::Info, text: text.into() });
    }

    fn error(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.toast = Some((text.clone(), ERR, 0.0));
        self.log.push(LogLine { level: Level::Error, text });
    }

    fn notify(&mut self, text: impl Into<String>) {
        let text = text.into();
        self.toast = Some((text.clone(), OK, 0.0));
        self.log.push(LogLine { level: Level::Success, text });
    }

    fn reload_library(&mut self) {
        self.library = mods::load_library();
        self.sync_profiles();
    }

    fn sync_profiles(&mut self) {
        let ids: Vec<String> = self.library.iter().map(|m| m.id.clone()).collect();
        self.profiles.sync(&ids, &self.settings.current_profile);
        self.save_profiles();
        self.recompute_conflicts();
    }

    fn save_profiles(&mut self) {
        if let Err(e) = self.profiles.save() {
            self.error(format!("Could not save profiles: {e:#}"));
        }
    }

    fn save_settings(&mut self) {
        if let Err(e) = self.settings.save() {
            self.error(format!("Could not save settings: {e:#}"));
        }
    }

    fn order(&self) -> &Vec<ProfileMod> {
        &self.profiles.profiles[&self.settings.current_profile]
    }

    fn order_mut(&mut self) -> &mut Vec<ProfileMod> {
        self.profiles.profiles.get_mut(&self.settings.current_profile).unwrap()
    }

    fn mod_by_id(&self, id: &str) -> Option<&InstalledMod> {
        self.library.iter().find(|m| m.id == id)
    }

    fn enabled_mods(&self) -> Vec<&InstalledMod> {
        self.order().iter().filter(|p| p.enabled).filter_map(|p| self.mod_by_id(&p.id)).collect()
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.save_profiles();
        self.recompute_conflicts();
    }

    fn recompute_conflicts(&mut self) {
        let enabled: Vec<&InstalledMod> = self.enabled_mods();
        let conflicts = merger::find_conflicts(&enabled);
        let mut stats: HashMap<String, (usize, usize)> = HashMap::new();
        for c in conflicts.iter().filter(|c| c.kind != ConflictKind::Rdb) {
            for (pos, &mi) in c.mods.iter().enumerate() {
                let s = stats.entry(enabled[mi].id.clone()).or_default();
                if pos == 0 { s.0 += 1 } else { s.1 += 1 }
            }
        }
        self.conflict_stats = stats;
        self.conflicts = conflicts;
    }

    fn load_index(&mut self, force: bool) {
        let Some(romfs) = self.settings.romfs.clone() else { return };
        if self.index_loading {
            return;
        }
        self.index_loading = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = GameIndex::load_or_build(&romfs, force, &mut |_| {}).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::Index(r));
        });
    }

    fn queue_install(&mut self, path: PathBuf, auto: bool) {
        self.queue.push_back((path, auto));
    }

    fn pump_queue(&mut self) {
        if self.dialog.is_some() || self.busy_installing > 0 {
            return;
        }
        if let Some((path, auto)) = self.queue.pop_front() {
            self.busy_installing += 1;
            let tx = self.tx.clone();
            std::thread::spawn(move || {
                let result = mods::prepare_install(&path).map_err(|e| format!("{e:#}"));
                let _ = tx.send(Msg::Prepared { result, auto });
            });
        }
    }

    fn commit(&mut self, dialog: InstallDialog) {
        self.busy_installing += 1;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let r = mods::commit_install(&dialog.prepared, dialog.choice, dialog.meta).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::Installed(r));
        });
    }

    fn handle_messages(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Prepared { result, auto } => {
                    self.busy_installing -= 1;
                    match result {
                        Ok(prepared) => {
                            let meta = prepared.meta.clone();
                            let dialog = InstallDialog { prepared, choice: 0, meta };
                            if auto && dialog.prepared.candidates.len() == 1 {
                                self.commit(dialog);
                            } else {
                                self.dialog = Some(dialog);
                            }
                        }
                        Err(e) => self.error(e),
                    }
                }
                Msg::Installed(r) => {
                    self.busy_installing -= 1;
                    match r {
                        Ok(id) => {
                            self.reload_library();
                            if let Some(pm) = self.order_mut().iter_mut().find(|p| p.id == id) {
                                pm.enabled = true;
                            }
                            let name = self.mod_by_id(&id).map(|m| m.meta.name.clone()).unwrap_or_default();
                            self.selected = Some(id);
                            self.changed();
                            self.notify(format!("Installed {name}"));
                        }
                        Err(e) => self.error(format!("Install failed: {e}")),
                    }
                }
                Msg::Index(r) => {
                    self.index_loading = false;
                    match r {
                        Ok(idx) => {
                            self.info(format!("Game dump indexed: {} RDB files, {} assets", idx.rdb_names.len(), idx.ktid_count()));
                            self.index = Some(idx);
                        }
                        Err(e) => self.error(format!("Could not read the game dump: {e}")),
                    }
                }
            }
        }

        if let Some(rx) = &self.merge_rx {
            let mut done = None;
            let mut lines = Vec::new();
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    Event::Log(level, text) => lines.push(LogLine { level, text }),
                    Event::Progress(f, s) => self.progress = Some((f, s)),
                    Event::Done(r) => done = Some(r),
                }
            }
            self.log.extend(lines);
            if let Some(r) = done {
                self.merge_rx = None;
                self.progress = None;
                match r {
                    Ok(s) => {
                        self.dirty = false;
                        let warn = if s.warnings > 0 { format!(" ({} warnings, see Log)", s.warnings) } else { String::new() };
                        self.toast = Some((format!("Mods applied: {} assets merged{warn}", s.assets), OK, 0.0));
                        self.last_summary = Some(s);
                    }
                    Err(e) => {
                        self.toast = Some((format!("Merge failed: {e}"), ERR, 0.0));
                        self.tab = Tab::Log;
                    }
                }
            }
        }
    }

    fn apply(&mut self) {
        let Some(romfs) = self.settings.romfs.clone() else {
            self.error("Set your game dump (romfs) folder in Settings first.");
            self.tab = Tab::Settings;
            return;
        };
        let Some(output) = self.settings.merged_output() else {
            self.error("Choose where to put the merged mod in Settings first.");
            self.tab = Tab::Settings;
            return;
        };
        let mods: Vec<InstalledMod> = self.enabled_mods().into_iter().cloned().collect();
        let (tx, rx) = crossbeam_channel::unbounded();
        self.merge_rx = Some(rx);
        self.progress = Some((0.0, "Reading game dump".into()));
        std::thread::spawn(move || {
            let log_tx = tx.clone();
            let index = GameIndex::load_or_build(&romfs, false, &mut |s| {
                let _ = log_tx.send(Event::Log(Level::Info, s));
            });
            match index {
                Ok(index) => merger::run(MergeJob { index, output, mods }, tx),
                Err(e) => {
                    let _ = tx.send(Event::Log(Level::Error, format!("{e:#}")));
                    let _ = tx.send(Event::Done(Err(format!("{e:#}"))));
                }
            }
        });
    }

    fn import_from(&mut self, dir: PathBuf) {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            self.error(format!("Can't read {}", dir.display()));
            return;
        };
        let mut n = 0;
        for e in rd.flatten() {
            let p = e.path();
            let is_mod = p.join("romfs").is_dir() || p.join("exefs").is_dir();
            if is_mod && !p.join(merger::MANIFEST_FILE).exists() {
                self.queue_install(p, true);
                n += 1;
            }
        }
        if n == 0 {
            self.error(format!("No mods found in {}", dir.display()));
        } else {
            self.info(format!("Importing {n} mod(s) from {}", dir.display()));
        }
    }

    // ---------- UI ----------

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("⚔ AoC Mod Manager").size(20.0).strong().color(theme::heading(ui)));
            ui.label(RichText::new("Hyrule Warriors: Age of Calamity").weak());

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let merging = self.merge_rx.is_some();
                let label = if merging { "⏳ Applying…" } else { "▶ Apply mods" };
                let btn = egui::Button::new(RichText::new(label).size(16.0).strong().color(Color32::WHITE))
                    .fill(if self.dirty { ACCENT } else { theme::ACCENT_DIM })
                    .min_size(Vec2::new(150.0, 34.0));
                if ui.add_enabled(!merging, btn).on_hover_text("Merge all enabled mods into one mod the game can load").clicked() {
                    self.apply();
                }
                if self.dirty {
                    ui.label(RichText::new("• unapplied changes").color(theme::warn(ui)));
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (tab, label) in [(Tab::Mods, "📦 Mods"), (Tab::Conflicts, "⚠ Conflicts"), (Tab::Log, "📜 Log"), (Tab::Settings, "⚙ Settings")] {
                let text = if tab == Tab::Conflicts && !self.conflicts.is_empty() {
                    format!("{label} ({})", self.conflicts.iter().filter(|c| c.kind != ConflictKind::Rdb).count())
                } else {
                    label.to_string()
                };
                ui.selectable_value(&mut self.tab, tab, RichText::new(text).size(15.0));
            }
            ui.separator();
            self.profile_picker(ui);
        });
        ui.add_space(4.0);
    }

    fn profile_picker(&mut self, ui: &mut egui::Ui) {
        ui.label("Profile:");
        let current = self.settings.current_profile.clone();
        let names: Vec<String> = self.profiles.profiles.keys().cloned().collect();
        egui::ComboBox::from_id_salt("profile").selected_text(&current).show_ui(ui, |ui| {
            for n in names {
                if ui.selectable_label(n == current, &n).clicked() && n != current {
                    self.settings.current_profile = n;
                    self.save_settings();
                    self.dirty = true;
                    self.recompute_conflicts();
                }
            }
        });
        ui.menu_button("…", |ui| {
            if ui.button("New profile").clicked() {
                self.new_profile_name = Some(String::new());
                ui.close();
            }
            if ui.button("Duplicate profile").clicked() {
                let name = unique_name(&self.profiles, &format!("{current} copy"));
                let list = self.order().clone();
                self.profiles.profiles.insert(name.clone(), list);
                self.settings.current_profile = name;
                self.save_settings();
                self.save_profiles();
                ui.close();
            }
            if ui.button("Rename profile").clicked() {
                self.rename_profile = Some((current.clone(), current.clone()));
                ui.close();
            }
            if ui.add_enabled(self.profiles.profiles.len() > 1, egui::Button::new("Delete profile")).clicked() {
                self.confirm = Some(Confirm::DeleteProfile(current.clone()));
                ui.close();
            }
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            if let Some((f, s)) = &self.progress {
                ui.add(egui::ProgressBar::new(*f).text(s.as_str()).desired_width(320.0).animate(true));
            } else if self.busy_installing > 0 || !self.queue.is_empty() {
                ui.spinner();
                ui.label(format!("Installing… ({} queued)", self.queue.len()));
            } else if self.index_loading {
                ui.spinner();
                ui.label("Indexing game dump…");
            } else if let Some(line) = self.log.last() {
                ui.label(RichText::new(&line.text).color(level_color(line.level, ui)).small());
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let enabled = self.order().iter().filter(|m| m.enabled).count();
                ui.label(RichText::new(format!("{} mods · {enabled} enabled", self.library.len())).weak());
                match &self.index {
                    Some(_) => ui.label(RichText::new("✔ dump ready").color(theme::ok(ui)).small()),
                    None => ui.label(RichText::new("✖ no game dump").color(theme::err(ui)).small()),
                };
            });
        });
        ui.add_space(3.0);
    }

    fn mods_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("➕ Install archive…").on_hover_text(".zip or .7z").clicked() {
                if let Some(files) = rfd::FileDialog::new()
                    .set_title("Install mod archive")
                    .add_filter("Mod archives", &["zip", "7z"])
                    .pick_files()
                {
                    for f in files {
                        self.queue_install(f, false);
                    }
                }
            }
            if ui.button("📁 Install folder…").clicked() {
                if let Some(dir) = rfd::FileDialog::new().set_title("Install mod folder").pick_folder() {
                    self.queue_install(dir, false);
                }
            }
            ui.menu_button("📥 Import from emulator", |ui| {
                ui.label(RichText::new("Copies mods already in an emulator's mod folder").weak());
                for t in self.emulators.clone() {
                    let exists = t.path.is_dir();
                    if ui.add_enabled(exists, egui::Button::new(format!("{}  ({})", t.name, t.path.display()))).clicked() {
                        self.import_from(t.path.clone());
                        ui.close();
                    }
                }
                if ui.button("Other folder…").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().set_title("Folder containing mod folders").pick_folder() {
                        self.import_from(dir);
                    }
                    ui.close();
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("🔍 Filter").desired_width(180.0));
            });
        });
        ui.add_space(2.0);
        ui.label(
            RichText::new("Drag ☰ to reorder. Mods higher in the list win when two mods change the same asset.")
                .weak()
                .small(),
        );
        ui.separator();

        if self.library.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("No mods installed yet").size(18.0));
                ui.label("Drop a .zip / .7z / folder onto this window, or use the buttons above.");
            });
            return;
        }

        let filter = self.filter.to_lowercase();
        let order = self.order().clone();
        let mut move_op: Option<(usize, usize)> = None;
        let mut toggles: Vec<(usize, bool)> = Vec::new();
        let mut select = None;
        let mut remove_req = None;
        let row_h = 30.0;

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (i, pm) in order.iter().enumerate() {
                let Some(m) = self.mod_by_id(&pm.id) else { continue };
                if !filter.is_empty() && !m.meta.name.to_lowercase().contains(&filter) {
                    continue;
                }
                let selected = self.selected.as_deref() == Some(&pm.id);
                let (rect, row_resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::click());
                let visuals = ui.visuals();
                let bg = if selected {
                    visuals.selection.bg_fill
                } else if row_resp.hovered() {
                    visuals.widgets.hovered.weak_bg_fill
                } else if i % 2 == 0 {
                    visuals.faint_bg_color
                } else {
                    Color32::TRANSPARENT
                };
                ui.painter().rect_filled(rect, 5.0, bg);
                if row_resp.clicked() {
                    select = Some(pm.id.clone());
                }

                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(Vec2::new(6.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
                let handle_id = Id::unique(("drag", &pm.id));
                child.dnd_drag_source(handle_id, i, |ui| {
                    ui.label(RichText::new("☰").size(16.0).weak());
                });
                let mut enabled = pm.enabled;
                if child.checkbox(&mut enabled, "").changed() {
                    toggles.push((i, enabled));
                }
                child.label(RichText::new(format!("{:>2}", i + 1)).monospace().weak());
                let name = RichText::new(&m.meta.name).size(15.0);
                child.label(if pm.enabled { name.strong() } else { name.weak() });
                if !m.meta.version.is_empty() {
                    child.label(RichText::new(format!("v{}", m.meta.version)).weak().small());
                }
                child.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(human_size(m.contents.total_bytes)).weak().small());
                    ui.label(RichText::new(format!("{} assets", m.contents.data.len())).small());
                    if pm.enabled {
                        if let Some(&(wins, loses)) = self.conflict_stats.get(&pm.id) {
                            if loses > 0 {
                                ui.label(RichText::new(format!("⬇ {loses} overridden")).color(theme::warn(ui)).small())
                                    .on_hover_text("Some of this mod's files are replaced by a mod higher in the list");
                            }
                            if wins > 0 {
                                ui.label(RichText::new(format!("⬆ {wins} wins")).color(theme::ok(ui)).small())
                                    .on_hover_text("This mod overrides files from mods lower in the list");
                            }
                        }
                    }
                    if let Some(idx) = &self.index {
                        let unknown = m.contents.data.keys().filter(|k| !idx.contains(**k)).count();
                        if unknown > 0 {
                            ui.label(RichText::new(format!("? {unknown} unknown")).color(theme::err(ui)).small())
                                .on_hover_text("Assets not found in your game dump. They will be skipped. (DLC not dumped, or made for another game version?)");
                        }
                    }
                    if !m.contents.warnings.is_empty() {
                        ui.label(RichText::new("⚠").color(theme::warn(ui))).on_hover_text(m.contents.warnings.join("\n"));
                    }
                });

                // Drop target: the whole row.
                if let (Some(pointer), Some(_)) = (ui.input(|i| i.pointer.interact_pos()), row_resp.dnd_hover_payload::<usize>()) {
                    let y = if pointer.y < rect.center().y { rect.top() } else { rect.bottom() };
                    ui.painter().hline(rect.x_range(), y, Stroke::new(2.5, ACCENT));
                    if let Some(from) = row_resp.dnd_release_payload::<usize>() {
                        let to = if pointer.y < rect.center().y { i } else { i + 1 };
                        move_op = Some((*from, to));
                    }
                }
                row_resp.context_menu(|ui| {
                    if ui.button("⏫ Move to top").clicked() {
                        move_op = Some((i, 0));
                        ui.close();
                    }
                    if ui.button("⏬ Move to bottom").clicked() {
                        move_op = Some((i, order.len()));
                        ui.close();
                    }
                    if ui.button("📂 Open folder").clicked() {
                        let _ = opener::open(&m.dir);
                        ui.close();
                    }
                    if ui.button("🗑 Uninstall").clicked() {
                        remove_req = Some(pm.id.clone());
                        ui.close();
                    }
                });
            }
        });

        if let Some(id) = remove_req {
            self.confirm = Some(Confirm::Remove(id));
        }
        if let Some(id) = select {
            if self.selected.as_ref() != Some(&id) {
                self.editing = None;
            }
            self.selected = Some(id);
        }
        let mut changed = false;
        for (i, en) in toggles {
            self.order_mut()[i].enabled = en;
            changed = true;
        }
        if let Some((from, to)) = move_op {
            let list = self.order_mut();
            if from < list.len() {
                let item = list.remove(from);
                let to = if to > from { to - 1 } else { to }.min(list.len());
                list.insert(to, item);
                changed = true;
            }
        }
        if changed {
            self.changed();
        }
    }

    fn details_panel(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.selected.clone() else {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| ui.label(RichText::new("Select a mod to see its details").weak()));
            return;
        };
        let Some(m) = self.mod_by_id(&id).cloned() else {
            self.selected = None;
            return;
        };
        let pos = self.order().iter().position(|p| p.id == id).unwrap_or(0);
        let len = self.order().len();

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if let Some(preview) = m.preview_path() {
                let uri = format!("file://{}", preview.display());
                ui.add(egui::Image::new(uri).max_width(ui.available_width()).max_height(220.0).corner_radius(8));
                ui.add_space(4.0);
            }

            if let Some(edit) = &mut self.editing {
                egui::Grid::new("edit").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut edit.name);
                    ui.end_row();
                    ui.label("Version");
                    ui.text_edit_singleline(&mut edit.version);
                    ui.end_row();
                    ui.label("Author");
                    ui.text_edit_singleline(&mut edit.author);
                    ui.end_row();
                    ui.label("Link");
                    ui.text_edit_singleline(&mut edit.url);
                    ui.end_row();
                });
                ui.label("Description");
                ui.add(egui::TextEdit::multiline(&mut edit.description).desired_rows(6).desired_width(f32::INFINITY));
                let mut save = None;
                ui.horizontal(|ui| {
                    if ui.button("💾 Save").clicked() {
                        save = Some(true);
                    } else if ui.button("Cancel").clicked() {
                        save = Some(false);
                    }
                });
                match save {
                    Some(true) => {
                        let meta = self.editing.take().unwrap();
                        if let Some(lm) = self.library.iter_mut().find(|x| x.id == id) {
                            lm.meta = meta;
                            if let Err(e) = lm.save_meta() {
                                self.toast = Some((format!("Save failed: {e:#}"), ERR, 0.0));
                            }
                        }
                    }
                    Some(false) => self.editing = None,
                    None => {}
                }
                return;
            }

            ui.label(RichText::new(&m.meta.name).size(20.0).strong());
            ui.horizontal_wrapped(|ui| {
                if !m.meta.version.is_empty() {
                    ui.label(format!("v{}", m.meta.version));
                }
                if !m.meta.author.is_empty() {
                    ui.label(RichText::new(format!("by {}", m.meta.author)).italics());
                }
                if !m.meta.url.is_empty() {
                    ui.hyperlink_to("🔗 page", &m.meta.url);
                }
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("✏ Edit info").clicked() {
                    self.editing = Some(m.meta.clone());
                }
                if ui.button("🖼 Set image…").clicked() {
                    if let Some(img) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "webp"]).pick_file() {
                        self.set_preview(&id, img, ui.ctx());
                    }
                }
                if ui.button("📂 Open folder").clicked() {
                    let _ = opener::open(&m.dir);
                }
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(pos > 0, egui::Button::new("⏫")).on_hover_text("Move to top").clicked() {
                    self.move_mod(pos, 0);
                }
                if ui.add_enabled(pos > 0, egui::Button::new("⬆")).on_hover_text("Move up").clicked() {
                    self.move_mod(pos, pos - 1);
                }
                if ui.add_enabled(pos + 1 < len, egui::Button::new("⬇")).on_hover_text("Move down").clicked() {
                    self.move_mod(pos, pos + 1);
                }
                if ui.add_enabled(pos + 1 < len, egui::Button::new("⏬")).on_hover_text("Move to bottom").clicked() {
                    self.move_mod(pos, len - 1);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(RichText::new("🗑 Uninstall").color(theme::err(ui))).clicked() {
                        self.confirm = Some(Confirm::Remove(id.clone()));
                    }
                });
            });
            ui.separator();

            if !m.meta.description.is_empty() {
                ui.label(&m.meta.description);
                ui.separator();
            }

            ui.label(RichText::new("Contents").strong().color(theme::heading(ui)));
            egui::Grid::new("contents").num_columns(2).show(ui, |ui| {
                ui.label("Replaced assets");
                ui.label(m.contents.data.len().to_string());
                ui.end_row();
                ui.label("RDB files");
                ui.label(if m.contents.rdbs.is_empty() { "—".into() } else { m.contents.rdbs.keys().cloned().collect::<Vec<_>>().join(", ") });
                ui.end_row();
                ui.label("Other files");
                ui.label(m.contents.files.len().to_string());
                ui.end_row();
                ui.label("Size");
                ui.label(human_size(m.contents.total_bytes));
                ui.end_row();
            });

            if let Some(idx) = &self.index {
                let mut per_rdb: std::collections::BTreeMap<String, usize> = Default::default();
                let mut unknown = Vec::new();
                for k in m.contents.data.keys() {
                    let mut any = false;
                    for r in idx.rdbs_for(*k) {
                        *per_rdb.entry(r.to_string()).or_default() += 1;
                        any = true;
                    }
                    if !any {
                        unknown.push(k.to_string());
                    }
                }
                if !per_rdb.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new("Patches").strong().color(theme::heading(ui)));
                    for (r, n) in per_rdb {
                        ui.label(format!("• {r}: {n} asset(s)"));
                    }
                }
                if !unknown.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(format!("Not in your dump ({}):", unknown.len())).color(theme::err(ui)));
                    ui.label(RichText::new(unknown.iter().take(30).cloned().collect::<Vec<_>>().join(", ")).monospace().small());
                }
            }

            if !m.contents.files.is_empty() {
                ui.add_space(4.0);
                egui::CollapsingHeader::new(format!("Files ({})", m.contents.files.len())).show(ui, |ui| {
                    for f in m.contents.files.keys().take(300) {
                        ui.label(RichText::new(f).monospace().small());
                    }
                });
            }
            if !m.meta.source.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(format!("Installed from {}", m.meta.source)).weak().small());
            }
        });
    }

    fn set_preview(&mut self, id: &str, img: PathBuf, ctx: &egui::Context) {
        let Some(m) = self.library.iter_mut().find(|m| m.id == id) else { return };
        if let Some(old) = m.preview_path() {
            ctx.forget_image(&format!("file://{}", old.display()));
            let _ = std::fs::remove_file(old);
        }
        let ext = img.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let name = format!("preview.{ext}");
        match std::fs::copy(&img, m.dir.join(&name)) {
            Ok(_) => {
                m.meta.preview = Some(name);
                let _ = m.save_meta();
                ctx.forget_image(&format!("file://{}", m.dir.join(m.meta.preview.as_ref().unwrap()).display()));
            }
            Err(e) => self.toast = Some((format!("Could not copy image: {e}"), ERR, 0.0)),
        }
    }

    fn move_mod(&mut self, from: usize, to: usize) {
        let list = self.order_mut();
        let item = list.remove(from);
        list.insert(to.min(list.len()), item);
        self.changed();
    }

    fn conflicts_tab(&mut self, ui: &mut egui::Ui) {
        let enabled: Vec<InstalledMod> = self.enabled_mods().into_iter().cloned().collect();
        ui.label(RichText::new("Overlaps between enabled mods").size(17.0).strong());
        ui.label(
            RichText::new(
                "For replaced assets and plain files, the mod highest in the list wins. \
                 RDB files shipped by several mods are not a problem: they are rebuilt from your dump and merged.",
            )
            .weak(),
        );
        ui.separator();
        if self.conflicts.is_empty() {
            ui.label(RichText::new("✔ No conflicts").color(theme::ok(ui)).size(16.0));
            return;
        }
        let rows: Vec<&Conflict> = self.conflicts.iter().collect();
        egui_extras::TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .column(egui_extras::Column::exact(70.0))
            .column(egui_extras::Column::initial(260.0).at_least(120.0))
            .column(egui_extras::Column::initial(200.0).at_least(100.0))
            .column(egui_extras::Column::remainder())
            .header(22.0, |mut h| {
                for t in ["Type", "Item", "Winner", "Overridden"] {
                    h.col(|ui| {
                        ui.strong(t);
                    });
                }
            })
            .body(|body| {
                body.rows(22.0, rows.len(), |mut row| {
                    let c = rows[row.index()];
                    let (kind, rdb) = match c.kind {
                        ConflictKind::Asset => ("Asset", false),
                        ConflictKind::File => ("File", false),
                        ConflictKind::Rdb => ("RDB", true),
                    };
                    row.col(|ui| {
                        ui.label(RichText::new(kind).color(if rdb { theme::ok(ui) } else { theme::warn(ui) }));
                    });
                    row.col(|ui| {
                        ui.label(RichText::new(&c.key).monospace());
                    });
                    row.col(|ui| {
                        let w = &enabled[c.mods[0]].meta.name;
                        ui.label(if c.kind == ConflictKind::Rdb { "merged".to_string() } else { w.clone() });
                    });
                    row.col(|ui| {
                        let rest: Vec<&str> = c.mods[1..].iter().map(|&i| enabled[i].meta.name.as_str()).collect();
                        ui.label(RichText::new(rest.join(", ")).weak());
                    });
                });
            });
    }

    fn log_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("Clear").clicked() {
                self.log.clear();
            }
            if ui.button("Copy to clipboard").clicked() {
                let text = self.log.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n");
                ui.ctx().copy_text(text);
            }
            if let Some(s) = &self.last_summary {
                if ui.button("📂 Open merged mod").clicked() {
                    let _ = opener::open(&s.output);
                }
            }
        });
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            for l in &self.log {
                let prefix = match l.level {
                    Level::Info => "  ",
                    Level::Warn => "⚠ ",
                    Level::Error => "✖ ",
                    Level::Success => "✔ ",
                };
                ui.label(RichText::new(format!("{prefix}{}", l.text)).monospace().color(level_color(l.level, ui)));
            }
        });
    }

    fn settings_tab(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(820.0);
            if self.settings.romfs.is_none() {
                egui::Frame::new().fill(theme::ACCENT_DIM).corner_radius(8).inner_margin(10).show(ui, |ui| {
                    ui.label(RichText::new("Welcome! Two things to set up:").strong().color(Color32::WHITE));
                    ui.label(RichText::new("1. Your own dump of the game's RomFS (base game + latest update). In Citron/Eden/yuzu: right-click the game → Dump RomFS. In Ryujinx: right-click → Extract Data → RomFS.").color(Color32::WHITE));
                    ui.label(RichText::new("2. Where the merged mod should go (usually your emulator's mod folder).").color(Color32::WHITE));
                });
                ui.add_space(8.0);
            }

            section(ui, "Game dump (romfs)");
            ui.label(RichText::new("The folder containing asset/CharacterEditor.rdb. Used as the clean base every time mods are merged.").weak());
            let mut pick = false;
            ui.horizontal(|ui| {
                let text = self.settings.romfs.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "not set".into());
                ui.label(RichText::new(text).monospace());
                pick = ui.button("Browse…").clicked();
            });
            let citron_like: Vec<PathBuf> = dump_guesses();
            if !citron_like.is_empty() && self.settings.romfs.is_none() {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Found:");
                    for g in citron_like {
                        if ui.button(g.display().to_string()).clicked() {
                            self.set_romfs(g);
                        }
                    }
                });
            }
            if pick {
                if let Some(dir) = rfd::FileDialog::new().set_title("Choose the Age of Calamity romfs folder").pick_folder() {
                    match config::resolve_romfs(&dir) {
                        Some(r) => self.set_romfs(r),
                        None => self.error("That folder doesn't contain asset/CharacterEditor.rdb. Pick the dumped romfs folder."),
                    }
                }
            }
            ui.horizontal(|ui| {
                match (&self.index, self.index_loading) {
                    (_, true) => {
                        ui.spinner();
                        ui.label("Indexing…");
                    }
                    (Some(i), _) => {
                        ui.label(RichText::new(format!("✔ {} RDB files, {} assets", i.rdb_names.len(), i.ktid_count())).color(theme::ok(ui)));
                    }
                    (None, _) => {
                        ui.label(RichText::new("✖ not loaded").color(theme::err(ui)));
                    }
                }
                if ui.button("Re-index").on_hover_text("Do this after updating the game and re-dumping").clicked() {
                    self.index = None;
                    self.load_index(true);
                }
            });

            section(ui, "Output");
            ui.label(RichText::new("Where the merged mod is written. Pick your emulator below, or a custom folder.").weak());
            ui.horizontal_wrapped(|ui| {
                for t in self.emulators.clone() {
                    let active = self.settings.output_dir.as_ref() == Some(&t.path);
                    if ui.selectable_label(active, format!("🎮 {}", t.name)).on_hover_text(t.path.display().to_string()).clicked() {
                        self.settings.output_dir = Some(t.path.clone());
                        self.settings.output_subfolder = t.subfolder;
                        self.save_settings();
                    }
                }
                if ui.button("📁 Custom folder…").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.settings.output_dir = Some(dir);
                        self.save_settings();
                    }
                }
                if ui.button("💾 Switch SD card…").on_hover_text("Atmosphere: writes into atmosphere/contents/01002B00111A2000 on the SD card").clicked() {
                    if let Some(sd) = rfd::FileDialog::new().set_title("Choose the root of your SD card").pick_folder() {
                        self.settings.output_dir = Some(sd.join("atmosphere").join("contents").join(config::TITLE_ID));
                        self.settings.output_subfolder = false;
                        self.save_settings();
                    }
                }
            });
            let mut changed = false;
            ui.horizontal(|ui| {
                changed |= ui.checkbox(&mut self.settings.output_subfolder, "Put it in its own subfolder named").changed();
                ui.add_enabled_ui(self.settings.output_subfolder, |ui| {
                    changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.merged_name).desired_width(240.0)).changed();
                });
            });
            ui.label(RichText::new("Emulators need the subfolder; Atmosphere on a real Switch does not.").weak().small());
            if changed {
                if self.settings.merged_name.trim().is_empty() {
                    self.settings.merged_name = Settings::default().merged_name;
                }
                self.save_settings();
            }
            ui.horizontal(|ui| {
                ui.label("Merged mod goes to:");
                match self.settings.merged_output() {
                    Some(p) => {
                        ui.label(RichText::new(p.display().to_string()).monospace().color(theme::heading(ui)));
                        if p.is_dir() && ui.small_button("Open").clicked() {
                            let _ = opener::open(&p);
                        }
                    }
                    None => {
                        ui.label(RichText::new("not set").color(theme::err(ui)));
                    }
                }
            });
            if let Some(p) = self.settings.merged_output() {
                if p.join(merger::MANIFEST_FILE).exists() && ui.button("Remove merged mod from output").clicked() {
                    self.confirm = Some(Confirm::ClearOutput);
                }
            }

            section(ui, "Appearance");
            ui.horizontal(|ui| {
                let mut dark = self.settings.dark_mode;
                ui.selectable_value(&mut dark, true, "🌙 Dark");
                ui.selectable_value(&mut dark, false, "☀ Light");
                if dark != self.settings.dark_mode {
                    self.settings.dark_mode = dark;
                    theme::apply(ui.ctx(), dark);
                    self.save_settings();
                }
            });

            section(ui, "Storage");
            ui.horizontal(|ui| {
                ui.label("Installed mods and settings live in");
                ui.label(RichText::new(config::app_dir().display().to_string()).monospace());
                if ui.small_button("Open").clicked() {
                    let _ = std::fs::create_dir_all(config::app_dir());
                    let _ = opener::open(config::app_dir());
                }
            });
            ui.label(RichText::new("Put an empty portable.txt next to the program to keep everything in an aocmm-data folder beside it instead.").weak().small());

            section(ui, "About");
            ui.label(format!("AoC Mod Manager {}", env!("CARGO_PKG_VERSION")));
            ui.horizontal_wrapped(|ui| {
                ui.label("RDB format and merging approach based on");
                ui.hyperlink_to("SolidLink95's AoC merger", "https://github.com/SolidLink95/rdb_tool");
                ui.label("and");
                ui.hyperlink_to("Raytwo's rdb_tool", "https://github.com/Raytwo/rdb_tool");
                ui.label(". UI inspired by TKMM/UKMM.");
            });
        });
    }

    fn set_romfs(&mut self, romfs: PathBuf) {
        self.settings.romfs = Some(romfs);
        self.save_settings();
        self.index = None;
        self.load_index(false);
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        // Install dialog
        if let Some(d) = &mut self.dialog {
            let mut action = None;
            egui::Modal::new(Id::unique("install")).show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label(RichText::new("Install mod").size(18.0).strong());
                ui.label(RichText::new(d.prepared.source.display().to_string()).weak().small());
                ui.separator();
                if let Some(p) = &d.prepared.preview {
                    ui.add(egui::Image::new(format!("file://{}", p.display())).max_height(160.0).max_width(500.0).corner_radius(6));
                }
                if d.prepared.candidates.len() > 1 {
                    ui.label(RichText::new("This download contains several options. Pick one:").strong());
                    egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                        for (i, c) in d.prepared.candidates.iter().enumerate() {
                            if ui.radio(d.choice == i, &c.label).clicked() {
                                d.choice = i;
                                let suffix = c.label.rsplit('/').next().unwrap_or(&c.label);
                                let base = d.prepared.meta.name.clone();
                                d.meta.name = if suffix == "." || suffix.eq_ignore_ascii_case(&base) { base } else { format!("{base} ({suffix})") };
                            }
                        }
                    });
                    ui.separator();
                }
                egui::Grid::new("meta").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                    ui.label("Name");
                    ui.add(egui::TextEdit::singleline(&mut d.meta.name).desired_width(380.0));
                    ui.end_row();
                    ui.label("Version");
                    ui.text_edit_singleline(&mut d.meta.version);
                    ui.end_row();
                    ui.label("Author");
                    ui.text_edit_singleline(&mut d.meta.author);
                    ui.end_row();
                    ui.label("Link");
                    ui.add(egui::TextEdit::singleline(&mut d.meta.url).hint_text("https://gamebanana.com/mods/…"));
                    ui.end_row();
                });
                ui.label("Description");
                ui.add(egui::TextEdit::multiline(&mut d.meta.description).desired_rows(3).desired_width(f32::INFINITY));
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Install").strong().color(Color32::WHITE)).fill(ACCENT)).clicked() {
                        action = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        action = Some(false);
                    }
                });
            });
            match action {
                Some(true) => {
                    let d = self.dialog.take().unwrap();
                    self.commit(d);
                }
                Some(false) => self.dialog = None,
                None => {}
            }
        }

        // Confirmations
        if let Some(c) = &self.confirm {
            let (title, body) = match c {
                Confirm::Remove(id) => (
                    "Uninstall mod?",
                    format!("\"{}\" will be deleted from the library.", self.mod_by_id(id).map(|m| m.meta.name.as_str()).unwrap_or("?")),
                ),
                Confirm::DeleteProfile(p) => ("Delete profile?", format!("Profile \"{p}\" will be deleted. Mods stay installed.")),
                Confirm::ClearOutput => ("Remove merged mod?", "Files written by the last merge will be deleted from the output folder.".into()),
            };
            let mut answer = None;
            egui::Modal::new(Id::unique("confirm")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(RichText::new(title).size(17.0).strong());
                ui.label(body);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Yes").color(Color32::WHITE)).fill(ERR)).clicked() {
                        answer = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(false);
                    }
                });
            });
            if let Some(yes) = answer {
                let c = self.confirm.take().unwrap();
                if yes {
                    self.run_confirmed(c);
                }
            }
        }

        // Profile name prompts
        if let Some(name) = &mut self.new_profile_name {
            let mut done = None;
            egui::Modal::new(Id::unique("newprofile")).show(ctx, |ui| {
                ui.label(RichText::new("New profile").strong());
                let r = ui.text_edit_singleline(name);
                r.request_focus();
                ui.horizontal(|ui| {
                    if ui.button("Create").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                        done = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(false);
                    }
                });
            });
            if let Some(ok) = done {
                let name = self.new_profile_name.take().unwrap();
                if ok && !name.trim().is_empty() {
                    let name = unique_name(&self.profiles, name.trim());
                    let list = self.order().iter().map(|p| ProfileMod { id: p.id.clone(), enabled: false }).collect();
                    self.profiles.profiles.insert(name.clone(), list);
                    self.settings.current_profile = name;
                    self.save_settings();
                    self.changed();
                }
            }
        }
        if let Some((old, new)) = &mut self.rename_profile {
            let mut done = None;
            let old = old.clone();
            egui::Modal::new(Id::unique("renameprofile")).show(ctx, |ui| {
                ui.label(RichText::new(format!("Rename \"{old}\"")).strong());
                ui.text_edit_singleline(new);
                ui.horizontal(|ui| {
                    if ui.button("Rename").clicked() {
                        done = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(false);
                    }
                });
            });
            if let Some(ok) = done {
                let (old, new) = self.rename_profile.take().unwrap();
                let new = new.trim().to_string();
                if ok && !new.is_empty() && new != old && !self.profiles.profiles.contains_key(&new) {
                    if let Some(list) = self.profiles.profiles.remove(&old) {
                        self.profiles.profiles.insert(new.clone(), list);
                        self.settings.current_profile = new;
                        self.save_settings();
                        self.save_profiles();
                    }
                }
            }
        }
    }

    fn run_confirmed(&mut self, c: Confirm) {
        match c {
            Confirm::Remove(id) => {
                if let Some(m) = self.mod_by_id(&id).cloned() {
                    match mods::remove_mod(&m) {
                        Ok(()) => {
                            if self.selected.as_deref() == Some(&id) {
                                self.selected = None;
                            }
                            self.reload_library();
                            self.dirty = true;
                            self.notify(format!("Uninstalled {}", m.meta.name));
                        }
                        Err(e) => self.error(format!("{e:#}")),
                    }
                }
            }
            Confirm::DeleteProfile(p) => {
                self.profiles.profiles.remove(&p);
                self.settings.current_profile = self.profiles.profiles.keys().next().cloned().unwrap_or(DEFAULT_PROFILE.into());
                self.profiles.profiles.entry(self.settings.current_profile.clone()).or_default();
                self.save_settings();
                self.sync_profiles();
            }
            Confirm::ClearOutput => {
                if let Some(out) = self.settings.merged_output() {
                    match merger::clear_output(&out) {
                        Ok(n) => {
                            self.dirty = true;
                            self.notify(format!("Removed merged mod ({} files)", n.unwrap_or(0)));
                        }
                        Err(e) => self.error(format!("{e:#}")),
                    }
                }
            }
        }
    }

    fn toast(&mut self, ctx: &egui::Context) {
        let Some((text, color, start)) = &mut self.toast else { return };
        let now = ctx.input(|i| i.time);
        if *start == 0.0 {
            *start = now;
        }
        if now - *start > 5.0 {
            self.toast = None;
            return;
        }
        egui::Area::new(Id::unique("toast"))
            .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -48.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).stroke(Stroke::new(1.5, *color)).show(ui, |ui| {
                    ui.set_max_width(560.0);
                    ui.label(RichText::new(text.as_str()).color(*color));
                });
            });
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_messages();
        self.pump_queue();

        // Drag-and-drop install.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        for p in dropped {
            self.queue_install(p, false);
            self.tab = Tab::Mods;
        }

        egui::Panel::top("top").show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        if self.tab == Tab::Mods {
            egui::Panel::right("details").resizable(true).default_size(340.0).size_range(260.0..=600.0).show(ui, |ui| {
                ui.add_space(6.0);
                self.details_panel(ui);
            });
        }
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Mods => self.mods_tab(ui),
            Tab::Conflicts => self.conflicts_tab(ui),
            Tab::Log => self.log_tab(ui),
            Tab::Settings => self.settings_tab(ui),
        });

        // Highlight the window while files are dragged over it.
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let rect = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("drop")));
            painter.rect_filled(rect, 0.0, Color32::from_black_alpha(160));
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Drop to install", egui::FontId::proportional(28.0), Color32::WHITE);
        }

        self.dialogs(&ctx);
        self.toast(&ctx);

        if self.merge_rx.is_some() || self.busy_installing > 0 || self.index_loading || !self.queue.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(title).size(16.0).strong().color(theme::heading(ui)));
    ui.add_space(2.0);
}

fn level_color(level: Level, ui: &egui::Ui) -> Color32 {
    match level {
        Level::Info => ui.visuals().text_color(),
        Level::Warn => theme::warn(ui),
        Level::Error => theme::err(ui),
        Level::Success => theme::ok(ui),
    }
}

fn human_size(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{b} B")
    }
}

fn unique_name(p: &Profiles, base: &str) -> String {
    if !p.profiles.contains_key(base) {
        return base.to_string();
    }
    (2..).map(|i| format!("{base} {i}")).find(|n| !p.profiles.contains_key(n)).unwrap()
}

/// Dumped romfs folders in the usual emulator locations.
fn dump_guesses() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Some(data) = dirs::data_dir() else { return out };
    for emu in ["citron", "eden", "yuzu", "suyu", "sudachi", "torzu"] {
        let p = data.join(emu).join("dump").join(config::TITLE_ID).join("romfs");
        if config::resolve_romfs(&p).is_some() {
            out.push(p);
        }
    }
    out
}
