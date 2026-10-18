//! Builds one merged mod out of the enabled mods.
//!
//! For each replaced asset (`romfs/asset/data/0x<ktid>.file`) the winning mod's file is
//! (re)wrapped in an `IDRK` header built from the *vanilla* RDB entry, and that entry is
//! flagged external/uncompressed with the new size. All RDBs are rebuilt from the user's
//! dump, so mods that each ship their own patched `CharacterEditor.rdb` merge cleanly.
//! New entries that a mod adds to an RDB are carried over. Every other file is copied
//! as-is and the highest-priority mod wins.

use anyhow::{bail, Context, Result};
use crossbeam_channel::Sender;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use super::index::GameIndex;
use super::ktid::Ktid;
use super::mods::InstalledMod;
use super::rdb::{unwrap_idrk, Rdb, RdbEntry};

pub const MANIFEST_FILE: &str = ".acmm-manifest.json";
/// On a Switch SD card, executable patches go to `atmosphere/exefs_patches/ACMM/`, which is
/// two levels up from the title folder. Manifest entries outside the title folder must
/// start with exactly this.
const ATMOSPHERE_PATCHES: &str = "../../exefs_patches/ACMM/";
/// Name used before the app was called ACMM.
const OLD_MANIFEST_FILE: &str = ".aocmm-manifest.json";

/// Whether `dir` holds a merged mod written by this app.
pub fn is_merged_output(dir: &Path) -> bool {
    dir.join(MANIFEST_FILE).exists() || dir.join(OLD_MANIFEST_FILE).exists()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Error,
    Success,
}

#[derive(Debug)]
pub enum Event {
    Log(Level, String),
    Progress(f32, String),
    Done(Result<MergeSummary, String>),
}

#[derive(Debug, Clone, Default)]
pub struct MergeSummary {
    pub output: PathBuf,
    pub mods: usize,
    pub assets: usize,
    pub rdbs: usize,
    pub added_entries: usize,
    pub files: usize,
    pub warnings: usize,
}

#[derive(Debug, Serialize, Deserialize, Default)]
struct Manifest {
    app: String,
    created_at: u64,
    mods: Vec<String>,
    files: Vec<String>,
}

pub struct MergeJob {
    pub index: GameIndex,
    pub output: PathBuf,
    /// Enabled mods, highest priority first.
    pub mods: Vec<InstalledMod>,
    /// Executable patches from the Performance panel; they outrank every mod.
    pub perf: super::perf::Generated,
}

struct Ctx<'a> {
    tx: &'a Sender<Event>,
    warnings: usize,
}

impl Ctx<'_> {
    fn log(&self, level: Level, msg: impl Into<String>) {
        let _ = self.tx.send(Event::Log(level, msg.into()));
    }
    fn warn(&mut self, msg: impl Into<String>) {
        self.warnings += 1;
        self.log(Level::Warn, msg);
    }
    fn progress(&self, f: f32, msg: impl Into<String>) {
        let _ = self.tx.send(Event::Progress(f, msg.into()));
    }
}

pub fn run(job: MergeJob, tx: Sender<Event>) {
    let mut ctx = Ctx { tx: &tx, warnings: 0 };
    let result = merge(&job, &mut ctx).map_err(|e| format!("{e:#}"));
    if let Err(e) = &result {
        ctx.log(Level::Error, e.clone());
    }
    let _ = tx.send(Event::Done(result));
}

fn merge(job: &MergeJob, ctx: &mut Ctx) -> Result<MergeSummary> {
    let out = &job.output;
    let asset_dir = job.index.asset_dir();
    ctx.log(Level::Info, format!("Merging {} mod(s) into {}", job.mods.len(), out.display()));

    // ---- 1. Pick a winner for every key. Mods are highest priority first, so first one wins.
    let mut assets: BTreeMap<Ktid, (usize, PathBuf)> = BTreeMap::new();
    let mut files: BTreeMap<String, (usize, PathBuf)> = BTreeMap::new();
    // Text patches for the executable, highest priority first; merged instead of copied.
    let mut pchtxts: Vec<(String, PathBuf)> = Vec::new();
    let perf_on = !job.perf.is_empty();
    for (mi, m) in job.mods.iter().enumerate() {
        for w in &m.contents.warnings {
            ctx.warn(format!("[{}] {w}", m.meta.name));
        }
        for (k, p) in &m.contents.data {
            assets.entry(*k).or_insert((mi, p.clone()));
        }
        for (rel, p) in &m.contents.files {
            if is_pchtxt(rel) {
                // The Performance panel replaces the mods it is built from.
                let from_perf_source = m.meta.gamebanana.as_ref().is_some_and(|g| super::perf::SOURCE_MODS.contains(&g.mod_id));
                if !(perf_on && from_perf_source) {
                    pchtxts.push((m.meta.name.clone(), p.clone()));
                }
                continue;
            }
            files.entry(rel.clone()).or_insert((mi, p.clone()));
        }
        for (name, p) in &m.contents.rdbs {
            if !job.index.is_vanilla_rdb(name) {
                ctx.warn(format!("[{}] ships {name}, which isn't in your game dump; copying it as a plain file", m.meta.name));
                files.entry(format!("romfs/asset/{name}")).or_insert((mi, p.clone()));
            }
        }
    }

    // ---- 2. A mod that replaces an RDB's packed data (`X.rdb.bin*`) needs its own `X.rdb`
    // as the base, since the offsets inside it point into that new `.bin`.
    let mut base_override: HashMap<String, PathBuf> = HashMap::new();
    let mut unsafe_bins = Vec::new();
    for (rel, (mi, _)) in &files {
        let Some(name) = rel.strip_prefix("romfs/asset/") else { continue };
        let Some(pos) = name.to_lowercase().find(".rdb.bin") else { continue };
        let rdb_name = &name[..pos + 4];
        let owner = &job.mods[*mi];
        match owner.contents.rdbs.iter().find(|(n, _)| n.eq_ignore_ascii_case(rdb_name)) {
            Some((n, p)) => {
                let vanilla = job.index.rdb_names.iter().find(|v| v.eq_ignore_ascii_case(n)).cloned().unwrap_or(n.clone());
                if base_override.insert(vanilla.clone(), p.clone()).is_none() {
                    ctx.log(Level::Info, format!("[{}] replaces {vanilla}'s packed data; using its {vanilla} as the base", owner.meta.name));
                }
            }
            None => {
                ctx.warn(format!("[{}] ships {name} without {rdb_name}; skipped because it can't be used safely", owner.meta.name));
                unsafe_bins.push(rel.clone());
            }
        }
    }
    for rel in unsafe_bins {
        files.remove(&rel);
    }

    // Load base RDBs lazily.
    let mut rdbs: HashMap<String, Rdb> = HashMap::new();
    let mut touched: BTreeSet<String> = base_override.keys().cloned().collect();
    let load = |rdbs: &mut HashMap<String, Rdb>, name: &str| -> Result<()> {
        if !rdbs.contains_key(name) {
            let path = base_override.get(name).cloned().unwrap_or_else(|| asset_dir.join(name));
            rdbs.insert(name.to_string(), Rdb::open(&path)?);
        }
        Ok(())
    };

    // ---- 3. Entries that mods add to RDBs (new KTIDs not in the game).
    // (rdb name, ktid) -> entry; walk lowest priority first so higher priority overwrites.
    let mut added: BTreeMap<(String, Ktid), RdbEntry> = BTreeMap::new();
    for m in job.mods.iter().rev() {
        for (name, path) in &m.contents.rdbs {
            let Some(vanilla_name) = job.index.rdb_names.iter().find(|n| n.eq_ignore_ascii_case(name)).cloned() else {
                continue;
            };
            let modded = Rdb::open(path).with_context(|| format!("[{}] reading {name}", m.meta.name))?;
            load(&mut rdbs, &vanilla_name)?;
            let vanilla = &rdbs[&vanilla_name];
            let (mut new, mut stale) = (0, 0);
            for e in modded.entries {
                if vanilla.find(e.file_ktid).is_none() {
                    added.insert((vanilla_name.clone(), e.file_ktid), e);
                    new += 1;
                } else if !m.contents.data.contains_key(&e.file_ktid) && vanilla.find(e.file_ktid) != Some(&e) {
                    stale += 1;
                }
            }
            ctx.log(Level::Info, format!("[{}] {name}: rebuilt from your dump, {new} new entr{}", m.meta.name, if new == 1 { "y" } else { "ies" }));
            if stale > 0 {
                ctx.log(
                    Level::Info,
                    format!("[{}] {name}: ignored {stale} entries that differ from your dump without a matching asset (usually a different game version)", m.meta.name),
                );
            }
        }
    }

    // ---- 4. Prepare output folder.
    prepare_output(out, ctx)?;
    let mut written: Vec<String> = Vec::new();
    let data_out = out.join("romfs/asset/data");
    std::fs::create_dir_all(&data_out)?;

    // ---- 5. Assets.
    let total = assets.len().max(1) as f32;
    let mut asset_count = 0;
    for (i, (ktid, (mi, path))) in assets.iter().enumerate() {
        let mod_name = &job.mods[*mi].meta.name;
        if i % 16 == 0 {
            ctx.progress(0.05 + 0.75 * (i as f32 / total), format!("Patching assets ({}/{})", i + 1, assets.len()));
        }

        let mut targets: Vec<String> = job.index.rdbs_for(*ktid).map(str::to_string).collect();
        for (rdb_name, k) in added.keys() {
            if k == ktid && !targets.contains(rdb_name) {
                targets.push(rdb_name.clone());
            }
        }
        if targets.is_empty() {
            ctx.warn(format!("[{mod_name}] {ktid} isn't an asset of your game version (mod made for another version?); skipped"));
            continue;
        }

        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let raw = match unwrap_idrk(&bytes) {
            Ok(Some(raw)) => raw,
            Ok(None) => &bytes[..],
            Err(e) => {
                ctx.warn(format!("[{mod_name}] {ktid}: broken IDRK header ({e:#}); skipped"));
                continue;
            }
        };

        let mut idrk = None;
        for rdb_name in &targets {
            load(&mut rdbs, rdb_name)?;
            let rdb = rdbs.get_mut(rdb_name).unwrap();
            if let Some(e) = added.remove(&(rdb_name.clone(), *ktid)) {
                rdb.upsert(e);
            }
            let entry = rdb.find_mut(*ktid).expect("target RDB has the entry");
            entry.make_external(raw.len() as u64);
            if idrk.is_none() {
                idrk = Some(entry.build_idrk_file(raw));
            }
            touched.insert(rdb_name.clone());
        }
        let file_name = ktid.external_file_name();
        std::fs::write(data_out.join(&file_name), idrk.unwrap())?;
        written.push(format!("romfs/asset/data/{file_name}"));
        asset_count += 1;
    }

    // ---- 6. Remaining added entries (no asset file shipped alongside).
    let mut added_total = 0;
    for ((rdb_name, _), e) in std::mem::take(&mut added) {
        load(&mut rdbs, &rdb_name)?;
        rdbs.get_mut(&rdb_name).unwrap().upsert(e);
        touched.insert(rdb_name);
        added_total += 1;
    }

    // ---- 7. Write RDBs.
    ctx.progress(0.82, "Writing RDB files");
    for name in &touched {
        load(&mut rdbs, name)?;
        let bytes = rdbs[name].to_bytes();
        if !base_override.contains_key(name) && std::fs::read(asset_dir.join(name)).is_ok_and(|v| v == bytes) {
            continue; // every replaced asset was already external, nothing to patch
        }
        let dest = out.join("romfs/asset").join(name);
        std::fs::write(&dest, bytes).with_context(|| format!("writing {}", dest.display()))?;
        written.push(format!("romfs/asset/{name}"));
        ctx.log(Level::Info, format!("Patched {name}"));
    }

    let rdb_count = written.iter().filter(|w| w.to_lowercase().ends_with(".rdb")).count();

    // ---- 8. Plain files.
    let total_files = files.len().max(1) as f32;
    for (i, (rel, (_, src))) in files.iter().enumerate() {
        if i % 16 == 0 {
            ctx.progress(0.85 + 0.14 * (i as f32 / total_files), format!("Copying files ({}/{})", i + 1, files.len()));
        }
        if touched.iter().any(|n| rel.eq_ignore_ascii_case(&format!("romfs/asset/{n}"))) {
            continue;
        }
        let dest = out.join(rel);
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::copy(src, &dest).with_context(|| format!("copying {}", src.display()))?;
        written.push(rel.clone());
    }

    // ---- 9. Executable patches, combined per executable.
    let console = super::config::atmosphere_root(out).is_some();
    let mut by_build: BTreeMap<String, super::exefs::Combined> = BTreeMap::new();
    for (build, label, writes) in &job.perf {
        by_build.entry(build.clone()).or_default().add(&format!("Performance panel: {label}"), writes.clone());
    }
    for (mod_name, path) in &pchtxts {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        match super::exefs::Pchtxt::parse(&text) {
            Ok(p) => {
                for (build, writes) in p.by_build {
                    by_build.entry(build).or_default().add(mod_name, writes);
                }
            }
            Err(e) => ctx.warn(format!("[{mod_name}] {}: not a valid patch file ({e:#}); skipped", path.file_name().unwrap_or_default().to_string_lossy())),
        }
    }
    let mut patch_count = 0;
    for (build, combined) in &by_build {
        for (loser, winner, w) in &combined.dropped {
            let addr = w.offset.saturating_sub(super::exefs::NSO_HEADER);
            ctx.warn(format!("[{loser}] patch at {addr:08x} skipped: {winner} already patches it"));
        }
        if combined.is_empty() {
            continue;
        }
        // Emulators read text patches from the mod; Atmosphere wants IPS files by build id.
        let (rel, data) = if console {
            (format!("{ATMOSPHERE_PATCHES}{}.ips", build.to_ascii_uppercase()), combined.to_ips32())
        } else {
            let short: String = build.chars().take(16).collect();
            (format!("exefs/acmm_{short}.pchtxt"), combined.to_pchtxt(build).into_bytes())
        };
        let dest = out.join(&rel);
        std::fs::create_dir_all(dest.parent().unwrap())?;
        std::fs::write(&dest, data)?;
        written.push(rel);
        patch_count += combined.sections.len();
    }
    if patch_count > 0 {
        ctx.log(Level::Info, format!("Combined {patch_count} executable patch set(s)"));
    }

    let manifest = Manifest {
        app: format!("ACMM {}", env!("CARGO_PKG_VERSION")),
        created_at: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        mods: job.mods.iter().map(|m| m.meta.name.clone()).collect(),
        files: written,
    };
    super::config::write_json(&out.join(MANIFEST_FILE), &manifest)?;

    let summary = MergeSummary {
        output: out.clone(),
        mods: job.mods.len(),
        assets: asset_count,
        rdbs: rdb_count,
        added_entries: added_total,
        files: manifest.files.len() - asset_count - rdb_count,
        warnings: ctx.warnings,
    };
    ctx.progress(1.0, "Done");
    ctx.log(
        Level::Success,
        format!(
            "Merged {} mod(s): {} assets, {} RDB(s) patched, {} new RDB entries, {} other file(s). Output: {}",
            summary.mods, summary.assets, summary.rdbs, summary.added_entries, summary.files, out.display()
        ),
    );
    Ok(summary)
}

/// Remove what the previous merge wrote. Refuses to touch a non-empty folder that
/// wasn't created by this app, so it can never wipe someone's mods or save data.
fn prepare_output(out: &Path, ctx: &mut Ctx) -> Result<()> {
    if let Some(n) = clear_output(out)? {
        ctx.log(Level::Info, format!("Removed previous merge ({n} files)"));
    }
    std::fs::create_dir_all(out)?;

    // Warn about loose mods that would load on top of the merged one.
    if let Some(parent) = out.parent()
        && let Ok(rd) = std::fs::read_dir(parent) {
            let others: Vec<String> = rd
                .flatten()
                .filter(|e| e.path() != out && e.path().join("romfs/asset").is_dir())
                .filter(|e| !is_merged_output(&e.path()))
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect();
            if !others.is_empty() && parent.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(super::config::TITLE_ID)) {
                ctx.warn(format!(
                    "Other mods are also active in the emulator folder and may override the merged mod: {}. Disable them in your emulator (or move them) after importing them here.",
                    others.join(", ")
                ));
            }
        }
    Ok(())
}

/// Delete everything a previous merge wrote to `out`, and nothing else.
/// Returns how many files were removed, or `None` if there was no previous merge.
/// Fails if `out` holds a romfs/exefs this app didn't create.
pub fn clear_output(out: &Path) -> Result<Option<usize>> {
    let old = out.join(OLD_MANIFEST_FILE);
    if old.is_file() && !out.join(MANIFEST_FILE).exists() {
        std::fs::rename(&old, out.join(MANIFEST_FILE))?;
    }
    let manifest_path = out.join(MANIFEST_FILE);
    if !manifest_path.is_file() {
        if ["romfs", "exefs", "cheats"].iter().any(|d| out.join(d).exists()) {
            bail!(
                "{} already contains a romfs/exefs that wasn't made by ACMM. \
                 Pick another output folder or merged mod name, or move those files away first.",
                out.display()
            );
        }
        return Ok(None);
    }
    let old: Manifest = super::config::read_json(&manifest_path)?;
    for rel in &old.files {
        // Only files inside the output, or our own Atmosphere patch folder, are ever removed.
        let inside = rel.strip_prefix(ATMOSPHERE_PATCHES).unwrap_or(rel);
        if inside.split(['/', '\\']).any(|c| c == "..") || Path::new(inside).is_absolute() {
            continue;
        }
        let p = out.join(rel);
        if p.is_file() {
            std::fs::remove_file(&p).with_context(|| format!("removing old {}", p.display()))?;
        }
    }
    for top in ["romfs", "exefs", "cheats"] {
        prune_empty_dirs(&out.join(top));
    }
    let _ = std::fs::remove_dir(out.join(ATMOSPHERE_PATCHES));
    std::fs::remove_file(&manifest_path)?;
    // Drop the merged folder itself if nothing else is left in it.
    let _ = std::fs::remove_dir(out);
    Ok(Some(old.files.len()))
}

fn is_pchtxt(rel: &str) -> bool {
    rel.starts_with("exefs/") && rel.to_ascii_lowercase().ends_with(".pchtxt")
}

fn prune_empty_dirs(dir: &Path) {
    if !dir.is_dir() {
        return;
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.path().is_dir() {
                prune_empty_dirs(&e.path());
            }
        }
    }
    let _ = std::fs::remove_dir(dir); // only succeeds when empty
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictKind {
    Asset,
    /// Several mods ship this RDB; merged, not a real conflict.
    Rdb,
    /// Several mods patch the executable; combined, only overlapping writes clash.
    Patch,
    File,
}

#[derive(Debug, Clone)]
pub struct Conflict {
    pub kind: ConflictKind,
    pub key: String,
    /// Mod indices (into the given list), highest priority first. The first one wins.
    pub mods: Vec<usize>,
}

/// Overlaps between enabled mods. RDB overlaps are merged automatically, so they're informational.
pub fn find_conflicts(mods: &[&InstalledMod]) -> Vec<Conflict> {
    let mut by_key: BTreeMap<(u8, String), Vec<usize>> = BTreeMap::new();
    for (i, m) in mods.iter().enumerate() {
        for k in m.contents.data.keys() {
            by_key.entry((0, k.to_string())).or_default().push(i);
        }
        for n in m.contents.rdbs.keys() {
            by_key.entry((1, n.clone())).or_default().push(i);
        }
        for f in m.contents.files.keys() {
            let kind = if is_pchtxt(f) { 3 } else { 2 };
            by_key.entry((kind, f.clone())).or_default().push(i);
        }
    }
    by_key
        .into_iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|((kind, key), mods)| Conflict {
            kind: match kind {
                0 => ConflictKind::Asset,
                1 => ConflictKind::Rdb,
                3 => ConflictKind::Patch,
                _ => ConflictKind::File,
            },
            key,
            mods,
        })
        .collect()
}
