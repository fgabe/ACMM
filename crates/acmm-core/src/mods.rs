//! The mod library: installing, listing, scanning and removing mods.
//!
//! Every installed mod lives in `<app dir>/mods/<id>/`, laid out like an emulator mod
//! (`romfs/`, `exefs/`), next to an `acmm.json` metadata file. Loose asset files are
//! always normalised into `romfs/asset/data/`.
//!
//! A mod with options (e.g. 720p / 1080p / 1440p variants from one download) keeps each
//! option in `options/<dir>/` with the same layout; only the active one is merged.

use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

use super::config::{mods_dir, read_json, read_or_set_aside, write_json};
use super::ktid::Ktid;

const META_FILE: &str = "acmm.json";
const IMAGE_EXTS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModMeta {
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub url: String,
    pub category: String,
    /// File name of the preview image inside the mod folder.
    pub preview: Option<String>,
    /// Where it was installed from.
    pub source: String,
    pub installed_at: u64,
    /// Alternative contents; empty means the content sits at the mod root.
    pub options: Vec<ModOption>,
    pub active_option: usize,
    /// The options are parts that can be on together (like an outfit and a weapon), not
    /// variants to pick one of.
    pub parts: bool,
    /// Parts switched off, by option folder.
    pub parts_off: Vec<String>,
    pub gamebanana: Option<GbLink>,
}

impl ModMeta {
    /// Which options are in use, in priority order.
    pub fn active_options(&self) -> Vec<usize> {
        if self.parts {
            (0..self.options.len()).filter(|&i| !self.parts_off.contains(&self.options[i].dir)).collect()
        } else if self.options.is_empty() {
            Vec::new()
        } else {
            vec![self.active_option.min(self.options.len() - 1)]
        }
    }

    /// Compact form of the option choice, to tell whether it changed since the last apply.
    pub fn selection(&self) -> String {
        if self.parts { format!("parts-off:{}", self.parts_off.join(",")) } else { self.active_option.to_string() }
    }

    /// Changes whenever this mod would merge differently: updated, or other options in use.
    pub fn stamp(&self, id: &str) -> String {
        let options: Vec<&str> = self.active_options().into_iter().map(|i| self.options[i].dir.as_str()).collect();
        format!("{id}@{} {}", self.installed_at, options.join(","))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ModOption {
    pub label: String,
    /// Folder name under `options/`.
    pub dir: String,
    /// GameBanana file this option was installed from.
    pub gb_file: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GbLink {
    pub mod_id: u64,
    /// The page's last-modified time when it was installed or updated; newer means an update.
    pub modified: i64,
}

/// Where a prepared install goes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InstallTarget {
    /// A new mod. Several chosen candidates become its options.
    New,
    /// Extra options on an existing mod; with `part`, parts used together with the others.
    AddOption {
        id: String,
        #[serde(default)]
        part: bool,
    },
    /// Replace one option's content (or the whole content of a mod without options).
    Replace { id: String, option: usize },
}

#[derive(Debug, Clone, Default)]
pub struct ModContents {
    /// Replacement assets, keyed by KTID.
    pub data: BTreeMap<Ktid, PathBuf>,
    /// `.rdb` files shipped by the mod (file name -> path).
    pub rdbs: BTreeMap<String, PathBuf>,
    /// Every other file, keyed by its path relative to the mod root (`romfs/...`, `exefs/...`).
    pub files: BTreeMap<String, PathBuf>,
    pub warnings: Vec<String>,
    pub total_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct InstalledMod {
    pub id: String,
    pub dir: PathBuf,
    pub meta: ModMeta,
    pub contents: ModContents,
}

impl InstalledMod {
    pub fn preview_path(&self) -> Option<PathBuf> {
        self.meta.preview.as_ref().map(|p| self.dir.join(p)).filter(|p| p.is_file())
    }

    pub fn save_meta(&self) -> Result<()> {
        write_json(&self.dir.join(META_FILE), &self.meta)
    }

    pub fn set_active_option(&mut self, index: usize) -> Result<()> {
        ensure!(index < self.meta.options.len(), "no such option");
        self.meta.active_option = index;
        self.save_meta()?;
        self.contents = scan_active(&self.dir, &self.meta);
        Ok(())
    }

    /// Switch one part on or off.
    pub fn set_part(&mut self, index: usize, on: bool) -> Result<()> {
        ensure!(self.meta.parts, "this mod's options aren't parts");
        let dir = self.meta.options.get(index).context("no such option")?.dir.clone();
        let mut meta = self.meta.clone();
        meta.parts_off.retain(|d| d != &dir);
        if !on {
            meta.parts_off.push(dir);
            meta.parts_off.sort(); // The same choice always reads the same.
            ensure!(!meta.active_options().is_empty(), "keep at least one part on, or turn the whole mod off");
        }
        self.meta = meta;
        self.save_meta()?;
        self.contents = scan_active(&self.dir, &self.meta);
        Ok(())
    }

    /// Go back to a choice [`ModMeta::selection`] described; options removed since stay out of it.
    pub fn restore_selection(&mut self, selection: &str) -> Result<()> {
        match selection.strip_prefix("parts-off:") {
            Some(off) => {
                self.meta.parts = true;
                self.meta.parts_off = off.split(',').filter(|d| self.meta.options.iter().any(|o| o.dir == *d)).map(String::from).collect();
            }
            None => {
                self.meta.parts = false;
                self.meta.parts_off.clear();
                self.meta.active_option = selection.parse().unwrap_or(0);
            }
        }
        self.save_meta()?;
        self.contents = scan_active(&self.dir, &self.meta);
        Ok(())
    }

    /// Use the options as parts (all on) or as variants (pick one).
    pub fn set_parts_mode(&mut self, parts: bool) -> Result<()> {
        self.meta.parts = parts;
        self.meta.parts_off.clear();
        self.save_meta()?;
        self.contents = scan_active(&self.dir, &self.meta);
        Ok(())
    }

    pub fn remove_option(&mut self, index: usize) -> Result<()> {
        ensure!(index < self.meta.options.len(), "no such option");
        ensure!(self.meta.options.len() > 1, "a mod needs at least one option; uninstall it instead");
        let opt = self.meta.options.remove(index);
        if self.meta.active_option >= index && self.meta.active_option > 0 {
            self.meta.active_option -= 1;
        }
        self.meta.parts_off.retain(|d| d != &opt.dir);
        if self.meta.parts && self.meta.active_options().is_empty() {
            self.meta.parts_off.clear();
        }
        self.save_meta()?;
        let _ = std::fs::remove_dir_all(self.dir.join("options").join(&opt.dir));
        self.contents = scan_active(&self.dir, &self.meta);
        Ok(())
    }
}

impl InstalledMod {
    /// [`content_keys`] of each option (or of the content, for a mod without options).
    pub fn option_keys(&self) -> Vec<BTreeSet<String>> {
        if self.meta.options.is_empty() {
            return vec![content_keys(&self.contents)];
        }
        self.meta.options.iter().map(|o| content_keys(&scan_mod(&self.dir.join("options").join(&o.dir)))).collect()
    }

    /// Several variants that change entirely different things: parts installed as variants,
    /// so only one of them can be on.
    pub fn options_look_like_parts(&self) -> bool {
        !self.meta.parts && all_parts(&self.option_keys())
    }
}

/// Folders holding the content in use (`romfs/`, `exefs/`): the mod root, the chosen
/// variant, or every part that's on.
fn active_roots(dir: &Path, meta: &ModMeta) -> Vec<PathBuf> {
    if meta.options.is_empty() {
        return vec![dir.to_path_buf()];
    }
    meta.active_options().into_iter().map(|i| dir.join("options").join(&meta.options[i].dir)).collect()
}

/// The content in use; with several parts on, the first part wins any file they share.
fn scan_active(dir: &Path, meta: &ModMeta) -> ModContents {
    let mut all = ModContents::default();
    for root in active_roots(dir, meta) {
        let c = scan_mod(&root);
        for (k, p) in c.data {
            all.data.entry(k).or_insert(p);
        }
        for (k, p) in c.rdbs {
            all.rdbs.entry(k).or_insert(p);
        }
        for (k, p) in c.files {
            all.files.entry(k).or_insert(p);
        }
        all.warnings.extend(c.warnings);
        all.total_bytes += c.total_bytes;
    }
    all
}

/// What a mod's content changes: asset KTIDs and file paths. Two downloads from one page
/// that change some of the same things are variants of one mod; ones that share nothing
/// are separate parts meant to be used together.
pub fn content_keys(c: &ModContents) -> BTreeSet<String> {
    c.data.keys().map(|k| format!("asset:{k}")).chain(c.files.keys().map(|f| f.to_lowercase())).collect()
}

/// [`content_keys`] of a candidate that hasn't been installed yet.
pub fn candidate_keys(c: &Candidate) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    let mut add = |root: &Path, prefix: &str, loose: bool| {
        for e in walk(WalkDir::new(root)).filter_map(|e| e.ok()).filter(|e| e.file_type().is_file()) {
            let Ok(rel) = e.path().strip_prefix(root) else { continue };
            let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
            let is_asset = loose || (prefix == "romfs" && parts.len() == 3 && parts[0] == "asset" && (parts[1] == "data" || parts[1] == "patch"));
            match is_asset.then(|| Ktid::from_file_name(e.path())).flatten() {
                Some(k) => keys.insert(format!("asset:{k}")),
                None if parts.len() == 2 && parts[0] == "asset" && parts[1].ends_with(".rdb") => false,
                None => keys.insert(format!("{prefix}/{}", parts.join("/"))),
            };
        }
    };
    for (root, prefix) in [(&c.romfs, "romfs"), (&c.exefs, "exefs"), (&c.cheats, "cheats")] {
        if let Some(r) = root {
            add(r, prefix, false);
        }
    }
    if let Some(l) = &c.loose_data {
        add(l, "romfs", true);
    }
    keys
}

/// Whether two contents are separate parts: both change something, and nothing in common.
pub fn are_parts(a: &BTreeSet<String>, b: &BTreeSet<String>) -> bool {
    !a.is_empty() && !b.is_empty() && a.is_disjoint(b)
}

/// Several contents that are all parts of each other.
pub fn all_parts(keys: &[BTreeSet<String>]) -> bool {
    keys.len() > 1 && keys.iter().enumerate().all(|(i, a)| keys[i + 1..].iter().all(|b| are_parts(a, b)))
}

/// What can be told about a mod without its info file: its options are still there as folders.
fn meta_from_folder(dir: &Path, id: &str) -> ModMeta {
    let mut dirs: Vec<String> = std::fs::read_dir(dir.join("options"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    dirs.sort();
    let options = dirs.into_iter().map(|d| ModOption { label: d.clone(), dir: d, gb_file: None }).collect();
    ModMeta { name: id.into(), options, ..Default::default() }
}

pub fn load_library() -> Vec<InstalledMod> {
    let mut mods = Vec::new();
    let Ok(read) = std::fs::read_dir(mods_dir()) else { return mods };
    for entry in read.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().to_string();
        if id.starts_with(STAGING_PREFIX) {
            continue;
        }
        // Mods installed before the app was called ACMM.
        let old_meta = dir.join("aocmm.json");
        if old_meta.is_file() && !dir.join(META_FILE).exists() {
            let _ = std::fs::rename(&old_meta, dir.join(META_FILE));
        }
        let meta = read_or_set_aside(&dir.join(META_FILE), &format!("The details of the mod \"{id}\" couldn't be read, so its name, GameBanana link and chosen option are lost.")).unwrap_or_else(|| meta_from_folder(&dir, &id));
        let contents = scan_active(&dir, &meta);
        let mut m = InstalledMod { id, dir, meta, contents };
        // Fill in a missing category. Resolution/graphics mods guessed as "Performance"
        // before the Graphics category existed move over too.
        let guess = super::category::guess(&m.meta.name, &m.meta.description, Some(&m.contents));
        if m.meta.category.is_empty() || (m.meta.category == "Performance" && guess == "Graphics") {
            m.meta.category = guess;
            let _ = m.save_meta();
        }
        mods.push(m);
    }
    mods
}

/// Move mod folders out of an emulator's per-game mod folder so the emulator stops
/// loading them. They go to a sibling `ACMM-disabled-<folder>` folder, which emulators
/// don't scan. Returns where they went.
pub fn disable_emulator_mods(title_dir: &Path, folders: &[String]) -> Result<PathBuf> {
    let parent = title_dir.parent().context("emulator mod folder has no parent")?;
    let name = title_dir.file_name().context("bad emulator mod folder")?.to_string_lossy();
    let dest = parent.join(format!("ACMM-disabled-{name}"));
    std::fs::create_dir_all(&dest)?;
    for f in folders {
        ensure!(!f.contains(['/', '\\']) && f != ".." && !f.is_empty(), "invalid folder name {f}");
        let src = title_dir.join(f);
        ensure!(src.is_dir(), "{} no longer exists", src.display());
        let mut target = dest.join(f);
        let mut n = 2;
        while target.exists() {
            target = dest.join(format!("{f} ({n})"));
            n += 1;
        }
        std::fs::rename(&src, &target).with_context(|| format!("moving {}", src.display()))?;
    }
    Ok(dest)
}

pub fn remove_mod(m: &InstalledMod) -> Result<()> {
    let root = mods_dir();
    ensure!(m.dir.starts_with(&root) && m.dir != root, "refusing to delete {}", m.dir.display());
    // Out of the library in one step first, so a reload can't write into it mid-delete.
    let trash = root.join(format!("{STAGING_PREFIX}removed-{}", m.id));
    std::fs::rename(&m.dir, &trash).with_context(|| format!("deleting {}", m.dir.display()))?;
    std::fs::remove_dir_all(&trash).with_context(|| format!("deleting {}", m.dir.display()))
}

fn eq_ic(c: &Component, name: &str) -> bool {
    c.as_os_str().to_string_lossy().eq_ignore_ascii_case(name)
}

/// Everything under a folder except what macOS adds to zips: `__MACOSX` mirrors the whole mod
/// with tiny `._name` files that would pass for its own. Sorted, so a mod's variants come in
/// the same order on every system.
fn walk(w: WalkDir) -> walkdir::FilterEntry<walkdir::IntoIter, fn(&walkdir::DirEntry) -> bool> {
    w.sort_by_file_name().into_iter().filter_entry(|e| {
        let name = e.file_name().to_string_lossy();
        e.depth() == 0 || !(name == "__MACOSX" || name == ".DS_Store" || name.starts_with("._"))
    })
}

pub fn scan_mod(dir: &Path) -> ModContents {
    let mut c = ModContents::default();
    for entry in walk(WalkDir::new(dir)).filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let Ok(rel) = path.strip_prefix(dir) else { continue };
        let comps: Vec<Component> = rel.components().collect();
        if comps.len() < 2 || !(eq_ic(&comps[0], "romfs") || eq_ic(&comps[0], "exefs") || eq_ic(&comps[0], "cheats")) {
            continue;
        }
        c.total_bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);

        let in_asset = eq_ic(&comps[0], "romfs") && comps.len() >= 3 && eq_ic(&comps[1], "asset");
        if in_asset && comps.len() == 4 && (eq_ic(&comps[2], "data") || eq_ic(&comps[2], "patch")) {
            match Ktid::from_file_name(path) {
                Some(k) => {
                    c.data.insert(k, path.to_path_buf());
                }
                None => c.warnings.push(format!("Not an asset file name, ignored: {}", rel.display())),
            }
            continue;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
        if in_asset && comps.len() == 3 && name.to_lowercase().ends_with(".rdb") {
            c.rdbs.insert(name, path.to_path_buf());
            continue;
        }
        let key = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
        c.files.insert(key, path.to_path_buf());
    }
    c
}

/// One possible mod root inside a downloaded archive or folder.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub label: String,
    pub romfs: Option<PathBuf>,
    pub exefs: Option<PathBuf>,
    pub cheats: Option<PathBuf>,
    /// A folder of loose `0x????????.file` assets with no romfs around it.
    pub loose_data: Option<PathBuf>,
}

/// A source that has been unpacked and inspected, waiting for the user to confirm.
#[derive(Debug)]
pub struct PreparedInstall {
    pub source: PathBuf,
    pub candidates: Vec<Candidate>,
    pub meta: ModMeta,
    pub preview: Option<PathBuf>,
    /// Temporary extraction folder, deleted when this is dropped.
    temp: Option<PathBuf>,
}

impl Drop for PreparedInstall {
    fn drop(&mut self) {
        if let Some(t) = &self.temp {
            let _ = std::fs::remove_dir_all(t);
        }
    }
}

pub fn prepare_install(source: &Path) -> Result<PreparedInstall> {
    let (root, temp) = if source.is_dir() {
        (source.to_path_buf(), None)
    } else {
        let temp = super::config::cache_dir().join(format!("extract-{}", unique_suffix()));
        std::fs::create_dir_all(&temp)?;
        if let Err(e) = extract_archive(source, &temp) {
            let _ = std::fs::remove_dir_all(&temp);
            return Err(e);
        }
        (temp.clone(), Some(temp))
    };

    let candidates = find_candidates(&root);
    let stem = source.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let mut meta = ModMeta { name: clean_name(&stem), source: source.display().to_string(), ..Default::default() };
    // A folder inside the archive usually carries the real mod name ("Mod/romfs").
    if candidates.len() == 1 && candidates[0].label != "." {
        meta.name = clean_name(candidates[0].label.split('/').next().unwrap_or(&stem));
    }
    if let Some(text) = find_readme(&root) {
        meta.description = text;
    }
    meta.category = super::category::guess(&meta.name, &meta.description, None);
    // Mods packaged by ACMM (or copied out of a library) carry their info in acmm.json.
    if let Some(packed) = find_packaged_meta(&root, &candidates) {
        for (dst, src) in [
            (&mut meta.name, packed.name),
            (&mut meta.version, packed.version),
            (&mut meta.author, packed.author),
            (&mut meta.description, packed.description),
            (&mut meta.url, packed.url),
            (&mut meta.category, packed.category),
        ] {
            if !src.trim().is_empty() {
                *dst = src;
            }
        }
    }
    let preview = find_preview(&root);
    let prepared = PreparedInstall { source: source.to_path_buf(), candidates, meta, preview, temp };
    if prepared.candidates.is_empty() {
        bail!("No Age of Calamity mod found in {} (expected a romfs/ or exefs/ folder, or 0x????????.file assets)", source.display());
    }
    Ok(prepared)
}

/// Copy the chosen candidates into the library and return the mod's id.
/// `gb_file` is the GameBanana file the archive came from, if any.
pub fn commit_install(prepared: &PreparedInstall, chosen: &[usize], meta: ModMeta, target: InstallTarget, gb_file: Option<u64>) -> Result<String> {
    ensure!(!chosen.is_empty(), "nothing selected to install");
    let cands: Vec<&Candidate> = chosen
        .iter()
        .map(|&i| prepared.candidates.get(i).context("invalid option"))
        .collect::<Result<_>>()?;
    match target {
        InstallTarget::New => install_new(prepared, &cands, meta, gb_file),
        InstallTarget::AddOption { id, part } => {
            let mut m = load_one(&id)?;
            // The copying, which can fail, comes before anything in the mod changes.
            let new: Vec<ModOption> = cands.iter().map(|c| new_option(prepared, c, gb_file)).collect();
            let dir = |o: &ModOption| m.dir.join("options").join(&o.dir);
            if let Err(e) = cands.iter().zip(&new).try_for_each(|(c, o)| copy_candidate(c, &dir(o))) {
                for o in &new {
                    let _ = std::fs::remove_dir_all(dir(o));
                }
                let _ = std::fs::remove_dir(m.dir.join("options")); // Only if it's empty.
                return Err(e);
            }
            if m.meta.options.is_empty() {
                convert_to_options(&mut m)?;
            }
            let first_new = m.meta.options.len();
            m.meta.options.extend(new);
            // A new part goes on beside the others; a new variant becomes the chosen one.
            if part {
                m.meta.parts = true;
            }
            if !m.meta.parts {
                m.meta.active_option = first_new;
            }
            if meta.gamebanana.is_some() {
                m.meta.gamebanana = meta.gamebanana.clone();
            }
            m.save_meta()?;
            Ok(m.id)
        }
        InstallTarget::Replace { id, option } => {
            let mut m = load_one(&id)?;
            let c = cands[0];
            let root = if m.meta.options.is_empty() {
                m.dir.clone()
            } else {
                let opt = m.meta.options.get_mut(option).context("no such option")?;
                opt.gb_file = gb_file.or(opt.gb_file);
                m.dir.join("options").join(&opt.dir)
            };
            replace_content(c, &root)?;
            if !meta.version.is_empty() {
                m.meta.version = meta.version.clone();
            }
            if meta.gamebanana.is_some() {
                m.meta.gamebanana = meta.gamebanana.clone();
            }
            m.meta.installed_at = now_secs();
            m.save_meta()?;
            Ok(m.id)
        }
    }
}

/// Put a candidate in place of what's in `root`. If anything fails, `root` stays as it was.
fn replace_content(c: &Candidate, root: &Path) -> Result<()> {
    const SUBS: [&str; 3] = ["romfs", "exefs", "cheats"];
    let (new, old) = (root.join(".new"), root.join(".old"));
    // An earlier update that failed or was killed may have left the mod's only copy in there.
    for sub in SUBS.iter().filter(|s| old.join(s).exists() && !root.join(s).exists()) {
        std::fs::rename(old.join(sub), root.join(sub))?;
    }
    for d in [&new, &old] {
        if d.exists() {
            std::fs::remove_dir_all(d)?;
        }
    }
    let move_subs = |from: &Path, to: &Path| -> Result<()> {
        std::fs::create_dir_all(to)?;
        for sub in SUBS.iter().filter(|s| from.join(s).exists()) {
            std::fs::rename(from.join(sub), to.join(sub)).with_context(|| format!("replacing {}", root.join(sub).display()))?;
        }
        Ok(())
    };
    let result = copy_candidate(c, &new).and_then(|()| {
        move_subs(root, &old).and_then(|()| move_subs(&new, root)).inspect_err(|_| {
            for sub in SUBS.iter().filter(|s| old.join(s).exists()) {
                let _ = std::fs::remove_dir_all(root.join(sub));
                let _ = std::fs::rename(old.join(sub), root.join(sub));
            }
        })
    });
    let _ = std::fs::remove_dir_all(&new);
    if result.is_ok() {
        let _ = std::fs::remove_dir_all(&old);
    } else {
        let _ = std::fs::remove_dir(&old); // Kept if something couldn't be put back.
    }
    result
}

/// Delete unpacked archives and half-made mods left behind when the app was killed, and
/// GameBanana downloads (the library has its own copy). Only old ones: another ACMM (or its
/// command line) may be installing right now.
pub fn remove_leftovers() {
    const DAY: std::time::Duration = std::time::Duration::from_secs(24 * 3600);
    let cache = super::config::cache_dir();
    for (dir, prefixes) in [(mods_dir(), &[STAGING_PREFIX][..]), (cache.join("downloads"), &[""][..]), (cache, &["extract-", "package-", "testmod-"][..])] {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let ours = prefixes.iter().any(|p| e.file_name().to_string_lossy().starts_with(p));
            let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d > DAY));
            if ours && old {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

fn install_new(prepared: &PreparedInstall, cands: &[&Candidate], meta: ModMeta, gb_file: Option<u64>) -> Result<String> {
    let id = format!("{}-{}", slug(&meta.name), unique_suffix());
    let dest = staging_dir(&id);
    std::fs::create_dir_all(&dest)?;

    let result = (|| -> Result<()> {
        let mut meta = meta.clone();
        meta.options.clear();
        meta.active_option = 0;
        if cands.len() == 1 && gb_file.is_none() {
            copy_candidate(cands[0], &dest)?;
        } else {
            for c in cands {
                let opt = new_option(prepared, c, gb_file);
                copy_candidate(c, &dest.join("options").join(&opt.dir))?;
                meta.options.push(opt);
            }
            // Folders that change different things (gear + tunic) are parts, used together.
            meta.parts = all_parts(&cands.iter().map(|c| candidate_keys(c)).collect::<Vec<_>>());
            meta.parts_off.clear();
        }
        meta.installed_at = now_secs();
        if meta.category.is_empty() {
            meta.category = super::category::guess(&meta.name, &meta.description, Some(&scan_active(&dest, &meta)));
        }
        if let Some(preview) = &prepared.preview {
            let ext = preview.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            let name = format!("preview.{ext}");
            std::fs::copy(preview, dest.join(&name))?;
            meta.preview = Some(name);
        }
        write_json(&dest.join(META_FILE), &meta)?;
        publish_staged(&id)
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&dest);
        return Err(e);
    }
    Ok(id)
}

/// New mods are built under a hidden name and renamed into place once complete, so a
/// library reload never sees a half-written mod (and saves default info over it).
const STAGING_PREFIX: &str = ".staging-";

fn staging_dir(id: &str) -> PathBuf {
    mods_dir().join(format!("{STAGING_PREFIX}{id}"))
}

fn publish_staged(id: &str) -> Result<()> {
    std::fs::rename(staging_dir(id), mods_dir().join(id)).with_context(|| format!("finishing the install of {id}"))
}

fn load_one(id: &str) -> Result<InstalledMod> {
    ensure!(!id.contains(['/', '\\']) && !id.contains(".."), "invalid mod id");
    let dir = mods_dir().join(id);
    let meta: ModMeta = read_json(&dir.join(META_FILE))?;
    let contents = scan_active(&dir, &meta);
    Ok(InstalledMod { id: id.to_string(), dir, meta, contents })
}

/// Move a plain mod's content into `options/` so more options can sit beside it.
fn convert_to_options(m: &mut InstalledMod) -> Result<()> {
    let opt = ModOption { label: if m.meta.version.is_empty() { "Original".into() } else { format!("Original ({})", m.meta.version) }, dir: format!("opt-{}", unique_suffix()), gb_file: None };
    let dest = m.dir.join("options").join(&opt.dir);
    std::fs::create_dir_all(&dest)?;
    for sub in ["romfs", "exefs", "cheats"] {
        let p = m.dir.join(sub);
        if p.exists() {
            std::fs::rename(&p, dest.join(sub))?;
        }
    }
    m.meta.options.push(opt);
    m.meta.active_option = 0;
    Ok(())
}

/// The name a candidate gets as an option: its folder, or the archive's name.
fn candidate_label(prepared: &PreparedInstall, c: &Candidate) -> String {
    if c.label == "." {
        clean_name(&prepared.source.file_stem().unwrap_or_default().to_string_lossy())
    } else {
        clean_name(c.label.rsplit('/').next().unwrap_or(&c.label))
    }
}

fn new_option(prepared: &PreparedInstall, c: &Candidate, gb_file: Option<u64>) -> ModOption {
    ModOption { label: candidate_label(prepared, c), dir: format!("opt-{}", unique_suffix()), gb_file }
}

fn copy_candidate(c: &Candidate, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    if let Some(romfs) = &c.romfs {
        copy_tree(romfs, &dest.join("romfs"))?;
    }
    if let Some(exefs) = &c.exefs {
        copy_tree(exefs, &dest.join("exefs"))?;
    }
    if let Some(cheats) = &c.cheats {
        copy_tree(cheats, &dest.join("cheats"))?;
    }
    if let Some(loose) = &c.loose_data {
        copy_tree(loose, &dest.join("romfs/asset/data"))?;
    }
    Ok(())
}

/// Whether a file name is a loose game asset: `0x1234abcd.file`, or the `1234abcd.g1t`
/// style that extraction tools produce (8 hex digits, then the real extension).
fn is_asset_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    let hex = stem.strip_prefix("0x").or_else(|| stem.strip_prefix("0X")).unwrap_or(stem);
    hex.len() == 8 && hex.chars().all(|c| c.is_ascii_hexdigit()) && (stem.len() == 10 || name.contains('.'))
}

/// `acmm.json` next to a candidate or in one of its parent folders (up to the archive root).
fn find_packaged_meta(root: &Path, candidates: &[Candidate]) -> Option<ModMeta> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for c in candidates {
        let start = c.romfs.as_ref().or(c.exefs.as_ref()).or(c.loose_data.as_ref())?;
        let mut d = start.parent();
        while let Some(dir) = d {
            dirs.push(dir.to_path_buf());
            if dir == root || !dir.starts_with(root) {
                break;
            }
            d = dir.parent();
        }
    }
    dirs.push(root.to_path_buf());
    dirs.iter().find_map(|d| read_json::<ModMeta>(&d.join(META_FILE)).ok())
}

fn has_asset_files(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|rd| rd.flatten().any(|e| e.path().is_file() && is_asset_name(&e.file_name().to_string_lossy())))
        .unwrap_or(false)
}

fn child_ic(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name) && e.path().is_dir())
        .map(|e| e.path())
}

fn find_candidates(root: &Path) -> Vec<Candidate> {
    let label = |p: &Path| {
        let rel = p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('\\', "/");
        if rel.is_empty() { ".".to_string() } else { rel }
    };
    let mut out: Vec<Candidate> = Vec::new();

    // A folder that *is* a romfs.
    if root.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("romfs")) {
        out.push(Candidate { label: ".".into(), romfs: Some(root.to_path_buf()), exefs: None, cheats: None, loose_data: None });
        return out;
    }

    let mut walker = walk(WalkDir::new(root).max_depth(8));
    while let Some(Ok(entry)) = walker.next() {
        if !entry.file_type().is_dir() {
            continue;
        }
        let dir = entry.path();
        let romfs = child_ic(dir, "romfs");
        let exefs = child_ic(dir, "exefs");
        let cheats = child_ic(dir, "cheats");
        if romfs.is_some() || exefs.is_some() {
            // Mods run through the old command-line merger keep their assets in `data/` next to `romfs/`.
            let loose = child_ic(dir, "data").filter(|d| has_asset_files(d));
            out.push(Candidate { label: label(dir), romfs, exefs, cheats, loose_data: loose });
            walker.skip_current_dir();
            continue;
        }
        if dir.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("asset")) {
            // A bare `asset/` folder: its parent stands in for romfs.
            let parent = dir.parent().unwrap_or(root);
            out.push(Candidate { label: label(parent), romfs: Some(parent.to_path_buf()), exefs: None, cheats: None, loose_data: None });
            walker.skip_current_dir();
            continue;
        }
        if has_asset_files(dir) {
            // `Mod Name/data/…`: the mod is named after the folder holding `data`.
            let named = if dir.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("data")) && dir != root {
                dir.parent().unwrap_or(dir)
            } else {
                dir
            };
            out.push(Candidate { label: label(named), romfs: None, exefs: None, cheats: None, loose_data: Some(dir.to_path_buf()) });
            walker.skip_current_dir();
        }
    }
    out
}

fn find_preview(root: &Path) -> Option<PathBuf> {
    let mut images: Vec<PathBuf> = walk(WalkDir::new(root).max_depth(6))
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter(|e| !e.path().components().any(|c| eq_ic(&c, "romfs") || eq_ic(&c, "exefs")))
        .map(|e| e.into_path())
        .filter(|p| {
            p.extension()
                .is_some_and(|x| IMAGE_EXTS.contains(&x.to_string_lossy().to_lowercase().as_str()))
        })
        .collect();
    images.sort_by_key(|p| {
        let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        let preferred = ["preview", "thumb", "cover", "icon", "banner"].iter().any(|k| n.contains(k));
        (!preferred, p.components().count(), n)
    });
    images.into_iter().next()
}

fn find_readme(root: &Path) -> Option<String> {
    let path = walk(WalkDir::new(root).max_depth(3))
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .find(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            (n.ends_with(".txt") || n.ends_with(".md")) && (n.contains("readme") || n.contains("info") || n.contains("description"))
        })?;
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    Some(text.chars().take(4000).collect::<String>().trim().to_string())
}

fn extract_archive(src: &Path, dest: &Path) -> Result<()> {
    let ext = src.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    match ext.as_str() {
        "zip" => {
            let file = std::fs::File::open(src)?;
            let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).context("not a valid zip file")?;
            zip.extract(dest).context("extracting zip")?;
        }
        "7z" => {
            sevenz_rust2::decompress_file(src, dest).map_err(|e| anyhow::anyhow!("extracting 7z: {e}"))?;
        }
        "rar" => extract_rar(src, dest)?,
        _ => bail!("Unsupported file type .{ext}. Use a .zip, .7z or .rar archive, or a folder."),
    }
    Ok(())
}

/// The RAR format is closed, so this uses whichever tool the system has. Windows 10 and later ship one.
fn extract_rar(src: &Path, dest: &Path) -> Result<()> {
    let dest_str = dest.to_string_lossy();
    let src_str = src.to_string_lossy();
    let out_flag = format!("-o{dest_str}");
    // An empty password, so a locked archive fails instead of asking for one.
    let attempts: &[(&str, &[&str])] = &[
        ("unrar", &["x", "-y", "-idq", "-p-", &src_str, &dest_str]),
        ("7z", &["x", "-y", "-p", &out_flag, &src_str]),
        ("7zz", &["x", "-y", "-p", &out_flag, &src_str]),
        ("bsdtar", &["-xf", &src_str, "-C", &dest_str]),
        // Windows' own tar is bsdtar.
        ("tar", &["-xf", &src_str, "-C", &dest_str]),
    ];
    let mut could_read = false;
    for (bin, args) in attempts {
        // Don't mistake what a failed tool left behind for the next one's work.
        std::fs::remove_dir_all(dest)?;
        std::fs::create_dir_all(dest)?;
        let mut cmd = crate::process::command(bin);
        cmd.args(*args).stdin(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let Ok(out) = cmd.output() else { continue };
        // bsdtar calls a cut-off archive a success, without extracting anything.
        if out.status.success() && std::fs::read_dir(dest)?.next().is_some() {
            return Ok(());
        }
        // GNU tar is on every Linux and never reads RAR.
        could_read |= cfg!(windows) || *bin != "tar";
    }
    if could_read {
        bail!("Couldn't open this .rar. It may be damaged, incomplete or password-protected. Try downloading it again, or extract it yourself and install the folder.");
    }
    bail!("Opening .rar files needs `unrar`, `7z` or `bsdtar`. Install one of them, or extract the file yourself and install the folder.")
}

pub fn copy_tree(src: &Path, dest: &Path) -> Result<()> {
    for entry in walk(WalkDir::new(src)) {
        let entry = entry?;
        let rel = entry.path().strip_prefix(src)?;
        let target = dest.join(rel);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&target)?;
        } else if entry.file_type().is_file() {
            if let Some(p) = target.parent() {
                std::fs::create_dir_all(p)?;
            }
            std::fs::copy(entry.path(), &target).with_context(|| format!("copying {}", entry.path().display()))?;
        }
    }
    Ok(())
}

fn clean_name(s: &str) -> String {
    let s = s.replace(['_', '-'], " ");
    let s = s.trim().trim_start_matches(['[', '(']).trim_end_matches([']', ')']);
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() { "Unnamed mod".into() } else { s }
}

fn slug(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    let out = out.trim_matches('-');
    let out: String = out.chars().take(40).collect();
    if out.is_empty() { "mod".into() } else { out }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn unique_suffix() -> String {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{:x}{n:x}", (nanos as u64) ^ (std::process::id() as u64) << 48)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stamp_follows_what_would_be_merged() {
        let option = |dir: &str| ModOption { dir: dir.into(), ..Default::default() };
        let mut meta = ModMeta { options: vec![option("a"), option("b")], ..Default::default() };
        let mut seen = vec![meta.stamp("m")];
        meta.active_option = 1;
        seen.push(meta.stamp("m"));
        meta.parts = true;
        seen.push(meta.stamp("m"));
        meta.options.push(option("c")); // A part added later is on.
        seen.push(meta.stamp("m"));
        meta.installed_at = 5;
        seen.push(meta.stamp("m"));
        seen.push(meta.stamp("n"));
        assert_eq!(seen.iter().collect::<std::collections::HashSet<_>>().len(), seen.len(), "{seen:?}");
        meta.name = "Renamed".into();
        assert_eq!(&meta.stamp("n"), seen.last().unwrap());
    }

    #[test]
    fn opens_rar_and_refuses_a_cut_off_one() {
        let rar = include_bytes!("../test-data/mod.rar");
        let tmp = std::env::temp_dir().join(format!("acmm-rar-{}", unique_suffix()));
        let out = tmp.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let (whole, cut) = (tmp.join("mod.rar"), tmp.join("cut.rar"));
        std::fs::write(&whole, rar).unwrap();
        std::fs::write(&cut, &rar[..90]).unwrap();
        match extract_archive(&whole, &out) {
            Ok(()) => {
                assert_eq!(std::fs::read(out.join("My Mod/romfs/asset/data/0x8d932507.file")).unwrap(), b"IDRK-test");
                let e = extract_archive(&cut, &out).unwrap_err().to_string();
                assert!(e.contains("damaged"), "{e}");
                assert!(std::fs::read_dir(&out).unwrap().next().is_none(), "the first mod's files are still there");
            }
            // Windows has its own tool; a bare Linux may have none that reads RAR.
            Err(e) if cfg!(windows) => panic!("{e}"),
            Err(_) => {}
        }
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn variants_come_in_name_order() {
        let tmp = std::env::temp_dir().join(format!("acmm-order-{}", unique_suffix()));
        let names = ["m", "c", "z", "a", "k", "b", "y", "d"];
        for n in names {
            std::fs::create_dir_all(tmp.join(n).join("romfs/asset")).unwrap();
        }
        let found: Vec<String> = find_candidates(&tmp).into_iter().map(|c| c.label).collect();
        std::fs::remove_dir_all(&tmp).unwrap();
        assert_eq!(found, ["a", "b", "c", "d", "k", "m", "y", "z"]);
    }

    #[test]
    fn tells_parts_from_variants() {
        let tmp = std::env::temp_dir().join(format!("acmm-parts-{}", unique_suffix()));
        // Gear and tunic change different assets; the long/short hair dresses the same ones.
        for (dir, ktids) in [("Collection/Gear", [1u32, 2]), ("Collection/Tunic", [3, 4]), ("Dress/Long", [5, 6]), ("Dress/Short", [5, 6])] {
            let d = tmp.join(dir).join("romfs/asset/data");
            std::fs::create_dir_all(&d).unwrap();
            for k in ktids {
                std::fs::write(d.join(format!("0x{k:08x}.file")), [k as u8; 4]).unwrap();
            }
        }
        let keys = |dir: &str| {
            let p = prepare_install(&tmp.join(dir)).unwrap();
            p.candidates.iter().flat_map(candidate_keys).collect::<BTreeSet<_>>()
        };
        assert!(are_parts(&keys("Collection/Gear"), &keys("Collection/Tunic")));
        assert!(!are_parts(&keys("Dress/Long"), &keys("Dress/Short")));
        assert_eq!(keys("Collection/Gear"), ["asset:0x00000001", "asset:0x00000002"].map(String::from).into());

        // An archive holding both parts installs as one mod with both on.
        let ktids = |m: &InstalledMod| m.contents.data.keys().map(|k| k.0).collect::<Vec<_>>();
        let prep = prepare_install(&tmp.join("Collection")).unwrap();
        let id = commit_install(&prep, &[0, 1], prep.meta.clone(), InstallTarget::New, None).unwrap();
        let mut m = load_one(&id).unwrap();
        assert!(m.meta.parts && !m.options_look_like_parts());
        assert_eq!(ktids(&m), [1, 2, 3, 4]);
        let gear = m.meta.options.iter().position(|o| o.label == "Gear").unwrap();
        m.set_part(gear, false).unwrap();
        assert_eq!(ktids(&load_one(&id).unwrap()), [3, 4]);
        assert!(m.set_part(1 - gear, false).is_err(), "one part stays on");
        m.set_part(gear, true).unwrap();
        assert_eq!(ktids(&m), [1, 2, 3, 4]);

        // Variants stay pick-one.
        let dress = prepare_install(&tmp.join("Dress")).unwrap();
        let did = commit_install(&dress, &[0, 1], dress.meta.clone(), InstallTarget::New, None).unwrap();
        let d = load_one(&did).unwrap();
        assert!(!d.meta.parts && d.contents.data.len() == 2);

        // Parts installed one file at a time, first as variants, get flagged; switching fixes it.
        let one = prepare_install(&tmp.join("Collection/Gear")).unwrap();
        let oid = commit_install(&one, &[0], one.meta.clone(), InstallTarget::New, Some(1)).unwrap();
        let two = prepare_install(&tmp.join("Collection/Tunic")).unwrap();
        commit_install(&two, &[0], two.meta.clone(), InstallTarget::AddOption { id: oid.clone(), part: false }, Some(2)).unwrap();
        let mut o = load_one(&oid).unwrap();
        assert!(o.options_look_like_parts());
        o.set_parts_mode(true).unwrap();
        assert_eq!(ktids(&o), [1, 2, 3, 4]);
        // Adding as a part turns parts on by itself.
        let three = prepare_install(&tmp.join("Collection/Tunic")).unwrap();
        let pid = commit_install(&one, &[0], one.meta.clone(), InstallTarget::New, Some(1)).unwrap();
        commit_install(&three, &[0], three.meta.clone(), InstallTarget::AddOption { id: pid.clone(), part: true }, Some(2)).unwrap();
        assert_eq!(ktids(&load_one(&pid).unwrap()), [1, 2, 3, 4]);
        for id in [id, did, oid, pid] {
            remove_mod(&load_one(&id).unwrap()).unwrap();
        }
        std::fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn finds_nested_options() {
        let tmp = std::env::temp_dir().join(format!("acmm-test-{}", unique_suffix()));
        std::fs::create_dir_all(tmp.join("Mod/Option A/romfs/asset/data")).unwrap();
        std::fs::create_dir_all(tmp.join("Mod/Option B/romfs/asset/data")).unwrap();
        std::fs::create_dir_all(tmp.join("Other/asset")).unwrap();
        std::fs::create_dir_all(tmp.join("Loose")).unwrap();
        std::fs::write(tmp.join("Loose/0x00000001.file"), b"x").unwrap();
        std::fs::create_dir_all(tmp.join("Hollow_Terrako/data")).unwrap();
        std::fs::write(tmp.join("Hollow_Terrako/data/8d932507.g1m"), b"x").unwrap();
        let c = find_candidates(&tmp);
        let labels: Vec<_> = c.iter().map(|c| c.label.as_str()).collect();
        assert!(labels.contains(&"Mod/Option A") && labels.contains(&"Mod/Option B"));
        assert!(labels.contains(&"Other") && labels.contains(&"Loose"));
        assert!(labels.contains(&"Hollow_Terrako"), "hex-named assets in data/ are found: {labels:?}");
        assert!(is_asset_name("8d932507.g1m") && is_asset_name("0x8d932507.file") && is_asset_name("0x8d932507"));
        assert!(!is_asset_name("readme.txt") && !is_asset_name("12345678") && !is_asset_name("deadbeefcafe.g1t"));
        std::fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    #[cfg(unix)] // Only there can a folder's date be set with std.
    fn old_downloads_are_deleted() {
        let downloads = crate::config::cache_dir().join("downloads");
        let (old, new) = (downloads.join(format!("1{}", unique_suffix())), downloads.join(format!("2{}", unique_suffix())));
        for d in [&old, &new] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("mod.zip"), b"x").unwrap();
        }
        let two_days_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(48 * 3600);
        std::fs::File::open(&old).unwrap().set_modified(two_days_ago).unwrap();
        remove_leftovers();
        assert!(!old.exists() && new.join("mod.zip").is_file());
        std::fs::remove_dir_all(new).unwrap();
    }

    #[test]
    fn an_update_after_a_killed_one_keeps_the_only_copy() {
        let tmp = std::env::temp_dir().join(format!("acmm-old-{}", unique_suffix()));
        let root = tmp.join("mod");
        std::fs::create_dir_all(root.join(".old/romfs")).unwrap();
        std::fs::write(root.join(".old/romfs/a.bin"), b"only copy").unwrap();
        // The next update fails too: its source is gone.
        let gone = Candidate { label: "x".into(), romfs: Some(tmp.join("gone")), exefs: None, cheats: None, loose_data: None };
        assert!(replace_content(&gone, &root).is_err());
        assert_eq!(std::fs::read(root.join("romfs/a.bin")).unwrap(), b"only copy");
        std::fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn files_macos_adds_are_not_the_mod() {
        let tmp = std::env::temp_dir().join(format!("acmm-mac-{}", unique_suffix()));
        for (f, data) in [("__MACOSX/Mod/romfs/asset/._X.rdb", "junk"), ("Mod/romfs/asset/X.rdb", "real"), ("Mod/romfs/asset/._X.rdb", "junk"), ("Mod/romfs/.DS_Store", "junk")] {
            let p = tmp.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        }
        let prep = prepare_install(&tmp).unwrap();
        assert_eq!(prep.candidates.len(), 1);
        let id = commit_install(&prep, &[0], prep.meta.clone(), InstallTarget::New, None).unwrap();
        let m = load_one(&id).unwrap();
        assert_eq!((m.contents.rdbs.keys().map(String::as_str).collect::<Vec<_>>(), m.contents.files.len()), (vec!["X.rdb"], 0));
        // Installed by an older ACMM: ignored too.
        std::fs::write(m.dir.join("romfs/asset/._Y.rdb"), "junk").unwrap();
        assert_eq!(scan_mod(&m.dir).rdbs.len(), 1);
        remove_mod(&m).unwrap();
        std::fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn options_lifecycle() {
        let tmp = std::env::temp_dir().join(format!("acmm-opt-{}", unique_suffix()));
        let src = |name: &str, ktid: &str| {
            let d = tmp.join("src").join(name);
            std::fs::create_dir_all(d.join("romfs/asset/data")).unwrap();
            std::fs::write(d.join("romfs/asset/data").join(ktid), name).unwrap();
            d
        };
        let k = |s: &str| Ktid::from_file_name(Path::new(s)).unwrap();

        // A plain install, then a second option added to it.
        let a = prepare_install(&src("720p", "0x00000001.file")).unwrap();
        let id = commit_install(&a, &[0], a.meta.clone(), InstallTarget::New, None).unwrap();
        let b = prepare_install(&src("1080p", "0x00000002.file")).unwrap();
        let id2 = commit_install(&b, &[0], b.meta.clone(), InstallTarget::AddOption { id: id.clone(), part: false }, Some(42)).unwrap();
        assert_eq!(id, id2);

        let mut m = load_one(&id).unwrap();
        assert_eq!(m.meta.options.len(), 2);
        assert_eq!(m.meta.active_option, 1, "the new option becomes active");
        assert!(m.contents.data.contains_key(&k("0x00000002.file")) && !m.contents.data.contains_key(&k("0x00000001.file")));

        let before = m.meta.selection();
        m.set_active_option(0).unwrap();
        assert!(m.contents.data.contains_key(&k("0x00000001.file")));
        m.set_parts_mode(true).unwrap();
        m.set_part(1, false).unwrap();
        let parts = m.meta.selection();
        m.restore_selection(&before).unwrap();
        assert!(m.meta.active_option == 1 && !m.meta.parts && m.contents.data.contains_key(&k("0x00000002.file")));
        m.restore_selection(&parts).unwrap();
        assert_eq!(m.meta.selection(), parts);
        assert!(!m.contents.data.contains_key(&k("0x00000002.file")), "the part that was off is off again");
        m.restore_selection("0").unwrap();

        // Replacing option 1 swaps its files.
        let c = prepare_install(&src("1080p-v2", "0x00000003.file")).unwrap();
        commit_install(&c, &[0], c.meta.clone(), InstallTarget::Replace { id: id.clone(), option: 1 }, Some(43)).unwrap();
        let mut m = load_one(&id).unwrap();
        m.set_active_option(1).unwrap();
        assert_eq!(m.contents.data.keys().copied().collect::<Vec<_>>(), vec![k("0x00000003.file")]);
        assert_eq!(m.meta.options[1].gb_file, Some(43));

        m.remove_option(0).unwrap();
        assert_eq!(m.meta.options.len(), 1);
        assert!(m.remove_option(0).is_err(), "the last option can't be removed");
        remove_mod(&m).unwrap();
        std::fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn disables_emulator_mods_without_deleting() {
        let tmp = std::env::temp_dir().join(format!("acmm-emu-{}", unique_suffix()));
        let title = tmp.join("load").join("01002B00111A2000");
        std::fs::create_dir_all(title.join("Old Mod/romfs")).unwrap();
        std::fs::write(title.join("Old Mod/romfs/x"), b"x").unwrap();
        std::fs::create_dir_all(title.join("ACMM/romfs")).unwrap();
        let dest = disable_emulator_mods(&title, &["Old Mod".to_string()]).unwrap();
        assert_eq!(dest, tmp.join("load").join("ACMM-disabled-01002B00111A2000"));
        assert!(dest.join("Old Mod/romfs/x").is_file(), "moved, not deleted");
        assert!(!title.join("Old Mod").exists() && title.join("ACMM").exists(), "only the named folder moves");
        assert!(disable_emulator_mods(&title, &["../evil".to_string()]).is_err());
        std::fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Link's  Champion Tunic!"), "link-s-champion-tunic");
        assert_eq!(clean_name("heart_container-oot  style"), "heart container oot style");
    }

    #[test]
    fn a_mod_without_readable_info_keeps_its_options() {
        let dir = std::env::temp_dir().join(format!("acmm-meta-{}", std::process::id()));
        for opt in ["720p", "1080p"] {
            std::fs::create_dir_all(dir.join("options").join(opt).join("romfs")).unwrap();
        }
        let meta = meta_from_folder(&dir, "some-mod");
        assert_eq!(meta.options.iter().map(|o| o.dir.as_str()).collect::<Vec<_>>(), ["1080p", "720p"]);
        assert!(meta_from_folder(&dir.join("options"), "plain").options.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_install_leaves_the_mod_as_it_was() {
        let tmp = std::env::temp_dir().join(format!("acmm-failed-{}", unique_suffix()));
        std::fs::create_dir_all(tmp.join("Mod/romfs/asset/data")).unwrap();
        std::fs::write(tmp.join("Mod/romfs/asset/data/0x00000001.file"), b"old").unwrap();
        let good = prepare_install(&tmp.join("Mod")).unwrap();
        std::fs::create_dir_all(tmp.join("Next/romfs/asset/data")).unwrap();
        std::fs::write(tmp.join("Next/romfs/asset/data/0x00000002.file"), b"new").unwrap();
        let mut bad = prepare_install(&tmp.join("Next")).unwrap();
        bad.candidates[0].exefs = Some(tmp.join("gone"));

        let id = commit_install(&good, &[0], good.meta.clone(), InstallTarget::New, None).unwrap();
        let files = |id: &str| {
            let dir = mods_dir().join(id);
            WalkDir::new(&dir).into_iter().flatten().filter(|e| e.file_type().is_file()).map(|e| e.path().strip_prefix(&dir).unwrap().to_path_buf()).collect::<BTreeSet<_>>()
        };
        let before = files(&id);
        for target in [InstallTarget::Replace { id: id.clone(), option: 0 }, InstallTarget::AddOption { id: id.clone(), part: false }] {
            commit_install(&bad, &[0], bad.meta.clone(), target, None).unwrap_err();
            assert_eq!(files(&id), before);
            assert_eq!(load_one(&id).unwrap().contents.data.len(), 1);
        }
        // The same replacement without the fault leaves nothing of the old files.
        bad.candidates[0].exefs = None;
        commit_install(&bad, &[0], bad.meta.clone(), InstallTarget::Replace { id: id.clone(), option: 0 }, None).unwrap();
        assert_eq!(files(&id).iter().map(|p| p.to_string_lossy().replace('\\', "/")).collect::<Vec<_>>(), ["acmm.json", "romfs/asset/data/0x00000002.file"]);
        bad.candidates[0].exefs = Some(tmp.join("gone"));
        assert!(commit_install(&bad, &[0], bad.meta.clone(), InstallTarget::New, None).is_err());
        remove_mod(&load_one(&id).unwrap()).unwrap();
        std::fs::remove_dir_all(tmp).unwrap();
    }
}
