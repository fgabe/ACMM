//! Problems worth knowing about before merging: things that would make a mod silently
//! not work in-game.

use serde::Serialize;
use std::path::Path;

use super::exefs::Pchtxt;
use super::index::GameIndex;
use super::merger::MANIFEST_FILE;
use super::mods::InstalledMod;
use super::nx::GameSource;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct Issue {
    pub severity: Severity,
    /// Mod id, or `None` for setup problems.
    pub mod_id: Option<String>,
    pub mod_name: Option<String>,
    pub title: String,
    pub detail: String,
}

pub struct CheckInput<'a> {
    pub index: Option<&'a GameIndex>,
    pub game: Option<&'a GameSource>,
    /// Enabled mods, highest priority first.
    pub mods: &'a [&'a InstalledMod],
    pub output: Option<&'a Path>,
    pub perf_on: bool,
}

fn issue(severity: Severity, m: Option<&InstalledMod>, title: impl Into<String>, detail: impl Into<String>) -> Issue {
    Issue {
        severity,
        mod_id: m.map(|m| m.id.clone()),
        mod_name: m.map(|m| m.meta.name.clone()),
        title: title.into(),
        detail: detail.into(),
    }
}

pub fn check(input: &CheckInput) -> Vec<Issue> {
    let mut out = Vec::new();
    setup(input, &mut out);
    for m in input.mods {
        one_mod(input, m, &mut out);
    }
    out.sort_by_key(|i| std::cmp::Reverse(i.severity));
    out
}

fn setup(input: &CheckInput, out: &mut Vec<Issue>) {
    if input.index.is_none() {
        out.push(issue(Severity::Error, None, "Game files not ready", "Set your game files in Settings (or wait for them to finish loading)."));
    }
    let Some(output) = input.output else {
        out.push(issue(Severity::Error, None, "No output folder", "Choose where the merged mod goes in Settings → Output."));
        return;
    };
    // Other mods in the same emulator mod folder load alongside the merged one.
    if let Some(parent) = output.parent() {
        let is_emulator_folder = parent.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(super::config::TITLE_ID));
        if is_emulator_folder {
            let others: Vec<String> = std::fs::read_dir(parent)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.path() != output && !e.path().join(MANIFEST_FILE).exists())
                .filter(|e| ["romfs", "exefs"].iter().any(|d| e.path().join(d).is_dir()))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            if !others.is_empty() {
                out.push(issue(
                    Severity::Warning,
                    None,
                    format!("{} other mod folder{} in your emulator", others.len(), if others.len() == 1 { "" } else { "s" }),
                    format!(
                        "{} {} loaded by the emulator next to the merged mod and can override it. Import {} into the app (File → Import mods from a folder), then disable or move {} in the emulator.",
                        others.join(", "),
                        if others.len() == 1 { "is" } else { "are" },
                        if others.len() == 1 { "it" } else { "them" },
                        if others.len() == 1 { "it" } else { "them" },
                    ),
                ));
            }
        }
    }
}

fn one_mod(input: &CheckInput, m: &InstalledMod, out: &mut Vec<Issue>) {
    let c = &m.contents;
    let mut patch_files: Vec<&std::path::PathBuf> = c
        .files
        .iter()
        .filter(|(k, _)| k.starts_with("exefs/") && k.to_ascii_lowercase().ends_with(".pchtxt"))
        .map(|(_, p)| p)
        .collect();
    let replaced_by_panel = input.perf_on && m.meta.gamebanana.as_ref().is_some_and(|g| super::perf::SOURCE_MODS.contains(&g.mod_id));
    if replaced_by_panel {
        out.push(issue(Severity::Info, Some(m), "Replaced by the Performance panel", "Its patches are left out while the panel is on. You can uninstall this mod."));
        patch_files.clear();
    }

    if c.data.is_empty() && c.rdbs.is_empty() && c.files.is_empty() {
        out.push(issue(Severity::Error, Some(m), "Nothing to merge", "This mod has no romfs, exefs or cheats files. It may have been installed from the wrong folder."));
        return;
    }

    if let Some(idx) = input.index {
        let unknown: Vec<String> = c.data.keys().filter(|k| !idx.contains(**k)).map(|k| k.to_string()).collect();
        if !unknown.is_empty() {
            out.push(issue(
                Severity::Warning,
                Some(m),
                format!("{} asset{} not in your game version", unknown.len(), if unknown.len() == 1 { "" } else { "s" }),
                format!("They will be skipped: {}{}. The mod was probably made for another version of the game.", unknown.iter().take(6).cloned().collect::<Vec<_>>().join(", "), if unknown.len() > 6 { ", …" } else { "" }),
            ));
        }
        if let Some(game) = input.game {
            let mut missing: Vec<u8> = c.data.keys().filter_map(|k| idx.dlc_pack(*k)).filter(|p| !game.dlc_packs.contains(p)).collect();
            missing.sort_unstable();
            missing.dedup();
            if !missing.is_empty() {
                let packs = missing.iter().map(u8::to_string).collect::<Vec<_>>().join(", ");
                out.push(issue(
                    Severity::Warning,
                    Some(m),
                    format!("Needs DLC pack {packs}"),
                    format!("Some of its assets come from DLC pack {packs}, which isn't in your game files. Those changes only show up if the DLC is installed in your emulator."),
                ));
            }
        }
        for name in c.rdbs.keys() {
            if !idx.is_vanilla_rdb(name) {
                out.push(issue(Severity::Warning, Some(m), format!("Unknown file {name}"), "Your game has no such RDB file; it will be copied as-is and probably ignored by the game."));
            }
        }
    }

    for rel in c.files.keys() {
        if let Some(name) = rel.strip_prefix("romfs/asset/")
            && let Some(pos) = name.to_ascii_lowercase().find(".rdb.bin") {
                let rdb = &name[..pos + 4];
                if !c.rdbs.keys().any(|r| r.eq_ignore_ascii_case(rdb)) {
                    out.push(issue(Severity::Error, Some(m), format!("{name} without {rdb}"), "Packed game data can only be used together with its RDB file. It will be skipped."));
                }
            }
    }

    // Executable patches for another game build won't apply.
    if let Some(build) = input.game.and_then(|g| g.build_id.as_deref()) {
        let mut builds = Vec::new();
        for p in &patch_files {
            if let Ok(parsed) = std::fs::read_to_string(p).map_err(anyhow::Error::from).and_then(|t| Pchtxt::parse(&t)) {
                builds.extend(parsed.by_build.into_keys());
            }
        }
        // A mod may also patch other modules; it's only a problem if none target the game's executable.
        if !builds.is_empty() && !builds.iter().any(|b| build.to_ascii_uppercase().starts_with(b.as_str()) || b.starts_with(&build.to_ascii_uppercase())) {
            out.push(issue(
                Severity::Warning,
                Some(m),
                "Patches are for another game version",
                format!("Its executable patches target build {}…, your game is build {}…. They won't apply.", &builds[0][..builds[0].len().min(16)], &build[..build.len().min(16)]),
            ));
        }
    }

    if !c.warnings.is_empty() {
        out.push(issue(Severity::Info, Some(m), format!("{} file{} ignored", c.warnings.len(), if c.warnings.len() == 1 { "" } else { "s" }), c.warnings.join("\n")));
    }
}
