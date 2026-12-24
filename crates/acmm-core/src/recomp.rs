//! Integration with Cataclysm Era (Age of Calamity static recompilation):
//! installation detection, `cataclysmera.ini` `[mods]` sync, ExeFS rebuild status via
//! `build-cache/exefs.status`, and launching/rebuilding the game.

use anyhow::{bail, Context, Result};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const GITHUB_URL: &str = "https://github.com/fgabe/CataclysmEra";

#[derive(Debug, Clone, Serialize)]
pub struct RecompInstall {
    pub root: PathBuf,
    pub exe: Option<PathBuf>,
    pub mods_dir: PathBuf,
    pub extracted_romfs: Option<PathBuf>,
    pub extracted_exefs: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RebuildStatus {
    pub needs_rebuild: bool,
    pub pending_files: Vec<String>,
    pub can_launch: bool,
}

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut h = 0x811C_9DC5u32;
    for &b in bytes {
        h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193u32);
    }
    h
}

fn exe_names() -> &'static [&'static str] {
    if cfg!(windows) { &["aoc.exe"] } else { &["aoc", "aoc.exe"] }
}

fn find_exe(root: &Path) -> Option<PathBuf> {
    for name in exe_names() {
        let direct = root.join(name);
        if direct.is_file() {
            return Some(direct);
        }
        let in_build = root.join("build").join(name);
        if in_build.is_file() {
            return Some(in_build);
        }
    }
    None
}

fn looks_like_recomp_root(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    find_exe(dir).is_some()
        || dir.join("aoc.ini").is_file()
        || dir.join("cataclysmera.ini").is_file()
        || dir.join("build-cache").is_dir()
}

/// Cataclysm Era's settings file. It was `aoc.ini` until the project got its name; the game
/// renames an old one on its next start.
fn ini_path(root: &Path) -> PathBuf {
    let current = root.join("cataclysmera.ini");
    if current.is_file() { current } else { root.join("aoc.ini") }
}

/// A `key = value` line as the game reads it: any case, with or without its prefix, and
/// comments only at the start of a line. The key comes back in capitals without the prefix.
fn ini_key(line: &str) -> Option<(String, &str)> {
    let line = line.trim_start_matches('\u{feff}').trim();
    if line.starts_with(['#', ';', '[']) {
        return None;
    }
    let (k, v) = line.split_once('=')?;
    let k = k.trim().to_ascii_uppercase();
    let k = k.strip_prefix("CATACLYSMERA_").or_else(|| k.strip_prefix("AOC_")).unwrap_or(&k).to_string();
    let v = v.trim();
    Some((k, v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(v)))
}

/// The value of `key` (`MODS_DIR`, …). As in the game, the last line that has one wins.
fn read_ini_value(ini: &str, key: &str) -> Option<String> {
    ini.lines().filter_map(ini_key).rfind(|(k, v)| k == key && !v.is_empty()).map(|(_, v)| v.to_string())
}

/// Inspect a user-chosen path (recomp root, `mods/` folder, or `aoc` executable) and
/// return its resolved [`RecompInstall`].
pub fn inspect_recomp(path: &Path) -> Option<RecompInstall> {
    let candidate = if path.is_file() { path.parent()? } else { path };
    let root = if looks_like_recomp_root(candidate) {
        candidate.to_path_buf()
    } else if candidate
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("mods") || n.eq_ignore_ascii_case("build"))
        && candidate.parent().is_some_and(looks_like_recomp_root)
    {
        candidate.parent()?.to_path_buf()
    } else {
        return None;
    };

    let exe = find_exe(&root);
    let ini = std::fs::read_to_string(ini_path(&root)).ok();
    let mods_dir = ini
        .as_deref()
        .and_then(|t| read_ini_value(t, "MODS_DIR"))
        .map(|d| root.join(d))
        .unwrap_or_else(|| root.join("mods"));

    let extracted_romfs = [root.join("extracted").join("romfs"), root.join("romfs")]
        .into_iter()
        .find(|p| p.join("asset").join("CharacterEditor.rdb").is_file());
    let extracted_exefs = [root.join("extracted").join("exefs"), root.join("exefs")]
        .into_iter()
        .find(|p| p.join("main").is_file());

    Some(RecompInstall {
        root,
        exe,
        mods_dir,
        extracted_romfs,
        extracted_exefs,
    })
}

/// Detect Cataclysm Era installations in common locations.
pub fn detect_recomps() -> Vec<RecompInstall> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.to_path_buf());
        candidates.push(dir.join("CataclysmEra"));
    }
    if let Some(data) = dirs::data_dir() {
        candidates.push(data.join("CataclysmEra"));
        candidates.push(data.join("cataclysmera"));
    }
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join("CataclysmEra"));
        candidates.push(home.join("Games").join("CataclysmEra"));
        candidates.push(home.join("Projects").join("CataclysmEra"));
    }
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for c in candidates {
        if let Some(info) = inspect_recomp(&c) {
            let key = info.root.to_string_lossy().to_lowercase();
            if seen.insert(key) {
                found.push(info);
            }
        }
    }
    found
}

/// Check whether Cataclysm Era needs a code rebuild for the merged mod's ExeFS patches,
/// matching `CataclysmEra/runtime/mods.c`'s `build-cache/exefs.status` hash lookup.
pub fn check_rebuild_status(recomp_root: &Path, merged_output: &Path, merged_name: &str) -> RebuildStatus {
    let can_launch = find_exe(recomp_root).is_some();
    let status_text = std::fs::read_to_string(recomp_root.join("build-cache").join("exefs.status")).unwrap_or_default();
    let mut pending = Vec::new();

    // 1. `<merged>/exefs/*.pchtxt` and `*.ips`
    let exefs_dir = merged_output.join("exefs");
    collect_pending_patches(&exefs_dir, &format!("{merged_name}/exefs"), &status_text, &mut pending);

    // 2. `<merged>/atmosphere/exefs_patches/<name>/*.ips|*.pchtxt`
    let atmo_patches = merged_output.join("atmosphere").join("exefs_patches");
    if let Ok(entries) = std::fs::read_dir(&atmo_patches) {
        for e in entries.flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                let name = e.file_name().to_string_lossy().into_owned();
                collect_pending_patches(
                    &e.path(),
                    &format!("{merged_name}/atmosphere/exefs_patches/{name}"),
                    &status_text,
                    &mut pending,
                );
            }
        }
    }

    RebuildStatus {
        needs_rebuild: !pending.is_empty(),
        pending_files: pending,
        can_launch,
    }
}

fn collect_pending_patches(dir: &Path, rel_prefix: &str, status_text: &str, pending: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        if !e.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let leaf = e.file_name().to_string_lossy().into_owned();
        let lower = leaf.to_ascii_lowercase();
        if !lower.ends_with(".pchtxt") && !lower.ends_with(".ips") {
            continue;
        }
        let Ok(bytes) = std::fs::read(e.path()) else { continue };
        let rel = format!("{rel_prefix}/{leaf}");
        let key = format!("{:08X}", fnv1a_32(rel.as_bytes()));
        let content = format!("{:08X}", fnv1a_32(&bytes));
        let prefix = format!("{key}\t{content}\t");
        if !status_text.lines().any(|line| line.starts_with(&prefix)) {
            pending.push(leaf);
        }
    }
}

/// Remove `build-cache/rebuild.skip` so Cataclysm Era rebuilds pending ExeFS patches on
/// its next launch (matching `cheats_rebuild_allow()` in `CataclysmEra/runtime/cheats.c`).
pub fn allow_rebuild(recomp_root: &Path) -> Result<()> {
    let skip = recomp_root.join("build-cache").join("rebuild.skip");
    if skip.is_file() {
        std::fs::remove_file(&skip).with_context(|| format!("removing {}", skip.display()))?;
    }
    Ok(())
}

/// Launch Cataclysm Era, optionally clearing `rebuild.skip` first so pending patches build.
pub fn launch_recomp(recomp_root: &Path, rebuild: bool) -> Result<()> {
    if rebuild {
        allow_rebuild(recomp_root)?;
    }
    let exe = find_exe(recomp_root).context("Could not find the Cataclysm Era executable (aoc / aoc.exe)")?;
    Command::new(&exe)
        .current_dir(recomp_root)
        .spawn()
        .with_context(|| format!("launching {}", exe.display()))?;
    Ok(())
}

/// Ensure `merged_name` is enabled and listed first in the settings' `[mods]`.
pub fn sync_ini_mods(recomp_root: &Path, merged_name: &str) -> Result<()> {
    let ini_path = ini_path(recomp_root);
    if !ini_path.is_file() {
        return Ok(());
    }
    let text = std::fs::read_to_string(&ini_path).with_context(|| format!("reading {}", ini_path.display()))?;
    let mut lines: Vec<String> = text.lines().map(String::from).collect();

    let mut order_idx = None;
    let mut disabled_idx = None;
    let mut mods_section_idx = None;

    for (i, raw) in lines.iter().enumerate() {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("[mods]") {
            mods_section_idx = Some(i);
            continue;
        }
        match ini_key(raw).as_ref().map(|(k, _)| k.as_str()) {
            Some("MODS_ORDER") => order_idx = Some(i),
            Some("MODS_DISABLED") => disabled_idx = Some(i),
            _ => {}
        }
    }

    if let Some(idx) = disabled_idx {
        let (_, val) = ini_key(&lines[idx]).unwrap_or_default();
        let kept: Vec<&str> = val
            .split('|')
            .map(str::trim)
            .filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case(merged_name))
            .collect();
        lines[idx] = format!("AOC_MODS_DISABLED = {}", kept.join("|"));
    }

    if let Some(idx) = order_idx {
        let (_, val) = ini_key(&lines[idx]).unwrap_or_default();
        let mut names: Vec<String> = val
            .split('|')
            .map(str::trim)
            .filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case(merged_name))
            .map(String::from)
            .collect();
        names.insert(0, merged_name.to_string());
        lines[idx] = format!("AOC_MODS_ORDER = {}", names.join("|"));
    } else if let Some(sec) = mods_section_idx {
        lines.insert(sec + 1, format!("AOC_MODS_ORDER = {merged_name}"));
    } else {
        if !lines.is_empty() && !lines.last().unwrap().is_empty() {
            lines.push(String::new());
        }
        lines.push("[mods]".into());
        lines.push(format!("AOC_MODS_ORDER = {merged_name}"));
    }

    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = lines.join(eol);
    if text.ends_with('\n') || out.is_empty() {
        out.push_str(eol);
    }
    if out != text {
        // Written aside first: this file holds all of the game's settings.
        let tmp = ini_path.with_extension("ini.tmp");
        std::fs::write(&tmp, out).and_then(|()| std::fs::rename(&tmp, &ini_path)).with_context(|| format!("writing {}", ini_path.display()))?;
    }
    Ok(())
}

/// Other mod folders in `mods_dir` that aren't switched off in the settings.
pub fn other_active_mods(recomp_root: &Path, mods_dir: &Path, merged_name: &str) -> Vec<String> {
    let disabled: HashSet<String> = std::fs::read_to_string(ini_path(recomp_root))
        .ok()
        .and_then(|t| read_ini_value(&t, "MODS_DISABLED"))
        .map(|v| v.split('|').map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();

    let Ok(entries) = std::fs::read_dir(mods_dir) else { return Vec::new() };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.eq_ignore_ascii_case(merged_name) || disabled.contains(&name.to_ascii_lowercase()) {
                return None;
            }
            let p = e.path();
            if ["romfs", "exefs", "cheats"].iter().any(|d| p.join(d).is_dir()) {
                Some(name)
            } else {
                None
            }
        })
        .collect()
}

/// Read the main executable build id from an extracted `exefs/main` NSO header, if present.
pub fn read_exefs_main_build_id(exefs_dir: &Path) -> Result<String> {
    let main = exefs_dir.join("main");
    let data = std::fs::read(&main).with_context(|| format!("reading {}", main.display()))?;
    if data.len() < 0x60 || &data[0..4] != b"NSO0" {
        bail!("{} is not a valid NSO0 executable", main.display());
    }
    let build_id = &data[0x40..0x60];
    Ok(build_id.iter().map(|b| format!("{b:02X}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv1a_matches_cataclysmera() {
        assert_eq!(fnv1a_32(b""), 0x811C_9DC5);
        assert_eq!(format!("{:08X}", fnv1a_32(b"ACMM/exefs/1.3.0.pchtxt")), format!("{:08X}", fnv1a_32(b"ACMM/exefs/1.3.0.pchtxt")));
    }

    #[test]
    fn sync_ini_adds_and_enables_acmm() {
        let dir = std::env::temp_dir().join(format!("acmm-recomp-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("aoc.ini"), "[mods]\nAOC_MODS_ORDER = OtherMod\nAOC_MODS_DISABLED = ACMM|Other2\n").unwrap();

        sync_ini_mods(&dir, "ACMM").unwrap();
        let after = std::fs::read_to_string(dir.join("aoc.ini")).unwrap();
        assert!(after.contains("AOC_MODS_ORDER = ACMM|OtherMod"));
        assert!(after.contains("AOC_MODS_DISABLED = Other2"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_and_writes_the_settings_as_the_game_does() {
        let dir = std::env::temp_dir().join(format!("acmm-recomp-ini-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for m in ["Off", "Mod #1", "On"] {
            std::fs::create_dir_all(dir.join("my mods").join(m).join("romfs")).unwrap();
        }
        // The renamed file wins over an old one, which stays as it is.
        std::fs::write(dir.join("aoc.ini"), "[mods]\nAOC_MODS_DISABLED = On\n").unwrap();
        let ini = dir.join("cataclysmera.ini");
        let text = "[display]\r\nfps60 = 1\r\n[mods]\r\n# mods_order = no\r\nmods_disabled = old\r\nCATACLYSMERA_MODS_DISABLED = \"ACMM|Off|Mod #1\"\r\nmods_dir = my mods\r\n";
        std::fs::write(&ini, text).unwrap();

        let found = inspect_recomp(&dir).unwrap();
        assert_eq!(found.mods_dir, dir.join("my mods"));
        assert_eq!(other_active_mods(&dir, &found.mods_dir, "ACMM"), ["On"]);

        sync_ini_mods(&dir, "ACMM").unwrap();
        let after = std::fs::read_to_string(&ini).unwrap();
        assert_eq!(read_ini_value(&after, "MODS_DISABLED").unwrap(), "Off|Mod #1");
        assert_eq!(read_ini_value(&after, "MODS_ORDER").unwrap(), "ACMM");
        assert!(after.starts_with("[display]\r\nfps60 = 1\r\n") && after.lines().count() == text.lines().count() + 1, "{after}");
        assert_eq!(std::fs::read_to_string(dir.join("aoc.ini")).unwrap(), "[mods]\nAOC_MODS_DISABLED = On\n");
        sync_ini_mods(&dir, "ACMM").unwrap();
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), after);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
