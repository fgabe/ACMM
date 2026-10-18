//! The mod library: installing, listing, scanning and removing mods.
//!
//! Every installed mod lives in `<app dir>/mods/<id>/`, laid out like an emulator mod
//! (`romfs/`, `exefs/`), next to an `aocmm.json` metadata file. Loose asset files are
//! always normalised into `romfs/asset/data/`.

use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

use super::config::{mods_dir, read_json, write_json};
use super::ktid::Ktid;

const META_FILE: &str = "aocmm.json";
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
        let meta = read_json::<ModMeta>(&dir.join(META_FILE)).unwrap_or_else(|_| ModMeta { name: id.clone(), ..Default::default() });
        let contents = scan_mod(&dir);
        mods.push(InstalledMod { id, dir, meta, contents });
    }
    mods
}

pub fn remove_mod(m: &InstalledMod) -> Result<()> {
    let root = mods_dir();
    ensure!(m.dir.starts_with(&root) && m.dir != root, "refusing to delete {}", m.dir.display());
    std::fs::remove_dir_all(&m.dir).with_context(|| format!("deleting {}", m.dir.display()))
}

fn eq_ic(c: &Component, name: &str) -> bool {
    c.as_os_str().to_string_lossy().eq_ignore_ascii_case(name)
}

pub fn scan_mod(dir: &Path) -> ModContents {
    let mut c = ModContents::default();
    for entry in WalkDir::new(dir).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let Ok(rel) = path.strip_prefix(dir) else { continue };
        let comps: Vec<Component> = rel.components().collect();
        if comps.len() < 2 || !(eq_ic(&comps[0], "romfs") || eq_ic(&comps[0], "exefs")) {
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
    let preview = find_preview(&root);
    let prepared = PreparedInstall { source: source.to_path_buf(), candidates, meta, preview, temp };
    if prepared.candidates.is_empty() {
        bail!("No Age of Calamity mod found in {} (expected a romfs/ or exefs/ folder, or 0x????????.file assets)", source.display());
    }
    Ok(prepared)
}

/// Copy the chosen candidate into the library and return the new mod's id.
pub fn commit_install(prepared: &PreparedInstall, candidate: usize, meta: ModMeta) -> Result<String> {
    let cand = prepared.candidates.get(candidate).context("invalid option")?;
    let id = format!("{}-{}", slug(&meta.name), unique_suffix());
    let dest = mods_dir().join(&id);
    std::fs::create_dir_all(&dest)?;

    let result = (|| -> Result<()> {
        if let Some(romfs) = &cand.romfs {
            copy_tree(romfs, &dest.join("romfs"))?;
        }
        if let Some(exefs) = &cand.exefs {
            copy_tree(exefs, &dest.join("exefs"))?;
        }
        if let Some(loose) = &cand.loose_data {
            copy_tree(loose, &dest.join("romfs/asset/data"))?;
        }

        let mut meta = meta.clone();
        meta.installed_at = now_secs();
        if let Some(preview) = &prepared.preview {
            let ext = preview.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            let name = format!("preview.{ext}");
            std::fs::copy(preview, dest.join(&name))?;
            meta.preview = Some(name);
        }
        write_json(&dest.join(META_FILE), &meta)
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&dest);
        return Err(e);
    }
    Ok(id)
}

fn has_asset_files(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .any(|e| e.path().is_file() && e.file_name().to_string_lossy().to_lowercase().starts_with("0x"))
        })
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
        out.push(Candidate { label: ".".into(), romfs: Some(root.to_path_buf()), exefs: None, loose_data: None });
        return out;
    }

    let mut walker = WalkDir::new(root).max_depth(8).into_iter();
    while let Some(Ok(entry)) = walker.next() {
        if !entry.file_type().is_dir() {
            continue;
        }
        let dir = entry.path();
        let romfs = child_ic(dir, "romfs");
        let exefs = child_ic(dir, "exefs");
        if romfs.is_some() || exefs.is_some() {
            // Mods run through the old command-line merger keep their assets in `data/` next to `romfs/`.
            let loose = child_ic(dir, "data").filter(|d| has_asset_files(d));
            out.push(Candidate { label: label(dir), romfs, exefs, loose_data: loose });
            walker.skip_current_dir();
            continue;
        }
        if dir.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("asset")) {
            // A bare `asset/` folder: its parent stands in for romfs.
            let parent = dir.parent().unwrap_or(root);
            out.push(Candidate { label: label(parent), romfs: Some(parent.to_path_buf()), exefs: None, loose_data: None });
            walker.skip_current_dir();
            continue;
        }
        if has_asset_files(dir) {
            out.push(Candidate { label: label(dir), romfs: None, exefs: None, loose_data: Some(dir.to_path_buf()) });
            walker.skip_current_dir();
        }
    }
    out
}

fn find_preview(root: &Path) -> Option<PathBuf> {
    let mut images: Vec<PathBuf> = WalkDir::new(root)
        .max_depth(6)
        .into_iter()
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
    let path = WalkDir::new(root)
        .max_depth(3)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .find(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            (n.ends_with(".txt") || n.ends_with(".md")) && (n.contains("readme") || n.contains("info") || n.contains("description"))
        })?;
    let text = std::fs::read_to_string(path).ok()?;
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
        "rar" => bail!("RAR archives aren't supported. Extract it first, then use \"Install from folder\"."),
        _ => bail!("Unsupported file type .{ext}. Use a .zip or .7z archive, or a folder."),
    }
    Ok(())
}

pub fn copy_tree(src: &Path, dest: &Path) -> Result<()> {
    for entry in WalkDir::new(src) {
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
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{:x}", (nanos as u64) ^ (std::process::id() as u64) << 48)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_nested_options() {
        let tmp = std::env::temp_dir().join(format!("aocmm-test-{}", unique_suffix()));
        std::fs::create_dir_all(tmp.join("Mod/Option A/romfs/asset/data")).unwrap();
        std::fs::create_dir_all(tmp.join("Mod/Option B/romfs/asset/data")).unwrap();
        std::fs::create_dir_all(tmp.join("Other/asset")).unwrap();
        std::fs::create_dir_all(tmp.join("Loose")).unwrap();
        std::fs::write(tmp.join("Loose/0x00000001.file"), b"x").unwrap();
        let c = find_candidates(&tmp);
        let labels: Vec<_> = c.iter().map(|c| c.label.as_str()).collect();
        assert!(labels.contains(&"Mod/Option A") && labels.contains(&"Mod/Option B"));
        assert!(labels.contains(&"Other") && labels.contains(&"Loose"));
        std::fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Link's  Champion Tunic!"), "link-s-champion-tunic");
        assert_eq!(clean_name("heart_container-oot  style"), "heart container oot style");
    }
}
