//! Problems worth knowing about before merging: things that would make a mod silently
//! not work in-game.

use serde::Serialize;
use std::path::{Path, PathBuf};

use super::config::TargetMode;
use super::exefs::Pchtxt;
use super::index::GameIndex;
use super::merger::is_merged_output;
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
    /// What the user can do about it, best first.
    pub fixes: Vec<Fix>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Fix {
    /// Turn the mod off in the current profile.
    DisableMod,
    Uninstall,
    OpenSettings,
    /// The Performance panel, where emulator settings are tuned.
    OpenPerformance,
    /// Open the mod's GameBanana page in the browser view.
    GameBanana { gb_id: u64 },
    /// Import these emulator mod folders into ACMM, then move them out of the emulator's way.
    ImportAndDisable { dir: PathBuf, folders: Vec<String> },
    /// Use the mod's options as parts that are all on, instead of pick-one variants.
    UseAsParts,
}

impl Issue {
    fn fix(mut self, f: Fix) -> Self {
        self.fixes.push(f);
        self
    }
}

pub struct CheckInput<'a> {
    pub index: Option<&'a GameIndex>,
    pub game: Option<&'a GameSource>,
    /// The game's romfs folder, to compare replaced files with the originals when they're
    /// there (a full dump has them; ACMM's cache from .xci/.nsp only keeps the RDBs).
    pub romfs: Option<&'a Path>,
    /// Enabled mods, highest priority first.
    pub mods: &'a [&'a InstalledMod],
    pub output: Option<&'a Path>,
    pub perf_on: bool,
    /// The Performance panel's 60 FPS patch is on.
    pub perf_fps60: bool,
    pub target_mode: Option<TargetMode>,
    pub recomp_dir: Option<&'a Path>,
}

fn issue(severity: Severity, m: Option<&InstalledMod>, title: impl Into<String>, detail: impl Into<String>) -> Issue {
    Issue {
        severity,
        mod_id: m.map(|m| m.id.clone()),
        mod_name: m.map(|m| m.meta.name.clone()),
        title: title.into(),
        detail: detail.into(),
        fixes: Vec::new(),
    }
}

/// "Disable" plus, for GameBanana mods, a link to look for a newer version.
fn version_fixes(i: Issue, m: &InstalledMod) -> Issue {
    let i = i.fix(Fix::DisableMod);
    match &m.meta.gamebanana {
        Some(g) => i.fix(Fix::GameBanana { gb_id: g.mod_id }),
        None => i,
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
    if input.perf_fps60 && input.output.is_some_and(|o| super::config::atmosphere_root(o).is_some()) {
        out.push(issue(
            Severity::Warning,
            None,
            "60 FPS can't run on a real Switch",
            "The 60 FPS patch only works on emulators: its added code sits where the console won't run code, so it crashes on launch. It's left out of this merge; resolution and graphics patches still apply.",
        ));
    }
    if input.index.is_none() {
        out.push(issue(Severity::Error, None, "Game files not ready", "Set your game files in Settings (or wait for them to finish loading).").fix(Fix::OpenSettings));
    }
    let Some(output) = input.output else {
        out.push(issue(Severity::Error, None, "No output folder", "Choose where the merged mod goes in Settings → Output.").fix(Fix::OpenSettings));
        return;
    };
    // Other mods in the same emulator or recomp mod folder load alongside the merged one.
    if input.target_mode == Some(TargetMode::Recomp)
        && let (Some(recomp_root), Some(parent)) = (input.recomp_dir, output.parent())
    {
        let merged_name = output.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "ACMM".into());
        let others = super::recomp::other_active_mods(recomp_root, parent, &merged_name);
        if !others.is_empty() {
            out.push(issue(
                Severity::Warning,
                None,
                format!("{} other active mod{} in Cataclysm Era", others.len(), if others.len() == 1 { "" } else { "s" }),
                format!(
                    "{} {} enabled in Cataclysm Era's mods folder alongside the merged mod and can override it.",
                    others.join(", "),
                    if others.len() == 1 { "is" } else { "are" },
                ),
            ));
        }
    } else if let Some(parent) = output.parent() {
        let is_emulator_folder = parent.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(super::config::TITLE_ID));
        if is_emulator_folder {
            let others: Vec<String> = std::fs::read_dir(parent)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.path() != output && !is_merged_output(&e.path()))
                .filter(|e| ["romfs", "exefs"].iter().any(|d| e.path().join(d).is_dir()))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            if !others.is_empty() {
                let fix = Fix::ImportAndDisable { dir: parent.to_path_buf(), folders: others.clone() };
                out.push(issue(
                    Severity::Warning,
                    None,
                    format!("{} other mod folder{} in your emulator", others.len(), if others.len() == 1 { "" } else { "s" }),
                    format!(
                        "{} {} loaded by the emulator next to the merged mod and can override it. Import & disable copies {} into ACMM and moves the folder{} out of the emulator's mod folder (nothing is deleted).",
                        others.join(", "),
                        if others.len() == 1 { "is" } else { "are" },
                        if others.len() == 1 { "it" } else { "them" },
                        if others.len() == 1 { "" } else { "s" },
                    ),
                ).fix(fix));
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
        out.push(
            issue(Severity::Error, Some(m), "Nothing to merge", "This mod has no romfs, exefs or cheats files. It may have been installed from the wrong folder; reinstall it from the right one.")
                .fix(Fix::Uninstall)
                .fix(Fix::DisableMod),
        );
        return;
    }

    if m.options_look_like_parts() {
        out.push(
            issue(
                Severity::Warning,
                Some(m),
                "Options look like separate parts",
                format!(
                    "Its {} options change entirely different things, so they're probably meant to be used together, but only one is on. Use them as parts to turn them all on.",
                    m.meta.options.len()
                ),
            )
            .fix(Fix::UseAsParts),
        );
    }

    if let Some(idx) = input.index {
        let unknown: Vec<String> = c.data.keys().filter(|k| !idx.contains(**k)).map(|k| k.to_string()).collect();
        if !unknown.is_empty() {
            out.push(version_fixes(
                issue(
                    Severity::Warning,
                    Some(m),
                    format!("{} asset{} not in your game version", unknown.len(), if unknown.len() == 1 { "" } else { "s" }),
                    format!(
                        "They will be skipped: {}{}. The mod was probably made for another version of the game; a newer version of the mod may fix it.",
                        unknown.iter().take(6).cloned().collect::<Vec<_>>().join(", "),
                        if unknown.len() > 6 { ", …" } else { "" }
                    ),
                ),
                m,
            ));
        }
        if let Some(game) = input.game {
            let mut missing: Vec<u8> = c.data.keys().filter_map(|k| idx.dlc_pack(*k)).filter(|p| !game.dlc_packs.contains(p)).collect();
            missing.sort_unstable();
            missing.dedup();
            if !missing.is_empty() {
                let packs = missing.iter().map(u8::to_string).collect::<Vec<_>>().join(", ");
                out.push(
                    issue(
                        Severity::Warning,
                        Some(m),
                        format!("Needs DLC pack {packs}"),
                        format!("Some of its assets come from DLC pack {packs}, which isn't in your game files. Those changes only show up if the DLC is installed in your emulator. If you own it, add its file in Settings."),
                    )
                    .fix(Fix::OpenSettings)
                    .fix(Fix::DisableMod),
                );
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
                    out.push(
                        issue(Severity::Error, Some(m), format!("{name} without {rdb}"), "Packed game data can only be used together with its RDB file, which this mod doesn't include. It will be skipped.")
                            .fix(Fix::DisableMod),
                    );
                }
            }
    }

    // Replacement videos the game's player may not be able to play.
    let mut bad_videos = Vec::new();
    for (rel, path) in &c.files {
        let Some(game_rel) = rel.strip_prefix("romfs/").filter(|r| r.to_ascii_lowercase().ends_with(".webm")) else { continue };
        let Some(info) = super::video::read_info(path) else { continue };
        let original = input.romfs.map(|r| r.join(game_rel)).filter(|p| p.is_file()).and_then(|p| super::video::read_info(&p));
        let problem = match &original {
            Some(o) if o.codec != info.codec || (o.width, o.height) != (info.width, info.height) => Some(format!("{game_rel}: {}, the game's is {}", info.describe(), o.describe())),
            None if info.codec != super::video::GAME_CODEC => Some(format!("{game_rel}: {}, the game's videos are all VP9", info.describe())),
            _ => None,
        };
        bad_videos.extend(problem);
    }
    if !bad_videos.is_empty() {
        let n = bad_videos.len();
        out.push(version_fixes(
            issue(
                Severity::Warning,
                Some(m),
                if n == 1 { "A video in a format the game may not play".to_string() } else { format!("{n} videos in a format the game may not play") },
                format!(
                    "The game can freeze when such a video comes up; for the logo videos that's at startup, so the game seems not to launch.\n{}",
                    bad_videos.join("\n")
                ),
            ),
            m,
        ));
    }

    // Executable patches for another game build won't apply.
    if let Some(build) = input.game.and_then(|g| g.build_id.as_deref()) {
        let mut builds = Vec::new();
        for p in &patch_files {
            if let Ok(parsed) = Pchtxt::read_text(p).and_then(|t| Pchtxt::parse(&t)) {
                builds.extend(parsed.by_build.into_keys());
            }
        }
        // A mod may also patch other modules; it's only a problem if none target the game's executable.
        if !builds.is_empty() && !builds.iter().any(|b| build.to_ascii_uppercase().starts_with(b.as_str()) || b.starts_with(&build.to_ascii_uppercase())) {
            out.push(version_fixes(
                issue(
                    Severity::Warning,
                    Some(m),
                    "Patches are for another game version",
                    format!("Its executable patches target build {}…, your game is build {}…. They won't apply.", builds[0].chars().take(16).collect::<String>(), build.chars().take(16).collect::<String>()),
                ),
                m,
            ));
        }
    }

    if input.target_mode == Some(TargetMode::Recomp) {
        let has_plugin = c.files.keys().any(|k| {
            let lower = k.to_ascii_lowercase();
            lower == "exefs/main" || lower.starts_with("exefs/subsdk")
        });
        if has_plugin {
            out.push(
                issue(
                    Severity::Warning,
                    Some(m),
                    "Code plugin not supported on Cataclysm Era",
                    "This mod includes exefs/main or subsdk* modules. Cataclysm Era has no Switch module loader and keeps plugin mods disabled.",
                )
                .fix(Fix::DisableMod),
            );
        }
    }

    if !c.warnings.is_empty() {
        out.push(issue(Severity::Info, Some(m), format!("{} file{} ignored", c.warnings.len(), if c.warnings.len() == 1 { "" } else { "s" }), c.warnings.join("\n")));
    }
}

#[cfg(test)]
mod tests {
    use super::super::mods::{GbLink, ModMeta};
    use super::super::rdb::tests::{entry, sample_rdb};
    use super::super::ktid::Ktid;
    use super::*;

    struct Dir(PathBuf);

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl Dir {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("acmm-check-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            Dir(d)
        }

        fn put(&self, rel: &str, bytes: &[u8]) -> PathBuf {
            let p = self.0.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, bytes).unwrap();
            p
        }

        /// Asset 1 is base-game data, asset 2 comes from DLC pack 2.
        fn index(&self) -> GameIndex {
            self.put("game/asset/A.rdb", &sample_rdb(vec![entry(1, "0@1", 8), entry(2, "0@1#2", 8)]));
            GameIndex::load_or_build(&self.0.join("game"), true, &mut |_| {}).unwrap()
        }
    }

    fn a_mod(name: &str) -> InstalledMod {
        InstalledMod { id: name.into(), dir: PathBuf::new(), meta: ModMeta { name: name.into(), ..Default::default() }, contents: Default::default() }
    }

    fn game() -> GameSource {
        GameSource { files: vec![], keys: PathBuf::new(), fingerprint: vec![], version: None, build_id: Some("ABCDEF0123".into()), dlc_packs: vec![1] }
    }

    fn input<'a>(index: &'a GameIndex, mods: &'a [&'a InstalledMod], output: &'a Path) -> CheckInput<'a> {
        CheckInput { index: Some(index), game: None, romfs: None, mods, output: Some(output), perf_on: false, perf_fps60: false, target_mode: None, recomp_dir: None }
    }

    fn titles(issues: &[Issue]) -> Vec<&str> {
        issues.iter().map(|i| i.title.as_str()).collect()
    }

    #[test]
    fn a_missing_setup_is_an_error_and_a_good_one_is_silent() {
        let d = Dir::new("setup");
        let none = check(&CheckInput { index: None, game: None, romfs: None, mods: &[], output: None, perf_on: false, perf_fps60: false, target_mode: None, recomp_dir: None });
        assert_eq!(titles(&none), ["Game files not ready", "No output folder"]);
        assert!(none.iter().all(|i| i.severity == Severity::Error && matches!(i.fixes[..], [Fix::OpenSettings])));

        let index = d.index();
        let mut m = a_mod("fine");
        m.contents.data.insert(Ktid(1), PathBuf::new());
        assert!(check(&input(&index, &[&m], &d.0.join("load/ACMM"))).is_empty());
    }

    #[test]
    fn finds_other_mods_next_to_the_output() {
        let d = Dir::new("others");
        let index = d.index();
        let load = format!("load/{}", super::super::config::TITLE_ID);
        d.put(&format!("{load}/Loose/romfs/a"), b"");
        d.put(&format!("{load}/Notes/readme.txt"), b"");
        d.put(&format!("{load}/Old merge/romfs/a"), b"");
        d.put(&format!("{load}/Old merge/{}", super::super::merger::MANIFEST_FILE), b"{}");
        d.put(&format!("{load}/ACMM/romfs/a"), b"");
        let issues = check(&input(&index, &[], &d.0.join(&load).join("ACMM")));
        assert_eq!(titles(&issues), ["1 other mod folder in your emulator"]);
        assert!(matches!(&issues[0].fixes[..], [Fix::ImportAndDisable { folders, .. }] if folders == &["Loose"]));

        // Cataclysm Era skips the mods turned off in its own settings.
        d.put("era/aoc.ini", b"[env]\nAOC_MODS_DISABLED = Off\n");
        d.put("era/mods/Off/romfs/a", b"");
        d.put("era/mods/On/romfs/a", b"");
        let (era, out) = (d.0.join("era"), d.0.join("era/mods/ACMM"));
        let issues = check(&CheckInput { target_mode: Some(TargetMode::Recomp), recomp_dir: Some(&era), ..input(&index, &[], &out) });
        assert_eq!(titles(&issues), ["1 other active mod in Cataclysm Era"]);
        assert!(issues[0].detail.starts_with("On is enabled"));
    }

    #[test]
    fn finds_assets_the_game_does_not_have() {
        let d = Dir::new("assets");
        let index = d.index();
        let mut m = a_mod("m");
        m.meta.gamebanana = Some(GbLink { mod_id: 42, ..Default::default() });
        for k in [2, 77, 78] {
            m.contents.data.insert(Ktid(k), PathBuf::new());
        }
        m.contents.rdbs.insert("Nope.rdb".into(), PathBuf::new());
        m.contents.rdbs.insert("a.RDB".into(), PathBuf::new());
        let source = game();
        let out = d.0.join("load/ACMM");
        let issues = check(&CheckInput { game: Some(&source), ..input(&index, &[&m], &out) });
        assert_eq!(titles(&issues), ["2 assets not in your game version", "Needs DLC pack 2", "Unknown file Nope.rdb"]);
        assert!(matches!(issues[0].fixes[..], [Fix::DisableMod, Fix::GameBanana { gb_id: 42 }]));
        assert!(issues[0].detail.contains("0x0000004d, 0x0000004e."), "{}", issues[0].detail);
    }

    #[test]
    fn finds_mods_that_cannot_work_worst_first() {
        let d = Dir::new("files");
        let index = d.index();
        let mut packed = a_mod("packed");
        packed.contents.warnings.push("odd file".into());
        packed.contents.files.insert("romfs/asset/A.rdb.bin1_0".into(), PathBuf::new());
        let empty = a_mod("empty");
        let out = d.0.join("load/ACMM");
        let issues = check(&input(&index, &[&packed, &empty], &out));
        assert_eq!(titles(&issues), ["A.rdb.bin1_0 without A.rdb", "Nothing to merge", "1 file ignored"]);
        assert!(matches!(issues[1].fixes[..], [Fix::Uninstall, Fix::DisableMod]));

        packed.contents.rdbs.insert("a.rdb".into(), PathBuf::new());
        assert_eq!(titles(&check(&input(&index, &[&packed], &out))), ["1 file ignored"]);
    }

    #[test]
    fn finds_patches_for_another_game_build() {
        let d = Dir::new("patches");
        let index = d.index();
        let source = game();
        let out = d.0.join("load/ACMM");
        let found = |ids: &[&str], perf_on: bool, gb: u64| {
            let mut m = a_mod("m");
            m.meta.gamebanana = Some(GbLink { mod_id: gb, ..Default::default() });
            for id in ids {
                let p = d.put(&format!("{id}.pchtxt"), format!("@nsobid-{id}\n@enabled\n00000110 01\n").as_bytes());
                m.contents.files.insert(format!("exefs/{id}.PCHTXT"), p);
            }
            check(&CheckInput { game: Some(&source), perf_on, ..input(&index, &[&m], &out) }).into_iter().map(|i| i.title).collect::<Vec<_>>()
        };
        assert_eq!(found(&["99"], false, 1), ["Patches are for another game version"]);
        // Full ids, shortened ones, and mods that also patch another module are all fine.
        assert!(found(&["abcdef0123"], false, 1).is_empty());
        assert!(found(&["ABCD"], false, 1).is_empty());
        assert!(found(&["99", "ABCDEF012300"], false, 1).is_empty());
        // The Performance panel takes the place of the mods it's built from.
        assert_eq!(found(&["99"], true, super::super::perf::SOURCE_MODS[0]), ["Replaced by the Performance panel"]);
    }

    #[test]
    fn warns_about_what_a_target_cannot_run() {
        let d = Dir::new("target");
        let index = d.index();
        let mut m = a_mod("plugin");
        m.contents.files.insert("exefs/subsdk9".into(), PathBuf::new());
        let out = d.0.join("mods/ACMM");
        assert!(check(&input(&index, &[&m], &out)).is_empty());
        let issues = check(&CheckInput { target_mode: Some(TargetMode::Recomp), ..input(&index, &[&m], &out) });
        assert_eq!(titles(&issues), ["Code plugin not supported on Cataclysm Era"]);

        let sd = d.0.join("sd/atmosphere/contents").join(super::super::config::TITLE_ID);
        std::fs::create_dir_all(&sd).unwrap();
        assert_eq!(titles(&check(&CheckInput { perf_fps60: true, ..input(&index, &[], &sd) })), ["60 FPS can't run on a real Switch"]);
        assert!(check(&CheckInput { perf_fps60: true, ..input(&index, &[], &out) }).is_empty());
    }
}
