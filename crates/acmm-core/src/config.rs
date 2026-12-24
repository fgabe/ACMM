//! Settings, profiles and on-disk locations.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const TITLE_ID: &str = "01002B00111A2000";
pub const APP_DIR_NAME: &str = "acmm";
pub const DEFAULT_PROFILE: &str = "Default";

/// Root folder for all app data. A `portable.txt` next to the executable makes the
/// app keep everything in `<exe dir>/acmm-data` instead (handy on Windows), and
/// `ACMM_HOME` overrides both.
pub fn app_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("ACMM_HOME") {
        return PathBuf::from(dir);
    }
    // Tests never touch the real data folder.
    if cfg!(test) {
        return std::env::temp_dir().join("acmm-test-home");
    }
    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf))
        && exe_dir.join("portable.txt").exists() {
            return exe_dir.join("acmm-data");
        }
    let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join(APP_DIR_NAME);
    // Data from before the app was renamed ACMM.
    let old = base.join("aoc-mod-manager");
    if !dir.exists() && old.is_dir() {
        let _ = std::fs::rename(&old, &dir);
    }
    dir
}

pub fn mods_dir() -> PathBuf {
    app_dir().join("mods")
}

pub fn cache_dir() -> PathBuf {
    app_dir().join("cache")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetMode {
    Recomp,
    Emulator,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Whether the user is targeting Cataclysm Era (recomp) or an emulator / Switch.
    /// `None` on first launch so the UI can ask.
    pub target_mode: Option<TargetMode>,
    /// Root folder of the Cataclysm Era installation, when `target_mode == Recomp`.
    pub recomp_dir: Option<PathBuf>,
    /// Folder of the game dump that contains `asset/` (the `romfs` folder).
    pub romfs: Option<PathBuf>,
    /// Where the merged mod is written, e.g. `.../load/01002B00111A2000`.
    pub output_dir: Option<PathBuf>,
    /// Write into `<output_dir>/<merged_name>` (emulators) instead of directly
    /// into `output_dir` (Atmosphere `contents/<title id>` on a real Switch).
    pub output_subfolder: bool,
    /// Remembered emulator/Switch output folder when switching between modes.
    pub emu_output_dir: Option<PathBuf>,
    pub emu_output_subfolder: bool,
    /// Remembered Cataclysm Era output folder when switching between modes.
    pub recomp_output_dir: Option<PathBuf>,
    pub merged_name: String,
    pub current_profile: String,
    pub dark_mode: bool,
    /// Accent colour name used by the UI.
    pub accent: String,
    pub perf: super::perf::PerfSettings,
    /// Set when the game comes from .xci/.nsp files rather than a RomFS dump.
    pub game_source: Option<super::nx::GameSource>,
    /// Performance settings at the last successful Apply.
    pub applied_perf: Option<super::perf::PerfSettings>,
    /// Output folder at the last successful Apply.
    pub applied_output: Option<PathBuf>,
    /// The screen's height in pixels, reported by the window; picks the emulator scale.
    pub screen_height: Option<u32>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            target_mode: None,
            recomp_dir: None,
            romfs: None,
            output_dir: None,
            output_subfolder: true,
            emu_output_dir: None,
            emu_output_subfolder: true,
            recomp_output_dir: None,
            merged_name: "ACMM".into(),
            current_profile: DEFAULT_PROFILE.into(),
            dark_mode: true,
            accent: "malice".into(),
            perf: Default::default(),
            game_source: None,
            applied_perf: None,
            applied_output: None,
            screen_height: None,
        }
    }
}

impl Settings {
    fn path() -> PathBuf {
        app_dir().join("settings.json")
    }

    pub fn load() -> Self {
        let mut s: Self = read_or_set_aside(&Self::path(), "Your settings couldn't be read, so they're back to the defaults.").unwrap_or_default();
        s.perf.migrate();
        if let Some(p) = &mut s.applied_perf {
            p.migrate();
        }
        if s.target_mode != Some(TargetMode::Recomp) && s.emu_output_dir.is_none() && s.output_dir.is_some() {
            s.emu_output_dir = s.output_dir.clone();
            s.emu_output_subfolder = s.output_subfolder;
        }
        s
    }

    pub fn save(&self) -> Result<()> {
        write_json(&Self::path(), self)
    }

    /// The folder the merged mod's `romfs/` and `exefs/` go into.
    pub fn merged_output(&self) -> Option<PathBuf> {
        let dir = self.output_dir.as_ref()?;
        Some(if self.output_subfolder { dir.join(&self.merged_name) } else { dir.clone() })
    }
}

/// The `atmosphere` folder when `out` is `…/atmosphere/contents/01002B00111A2000` on a
/// Switch SD card; `None` for emulator outputs.
pub fn atmosphere_root(out: &Path) -> Option<PathBuf> {
    let title = out.file_name()?.to_string_lossy();
    let contents = out.parent()?;
    let atmosphere = contents.parent()?;
    let is = |p: &Path, name: &str| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name));
    (title.eq_ignore_ascii_case(TITLE_ID) && is(contents, "contents") && is(atmosphere, "atmosphere")).then(|| atmosphere.to_path_buf())
}

/// Accepts the `romfs` folder, a folder containing it, or the `asset` folder itself.
/// Only `asset/*.rdb` is needed, so a folder with just those 8 files works too.
pub fn resolve_romfs(path: &Path) -> Option<PathBuf> {
    let mut candidates = vec![
        path.to_path_buf(),
        path.join("romfs"),
        path.join("extracted").join("romfs"),
    ];
    if path.join("CharacterEditor.rdb").is_file() {
        candidates.push(path.parent()?.to_path_buf());
    }
    candidates.into_iter().find(|p| p.join("asset").join("CharacterEditor.rdb").is_file())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProfileMod {
    pub id: String,
    pub enabled: bool,
}

/// Mod order per profile. Index 0 is the highest priority.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Profiles {
    pub profiles: BTreeMap<String, Vec<ProfileMod>>,
    /// What each profile looked like when it was last applied.
    #[serde(default)]
    pub applied: BTreeMap<String, Vec<ProfileMod>>,
    /// Each mod's option choice ([`crate::mods::ModMeta::selection`]) when the profile was
    /// last applied.
    #[serde(default)]
    pub applied_selection: BTreeMap<String, BTreeMap<String, String>>,
    /// What the output holds, whichever profile it came from: the [`crate::mods::ModMeta::stamp`]
    /// of each merged mod, in order. None when that's not known.
    #[serde(default)]
    pub output: Option<Vec<String>>,
}

impl Profiles {
    fn path() -> PathBuf {
        app_dir().join("profiles.json")
    }

    pub fn load() -> Self {
        let mut p: Self = read_or_set_aside(&Self::path(), "Your profiles couldn't be read, so there's one new profile with every mod on.").unwrap_or_default();
        // Only when there are none: a "Default" the user renamed or deleted stays gone.
        if p.profiles.is_empty() {
            p.profiles.insert(DEFAULT_PROFILE.into(), Vec::new());
        }
        p
    }

    pub fn save(&self) -> Result<()> {
        write_json(&Self::path(), self)
    }

    /// Take a profile out, with what it looked like when last applied.
    pub fn remove(&mut self, name: &str) -> Option<Vec<ProfileMod>> {
        self.applied.remove(name);
        self.applied_selection.remove(name);
        self.profiles.remove(name)
    }

    /// Returns false when there's no profile named `old`.
    pub fn rename(&mut self, old: &str, new: &str) -> bool {
        let (applied, selection) = (self.applied.get(old).cloned(), self.applied_selection.get(old).cloned());
        let Some(list) = self.remove(old) else { return false };
        self.profiles.insert(new.into(), list);
        self.applied.extend(applied.map(|a| (new.to_string(), a)));
        self.applied_selection.extend(selection.map(|s| (new.to_string(), s)));
        true
    }

    /// How many mods differ between a profile and its last applied state.
    pub fn pending(&self, profile: &str) -> usize {
        let enabled = |list: &[ProfileMod]| list.iter().filter(|m| m.enabled).map(|m| m.id.clone()).collect::<Vec<_>>();
        let now = self.profiles.get(profile).map(|l| enabled(l)).unwrap_or_default();
        let Some(then) = self.applied.get(profile).map(|l| enabled(l)) else { return now.len() };
        if now == then {
            return 0;
        }
        let added = now.iter().filter(|id| !then.contains(id)).count();
        let removed = then.iter().filter(|id| !now.contains(id)).count();
        if added + removed > 0 {
            return added + removed;
        }
        now.iter().zip(&then).filter(|(a, b)| a != b).count()
    }

    /// Make sure every installed mod appears exactly once in every profile and
    /// drop mods that were deleted. New mods go at the bottom (lowest priority), disabled in
    /// other profiles.
    pub fn sync(&mut self, installed: &[String], current: &str) {
        for list in self.applied.values_mut() {
            list.retain(|m| installed.contains(&m.id));
        }
        for (name, list) in self.profiles.iter_mut() {
            list.retain(|m| installed.contains(&m.id));
            let mut seen = std::collections::HashSet::new();
            list.retain(|m| seen.insert(m.id.clone()));
            for id in installed {
                if !list.iter().any(|m| &m.id == id) {
                    list.push(ProfileMod { id: id.clone(), enabled: name == current });
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct EmulatorTarget {
    pub name: String,
    pub path: PathBuf,
    /// Atmosphere loads `romfs/` straight from the title folder; emulators want a subfolder per mod.
    pub subfolder: bool,
}

/// Emulator mod folders for Age of Calamity that look present on this machine.
pub fn detect_emulators() -> Vec<EmulatorTarget> {
    let mut found = Vec::new();
    let yuzu_likes = ["yuzu", "suyu", "sudachi", "torzu", "eden", "citron"];
    let lower_id = TITLE_ID.to_lowercase();

    let mut bases: Vec<(String, PathBuf)> = Vec::new();
    if let Some(data) = dirs::data_dir() {
        for emu in yuzu_likes {
            bases.push((emu.into(), data.join(emu)));
            // Windows builds sometimes use a capitalised folder.
            bases.push((emu.into(), data.join(capitalize(emu))));
        }
    }
    if let Some(home) = dirs::home_dir() {
        for (emu, app_id) in [
            ("yuzu", "org.yuzu_emu.yuzu"),
            ("suyu", "org.suyu_emu.suyu"),
            ("eden", "dev.eden_emu.eden"),
            ("citron", "org.citron_emu.citron"),
        ] {
            bases.push((format!("{emu} (Flatpak)"), home.join(".var/app").join(app_id).join("data").join(emu)));
        }
    }
    for (name, base) in bases {
        if base.is_dir() {
            let path = base.join("load").join(TITLE_ID);
            let key = path.to_string_lossy().to_lowercase();
            if !found.iter().any(|t: &EmulatorTarget| t.path.to_string_lossy().to_lowercase() == key) {
                found.push(EmulatorTarget { name: pretty(&name), path, subfolder: true });
            }
        }
    }

    let mut ryujinx_bases = Vec::new();
    if let Some(cfg) = dirs::config_dir() {
        ryujinx_bases.push(("Ryujinx".to_string(), cfg.join("Ryujinx")));
    }
    if let Some(home) = dirs::home_dir() {
        ryujinx_bases.push((
            "Ryujinx (Flatpak)".to_string(),
            home.join(".var/app/io.github.ryubing.Ryujinx/config/Ryujinx"),
        ));
        ryujinx_bases.push(("Ryujinx (Flatpak)".to_string(), home.join(".var/app/org.ryujinx.Ryujinx/config/Ryujinx")));
    }
    for (name, base) in ryujinx_bases {
        if base.is_dir() {
            found.push(EmulatorTarget {
                name,
                path: base.join("mods").join("contents").join(&lower_id),
                subfolder: true,
            });
        }
    }
    found
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn pretty(name: &str) -> String {
    let (base, rest) = name.split_once(' ').map_or((name, ""), |(a, b)| (a, b));
    let base = capitalize(&base.to_lowercase());
    if rest.is_empty() { base } else { format!("{base} {rest}") }
}

pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

/// Files that couldn't be read since the last [`take_problems`], in words for the user.
static PROBLEMS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn take_problems() -> Vec<String> {
    std::mem::take(&mut PROBLEMS.lock().unwrap_or_else(|p| p.into_inner()))
}

/// Damaged files in the library, without touching them: the command line stops on these and
/// leaves it to the app to set them aside.
pub fn damaged_files() -> Vec<PathBuf> {
    let mods = std::fs::read_dir(mods_dir()).into_iter().flatten().flatten().map(|e| e.path().join("acmm.json"));
    [Settings::path(), Profiles::path()]
        .into_iter()
        .chain(mods)
        .filter(|p| p.exists() && read_json::<serde_json::Value>(p).is_err())
        .collect()
}

/// Read a file ACMM will write again later. `None` if it isn't there; if it's there but
/// unreadable, it's renamed first so starting fresh can't overwrite it. `what` tells the user
/// what was lost.
pub fn read_or_set_aside<T: serde::de::DeserializeOwned>(path: &Path, what: &str) -> Option<T> {
    if !path.exists() {
        return None;
    }
    let error = match read_json(path) {
        Ok(v) => return Some(v),
        Err(e) => e,
    };
    let kept = (1..).map(|n| path.with_extension(format!("broken-{n}.json"))).find(|p| !p.exists())?;
    let outcome = match std::fs::rename(path, &kept) {
        Ok(()) => format!("The file was kept as {}.", kept.display()),
        Err(e) => format!("The file couldn't be set aside either ({e})."),
    };
    PROBLEMS.lock().unwrap_or_else(|p| p.into_inner()).push(format!("{what} {outcome} Details: {:#}", error.root_cause()));
    None
}

pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(&serde_json::to_vec_pretty(value)?)?;
    // On disk before it replaces the old file, or a power cut can leave an empty one.
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, path).with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renaming_and_removing_a_profile_take_its_applied_state_along() {
        let mut p = Profiles::default();
        p.profiles.insert("A".into(), vec![ProfileMod { id: "m".into(), enabled: true }]);
        p.applied = p.profiles.clone();
        p.applied_selection.insert("A".into(), BTreeMap::from([("m".into(), "1080p".into())]));
        assert!(p.rename("A", "B") && !p.rename("A", "C"));
        assert_eq!((p.profiles.len(), p.pending("B")), (1, 0));
        assert_eq!(p.applied_selection["B"]["m"], "1080p");
        p.remove("B");
        assert!(p.profiles.is_empty() && p.applied.is_empty() && p.applied_selection.is_empty());
    }

    #[test]
    fn an_unreadable_file_is_kept_and_reported() {
        let dir = std::env::temp_dir().join(format!("acmm-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("profiles.json");
        assert!(read_or_set_aside::<Profiles>(&path, "Missing").is_none());

        for n in 1..=2 {
            std::fs::write(&path, format!("{{ damaged {n}")).unwrap();
            assert!(read_or_set_aside::<Profiles>(&path, "Test profiles").is_none());
            write_json(&path, &Profiles::default()).unwrap();
            assert_eq!(std::fs::read_to_string(dir.join(format!("profiles.broken-{n}.json"))).unwrap(), format!("{{ damaged {n}"));
        }
        assert!(read_or_set_aside::<Profiles>(&path, "Test profiles").is_some());
        // Other tests may add their own; a file that's simply missing is not a problem.
        let problems = take_problems();
        assert_eq!(problems.iter().filter(|p| p.starts_with("Test profiles")).count(), 2);
        assert!(!problems.iter().any(|p| p.starts_with("Missing")));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
