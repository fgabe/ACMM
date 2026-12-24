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
/// The merge is built here, inside the output folder: on the same disk, so finished files can
/// be moved into place, and where neither emulators nor the game look for mod files.
const STAGING_DIR: &str = ".acmm-staging";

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

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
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

/// Build the merge next to the current one and swap it in once it's complete, so a failure
/// at any point leaves the previous merge working.
fn merge(job: &MergeJob, ctx: &mut Ctx) -> Result<MergeSummary> {
    let out = &job.output;
    read_manifest(out)?; // Refuses an output that isn't ours before doing any work.
    let existed = out.exists();
    let staging = out.join(STAGING_DIR);
    remove_staging(&staging)?;
    let result = build(job, &staging.join("new"), ctx).and_then(|(summary, manifest)| {
        ctx.progress(0.99, "Replacing the previous merge");
        swap_in(out, &staging, &manifest)?;
        Ok(summary)
    });
    // Whatever is left is a copy or the replaced merge; a stray folder is harmless.
    if let Err(e) = remove_staging(&staging) {
        ctx.warn(format!("{e:#}"));
    }
    if result.is_err() && !existed {
        let _ = std::fs::remove_dir(out);
    }
    let summary = result?;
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

fn remove_staging(staging: &Path) -> Result<()> {
    if staging.exists() {
        std::fs::remove_dir_all(staging).with_context(|| format!("removing {}", staging.display()))?;
    }
    Ok(())
}

/// Where a manifest path sits inside a staging folder; the Atmosphere patches, which end up
/// outside the output, get their own folder there.
fn staged(root: &Path, rel: &str) -> PathBuf {
    match rel.strip_prefix(ATMOSPHERE_PATCHES) {
        Some(name) => root.join("exefs_patches").join(name),
        None => root.join(rel),
    }
}

/// Only files inside the output, or our own Atmosphere patch folder, are ever touched.
fn is_ours(rel: &str) -> bool {
    let inside = rel.strip_prefix(ATMOSPHERE_PATCHES).unwrap_or(rel);
    !inside.split(['/', '\\']).any(|c| c == "..") && !Path::new(inside).is_absolute()
}

fn move_file(from: &Path, to: &Path) -> Result<()> {
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::rename(from, to).with_context(|| format!("replacing {} (is the game or emulator running?)", to.display()))
}

/// Replace the previous merge's files with the ones in `staging/new`. Undone if any file
/// can't be moved.
fn swap_in(out: &Path, staging: &Path, manifest: &Manifest) -> Result<()> {
    let old = read_manifest(out)?;
    let old_files: Vec<&String> = old.iter().flat_map(|m| &m.files).filter(|f| is_ours(f)).collect();
    // Lists both merges until the swap is over: if the app is killed in between, the next
    // Apply still knows every file is ours.
    let both = Manifest {
        files: old_files.iter().copied().chain(&manifest.files).cloned().collect::<BTreeSet<_>>().into_iter().collect(),
        ..manifest.clone()
    };
    let manifest_path = out.join(MANIFEST_FILE);
    super::config::write_json(&manifest_path, &both)?;

    let (new, backup) = (staging.join("new"), staging.join("old"));
    let mut backed_up: Vec<&String> = Vec::new();
    let mut placed: Vec<&String> = Vec::new();
    let mut swap = || -> Result<()> {
        for rel in &both.files {
            if out.join(rel).is_file() {
                move_file(&out.join(rel), &staged(&backup, rel))?;
                backed_up.push(rel);
            }
        }
        for rel in &manifest.files {
            // Already placed under another spelling (`Foo` and `foo` on Windows).
            if !staged(&new, rel).exists() && out.join(rel).is_file() {
                continue;
            }
            move_file(&staged(&new, rel), &out.join(rel))?;
            placed.push(rel);
        }
        Ok(())
    };
    if let Err(e) = swap() {
        for rel in placed {
            let _ = std::fs::remove_file(out.join(rel));
        }
        let lost = backed_up.into_iter().map(|rel| move_file(&staged(&backup, rel), &out.join(rel))).filter(Result::is_err).count();
        prune_output(out);
        if lost > 0 {
            return Err(e.context(format!("{lost} file(s) of the previous merge couldn't be put back; Apply again")));
        }
        match &old {
            Some(m) => super::config::write_json(&manifest_path, m)?,
            None => std::fs::remove_file(&manifest_path)?,
        }
        return Err(e.context("the previous merge was kept"));
    }
    prune_output(out);
    super::config::write_json(&manifest_path, manifest)
}

/// Write the merged files under `out` (see [`staged`]) and return what they are.
fn build(job: &MergeJob, out: &Path, ctx: &mut Ctx) -> Result<(MergeSummary, Manifest)> {
    let asset_dir = job.index.asset_dir();
    ctx.log(Level::Info, format!("Merging {} mod(s) into {}", job.mods.len(), job.output.display()));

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
    std::fs::create_dir_all(out)?;
    warn_other_mods(&job.output, ctx);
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
                // Without its file, an entry the mod adds would point at nothing.
                added.retain(|(_, k), _| k != ktid);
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
            if rdb.find(*ktid).is_none() {
                // The base is a mod's own table that lacks this entry; the game's has it.
                let game = Rdb::open(&asset_dir.join(rdb_name))?;
                rdb.upsert(game.find(*ktid).with_context(|| format!("{ktid} isn't in {rdb_name}; reload your game files in Settings"))?.clone());
            }
            let entry = rdb.find_mut(*ktid).expect("just added");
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
    let console = super::config::atmosphere_root(&job.output).is_some();
    let mut by_build: BTreeMap<String, super::exefs::Combined> = BTreeMap::new();
    for (build, label, writes) in &job.perf {
        by_build.entry(build.clone()).or_default().add(&format!("Performance panel: {label}"), writes.clone());
    }
    for (mod_name, path) in &pchtxts {
        match super::exefs::Pchtxt::parse(&super::exefs::Pchtxt::read_text(path)?) {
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
        let dest = staged(out, &rel);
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

    let summary = MergeSummary {
        output: job.output.clone(),
        mods: job.mods.len(),
        assets: asset_count,
        rdbs: rdb_count,
        added_entries: added_total,
        files: manifest.files.len() - asset_count - rdb_count,
        warnings: ctx.warnings,
    };
    Ok((summary, manifest))
}

/// Warn about loose mods that would load on top of the merged one.
fn warn_other_mods(out: &Path, ctx: &mut Ctx) {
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
}

/// The manifest of the merge in `out`, or `None` if there is none. Fails if `out` holds a
/// romfs/exefs this app didn't create, so it can never wipe someone's mods or save data.
fn read_manifest(out: &Path) -> Result<Option<Manifest>> {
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
    super::config::read_json(&manifest_path).map(Some)
}

/// Drop the folders a removed merge leaves empty.
fn prune_output(out: &Path) {
    for top in ["romfs", "exefs", "cheats"] {
        prune_empty_dirs(&out.join(top));
    }
    let _ = std::fs::remove_dir(out.join(ATMOSPHERE_PATCHES));
}

/// Delete everything a previous merge wrote to `out`, and nothing else.
/// Returns how many files were removed, or `None` if there was no previous merge.
/// Fails if `out` holds a romfs/exefs this app didn't create.
pub fn clear_output(out: &Path) -> Result<Option<usize>> {
    let Some(old) = read_manifest(out)? else { return Ok(None) };
    for rel in old.files.iter().filter(|f| is_ours(f)) {
        let p = out.join(rel);
        if p.is_file() {
            std::fs::remove_file(&p).with_context(|| format!("removing old {}", p.display()))?;
        }
    }
    prune_output(out);
    let _ = remove_staging(&out.join(STAGING_DIR)); // Left if an Apply was killed.
    std::fs::remove_file(out.join(MANIFEST_FILE))?;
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

#[cfg(test)]
mod tests {
    use super::super::rdb::tests::{entry, sample_rdb};
    use super::*;

    /// A tiny game dump and an output folder, deleted afterwards.
    struct World {
        root: PathBuf,
        index: GameIndex,
    }

    impl Drop for World {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn put(path: &Path, bytes: impl AsRef<[u8]>) -> PathBuf {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
        path.to_path_buf()
    }

    impl World {
        /// Assets 1, 2 and 3 are in CharacterEditor.rdb; 3 is also in RRPreview.rdb.
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("acmm-merger-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let asset = root.join("game/romfs/asset");
            put(&asset.join("CharacterEditor.rdb"), sample_rdb(vec![entry(1, "0@1", 8), entry(2, "1@1", 8), entry(3, "2@1", 8)]));
            put(&asset.join("RRPreview.rdb"), sample_rdb(vec![entry(3, "0@1", 8)]));
            let index = GameIndex::load_or_build(&root.join("game/romfs"), true, &mut |_| {}).unwrap();
            World { root, index }
        }

        fn out(&self) -> PathBuf {
            self.root.join("load/ACMM")
        }

        fn make_mod(&self, name: &str) -> InstalledMod {
            let dir = self.root.join("mods").join(name);
            InstalledMod { id: name.into(), dir, meta: super::super::mods::ModMeta { name: name.into(), ..Default::default() }, contents: Default::default() }
        }

        fn asset(&self, m: &mut InstalledMod, ktid: u32, data: &str) {
            let k = Ktid(ktid);
            m.contents.data.insert(k, put(&m.dir.join("romfs/asset/data").join(k.external_file_name()), data));
        }

        fn file(&self, m: &mut InstalledMod, rel: &str, data: &str) {
            m.contents.files.insert(rel.into(), put(&m.dir.join(rel), data));
        }

        fn rdb(&self, m: &mut InstalledMod, name: &str, entries: Vec<RdbEntry>) {
            m.contents.rdbs.insert(name.into(), put(&m.dir.join("romfs/asset").join(name), sample_rdb(entries)));
        }

        fn merge_to(&self, out: &Path, mods: &[&InstalledMod]) -> Result<(MergeSummary, Vec<String>), String> {
            let (tx, rx) = crossbeam_channel::unbounded();
            run(MergeJob { index: self.index.clone(), output: out.to_path_buf(), mods: mods.iter().map(|m| (*m).clone()).collect(), perf: Vec::new() }, tx);
            let mut warnings = Vec::new();
            for e in rx {
                match e {
                    Event::Log(Level::Warn, w) => warnings.push(w),
                    Event::Done(r) => return r.map(|s| (s, warnings)),
                    _ => {}
                }
            }
            unreachable!("run always sends Done")
        }

        fn merge(&self, mods: &[&InstalledMod]) -> Result<(MergeSummary, Vec<String>), String> {
            self.merge_to(&self.out(), mods)
        }
    }

    /// Every file under `dir`, with its content.
    fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        walkdir::WalkDir::new(dir)
            .into_iter()
            .flatten()
            .filter(|e| e.file_type().is_file())
            .map(|e| (e.path().strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read(e.path()).unwrap()))
            .collect()
    }

    fn payload(out: &Path, ktid: u32) -> Vec<u8> {
        let bytes = std::fs::read(out.join("romfs/asset/data").join(Ktid(ktid).external_file_name())).unwrap();
        unwrap_idrk(&bytes).unwrap().expect("IDRK-wrapped").to_vec()
    }

    /// Fails while copying plain files, after the assets and RDBs were built.
    fn broken_mod(w: &World) -> InstalledMod {
        let mut m = w.make_mod("broken");
        w.asset(&mut m, 1, "half");
        m.contents.files.insert("romfs/gone.bin".into(), w.root.join("does-not-exist"));
        m
    }

    #[test]
    fn a_failed_apply_keeps_the_previous_merge() {
        let w = World::new("keeps");
        let mut good = w.make_mod("good");
        w.asset(&mut good, 1, "good");
        w.file(&mut good, "romfs/movie/a.mp4", "movie");
        w.merge(&[&good]).unwrap();
        let before = tree(&w.out());

        w.merge(&[&broken_mod(&w)]).unwrap_err();
        assert_eq!(tree(&w.out()), before);
        w.merge(&[&good]).unwrap();
    }

    #[test]
    fn a_failed_first_apply_does_not_block_the_next() {
        let w = World::new("first");
        let mut good = w.make_mod("good");
        w.asset(&mut good, 1, "good");

        w.merge(&[&broken_mod(&w)]).unwrap_err();
        assert!(tree(&w.out()).is_empty());
        w.merge(&[&good]).unwrap();
        assert_eq!(payload(&w.out(), 1), b"good");
    }

    #[test]
    fn a_file_that_cannot_be_replaced_undoes_the_swap() {
        let w = World::new("undo");
        let mut good = w.make_mod("good");
        w.asset(&mut good, 1, "good");
        w.file(&mut good, "romfs/movie/a.mp4", "movie");
        w.merge(&[&good]).unwrap();
        // Someone's own folder sits where the next merge needs a file.
        put(&w.out().join("romfs/zz.bin/theirs.txt"), "keep me");
        let before = tree(&w.out());

        let mut next = w.make_mod("next");
        w.asset(&mut next, 1, "next");
        w.file(&mut next, "romfs/movie/a.mp4", "other");
        w.file(&mut next, "romfs/zz.bin", "blocked");
        let err = w.merge(&[&next]).unwrap_err();
        assert!(err.contains("the previous merge was kept"), "{err}");
        assert_eq!(tree(&w.out()), before);
    }

    #[test]
    fn an_apply_killed_during_the_swap_can_be_redone_or_removed() {
        for redo in [true, false] {
            let w = World::new(if redo { "killed-redo" } else { "killed-remove" });
            let mut good = w.make_mod("good");
            w.asset(&mut good, 1, "good");
            w.merge(&[&good]).unwrap();
            // The state swap_in leaves if it stops halfway: both merges listed, files spread out.
            let out = w.out();
            let mut both = read_manifest(&out).unwrap().unwrap();
            both.files.push("romfs/new.bin".into());
            super::super::config::write_json(&out.join(MANIFEST_FILE), &both).unwrap();
            put(&out.join("romfs/new.bin"), "new");
            move_file(&out.join("romfs/asset/CharacterEditor.rdb"), &out.join(STAGING_DIR).join("old/romfs/asset/CharacterEditor.rdb")).unwrap();

            if redo {
                w.merge(&[&good]).unwrap();
                assert_eq!(payload(&out, 1), b"good");
                assert!(!out.join("romfs/new.bin").exists() && !out.join(STAGING_DIR).exists());
            } else {
                clear_output(&out).unwrap();
                assert!(!out.exists());
            }
        }
    }

    #[test]
    fn only_removes_files_it_wrote() {
        let w = World::new("ours");
        let mut good = w.make_mod("good");
        w.asset(&mut good, 1, "good");
        w.merge(&[&good]).unwrap();
        let theirs = put(&w.out().join("romfs/theirs.bin"), "theirs");
        // A damaged or crafted manifest must not reach outside the output.
        let outside = put(&w.root.join("load/save.bin"), "save");
        let mut m = read_manifest(&w.out()).unwrap().unwrap();
        m.files.push("../save.bin".into());
        m.files.push(format!("{ATMOSPHERE_PATCHES}../../save.bin"));
        m.files.push(outside.to_string_lossy().into());
        super::super::config::write_json(&w.out().join(MANIFEST_FILE), &m).unwrap();

        w.merge(&[&good]).unwrap();
        assert!(theirs.exists() && outside.exists());
        clear_output(&w.out()).unwrap();
        assert_eq!(tree(&w.root.join("load")).into_keys().collect::<Vec<_>>(), ["ACMM/romfs/theirs.bin", "save.bin"]);
    }

    #[test]
    fn refuses_a_folder_it_did_not_make() {
        let w = World::new("foreign");
        put(&w.out().join("romfs/asset/CharacterEditor.rdb"), "someone's mod");
        let before = tree(&w.out());
        let mut good = w.make_mod("good");
        w.asset(&mut good, 1, "good");
        assert!(w.merge(&[&good]).unwrap_err().contains("wasn't made by ACMM"));
        assert!(clear_output(&w.out()).is_err());
        assert_eq!(tree(&w.out()), before);
    }

    #[test]
    fn switch_patches_outside_the_title_folder_follow_the_merge() {
        let w = World::new("switch");
        let sd = w.root.join("sd/atmosphere");
        let out = sd.join("contents").join(super::super::config::TITLE_ID);
        let other = put(&sd.join("exefs_patches/Other/a.ips"), "other");
        let mut patch = w.make_mod("patch");
        w.asset(&mut patch, 1, "good");
        w.file(&mut patch, "exefs/fps.pchtxt", "@nsobid-AB\n@enabled\n00000010 01020304\n@stop\n");
        w.merge_to(&out, &[&patch]).unwrap();
        let before = tree(&sd);
        assert!(before["exefs_patches/ACMM/AB.ips"].starts_with(b"IPS32"), "{:?}", before.keys());

        w.merge_to(&out, &[&broken_mod(&w)]).unwrap_err();
        assert_eq!(tree(&sd), before);

        // Without the patch mod its file goes away, and nobody else's does.
        let mut plain = w.make_mod("plain");
        w.asset(&mut plain, 2, "plain");
        w.merge_to(&out, &[&plain]).unwrap();
        assert!(!sd.join("exefs_patches/ACMM").exists() && other.exists());
        clear_output(&out).unwrap();
        assert_eq!(tree(&sd).into_keys().collect::<Vec<_>>(), ["exefs_patches/Other/a.ips"]);
    }

    fn out_rdb(w: &World, name: &str) -> Rdb {
        Rdb::open(&w.out().join("romfs/asset").join(name)).unwrap()
    }

    #[test]
    fn the_highest_mod_wins_and_only_touched_entries_change() {
        let w = World::new("priority");
        let (mut top, mut low) = (w.make_mod("top"), w.make_mod("low"));
        w.asset(&mut top, 1, "top");
        w.file(&mut top, "romfs/a.bin", "top");
        w.asset(&mut low, 1, "low");
        w.asset(&mut low, 2, "low two");
        w.file(&mut low, "romfs/a.bin", "low");
        let (sum, warnings) = w.merge(&[&top, &low]).unwrap();
        assert_eq!((sum.assets, sum.rdbs, sum.files, sum.added_entries), (2, 1, 1, 0));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!((payload(&w.out(), 1), payload(&w.out(), 2)), (b"top".to_vec(), b"low two".to_vec()));
        assert_eq!(std::fs::read(w.out().join("romfs/a.bin")).unwrap(), b"top");

        let rdb = out_rdb(&w, "CharacterEditor.rdb");
        assert_eq!(rdb.entries.iter().map(|e| e.is_external()).collect::<Vec<_>>(), [true, true, false]);
        assert_eq!(rdb.entries.iter().map(|e| e.file_size).collect::<Vec<_>>(), [3, 7, 0x1234]);
        assert_eq!(rdb.entries[2], entry(3, "2@1", 8));
        assert!(!w.out().join("romfs/asset/RRPreview.rdb").exists(), "nothing in it changed");

        // The other order gives the other winner, with nothing left from before.
        w.merge(&[&low, &top]).unwrap();
        assert_eq!(payload(&w.out(), 1), b"low");
    }

    #[test]
    fn an_asset_in_several_rdbs_is_patched_in_each() {
        let w = World::new("several");
        let mut m = w.make_mod("m");
        w.asset(&mut m, 3, "three");
        assert_eq!(w.merge(&[&m]).unwrap().0.rdbs, 2);
        for name in ["CharacterEditor.rdb", "RRPreview.rdb"] {
            let rdb = out_rdb(&w, name);
            let e = rdb.find(Ktid(3)).unwrap();
            assert!(e.is_external() && e.file_size == 5, "{name}");
        }
    }

    #[test]
    fn wrapped_assets_are_not_wrapped_twice() {
        let w = World::new("wrapped");
        let mut m = w.make_mod("m");
        let file = entry(1, "", 8).build_idrk_file(b"raw");
        m.contents.data.insert(Ktid(1), put(&m.dir.join("0x1.file"), &file));
        m.contents.data.insert(Ktid(2), put(&m.dir.join("0x2.file"), &file[..file.len() - 1]));
        m.contents.data.insert(Ktid(100), put(&m.dir.join("0x64.file"), &file[..file.len() - 1]));
        w.rdb(&mut m, "CharacterEditor.rdb", vec![entry(100, "", 8)]);
        let (sum, warnings) = w.merge(&[&m]).unwrap();
        assert_eq!(payload(&w.out(), 1), b"raw");
        assert!(out_rdb(&w, "CharacterEditor.rdb").find(Ktid(100)).is_none());
        assert_eq!(sum.assets, 1);
        assert!(warnings.len() == 2 && warnings.iter().all(|w| w.contains("broken IDRK")), "{warnings:?}");
    }

    #[test]
    fn mods_rdbs_only_contribute_their_new_entries() {
        let w = World::new("added");
        let (mut top, mut low) = (w.make_mod("top"), w.make_mod("low"));
        // Made for another game version: entry 2 differs, without an asset for it.
        w.rdb(&mut top, "characterEDITOR.rdb", vec![entry(1, "0@1", 8), entry(2, "stale", 8), entry(100, "", 8)]);
        w.asset(&mut top, 100, "new");
        w.rdb(&mut low, "CharacterEditor.rdb", vec![entry(100, "", 8), entry(200, "low", 8)]);
        w.asset(&mut low, 999, "of another game version");
        let (sum, warnings) = w.merge(&[&top, &low]).unwrap();

        let rdb = out_rdb(&w, "CharacterEditor.rdb");
        assert_eq!(rdb.entries.iter().map(|e| e.file_ktid.0).collect::<Vec<_>>(), [1, 2, 3, 100, 200]);
        assert_eq!(rdb.entries[1], entry(2, "1@1", 8), "the game's own entry is kept");
        assert_eq!(rdb.entries[4], entry(200, "low", 8));
        assert_eq!(payload(&w.out(), 100), b"new");
        assert_eq!((sum.assets, sum.rdbs), (1, 1));
        assert!(warnings.len() == 1 && warnings[0].contains("isn't an asset of your game version"), "{warnings:?}");
    }

    #[test]
    fn packed_data_needs_and_uses_its_own_rdb() {
        let w = World::new("packed");
        let mut alone = w.make_mod("alone");
        w.file(&mut alone, "romfs/asset/CharacterEditor.rdb.bin", "data");
        let (sum, warnings) = w.merge(&[&alone]).unwrap();
        assert_eq!((sum.files, sum.rdbs), (0, 0));
        assert!(warnings.len() == 1 && warnings[0].contains("without CharacterEditor.rdb"), "{warnings:?}");

        // Its table becomes the base, even when it lacks an entry another mod replaces.
        let mut packed = w.make_mod("packed");
        w.file(&mut packed, "romfs/asset/CharacterEditor.rdb.bin", "data");
        w.rdb(&mut packed, "CharacterEditor.rdb", vec![entry(1, "moved@1", 8), entry(2, "moved@2", 8)]);
        let mut other = w.make_mod("other");
        w.asset(&mut other, 2, "two");
        w.asset(&mut other, 3, "three");
        w.merge(&[&packed, &other]).unwrap();
        let rdb = out_rdb(&w, "CharacterEditor.rdb");
        assert_eq!(rdb.entries[0], entry(1, "moved@1", 8));
        assert!(rdb.entries[1].is_external());
        assert!(rdb.find(Ktid(3)).unwrap().is_external());
        assert_eq!(payload(&w.out(), 3), b"three");
    }

    #[test]
    fn patches_are_combined_and_the_highest_wins_an_address() {
        let w = World::new("patches");
        let (mut top, mut low) = (w.make_mod("top"), w.make_mod("low"));
        // Comments in another encoding don't matter.
        top.contents.files.insert("exefs/a.pchtxt".into(), put(&top.dir.join("a.pchtxt"), b"@nsobid-AB\n// caf\xe9\n@enabled\n00000110 01020304\n@stop\n"));
        w.file(&mut low, "exefs/b.pchtxt", "@nsobid-AB\n@enabled\n00000110 0A0B0C0D\n00000120 05060708\n@stop\n");
        let (_, warnings) = w.merge(&[&top, &low]).unwrap();
        assert!(warnings.len() == 1 && warnings[0].contains("[low] patch at 00000010 skipped"), "{warnings:?}");
        let text = std::fs::read_to_string(w.out().join("exefs/acmm_AB.pchtxt")).unwrap();
        let writes = super::super::exefs::Pchtxt::parse(&text).unwrap().by_build.remove("AB").unwrap();
        assert_eq!(writes.iter().map(|w| w.bytes.clone()).collect::<Vec<_>>(), [vec![1, 2, 3, 4], vec![5, 6, 7, 8]]);
    }

    #[test]
    fn conflicts_list_the_winner_first() {
        let w = World::new("conflicts");
        let (mut a, mut b, mut c) = (w.make_mod("a"), w.make_mod("b"), w.make_mod("c"));
        w.asset(&mut a, 1, "a");
        w.asset(&mut c, 1, "c");
        w.asset(&mut b, 2, "only b");
        for m in [&mut b, &mut c] {
            w.rdb(m, "CharacterEditor.rdb", vec![]);
            w.file(m, "romfs/a.bin", "x");
            w.file(m, "exefs/p.pchtxt", "x");
        }
        let found: Vec<_> = find_conflicts(&[&a, &b, &c]).into_iter().map(|c| (c.kind, c.mods)).collect();
        use ConflictKind::*;
        assert_eq!(found, [(Asset, vec![0, 2]), (Rdb, vec![1, 2]), (File, vec![1, 2]), (Patch, vec![1, 2])]);
    }
}
