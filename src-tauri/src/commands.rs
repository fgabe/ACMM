//! Tauri commands: the bridge between the web UI and `acmm-core`.
//!
//! The UI never holds authoritative state. It calls `get_state` and re-fetches
//! whenever the backend emits `state-changed`.

use acmm_core::config::{self, ProfileMod, Profiles, Settings, DEFAULT_PROFILE};
use acmm_core::index::GameIndex;
use acmm_core::merger::{self, ConflictKind, Event, Level, MergeJob};
use acmm_core::gamebanana as gb;
use acmm_core::mods::{self, GbLink, InstallTarget, InstalledMod, ModMeta, PreparedInstall};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use tauri::{AppHandle, Emitter, Manager, State};

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Clone, Serialize)]
pub struct LogLine {
    level: &'static str,
    text: String,
}

fn level_name(l: Level) -> &'static str {
    match l {
        Level::Info => "info",
        Level::Warn => "warn",
        Level::Error => "error",
        Level::Success => "success",
    }
}

#[derive(Default)]
struct Inner {
    settings: Settings,
    profiles: Profiles,
    library: Vec<InstalledMod>,
    index: Option<GameIndex>,
    index_loading: bool,
    index_error: Option<String>,
    prepared: HashMap<u64, Pending>,
    /// Installed mod id -> newer GameBanana modification time.
    gb_updates: HashMap<String, i64>,
    next_token: u64,
    merging: bool,
    log: Vec<LogLine>,
    new_version: Option<acmm_core::update::NewVersion>,
    /// Unreadable files the user hasn't been told about yet.
    problems: Vec<String>,
}

pub struct AppState(Mutex<Inner>);

impl AppState {
    pub fn load() -> Self {
        let mut inner = Inner { settings: Settings::load(), profiles: Profiles::load(), ..Default::default() };
        if !inner.profiles.profiles.contains_key(&inner.settings.current_profile) {
            inner.settings.current_profile = inner.profiles.profiles.keys().next().cloned().unwrap_or(DEFAULT_PROFILE.into());
        }
        inner.reload_library();
        Self(Mutex::new(inner))
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl Inner {
    fn reload_library(&mut self) {
        self.library = mods::load_library();
        let ids: Vec<String> = self.library.iter().map(|m| m.id.clone()).collect();
        self.profiles.sync(&ids, &self.settings.current_profile);
        let _ = self.profiles.save();
        for p in config::take_problems() {
            self.push_log(Level::Warn, p.clone());
            self.problems.push(p);
        }
    }

    fn order(&self) -> &Vec<ProfileMod> {
        &self.profiles.profiles[&self.settings.current_profile]
    }

    fn order_mut(&mut self) -> &mut Vec<ProfileMod> {
        self.profiles.profiles.entry(self.settings.current_profile.clone()).or_default()
    }

    fn mod_by_id(&self, id: &str) -> Option<&InstalledMod> {
        self.library.iter().find(|m| m.id == id)
    }

    fn enabled_mods(&self) -> Vec<&InstalledMod> {
        self.order().iter().filter(|p| p.enabled).filter_map(|p| self.mod_by_id(&p.id)).collect()
    }

    fn push_log(&mut self, level: Level, text: impl Into<String>) -> LogLine {
        let line = LogLine { level: level_name(level), text: text.into() };
        crate::report::append(line.level, &line.text);
        self.log.push(line.clone());
        if self.log.len() > 5000 {
            self.log.drain(..1000);
        }
        line
    }

    fn save(&self) -> CmdResult<()> {
        self.profiles.save().map_err(err)?;
        self.settings.save().map_err(err)
    }
}

fn changed(app: &AppHandle) {
    let _ = app.emit("state-changed", ());
}

fn log(app: &AppHandle, level: Level, text: impl Into<String>) {
    let line = app.state::<AppState>().lock().push_log(level, text);
    let _ = app.emit("log", line);
}

// ---------- state snapshot ----------

#[derive(Serialize)]
pub struct ModRow {
    id: String,
    name: String,
    version: String,
    author: String,
    category: String,
    description: String,
    url: String,
    source: String,
    enabled: bool,
    /// When the preview image last changed (ms), so the UI knows to reload it. None without one.
    preview_at: Option<u64>,
    assets: usize,
    /// Game tables Apply patches for this mod: the ones it ships and the ones its assets are in.
    rdbs: Vec<String>,
    files: usize,
    size: u64,
    warnings: Vec<String>,
    unknown: usize,
    wins: usize,
    loses: usize,
    options: Vec<String>,
    active_option: usize,
    /// The options are parts used together; `parts_on` says which are on.
    parts: bool,
    parts_on: Vec<bool>,
    gb_id: Option<u64>,
    update: bool,
    /// DLC packs whose assets this mod replaces.
    dlc: Vec<u8>,
}

#[derive(Serialize)]
pub struct IndexStatus {
    ready: bool,
    loading: bool,
    rdbs: usize,
    assets: usize,
    error: Option<String>,
}

#[derive(Serialize)]
pub struct Snapshot {
    settings: Settings,
    merged_output: Option<PathBuf>,
    /// The merge there isn't what the current profile would give (or the output folder changed).
    output_stale: bool,
    output_has_merge: bool,
    profiles: Vec<String>,
    mods: Vec<ModRow>,
    pending: usize,
    merging: bool,
    index: IndexStatus,
    recomp: Option<acmm_core::recomp::RebuildStatus>,
    app_dir: PathBuf,
    version: &'static str,
    /// A newer ACMM release, once the check at start has found one.
    new_version: Option<acmm_core::update::NewVersion>,
}

#[tauri::command]
pub fn get_state(state: State<'_, AppState>) -> Snapshot {
    let s = state.lock();
    let enabled = s.enabled_mods();
    let mut stats: HashMap<&str, (usize, usize)> = HashMap::new();
    for c in merger::find_conflicts(&enabled).iter().filter(|c| matches!(c.kind, ConflictKind::Asset | ConflictKind::File)) {
        for (pos, &mi) in c.mods.iter().enumerate() {
            let e = stats.entry(enabled[mi].id.as_str()).or_default();
            if pos == 0 { e.0 += 1 } else { e.1 += 1 }
        }
    }
    let mods = s
        .order()
        .iter()
        .filter_map(|pm| s.mod_by_id(&pm.id).map(|m| (pm, m)))
        .map(|(pm, m)| {
            let (wins, loses) = stats.get(m.id.as_str()).copied().unwrap_or_default();
            ModRow {
                id: m.id.clone(),
                name: m.meta.name.clone(),
                version: m.meta.version.clone(),
                author: m.meta.author.clone(),
                category: m.meta.category.clone(),
                description: m.meta.description.clone(),
                url: m.meta.url.clone(),
                source: m.meta.source.clone(),
                enabled: pm.enabled,
                preview_at: m
                    .preview_path()
                    .and_then(|p| p.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64),
                assets: m.contents.data.len(),
                rdbs: m
                    .contents
                    .rdbs
                    .keys()
                    .cloned()
                    .chain(s.index.iter().flat_map(|i| m.contents.data.keys().flat_map(|k| i.rdbs_for(*k)).map(|r| r.to_string())))
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect(),
                files: m.contents.files.len(),
                size: m.contents.total_bytes,
                warnings: m.contents.warnings.clone(),
                unknown: s.index.as_ref().map_or(0, |i| m.contents.data.keys().filter(|k| !i.contains(**k)).count()),
                wins,
                loses,
                options: m.meta.options.iter().map(|o| o.label.clone()).collect(),
                active_option: m.meta.active_option,
                parts: m.meta.parts,
                parts_on: m.meta.options.iter().map(|o| !m.meta.parts_off.contains(&o.dir)).collect(),
                gb_id: m.meta.gamebanana.as_ref().map(|g| g.mod_id),
                update: s.gb_updates.contains_key(&m.id),
                dlc: s.index.as_ref().map_or_else(Vec::new, |i| {
                    let mut packs: Vec<u8> = m.contents.data.keys().filter_map(|k| i.dlc_pack(*k)).collect();
                    packs.sort_unstable();
                    packs.dedup();
                    packs
                }),
            }
        })
        .collect();
    let merged_output = s.settings.merged_output();
    let recomp = match (s.settings.target_mode, s.settings.recomp_dir.as_deref(), merged_output.as_deref()) {
        (Some(config::TargetMode::Recomp), Some(root), Some(out)) => {
            Some(acmm_core::recomp::check_rebuild_status(root, out, &s.settings.merged_name))
        }
        _ => None,
    };
    let stamps = mod_stamps(&s.enabled_mods());
    Snapshot {
        output_stale: s.settings.applied_output.as_ref().is_some_and(|o| Some(o) != merged_output.as_ref())
            || s.profiles.output.as_ref().is_some_and(|o| *o != stamps),
        output_has_merge: merged_output.as_ref().is_some_and(|p| merger::is_merged_output(p)),
        merged_output,
        settings: s.settings.clone(),
        profiles: s.profiles.profiles.keys().cloned().collect(),
        mods,
        pending: {
            let profile = &s.settings.current_profile;
            let switched = s.profiles.applied_selection.get(profile).map_or(0, |applied| {
                enabled.iter().filter(|m| applied.get(&m.id).is_some_and(|o| *o != m.meta.selection())).count()
            });
            // Turning the panel off is a change; while it's on, any setting change is.
            let applied = s.settings.applied_perf.as_ref();
            let perf_changed = if s.settings.target_mode == Some(config::TargetMode::Recomp) {
                false
            } else if s.settings.perf.enabled {
                applied != Some(&s.settings.perf)
            } else {
                applied.is_some_and(|p| p.enabled)
            };
            s.profiles.pending(profile) + switched + usize::from(perf_changed)
        },
        merging: s.merging,
        index: IndexStatus {
            ready: s.index.is_some(),
            loading: s.index_loading,
            rdbs: s.index.as_ref().map_or(0, |i| i.rdb_names.len()),
            assets: s.index.as_ref().map_or(0, |i| i.ktid_count()),
            error: s.index_error.clone(),
        },
        recomp,
        app_dir: config::app_dir(),
        version: env!("CARGO_PKG_VERSION"),
        new_version: s.new_version.clone(),
    }
}

/// Files that couldn't be read; each is returned once.
#[tauri::command]
pub fn take_problems(state: State<'_, AppState>) -> Vec<String> {
    std::mem::take(&mut state.lock().problems)
}

#[tauri::command]
pub fn get_log(state: State<'_, AppState>) -> Vec<LogLine> {
    state.lock().log.clone()
}

/// What someone helping needs to know, without the user's name or keys. Shown before it's copied.
#[tauri::command]
pub fn bug_report(state: State<'_, AppState>) -> String {
    let s = state.lock();
    let game = s.settings.game_source.as_ref();
    let mut out = format!("ACMM {} on {} {}\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    out += &format!(
        "Target: {}\n",
        match s.settings.target_mode {
            Some(config::TargetMode::Recomp) => "Cataclysm Era",
            Some(config::TargetMode::Emulator) => "emulator or Switch",
            None => "not chosen",
        }
    );
    out += &format!(
        "Game: {}\n",
        match (game, &s.index, &s.index_error) {
            (_, None, Some(e)) => format!("couldn't be read: {e}"),
            (_, None, None) => "not ready".into(),
            (Some(g), _, _) => format!(
                "{}, build {}, DLC packs {:?}",
                g.version.as_deref().unwrap_or("?"),
                g.build_id.as_deref().unwrap_or("?").chars().take(16).collect::<String>(),
                g.dlc_packs
            ),
            (None, Some(i), _) => format!("RomFS dump, {} assets", i.ktid_count()),
        }
    );
    out += &format!("Output: {}\n", s.settings.merged_output().map_or("not set".into(), |o| o.display().to_string()));
    out += &format!("\nMods, highest priority first ({} of {} on):\n", s.enabled_mods().len(), s.library.len());
    for p in s.order() {
        let Some(m) = s.mod_by_id(&p.id) else { continue };
        let version = if m.meta.version.is_empty() { String::new() } else { format!(" {}", m.meta.version) };
        let gb = m.meta.gamebanana.as_ref().map(|g| format!(" (GameBanana {})", g.mod_id)).unwrap_or_default();
        out += &format!("[{}] {}{version}{gb}\n", if p.enabled { "x" } else { " " }, m.meta.name);
    }
    drop(s);
    out += &format!("\nLog:\n{}\n", crate::report::tail(200));
    crate::report::clean(&out, &crate::report::user_names())
}

#[derive(Serialize)]
pub struct ModDetails {
    files: Vec<String>,
    patches: BTreeMap<String, usize>,
    unknown: Vec<String>,
    dir: PathBuf,
}

#[tauri::command]
pub fn get_mod_details(state: State<'_, AppState>, id: String) -> CmdResult<ModDetails> {
    let s = state.lock();
    let m = s.mod_by_id(&id).ok_or("mod not found")?;
    let mut files: Vec<String> = m.contents.data.keys().map(|k| format!("romfs/asset/data/{}", k.external_file_name())).collect();
    files.extend(m.contents.rdbs.keys().map(|n| format!("romfs/asset/{n}")));
    files.extend(m.contents.files.keys().cloned());
    let mut patches = BTreeMap::new();
    let mut unknown = Vec::new();
    if let Some(idx) = &s.index {
        for k in m.contents.data.keys() {
            let mut any = false;
            for r in idx.rdbs_for(*k) {
                *patches.entry(r.to_string()).or_default() += 1;
                any = true;
            }
            if !any {
                unknown.push(k.to_string());
            }
        }
    }
    Ok(ModDetails { files, patches, unknown, dir: m.dir.clone() })
}

#[tauri::command]
pub fn get_preview(state: State<'_, AppState>, id: String) -> Option<String> {
    let path = state.lock().mod_by_id(&id)?.preview_path()?;
    let bytes = std::fs::read(&path).ok()?;
    let mime = match path.extension()?.to_string_lossy().to_lowercase().as_str() {
        "png" => "image/png",
        "webp" => "image/webp",
        _ => "image/jpeg",
    };
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

// ---------- load order ----------

#[tauri::command]
pub fn set_enabled(app: AppHandle, state: State<'_, AppState>, id: String, enabled: bool) -> CmdResult<()> {
    let mut s = state.lock();
    if let Some(pm) = s.order_mut().iter_mut().find(|p| p.id == id) {
        pm.enabled = enabled;
    }
    s.save()?;
    drop(s);
    changed(&app);
    Ok(())
}

/// Move a mod to `to` (0 = highest priority).
#[tauri::command]
pub fn move_mod(app: AppHandle, state: State<'_, AppState>, id: String, to: usize) -> CmdResult<()> {
    let mut s = state.lock();
    let list = s.order_mut();
    let from = list.iter().position(|p| p.id == id).ok_or("mod not found")?;
    let item = list.remove(from);
    let to = to.min(list.len());
    list.insert(to, item);
    s.save()?;
    drop(s);
    changed(&app);
    Ok(())
}

/// Revert the current profile to how it was last applied.
#[tauri::command]
pub fn cancel_changes(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    let mut s = state.lock();
    let profile = s.settings.current_profile.clone();
    let Some(applied) = s.profiles.applied.get(&profile).cloned() else {
        // Never applied: "cancel" means nothing enabled.
        s.order_mut().iter_mut().for_each(|p| p.enabled = false);
        s.save()?;
        drop(s);
        changed(&app);
        return Ok(());
    };
    let mut list = applied;
    for pm in s.order().clone() {
        if !list.iter().any(|p| p.id == pm.id) {
            list.push(ProfileMod { id: pm.id, enabled: false });
        }
    }
    *s.order_mut() = list;
    let ids: Vec<String> = s.library.iter().map(|m| m.id.clone()).collect();
    let cur = s.settings.current_profile.clone();
    s.profiles.sync(&ids, &cur);
    // The variants too, for the mods that count as pending.
    let choices = s.profiles.applied_selection.get(&cur).cloned().unwrap_or_default();
    let on: Vec<String> = s.enabled_mods().iter().map(|m| m.id.clone()).collect();
    for m in s.library.iter_mut().filter(|m| on.contains(&m.id)) {
        if let Some(c) = choices.get(&m.id).filter(|c| **c != m.meta.selection()) {
            m.restore_selection(c).map_err(|e| format!("{e:#}"))?;
        }
    }
    s.save()?;
    drop(s);
    changed(&app);
    Ok(())
}

// ---------- profiles ----------

fn unique_name(p: &Profiles, base: &str) -> String {
    if !p.profiles.contains_key(base) {
        return base.to_string();
    }
    (2..).map(|i| format!("{base} {i}")).find(|n| !p.profiles.contains_key(n)).unwrap()
}

#[tauri::command]
pub fn profile_select(app: AppHandle, state: State<'_, AppState>, name: String) -> CmdResult<()> {
    let mut s = state.lock();
    if !s.profiles.profiles.contains_key(&name) {
        return Err(format!("no profile named {name}"));
    }
    s.settings.current_profile = name;
    s.save()?;
    drop(s);
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn profile_create(app: AppHandle, state: State<'_, AppState>, name: String, copy_current: bool) -> CmdResult<String> {
    let mut s = state.lock();
    let name = name.trim();
    if name.is_empty() {
        return Err("Profile name can't be empty".into());
    }
    let name = unique_name(&s.profiles, name);
    let list = s
        .order()
        .iter()
        .map(|p| ProfileMod { id: p.id.clone(), enabled: copy_current && p.enabled })
        .collect();
    s.profiles.profiles.insert(name.clone(), list);
    s.settings.current_profile = name.clone();
    s.save()?;
    drop(s);
    changed(&app);
    Ok(name)
}

#[tauri::command]
pub fn profile_rename(app: AppHandle, state: State<'_, AppState>, old: String, new: String) -> CmdResult<()> {
    let mut s = state.lock();
    let new = new.trim().to_string();
    if new.is_empty() || s.profiles.profiles.contains_key(&new) {
        return Err("That name is empty or already used".into());
    }
    if !s.profiles.rename(&old, &new) {
        return Err("profile not found".into());
    }
    if s.settings.current_profile == old {
        s.settings.current_profile = new;
    }
    s.save()?;
    drop(s);
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn profile_delete(app: AppHandle, state: State<'_, AppState>, name: String) -> CmdResult<()> {
    let mut s = state.lock();
    if s.profiles.profiles.len() <= 1 {
        return Err("Can't delete the last profile".into());
    }
    s.profiles.remove(&name);
    if s.settings.current_profile == name {
        s.settings.current_profile = s.profiles.profiles.keys().next().cloned().unwrap_or(DEFAULT_PROFILE.into());
    }
    s.save()?;
    drop(s);
    changed(&app);
    Ok(())
}

// ---------- installing ----------

/// GameBanana context carried by an install that came from the browser.
#[derive(Clone)]
pub struct GbContext {
    mod_id: u64,
    file_id: u64,
    modified: i64,
}

pub struct Pending {
    prepared: PreparedInstall,
    gb: Option<GbContext>,
}

#[derive(Serialize)]
pub struct ExistingMod {
    id: String,
    name: String,
    options: Vec<String>,
    /// Option that came from the same GameBanana file, if any.
    same_file: Option<usize>,
    /// GameBanana file each option was installed from.
    gb_files: Vec<Option<u64>>,
    /// A new part can join it: it already uses parts, or has a single option.
    takes_parts: bool,
}

impl ExistingMod {
    fn of(m: &InstalledMod, file: Option<u64>) -> Self {
        ExistingMod {
            id: m.id.clone(),
            name: m.meta.name.clone(),
            options: m.meta.options.iter().map(|o| o.label.clone()).collect(),
            same_file: file.and_then(|f| m.meta.options.iter().position(|o| o.gb_file == Some(f))),
            gb_files: m.meta.options.iter().map(|o| o.gb_file).collect(),
            takes_parts: m.meta.parts || m.meta.options.len() <= 1,
        }
    }
}

/// Installed mods that came from a GameBanana page (several when its files are parts).
fn page_mods(library: &[InstalledMod], gb_id: u64) -> impl Iterator<Item = &InstalledMod> {
    library.iter().filter(move |m| m.meta.gamebanana.as_ref().is_some_and(|l| l.mod_id == gb_id))
}

#[derive(Serialize)]
pub struct InstallPreview {
    token: u64,
    source: String,
    options: Vec<String>,
    meta: ModMeta,
    preview: Option<String>,
    /// Installed mod from the same GameBanana page, offered as a target.
    existing: Option<ExistingMod>,
    /// The download changes nothing that the page's installed mod changes: it's another
    /// part to use together with it, not another variant.
    parts: bool,
}

fn image_data_url(path: &std::path::Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() > 8 * 1024 * 1024 {
        return None;
    }
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "webp" => "image/webp",
        _ => "image/jpeg",
    };
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

fn register_pending(app: &AppHandle, prepared: PreparedInstall, gb: Option<GbContext>) -> InstallPreview {
    let state = app.state::<AppState>();
    let mut s = state.lock();
    s.next_token += 1;
    let token = s.next_token;
    // Another file from a page already in the library: the same file means an update,
    // overlapping content a variant, and content with nothing in common a separate part.
    let mut existing = None;
    let mut parts = false;
    if let Some(g) = &gb {
        let keys: std::collections::BTreeSet<String> = prepared.candidates.iter().flat_map(mods::candidate_keys).collect();
        let same = page_mods(&s.library, g.mod_id).find(|m| m.meta.options.iter().any(|o| o.gb_file == Some(g.file_id)));
        let overlapping = || page_mods(&s.library, g.mod_id).find(|m| m.option_keys().iter().any(|k| !mods::are_parts(k, &keys)));
        match same.or_else(overlapping) {
            Some(m) => existing = Some(ExistingMod::of(m, Some(g.file_id))),
            None => {
                existing = page_mods(&s.library, g.mod_id).next().map(|m| ExistingMod::of(m, None));
                parts = existing.is_some();
            }
        }
    }
    let preview = InstallPreview {
        token,
        source: prepared.source.display().to_string(),
        options: prepared.candidates.iter().map(|c| c.label.clone()).collect(),
        meta: prepared.meta.clone(),
        preview: prepared.preview.as_deref().and_then(image_data_url),
        existing,
        parts,
    };
    s.prepared.insert(token, Pending { prepared, gb });
    preview
}

#[tauri::command]
pub async fn prepare_install(app: AppHandle, path: String) -> CmdResult<InstallPreview> {
    let src = PathBuf::from(&path);
    let prepared = tauri::async_runtime::spawn_blocking(move || mods::prepare_install(&src))
        .await
        .map_err(err)?
        .map_err(|e| format!("{e:#}"))?;
    Ok(register_pending(&app, prepared, None))
}

#[tauri::command]
pub async fn commit_install(app: AppHandle, token: u64, choices: Vec<usize>, meta: ModMeta, target: InstallTarget) -> CmdResult<String> {
    let pending = app.state::<AppState>().lock().prepared.remove(&token).ok_or("install expired; try again")?;
    let name = meta.name.clone();
    let mut meta = meta;
    if let Some(g) = &pending.gb {
        meta.gamebanana = Some(GbLink { mod_id: g.mod_id, modified: g.modified });
    }
    let gb_file = pending.gb.as_ref().map(|g| g.file_id);
    let is_new = matches!(target, InstallTarget::New);
    let id = tauri::async_runtime::spawn_blocking(move || mods::commit_install(&pending.prepared, &choices, meta, target, gb_file))
        .await
        .map_err(err)?
        .map_err(|e| format!("{e:#}"))?;
    {
        let state = app.state::<AppState>();
        let mut s = state.lock();
        s.reload_library();
        if is_new
            && let Some(pm) = s.order_mut().iter_mut().find(|p| p.id == id) {
                pm.enabled = true;
            }
        s.gb_updates.remove(&id);
        s.save()?;
    }
    log(&app, Level::Success, format!("Installed {name}"));
    changed(&app);
    Ok(id)
}

#[tauri::command]
pub fn cancel_install(state: State<'_, AppState>, token: u64) {
    state.lock().prepared.remove(&token);
}

/// Install every mod folder inside `dir` (e.g. an emulator's mod folder), first option each.
#[tauri::command]
pub async fn import_folder(app: AppHandle, dir: String) -> CmdResult<usize> {
    let dir = PathBuf::from(dir);
    let entries: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map_err(|e| format!("Can't read {}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| (p.join("romfs").is_dir() || p.join("exefs").is_dir()) && !merger::is_merged_output(p))
        .collect();
    if entries.is_empty() {
        return Err(format!("No mod folders found in {}", dir.display()));
    }
    let app2 = app.clone();
    let count = tauri::async_runtime::spawn_blocking(move || {
        let mut n = 0;
        for p in entries {
            match mods::prepare_install(&p).and_then(|prep| mods::commit_install(&prep, &[0], prep.meta.clone(), InstallTarget::New, None)) {
                Ok(_) => {
                    n += 1;
                    log(&app2, Level::Success, format!("Imported {}", p.display()));
                }
                Err(e) => log(&app2, Level::Error, format!("Couldn't import {}: {e:#}", p.display())),
            }
        }
        n
    })
    .await
    .map_err(err)?;
    {
        let state = app.state::<AppState>();
        let mut s = state.lock();
        s.reload_library();
        s.save()?;
    }
    changed(&app);
    Ok(count)
}

#[tauri::command]
pub fn remove_mod(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let mut s = state.lock();
    let m = s.mod_by_id(&id).cloned().ok_or("mod not found")?;
    mods::remove_mod(&m).map_err(|e| format!("{e:#}"))?;
    s.reload_library();
    let line = s.push_log(Level::Info, format!("Uninstalled {}", m.meta.name));
    drop(s);
    let _ = app.emit("log", line);
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn update_meta(app: AppHandle, state: State<'_, AppState>, id: String, meta: ModMeta) -> CmdResult<()> {
    let mut s = state.lock();
    let m = s.library.iter_mut().find(|m| m.id == id).ok_or("mod not found")?;
    // Only the fields the editor shows; options, GameBanana link, preview etc. stay.
    m.meta.name = meta.name;
    m.meta.version = meta.version;
    m.meta.author = meta.author;
    m.meta.category = meta.category;
    m.meta.url = meta.url;
    m.meta.description = meta.description;
    m.save_meta().map_err(|e| format!("{e:#}"))?;
    drop(s);
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn set_category(app: AppHandle, state: State<'_, AppState>, id: String, category: String) -> CmdResult<()> {
    let mut s = state.lock();
    let m = s.library.iter_mut().find(|m| m.id == id).ok_or("mod not found")?;
    m.meta.category = category.trim().to_string();
    m.save_meta().map_err(|e| format!("{e:#}"))?;
    drop(s);
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn set_preview_image(app: AppHandle, state: State<'_, AppState>, id: String, path: String) -> CmdResult<()> {
    let mut s = state.lock();
    let m = s.library.iter_mut().find(|m| m.id == id).ok_or("mod not found")?;
    let src = PathBuf::from(path);
    let ext = src.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let name = format!("preview.{ext}");
    // Copied first: a failed copy keeps the old picture, and `src` may be that very file.
    let tmp = m.dir.join("preview.new");
    std::fs::copy(&src, &tmp).map_err(err)?;
    if let Some(old) = m.preview_path() {
        let _ = std::fs::remove_file(old);
    }
    std::fs::rename(&tmp, m.dir.join(&name)).map_err(err)?;
    m.meta.preview = Some(name);
    m.save_meta().map_err(|e| format!("{e:#}"))?;
    drop(s);
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn set_option(app: AppHandle, state: State<'_, AppState>, id: String, index: usize) -> CmdResult<()> {
    let mut s = state.lock();
    let m = s.library.iter_mut().find(|m| m.id == id).ok_or("mod not found")?;
    m.set_active_option(index).map_err(|e| format!("{e:#}"))?;
    drop(s);
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn set_part(app: AppHandle, state: State<'_, AppState>, id: String, index: usize, on: bool) -> CmdResult<()> {
    let mut s = state.lock();
    let m = s.library.iter_mut().find(|m| m.id == id).ok_or("mod not found")?;
    m.set_part(index, on).map_err(|e| format!("{e:#}"))?;
    drop(s);
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn set_parts_mode(app: AppHandle, state: State<'_, AppState>, id: String, parts: bool) -> CmdResult<()> {
    let mut s = state.lock();
    let m = s.library.iter_mut().find(|m| m.id == id).ok_or("mod not found")?;
    m.set_parts_mode(parts).map_err(|e| format!("{e:#}"))?;
    drop(s);
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn remove_option(app: AppHandle, state: State<'_, AppState>, id: String, index: usize) -> CmdResult<()> {
    let mut s = state.lock();
    let m = s.library.iter_mut().find(|m| m.id == id).ok_or("mod not found")?;
    m.remove_option(index).map_err(|e| format!("{e:#}"))?;
    drop(s);
    changed(&app);
    Ok(())
}

// ---------- GameBanana ----------

#[derive(Serialize)]
pub struct GbRow {
    #[serde(flatten)]
    summary: gb::ModSummary,
    installed: Option<String>,
    update: bool,
}

fn gb_rows(s: &Inner, list: Vec<gb::ModSummary>) -> Vec<GbRow> {
    list.into_iter()
        .map(|summary| {
            let installed = page_mods(&s.library, summary.id).next();
            GbRow {
                update: page_mods(&s.library, summary.id).any(|m| s.gb_updates.contains_key(&m.id)),
                installed: installed.map(|m| m.id.clone()),
                summary,
            }
        })
        .collect()
}

/// Record which installed mods have a newer GameBanana page than when installed.
fn note_updates(s: &mut Inner, list: &[gb::ModSummary]) -> usize {
    s.gb_updates.clear();
    for m in &s.library {
        let Some(link) = &m.meta.gamebanana else { continue };
        if acmm_core::perf::SOURCE_MODS.contains(&link.mod_id) {
            continue;
        }
        if let Some(remote) = list.iter().find(|r| r.id == link.mod_id)
            && remote.modified > link.modified {
                s.gb_updates.insert(m.id.clone(), remote.modified);
            }
    }
    s.gb_updates.len()
}

#[tauri::command]
pub async fn gb_list(app: AppHandle, sort: gb::Sort) -> CmdResult<Vec<GbRow>> {
    let list = tauri::async_runtime::spawn_blocking(move || gb::list_all(sort)).await.map_err(err)?.map_err(|e| format!("{e:#}"))?;
    let state = app.state::<AppState>();
    let mut s = state.lock();
    let before = s.gb_updates.len();
    note_updates(&mut s, &list);
    let rows = gb_rows(&s, list);
    let after = s.gb_updates.len();
    drop(s);
    if before != after {
        changed(&app);
    }
    Ok(rows)
}

/// Background update check at startup.
pub fn start_update_check(app: AppHandle) {
    let for_app = app.clone();
    std::thread::spawn(move || match acmm_core::update::check(env!("CARGO_PKG_VERSION")) {
        Ok(Some(new)) => {
            log(&for_app, Level::Info, format!("ACMM {} is available: {}", new.version, new.url));
            for_app.state::<AppState>().lock().new_version = Some(new);
            changed(&for_app);
        }
        Ok(None) => {}
        // Being offline isn't worth bothering anyone about.
        Err(e) => crate::report::append("info", &format!("Couldn't check for a new ACMM: {e:#}")),
    });
    std::thread::spawn(move || {
        let has_links = app.state::<AppState>().lock().library.iter().any(|m| m.meta.gamebanana.is_some());
        if !has_links {
            return;
        }
        if let Ok(list) = gb::list_all(gb::Sort::LatestUpdated) {
            let n = note_updates(&mut app.state::<AppState>().lock(), &list);
            if n > 0 {
                log(&app, Level::Info, format!("GameBanana: {n} update(s) available"));
                changed(&app);
            }
        }
    });
}

#[derive(Serialize)]
pub struct GbPage {
    #[serde(flatten)]
    page: gb::ModPage,
    /// The page's mods in the library: one, or several when its files are separate parts.
    installed: Vec<ExistingMod>,
    update: bool,
}

#[tauri::command]
pub async fn gb_page(app: AppHandle, id: u64) -> CmdResult<GbPage> {
    let page = tauri::async_runtime::spawn_blocking(move || gb::mod_page(id)).await.map_err(err)?.map_err(|e| format!("{e:#}"))?;
    let state = app.state::<AppState>();
    let s = state.lock();
    Ok(GbPage {
        update: page_mods(&s.library, id).any(|m| s.gb_updates.contains_key(&m.id)),
        installed: page_mods(&s.library, id).map(|m| ExistingMod::of(m, None)).collect(),
        page,
    })
}

#[derive(Clone, Serialize)]
struct DownloadProgress {
    file: String,
    received: u64,
    total: u64,
}

#[tauri::command]
pub async fn gb_install(app: AppHandle, mod_id: u64, file_id: u64) -> CmdResult<InstallPreview> {
    if acmm_core::perf::SOURCE_MODS.contains(&mod_id) {
        return Err("This mod is handled by the Performance panel; there's no need to install it.".into());
    }
    let app2 = app.clone();
    let (prepared, ctx) = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<(PreparedInstall, GbContext)> {
        let (prepared, modified) = gb::prepare_install(mod_id, file_id, &mut |file, received, total| {
            let _ = app2.emit("download-progress", DownloadProgress { file: file.to_string(), received, total });
        })?;
        Ok((prepared, GbContext { mod_id, file_id, modified }))
    })
    .await
    .map_err(err)?
    .map_err(|e| format!("{e:#}"))?;
    let _ = app.emit("download-progress", ());
    Ok(register_pending(&app, prepared, Some(ctx)))
}

// ---------- packaging ----------

#[derive(Serialize)]
pub struct PackageResult {
    report: acmm_core::package::PackageReport,
    issues: Vec<acmm_core::check::Issue>,
}

/// Problems with one mod, as the pre-apply check sees them.
#[tauri::command]
pub fn check_one_mod(state: State<'_, AppState>, id: String) -> CmdResult<Vec<acmm_core::check::Issue>> {
    let s = state.lock();
    let m = s.mod_by_id(&id).ok_or("mod not found")?;
    let issues = acmm_core::check::check(&acmm_core::check::CheckInput {
        index: s.index.as_ref(),
        game: s.settings.game_source.as_ref(),
        romfs: s.settings.romfs.as_deref(),
        mods: &[m],
        output: None,
        perf_on: false,
        perf_fps60: false,
        target_mode: s.settings.target_mode,
        recomp_dir: s.settings.recomp_dir.as_deref(),
    });
    // Setup problems (like "no output folder") don't matter for packaging.
    Ok(issues.into_iter().filter(|i| i.mod_id.is_some()).collect())
}

/// Zip a mod for sharing; with `standalone`, also merge it alone into a ready-to-play zip.
#[tauri::command]
pub async fn package_mod(app: AppHandle, id: String, out_dir: PathBuf, standalone: bool) -> CmdResult<PackageResult> {
    let issues = check_one_mod(app.state::<AppState>(), id.clone())?;
    let (m, index) = {
        let state = app.state::<AppState>();
        let s = state.lock();
        (s.mod_by_id(&id).cloned().ok_or("mod not found")?, s.index.clone())
    };
    let report = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<acmm_core::package::PackageReport> {
        if !standalone {
            return acmm_core::package::package(&m, &out_dir, None);
        }
        let index = index.ok_or_else(|| anyhow::anyhow!("the game files are still loading; the ready-to-play version needs them"))?;
        let tmp = config::cache_dir().join(format!("package-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let (tx, rx) = crossbeam_channel::unbounded();
        merger::run(MergeJob { index, output: tmp.clone(), mods: vec![m.clone()], perf: Vec::new() }, tx);
        let done = rx.iter().find_map(|e| if let Event::Done(r) = e { Some(r) } else { None });
        if let Some(Err(e)) = done {
            anyhow::bail!("couldn't build the ready-to-play version: {e}");
        }
        let r = acmm_core::package::package(&m, &out_dir, Some(&tmp));
        let _ = std::fs::remove_dir_all(&tmp);
        r
    })
    .await
    .map_err(err)?
    .map_err(|e| format!("{e:#}"))?;
    log(&app, Level::Success, format!("Packaged {}", report.zip.display()));
    Ok(PackageResult { report, issues })
}

// ---------- sharing profiles ----------

#[derive(Serialize)]
pub struct ExportedProfile {
    json: String,
    text: String,
}

fn current_shared(s: &Inner, include_perf: bool) -> acmm_core::share::SharedProfile {
    acmm_core::share::export(
        &s.settings.current_profile,
        s.order(),
        &s.library,
        s.settings.game_source.as_ref().and_then(|g| g.version.clone()),
        include_perf.then(|| s.settings.perf.clone()),
    )
}

#[tauri::command]
pub fn export_profile(state: State<'_, AppState>, include_perf: bool) -> ExportedProfile {
    let p = current_shared(&state.lock(), include_perf);
    ExportedProfile { json: p.to_json(), text: p.to_text() }
}

#[tauri::command]
pub fn export_profile_file(state: State<'_, AppState>, path: PathBuf, include_perf: bool) -> CmdResult<()> {
    let p = current_shared(&state.lock(), include_perf);
    std::fs::write(&path, p.to_json()).map_err(|e| format!("Couldn't save {}: {e}", path.display()))
}

/// `source` is pasted text or a path to a .acmm file.
fn read_shared(source: &str) -> CmdResult<acmm_core::share::SharedProfile> {
    let path = PathBuf::from(source.trim());
    let text = if source.len() < 4096 && path.is_file() { std::fs::read_to_string(&path).map_err(err)? } else { source.to_string() };
    acmm_core::share::SharedProfile::parse(&text).map_err(|e| format!("{e:#}"))
}

#[derive(Serialize)]
pub struct ImportPreview {
    name: String,
    game_version: Option<String>,
    has_perf: bool,
    mods: Vec<acmm_core::share::PlannedMod>,
}

#[tauri::command]
pub fn import_preview(state: State<'_, AppState>, source: String) -> CmdResult<ImportPreview> {
    let p = read_shared(&source)?;
    let s = state.lock();
    Ok(ImportPreview { mods: acmm_core::share::plan(&p, &s.library), name: p.name, game_version: p.game_version, has_perf: p.perf.is_some() })
}

#[derive(Serialize)]
pub struct Imported {
    profile: String,
    /// Mods that couldn't be downloaded; the Log says why.
    failed: Vec<String>,
}

/// Download what's missing, then create a profile with the shared order and switch to it.
#[tauri::command]
pub async fn import_profile(app: AppHandle, source: String, name: String, apply_perf: bool) -> CmdResult<Imported> {
    use acmm_core::share::{plan, Plan};
    let shared = read_shared(&source)?;
    let planned = plan(&shared, &app.state::<AppState>().lock().library);
    // Position in the profile and GameBanana page of each mod to download.
    let (to_download, pages): (Vec<usize>, Vec<u64>) =
        planned.iter().enumerate().filter_map(|(i, p)| if let Plan::Download { mod_id, .. } = p.plan { Some((i, mod_id)) } else { None }).unzip();
    let mut ids: Vec<Option<String>> = Vec::new();
    for pm in &planned {
        ids.push(if let Plan::Installed { id } = &pm.plan { Some(id.clone()) } else { None });
        if matches!(pm.plan, Plan::Missing) {
            log(&app, Level::Warn, format!("{} isn't on GameBanana; left out", pm.name));
        }
    }
    let (app2, shared2, positions) = (app.clone(), shared.clone(), to_download.clone());
    // Download first, without holding the state lock.
    let downloaded = tauri::async_runtime::spawn_blocking(move || {
        let count = positions.len();
        // Finished mods, and how far each file is as a share of the whole import.
        let state = Mutex::new((0, HashMap::<(usize, String), f64>::new()));
        acmm_core::share::in_parallel(&pages, |i| {
            let sm = &shared2.mods[positions[i]];
            let files = sm.gamebanana.as_ref().map_or(1, |g| g.files.len()).max(1);
            let result = acmm_core::share::download_mod(sm, &mut |file, received, total| {
                let mut st = state.lock().unwrap_or_else(|p| p.into_inner());
                st.1.insert((i, file.to_string()), received as f64 / total.max(1) as f64 / (files * count) as f64);
                let label = if count == 1 { file.to_string() } else { format!("mods, {} of {count} done", st.0) };
                let _ = app2.emit("download-progress", DownloadProgress { file: label, received: (st.1.values().sum::<f64>() * 1000.0) as u64, total: 1000 });
            });
            state.lock().unwrap_or_else(|p| p.into_inner()).0 += 1;
            match &result {
                Ok(_) => log(&app2, Level::Success, format!("Downloaded {}", sm.name)),
                Err(e) => log(&app2, Level::Error, format!("Couldn't download {}: {e:#}", sm.name)),
            }
            result.ok()
        })
    })
    .await
    .map_err(err)?;
    let _ = app.emit("download-progress", ());
    let mut failed = Vec::new();
    for (i, id) in to_download.into_iter().zip(downloaded) {
        if id.is_none() {
            failed.push(shared.mods[i].name.clone());
        }
        ids[i] = id;
    }

    let state = app.state::<AppState>();
    let mut s = state.lock();
    s.reload_library();
    let base = if name.trim().is_empty() { shared.name.clone() } else { name.trim().to_string() };
    let profile = unique_name(&s.profiles, &base);
    // Shared mods in their order, then the rest of the library switched off.
    let mut list: Vec<ProfileMod> = Vec::new();
    for (id, sm) in ids.iter().zip(&shared.mods) {
        if let Some(id) = id
            && !list.iter().any(|p| &p.id == id) {
                list.push(ProfileMod { id: id.clone(), enabled: sm.enabled });
            }
    }
    for m in &s.library {
        if !list.iter().any(|p| p.id == m.id) {
            list.push(ProfileMod { id: m.id.clone(), enabled: false });
        }
    }
    s.profiles.profiles.insert(profile.clone(), list);
    s.settings.current_profile = profile.clone();
    if apply_perf
        && let Some(perf) = shared.perf.clone() {
            s.settings.perf = perf;
        }
    s.save()?;
    drop(s);
    changed(&app);
    Ok(Imported { profile, failed })
}

// ---------- pre-apply check ----------

#[tauri::command]
pub fn check_mods(state: State<'_, AppState>) -> Vec<acmm_core::check::Issue> {
    let s = state.lock();
    let mods = s.enabled_mods();
    let output = s.settings.merged_output();
    let mut issues = acmm_core::check::check(&acmm_core::check::CheckInput {
        index: s.index.as_ref(),
        game: s.settings.game_source.as_ref(),
        romfs: s.settings.romfs.as_deref(),
        mods: &mods,
        output: output.as_deref(),
        perf_on: s.settings.perf.enabled && s.settings.target_mode != Some(config::TargetMode::Recomp),
        perf_fps60: s.settings.perf.enabled && s.settings.perf.fps60 && s.settings.target_mode != Some(config::TargetMode::Recomp),
        target_mode: s.settings.target_mode,
        recomp_dir: s.settings.recomp_dir.as_deref(),
    });
    // Emulator settings that a Low/Mid/High preset would fix on Apply don't need a warning.
    if s.settings.target_mode != Some(config::TargetMode::Recomp)
        && let Some((e, None)) = emulator_plan(&s.settings)
    {
        for w in emu::warnings(&e, &s.settings.perf, s.settings.screen_height) {
            issues.push(acmm_core::check::Issue {
                severity: acmm_core::check::Severity::Warning,
                mod_id: None,
                mod_name: None,
                title: format!("{} setting worth changing", e.name),
                detail: w,
                fixes: vec![acmm_core::check::Fix::OpenPerformance],
            });
        }
    }
    issues
}

/// Import emulator mod folders into ACMM (unless already imported) and move them out of
/// the emulator's way.
#[tauri::command]
pub async fn import_and_disable(app: AppHandle, dir: PathBuf, folders: Vec<String>) -> CmdResult<String> {
    let already: Vec<String> = app.state::<AppState>().lock().library.iter().map(|m| m.meta.source.clone()).collect();
    let app2 = app.clone();
    let moved_to = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<PathBuf> {
        for f in &folders {
            let p = dir.join(f);
            if already.iter().any(|s| s == &p.display().to_string()) {
                continue;
            }
            match mods::prepare_install(&p).and_then(|prep| mods::commit_install(&prep, &[0], prep.meta.clone(), InstallTarget::New, None)) {
                Ok(_) => log(&app2, Level::Success, format!("Imported {f}")),
                Err(e) => log(&app2, Level::Warn, format!("Couldn't import {f} ({e:#}); moving it anyway")),
            }
        }
        mods::disable_emulator_mods(&dir, &folders)
    })
    .await
    .map_err(err)?
    .map_err(|e| format!("{e:#}"))?;
    {
        let state = app.state::<AppState>();
        let mut s = state.lock();
        s.reload_library();
        s.save()?;
    }
    log(&app, Level::Info, format!("Moved the emulator's own mod folders to {}", moved_to.display()));
    changed(&app);
    Ok(moved_to.display().to_string())
}

// ---------- extracting game assets ----------

#[derive(Serialize)]
pub struct ExtractReport {
    written: Vec<PathBuf>,
    errors: Vec<(String, String)>,
    test_mod: Option<String>,
}

/// Extract original assets to `dest`; optionally also install them unchanged as a test mod.
#[tauri::command]
pub async fn extract_assets(app: AppHandle, ktids: Vec<String>, dest: Option<PathBuf>, test_mod: bool) -> CmdResult<ExtractReport> {
    use acmm_core::{assets, ktid::Ktid};
    let mut parsed = Vec::new();
    for k in &ktids {
        let t = k.trim();
        if t.is_empty() {
            continue;
        }
        parsed.push(Ktid::from_file_name(std::path::Path::new(&format!("{t}.file"))).ok_or_else(|| format!("\"{t}\" isn't an asset id like 0x0041f7cb"))?);
    }
    parsed.sort_unstable();
    parsed.dedup();
    if parsed.is_empty() {
        return Err("Enter at least one asset id.".into());
    }
    if dest.is_none() && !test_mod {
        return Err("Choose a folder, or install as a test mod.".into());
    }
    let (settings, index) = {
        let state = app.state::<AppState>();
        let s = state.lock();
        (s.settings.clone(), s.index.clone().ok_or("The game files are still being read; try again in a moment.")?)
    };
    let app2 = app.clone();
    let report = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<ExtractReport> {
        let game = assets::GameData::open(&settings)?;
        let mut ok = Vec::new();
        let mut errors = Vec::new();
        for (k, r) in assets::extract_many(&game, &index, &parsed) {
            match r {
                Ok(a) => ok.push(a),
                Err(e) => errors.push((k.to_string(), format!("{e:#}"))),
            }
        }
        let written = match &dest {
            Some(d) => assets::write_assets(&ok, d)?,
            None => Vec::new(),
        };
        let mut test = None;
        if test_mod && !ok.is_empty() {
            // An unchanged copy of the assets as a mod: applying it must load exactly like vanilla.
            let tmp = config::cache_dir().join(format!("testmod-{}", std::process::id()));
            let data = tmp.join("Vanilla test").join("romfs/asset/data");
            std::fs::create_dir_all(&data)?;
            for a in &ok {
                std::fs::write(data.join(a.ktid.external_file_name()), &a.data)?;
            }
            let prepared = mods::prepare_install(&tmp.join("Vanilla test"))?;
            let mut meta = prepared.meta.clone();
            meta.name = format!("Vanilla test ({} asset{})", ok.len(), if ok.len() == 1 { "" } else { "s" });
            meta.category = "Other".into();
            meta.description = "Original game assets re-inserted unchanged by Tools → Extract game asset. If the game looks and plays exactly like without mods, the merger's handling of these assets works.".into();
            let id = mods::commit_install(&prepared, &[0], meta, InstallTarget::New, None);
            drop(prepared);
            let _ = std::fs::remove_dir_all(&tmp);
            test = Some(id?);
        }
        for p in &written {
            log(&app2, Level::Info, format!("Extracted {}", p.display()));
        }
        Ok(ExtractReport { written, errors, test_mod: test })
    })
    .await
    .map_err(err)?
    .map_err(|e| format!("{e:#}"))?;
    if let Some(id) = &report.test_mod {
        let state = app.state::<AppState>();
        let mut s = state.lock();
        s.reload_library();
        if let Some(pm) = s.order_mut().iter_mut().find(|p| &p.id == id) {
            pm.enabled = true;
        }
        s.save()?;
        drop(s);
        changed(&app);
    }
    Ok(report)
}

/// The asset ids a mod replaces, for extracting their originals.
#[tauri::command]
pub fn mod_asset_ids(state: State<'_, AppState>, id: String) -> CmdResult<Vec<String>> {
    let s = state.lock();
    let m = s.mod_by_id(&id).ok_or("mod not found")?;
    Ok(m.contents.data.keys().map(|k| k.to_string()).collect())
}

// ---------- conflicts ----------

#[derive(Serialize)]
pub struct ConflictRow {
    kind: &'static str,
    key: String,
    winner: String,
    losers: Vec<String>,
    /// Mod ids, the winner first.
    mods: Vec<String>,
}

#[tauri::command]
pub fn get_conflicts(state: State<'_, AppState>) -> Vec<ConflictRow> {
    let s = state.lock();
    let enabled = s.enabled_mods();
    merger::find_conflicts(&enabled)
        .into_iter()
        .map(|c| ConflictRow {
            kind: match c.kind {
                ConflictKind::Asset => "asset",
                ConflictKind::Rdb => "rdb",
                ConflictKind::Patch => "patch",
                ConflictKind::File => "file",
            },
            key: c.key,
            winner: enabled[c.mods[0]].meta.name.clone(),
            losers: c.mods[1..].iter().map(|&i| enabled[i].meta.name.clone()).collect(),
            mods: c.mods.iter().map(|&i| enabled[i].id.clone()).collect(),
        })
        .collect()
}

// ---------- settings ----------

#[derive(Deserialize)]
pub struct SettingsPatch {
    target_mode: Option<config::TargetMode>,
    recomp_dir: Option<Option<PathBuf>>,
    output_dir: Option<Option<PathBuf>>,
    output_subfolder: Option<bool>,
    merged_name: Option<String>,
    dark_mode: Option<bool>,
    accent: Option<String>,
    screen_height: Option<u32>,
}

#[tauri::command]
pub fn update_settings(app: AppHandle, state: State<'_, AppState>, patch: SettingsPatch) -> CmdResult<()> {
    let mut s = state.lock();
    if let Some(v) = patch.recomp_dir {
        s.settings.recomp_dir = v;
    }
    if let Some(mode) = patch.target_mode
        && s.settings.target_mode != Some(mode)
    {
        // Save the outgoing mode's output before switching.
        match s.settings.target_mode {
            Some(config::TargetMode::Recomp) => {
                s.settings.recomp_output_dir = s.settings.output_dir.clone();
            }
            _ => {
                s.settings.emu_output_dir = s.settings.output_dir.clone();
                s.settings.emu_output_subfolder = s.settings.output_subfolder;
            }
        }
        s.settings.target_mode = Some(mode);
        match mode {
            config::TargetMode::Recomp => {
                let derived = s
                    .settings
                    .recomp_dir
                    .as_deref()
                    .and_then(acmm_core::recomp::inspect_recomp)
                    .map(|i| i.mods_dir);
                s.settings.output_dir = s.settings.recomp_output_dir.clone().or(derived);
                s.settings.output_subfolder = true;
            }
            config::TargetMode::Emulator => {
                s.settings.output_dir = s.settings.emu_output_dir.clone();
                s.settings.output_subfolder = s.settings.emu_output_subfolder;
            }
        }
    }
    if let Some(v) = patch.output_dir {
        s.settings.output_dir = v.clone();
        if s.settings.target_mode == Some(config::TargetMode::Recomp) {
            s.settings.recomp_output_dir = v;
        } else {
            s.settings.emu_output_dir = v;
        }
    }
    if let Some(v) = patch.output_subfolder {
        s.settings.output_subfolder = v;
        if s.settings.target_mode != Some(config::TargetMode::Recomp) {
            s.settings.emu_output_subfolder = v;
        }
    }
    if let Some(v) = patch.merged_name {
        let v = v.trim();
        // Also refuses "." and "..", which would merge into another folder.
        if v != acmm_core::package::safe_name(v) {
            return Err("The merged mod name can't be empty, end with a dot, or contain / \\ : * ? \" < > |".into());
        }
        s.settings.merged_name = v.to_string();
    }
    if let Some(v) = patch.dark_mode {
        s.settings.dark_mode = v;
    }
    if let Some(v) = patch.accent {
        s.settings.accent = v;
    }
    if let Some(v) = patch.screen_height {
        s.settings.screen_height = Some(v);
    }
    s.save()?;
    drop(s);
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn set_perf(app: AppHandle, state: State<'_, AppState>, perf: acmm_core::perf::PerfSettings) -> CmdResult<()> {
    let mut s = state.lock();
    s.settings.perf = perf;
    s.save()?;
    drop(s);
    changed(&app);
    Ok(())
}

#[tauri::command]
pub fn set_romfs(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<String> {
    let romfs = config::resolve_romfs(std::path::Path::new(&path))
        .ok_or("That folder doesn't contain asset/CharacterEditor.rdb. Pick the dumped romfs folder.")?;
    {
        let mut s = state.lock();
        s.settings.romfs = Some(romfs.clone());
        s.settings.game_source = None;
        s.index = None;
        s.save()?;
    }
    start_index(app);
    Ok(romfs.display().to_string())
}

#[derive(Serialize)]
pub struct GameFileHints {
    files: Vec<PathBuf>,
    keys: Vec<PathBuf>,
}

#[tauri::command]
pub async fn detect_game_files() -> GameFileHints {
    tauri::async_runtime::spawn_blocking(|| GameFileHints { files: acmm_core::nx::find_game_files(), keys: acmm_core::nx::find_prod_keys() })
        .await
        .unwrap_or(GameFileHints { files: vec![], keys: vec![] })
}

/// Use .xci/.nsp files as the game source: extract the RDBs into the cache and index them.
#[tauri::command]
pub async fn set_game_files(app: AppHandle, files: Vec<PathBuf>, keys: PathBuf) -> CmdResult<acmm_core::nx::GameSource> {
    if files.is_empty() {
        return Err("Pick at least one .xci or .nsp file.".into());
    }
    {
        let state = app.state::<AppState>();
        let mut s = state.lock();
        if s.index_loading {
            return Err("Still reading the game files; try again in a moment.".into());
        }
        if s.merging {
            return Err("Wait for the merge to finish first".into());
        }
        s.index_loading = true;
    }
    changed(&app);
    let app2 = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        acmm_core::nx::GameSource::extract(files, keys, &mut |m| log(&app2, Level::Info, m))
    })
    .await
    .unwrap_or_else(|e| Err(e.into()));
    {
        let state = app.state::<AppState>();
        let mut s = state.lock();
        s.index_loading = false;
        match &result {
            Ok(src) => {
                s.index = None;
                s.settings.romfs = Some(acmm_core::nx::GameSource::romfs_dir());
                s.settings.game_source = Some(src.clone());
                s.save()?;
            }
            // The game read before, if any, still works.
            Err(e) if s.index.is_none() => s.index_error = Some(format!("{e:#}")),
            Err(_) => {}
        }
    }
    changed(&app);
    let src = result.map_err(|e| format!("{e:#}"))?;
    log(&app, Level::Success, format!("Read game version {} from {} file(s)", src.version.as_deref().unwrap_or("?"), src.files.len()));
    index_thread(app, true);
    Ok(src)
}

#[tauri::command]
pub fn reindex(app: AppHandle, state: State<'_, AppState>) {
    state.lock().index = None;
    index_thread(app, true);
}

pub fn start_index(app: AppHandle) {
    index_thread(app, false);
}

fn index_thread(app: AppHandle, force: bool) {
    let romfs = {
        let state = app.state::<AppState>();
        let mut s = state.lock();
        if s.index_loading {
            return;
        }
        let Some(r) = s.settings.romfs.clone() else { return };
        s.index_loading = true;
        s.index_error = None;
        r
    };
    changed(&app);
    std::thread::spawn(move || {
        let app2 = app.clone();
        // Game read from .xci/.nsp: re-extract if those files changed (e.g. a new update).
        let source = app.state::<AppState>().lock().settings.game_source.clone();
        if let Some(src) = source.filter(|s| s.is_stale()) {
            log(&app2, Level::Info, "Your game files changed; reading them again…");
            match acmm_core::nx::GameSource::extract(src.files.clone(), src.keys.clone(), &mut |m| log(&app2, Level::Info, m)) {
                Ok(fresh) => {
                    let state = app.state::<AppState>();
                    let mut s = state.lock();
                    s.settings.game_source = Some(fresh);
                    let _ = s.settings.save();
                }
                Err(e) => log(&app2, Level::Error, format!("Couldn't read the game files again: {e:#}")),
            }
        }
        let result = GameIndex::load_or_build(&romfs, force, &mut |msg| log(&app2, Level::Info, msg));
        {
            let state = app.state::<AppState>();
            let mut s = state.lock();
            s.index_loading = false;
            match result {
                Ok(idx) => s.index = Some(idx),
                Err(e) => s.index_error = Some(format!("{e:#}")),
            }
        }
        changed(&app);
    });
}

#[derive(Serialize)]
pub struct Emulator {
    name: String,
    path: PathBuf,
    subfolder: bool,
    exists: bool,
}

#[tauri::command]
pub fn detect_emulators() -> Vec<Emulator> {
    config::detect_emulators()
        .into_iter()
        .map(|t| Emulator { exists: t.path.is_dir(), name: t.name, path: t.path, subfolder: t.subfolder })
        .collect()
}

/// Dumped romfs folders in the usual emulator and Cataclysm Era locations.
#[tauri::command]
pub fn detect_dumps() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(data) = dirs::data_dir() {
        for emu in ["citron", "eden", "yuzu", "suyu", "sudachi", "torzu"] {
            let p = data.join(emu).join("dump").join(config::TITLE_ID).join("romfs");
            if config::resolve_romfs(&p).is_some() {
                out.push(p);
            }
        }
    }
    for r in acmm_core::recomp::detect_recomps() {
        if let Some(romfs) = r.extracted_romfs
            && !out.contains(&romfs)
        {
            out.push(romfs);
        }
    }
    out
}

#[tauri::command]
pub fn detect_recomps() -> Vec<acmm_core::recomp::RecompInstall> {
    acmm_core::recomp::detect_recomps()
}

#[tauri::command]
pub fn set_recomp(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<acmm_core::recomp::RecompInstall> {
    let info = acmm_core::recomp::inspect_recomp(std::path::Path::new(&path))
        .ok_or("That folder doesn't look like a Cataclysm Era installation (no game executable or cataclysmera.ini found).")?;
    let mut start_idx = false;
    {
        let mut s = state.lock();
        if s.settings.target_mode != Some(config::TargetMode::Recomp) {
            s.settings.emu_output_dir = s.settings.output_dir.clone();
            s.settings.emu_output_subfolder = s.settings.output_subfolder;
        }
        s.settings.target_mode = Some(config::TargetMode::Recomp);
        s.settings.recomp_dir = Some(info.root.clone());
        s.settings.recomp_output_dir = Some(info.mods_dir.clone());
        s.settings.output_dir = Some(info.mods_dir.clone());
        s.settings.output_subfolder = true;
        if s.settings.romfs.is_none()
            && let Some(romfs) = &info.extracted_romfs
        {
            s.settings.romfs = Some(romfs.clone());
            s.index = None;
            start_idx = true;
        }
        s.save()?;
    }
    if start_idx {
        start_index(app.clone());
    }
    changed(&app);
    Ok(info)
}

#[tauri::command]
pub fn launch_recomp(app: AppHandle, state: State<'_, AppState>, rebuild: bool) -> CmdResult<()> {
    let root = {
        let s = state.lock();
        s.settings.recomp_dir.clone().ok_or("Set your Cataclysm Era folder in Settings first.")?
    };
    acmm_core::recomp::launch_recomp(&root, rebuild).map_err(|e| format!("{e:#}"))?;
    let msg = if rebuild {
        "Cleared rebuild.skip and launched Cataclysm Era"
    } else {
        "Launched Cataclysm Era"
    };
    log(&app, Level::Info, msg);
    changed(&app);
    Ok(())
}

// ---------- applying ----------

#[derive(Clone, Serialize)]
struct Progress {
    fraction: f32,
    message: String,
}

#[derive(Clone, Serialize)]
struct MergeDone {
    ok: bool,
    message: String,
    warnings: usize,
}

fn mod_stamps(mods: &[&InstalledMod]) -> Vec<String> {
    mods.iter().map(|m| m.meta.stamp(&m.id)).collect()
}

#[tauri::command]
pub fn apply(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    let ((options, stamps), romfs, output, mods, index, profile, order, perf, target_mode) = {
        let mut s = state.lock();
        if s.merging {
            return Err("A merge is already running".into());
        }
        let romfs = s.settings.romfs.clone().ok_or("Set your game dump (romfs) folder in Settings first.")?;
        let output = s.settings.merged_output().ok_or("Choose where to put the merged mod in Settings first.")?;
        let mods: Vec<InstalledMod> = s.enabled_mods().into_iter().cloned().collect();
        s.merging = true;
        let options: std::collections::BTreeMap<_, _> = s.library.iter().map(|m| (m.id.clone(), m.meta.selection())).collect();
        let applied = (options, mod_stamps(&s.enabled_mods()));
        (applied, romfs, output, mods, s.index.clone(), s.settings.current_profile.clone(), s.order().clone(), s.settings.perf.clone(), s.settings.target_mode)
    };
    changed(&app);
    let perf_applied = perf.clone();
    let applied_output = output.clone(); // The setting may change during the merge.
    std::thread::spawn(move || {
        let (tx, rx) = crossbeam_channel::unbounded();
        let app_log = app.clone();
        let worker = std::thread::spawn(move || {
            let index = match index {
                Some(i) => Ok(i),
                None => GameIndex::load_or_build(&romfs, false, &mut |m| log(&app_log, Level::Info, m)),
            };
            let console = config::atmosphere_root(&output).is_some();
            let perf_patches = if target_mode == Some(config::TargetMode::Recomp) {
                Ok(acmm_core::perf::Generated::default())
            } else {
                acmm_core::perf::generate(&perf, console, &mut |m| log(&app_log, Level::Info, m))
            };
            match (index, perf_patches) {
                (Ok(index), Ok(perf)) => merger::run(MergeJob { index, output, mods, perf }, tx),
                (_, Err(e)) => {
                    let msg = format!("Performance panel: {e:#}");
                    let _ = tx.send(Event::Log(Level::Error, msg.clone()));
                    let _ = tx.send(Event::Done(Err(msg)));
                }
                (Err(e), _) => {
                    let _ = tx.send(Event::Log(Level::Error, format!("{e:#}")));
                    let _ = tx.send(Event::Done(Err(format!("{e:#}"))));
                }
            }
        });
        for ev in rx {
            match ev {
                Event::Log(level, text) => log(&app, level, text),
                Event::Progress(fraction, message) => {
                    let _ = app.emit("progress", Progress { fraction, message });
                }
                Event::Done(result) => {
                    let done = match &result {
                        Ok(s) => MergeDone {
                            ok: true,
                            message: format!("Applied: {} assets, {} RDB file(s), {} other file(s)", s.assets, s.rdbs, s.files),
                            warnings: s.warnings,
                        },
                        Err(e) => MergeDone { ok: false, message: e.clone(), warnings: 0 },
                    };
                    {
                        let state = app.state::<AppState>();
                        let mut s = state.lock();
                        s.merging = false;
                        if result.is_ok() {
                            if s.settings.target_mode == Some(config::TargetMode::Recomp) {
                                if let Some(root) = &s.settings.recomp_dir
                                    && let Err(e) = acmm_core::recomp::sync_ini_mods(root, &s.settings.merged_name)
                                {
                                    let line = s.push_log(Level::Warn, format!("Could not update Cataclysm Era's settings: {e:#}"));
                                    let _ = app.emit("log", line);
                                }
                            } else if let Some(line) = tune_emulator(&s.settings) {
                                let line = s.push_log(line.0, line.1);
                                let _ = app.emit("log", line);
                            }
                            s.profiles.applied_selection.insert(profile.clone(), options.clone());
                            s.profiles.output = Some(stamps.clone());
                            s.profiles.applied.insert(profile.clone(), order.clone());
                            s.settings.applied_perf = Some(perf_applied.clone());
                            s.settings.applied_output = Some(applied_output.clone());
                            let _ = s.settings.save();
                            let _ = s.profiles.save();
                        }
                    }
                    let _ = app.emit("merge-done", done);
                    changed(&app);
                }
            }
        }
        let _ = worker.join();
        // In case the worker died without sending Done.
        let state = app.state::<AppState>();
        let mut s = state.lock();
        if s.merging {
            s.merging = false;
            drop(s);
            let message = "ACMM hit an internal error while merging. The previous merge was not replaced.".to_string();
            log(&app, Level::Error, message.clone());
            let _ = app.emit("merge-done", MergeDone { ok: false, message, warnings: 0 });
            changed(&app);
        }
    });
    Ok(())
}

#[tauri::command]
pub fn clear_output(app: AppHandle, state: State<'_, AppState>) -> CmdResult<usize> {
    let out = {
        let s = state.lock();
        if s.merging {
            return Err("Wait for the merge to finish first".into());
        }
        s.settings.merged_output().ok_or("No output folder set")?
    };
    let n = merger::clear_output(&out).map_err(|e| format!("{e:#}"))?.unwrap_or(0);
    {
        let mut s = state.lock();
        let p = s.settings.current_profile.clone();
        s.profiles.applied.remove(&p);
        let _ = s.profiles.save();
    }
    log(&app, Level::Info, format!("Removed the merged mod ({n} files)"));
    changed(&app);
    Ok(n)
}

#[tauri::command]
pub fn open_path(path: String) -> CmdResult<()> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err(format!("{} doesn't exist yet", p.display()));
    }
    if in_appimage() { xdg_open(p.as_os_str()) } else { tauri_plugin_opener::open_path(p, None::<&str>).map_err(err) }
}

#[tauri::command]
pub fn open_url(url: String) -> CmdResult<()> {
    // Mods and GameBanana pages bring their own links: never let one start a program.
    let lower = url.to_ascii_lowercase();
    if !["https://", "http://", "mailto:"].iter().any(|s| lower.starts_with(s)) {
        return Err(format!("{url} isn't a web link"));
    }
    if in_appimage() { xdg_open(url.as_ref()) } else { tauri_plugin_opener::open_url(url, None::<&str>).map_err(err) }
}

fn in_appimage() -> bool {
    std::env::var_os("APPDIR").is_some()
}

/// What the opener plugin does on Linux, but without the AppImage's library paths.
fn xdg_open(target: &std::ffi::OsStr) -> CmdResult<()> {
    use std::process::Stdio;
    let mut child = acmm_core::process::command("xdg-open")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Couldn't start xdg-open: {e}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

// ---------- app menu entry ----------

#[tauri::command]
pub fn launcher_status() -> crate::launcher::LauncherStatus {
    crate::launcher::status()
}

#[tauri::command]
pub fn install_launcher(app: AppHandle) -> CmdResult<crate::launcher::LauncherStatus> {
    let path = crate::launcher::install().map_err(|e| format!("{e:#}"))?;
    log(&app, Level::Success, format!("Added ACMM to the app menu ({})", path.display()));
    Ok(crate::launcher::status())
}

#[tauri::command]
pub fn remove_launcher(app: AppHandle) -> CmdResult<crate::launcher::LauncherStatus> {
    crate::launcher::remove().map_err(|e| format!("{e:#}"))?;
    log(&app, Level::Info, "Removed ACMM from the app menu");
    Ok(crate::launcher::status())
}

// ---------- emulator settings ----------

use acmm_core::emulator::{self as emu, Hardware, Tier};

/// Hardware doesn't change while the app runs; reading it calls nvidia-smi.
fn hardware() -> &'static Hardware {
    static HW: std::sync::OnceLock<Hardware> = std::sync::OnceLock::new();
    HW.get_or_init(emu::hardware)
}

/// A tier and the emulator settings it asks for.
type Profile = (Tier, Vec<emu::Setting>);

/// The emulator the merge goes to and the profile the current preset asks of it.
fn emulator_plan(settings: &Settings) -> Option<(emu::Emulator, Option<Profile>)> {
    let e = emu::for_output(&settings.merged_output()?)?;
    let tier = settings.perf.enabled.then(|| Tier::from_preset(&settings.perf.preset)).flatten();
    let wanted = tier.filter(|_| e.writable).map(|t| (t, emu::eden_profile(t, &settings.perf, hardware(), settings.screen_height)));
    Some((e, wanted))
}

/// After a merge: set the emulator's AoC settings to the preset's profile (Custom leaves them).
fn tune_emulator(settings: &Settings) -> Option<(Level, String)> {
    let (e, (tier, wanted)) = match emulator_plan(settings)? {
        (e, Some(w)) => (e, w),
        _ => return None,
    };
    let changes = emu::changes(&e, &wanted);
    if changes.is_empty() {
        return None;
    }
    Some(match emu::write(&e, &wanted) {
        Ok(()) => (
            Level::Success,
            format!(
                "Set {}'s settings for Age of Calamity ({}): {}. Restart the game if it's running.",
                e.name,
                tier.label(),
                changes.iter().map(|(s, _)| format!("{} {}", s.label, s.shown)).collect::<Vec<_>>().join(", ")
            ),
        ),
        Err(err) => (Level::Warn, format!("Couldn't change {}'s settings: {err:#}", e.name)),
    })
}

#[derive(Serialize)]
pub struct EmuChange {
    label: String,
    from: Option<String>,
    to: String,
}

#[derive(Serialize)]
pub struct EmulatorInfo {
    name: String,
    writable: bool,
    config: String,
    hardware: Hardware,
    recommended: Tier,
    /// The tier the current preset stands for (None for Custom or the panel off).
    tier: Option<Tier>,
    /// What Apply will change in the emulator.
    changes: Vec<EmuChange>,
    warnings: Vec<String>,
    has_backup: bool,
}

#[tauri::command]
pub fn emulator_info(state: State<'_, AppState>) -> Option<EmulatorInfo> {
    let s = state.lock();
    let (e, wanted) = emulator_plan(&s.settings)?;
    let changes = wanted
        .as_ref()
        .map(|(_, w)| emu::changes(&e, w).into_iter().map(|(st, from)| EmuChange { label: st.label.into(), from, to: st.shown }).collect())
        .unwrap_or_default();
    Some(EmulatorInfo {
        warnings: emu::warnings(&e, &s.settings.perf, s.settings.screen_height),
        config: e.per_game().display().to_string(),
        has_backup: e.has_backup(),
        recommended: emu::recommend(hardware()),
        hardware: hardware().clone(),
        tier: wanted.map(|(t, _)| t),
        name: e.name,
        writable: e.writable,
        changes,
    })
}

#[tauri::command]
pub fn restore_emulator(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    let s = state.lock();
    let e = s.settings.merged_output().and_then(|o| emu::for_output(&o)).ok_or("no emulator found for the output folder")?;
    emu::restore(&e).map_err(|e| format!("{e:#}"))?;
    drop(s);
    log(&app, Level::Info, format!("Restored {}'s settings for Age of Calamity", e.name));
    changed(&app);
    Ok(())
}
