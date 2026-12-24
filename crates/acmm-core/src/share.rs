//! Share a profile as a small `.acmm` file (or text): the load order, which mods are on,
//! where each came from on GameBanana and which variant is chosen, and optionally the
//! Performance panel settings. Importing reuses installed mods and downloads the rest.

use anyhow::{bail, ensure, Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;

use super::config::ProfileMod;
use super::mods::{InstallTarget, InstalledMod};
use super::perf::PerfSettings;

const FORMAT: u32 = 1;
const TEXT_PREFIX: &str = "ACMM1:";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedProfile {
    pub format: u32,
    pub name: String,
    pub game_version: Option<String>,
    pub perf: Option<PerfSettings>,
    /// Highest priority first.
    pub mods: Vec<SharedMod>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedMod {
    pub name: String,
    #[serde(default)]
    pub version: String,
    pub enabled: bool,
    #[serde(default)]
    pub gamebanana: Option<SharedGb>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedGb {
    pub mod_id: u64,
    /// GameBanana files installed as this mod's options, in order.
    pub files: Vec<u64>,
    /// The option that's switched on.
    pub active_file: Option<u64>,
    /// The files are parts used together rather than variants.
    #[serde(default)]
    pub parts: bool,
    /// Parts switched off.
    #[serde(default)]
    pub off_files: Vec<u64>,
}

pub fn export(name: &str, order: &[ProfileMod], library: &[InstalledMod], game_version: Option<String>, perf: Option<PerfSettings>) -> SharedProfile {
    let mods = order
        .iter()
        .filter_map(|pm| library.iter().find(|m| m.id == pm.id).map(|m| (pm, m)))
        .map(|(pm, m)| SharedMod {
            name: m.meta.name.clone(),
            version: m.meta.version.clone(),
            enabled: pm.enabled,
            gamebanana: m.meta.gamebanana.as_ref().map(|g| SharedGb {
                mod_id: g.mod_id,
                files: m.meta.options.iter().filter_map(|o| o.gb_file).collect(),
                active_file: m.meta.options.get(m.meta.active_option).and_then(|o| o.gb_file),
                parts: m.meta.parts,
                off_files: m.meta.options.iter().filter(|o| m.meta.parts_off.contains(&o.dir)).filter_map(|o| o.gb_file).collect(),
            }),
        })
        .collect();
    SharedProfile { format: FORMAT, name: name.to_string(), game_version, perf, mods }
}

impl SharedProfile {
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// One line to paste in a chat.
    pub fn to_text(&self) -> String {
        let json = serde_json::to_vec(self).unwrap_or_default();
        format!("{TEXT_PREFIX}{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json))
    }

    /// Accepts the file's JSON or the pasted text form.
    pub fn parse(input: &str) -> Result<Self> {
        let input = input.trim();
        let p: SharedProfile = if let Some(b64) = input.strip_prefix(TEXT_PREFIX) {
            let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(b64.trim())
                .context("the shared text is incomplete; copy all of it")?;
            serde_json::from_slice(&bytes)?
        } else if input.starts_with('{') {
            serde_json::from_str(input).context("not a valid ACMM profile file")?
        } else {
            bail!("that isn't an ACMM profile (it should start with {TEXT_PREFIX} or be a .acmm file)");
        };
        ensure!(p.format == FORMAT, "this profile was made by a newer ACMM; update the app to import it");
        Ok(p)
    }
}

/// What importing a shared mod will do.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Plan {
    /// Already in the library.
    Installed { id: String },
    /// Will be downloaded from GameBanana.
    Download { mod_id: u64, files: Vec<u64> },
    /// A local mod nobody can fetch; it's left out.
    Missing,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlannedMod {
    pub name: String,
    pub enabled: bool,
    pub plan: Plan,
}

/// Match each shared mod to the library: by GameBanana page first, then by name.
pub fn plan(p: &SharedProfile, library: &[InstalledMod]) -> Vec<PlannedMod> {
    p.mods
        .iter()
        .map(|sm| {
            // A page can be installed as several mods (separate parts): match the files too.
            let by_gb = sm.gamebanana.as_ref().and_then(|g| {
                let same_page = || library.iter().filter(|m| m.meta.gamebanana.as_ref().is_some_and(|l| l.mod_id == g.mod_id));
                same_page()
                    .find(|m| m.meta.options.iter().any(|o| o.gb_file.is_some_and(|f| g.files.contains(&f))))
                    .or_else(|| same_page().find(|m| m.meta.options.iter().all(|o| o.gb_file.is_none())))
            });
            let by_name = || library.iter().find(|m| m.meta.name.eq_ignore_ascii_case(&sm.name));
            let plan = match (by_gb.or_else(by_name), &sm.gamebanana) {
                (Some(m), _) => Plan::Installed { id: m.id.clone() },
                (None, Some(g)) if !g.files.is_empty() => Plan::Download { mod_id: g.mod_id, files: g.files.clone() },
                _ => Plan::Missing,
            };
            PlannedMod { name: sm.name.clone(), enabled: sm.enabled, plan }
        })
        .collect()
}

/// Run `work` for every key's position, up to 3 at once, and return the results in order. The
/// same key never runs twice at once: mods from one page may share files.
pub fn in_parallel<R: Send>(keys: &[u64], work: impl Fn(usize) -> R + Sync) -> Vec<R> {
    const AT_ONCE: usize = 3;
    let mut groups: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    for (i, k) in keys.iter().enumerate() {
        groups.entry(*k).or_default().push(i);
    }
    let queue = Mutex::new(groups.into_values());
    let done = Mutex::new(Vec::with_capacity(keys.len()));
    std::thread::scope(|s| {
        for _ in 0..AT_ONCE {
            s.spawn(|| {
                loop {
                    let Some(group) = queue.lock().unwrap().next() else { break };
                    for i in group {
                        let r = work(i);
                        done.lock().unwrap().push((i, r));
                    }
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, r)| r).collect()
}

/// Download a shared GameBanana mod with all its options; returns the new mod's id.
pub fn download_mod(sm: &SharedMod, progress: &mut dyn FnMut(&str, u64, u64)) -> Result<String> {
    let mut id = None;
    let done = download_files(sm, &mut id, progress);
    // Half a mod would count as installed the next time this profile is imported.
    if done.is_err()
        && let Some(m) = super::mods::load_library().into_iter().find(|m| Some(&m.id) == id.as_ref())
    {
        let _ = super::mods::remove_mod(&m);
    }
    done
}

/// `id` is the new mod's as soon as its first file is in.
fn download_files(sm: &SharedMod, id: &mut Option<String>, progress: &mut dyn FnMut(&str, u64, u64)) -> Result<String> {
    let g = sm.gamebanana.as_ref().context("not a GameBanana mod")?;
    for &file in &g.files {
        let (prepared, modified) = super::gamebanana::prepare_install(g.mod_id, file, progress)?;
        let mut meta = prepared.meta.clone();
        meta.gamebanana = Some(super::mods::GbLink { mod_id: g.mod_id, modified });
        let target = match &*id {
            None => InstallTarget::New,
            Some(existing) => InstallTarget::AddOption { id: existing.clone(), part: g.parts },
        };
        *id = Some(super::mods::commit_install(&prepared, &[0], meta, target, Some(file))?);
    }
    let id = id.clone().context("the shared mod lists no files")?;
    // Switch on what the sharer had on.
    if let Some(mut m) = super::mods::load_library().into_iter().find(|m| m.id == id) {
        if g.parts {
            for f in &g.off_files {
                if let Some(i) = m.meta.options.iter().position(|o| o.gb_file == Some(*f)) {
                    let _ = m.set_part(i, false);
                }
            }
        } else if let Some(i) = g.active_file.and_then(|a| m.meta.options.iter().position(|o| o.gb_file == Some(a))) {
            m.set_active_option(i)?;
        }
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> SharedProfile {
        SharedProfile {
            format: FORMAT,
            name: "Main".into(),
            game_version: Some("1.3.0".into()),
            perf: None,
            mods: vec![
                SharedMod { name: "Impa - Uchiha Armor".into(), version: String::new(), enabled: true, gamebanana: Some(SharedGb { mod_id: 548628, files: vec![1], active_file: Some(1), parts: false, off_files: vec![] }) },
                SharedMod { name: "My local edit".into(), version: String::new(), enabled: false, gamebanana: None },
            ],
        }
    }

    #[test]
    fn text_and_json_round_trip() {
        let p = sample();
        let back = SharedProfile::parse(&p.to_text()).unwrap();
        assert_eq!(back.mods.len(), 2);
        assert_eq!(back.mods[0].gamebanana.as_ref().unwrap().mod_id, 548628);
        assert_eq!(SharedProfile::parse(&p.to_json()).unwrap().name, "Main");
        assert!(SharedProfile::parse("hello").is_err());
        assert!(SharedProfile::parse(&p.to_text()[..20]).is_err());
    }

    /// Downloads from GameBanana: `cargo test -p acmm-core -- --ignored`.
    #[test]
    #[ignore]
    fn live_import_downloads_with_options() {
        let page = crate::gamebanana::mod_page(699911).unwrap(); // Invisible Hylian Shield
        let files: Vec<u64> = page.files.iter().map(|f| f.id).collect();
        let shared = SharedMod {
            name: page.summary.name.clone(),
            version: String::new(),
            enabled: true,
            gamebanana: Some(SharedGb { mod_id: 699911, files: files.clone(), active_file: files.last().copied(), parts: false, off_files: vec![] }),
        };
        let id = download_mod(&shared, &mut |_, _, _| {}).unwrap();
        let m = crate::mods::load_library().into_iter().find(|m| m.id == id).unwrap();
        assert_eq!(m.meta.gamebanana.as_ref().unwrap().mod_id, 699911);
        assert_eq!(m.meta.options.len(), files.len());
        assert_eq!(m.meta.options[m.meta.active_option].gb_file, files.last().copied());
        assert!(!m.contents.data.is_empty(), "the mod's assets were installed");
        eprintln!("installed {} with {} option(s), category {}", m.meta.name, files.len(), m.meta.category);
        crate::mods::remove_mod(&m).unwrap();
    }

    #[test]
    fn parallel_work_keeps_its_order_and_never_doubles_a_key() {
        let keys = [5, 1, 5, 2, 3, 5];
        let running = Mutex::new(Vec::new());
        let most = Mutex::new(0);
        let out = in_parallel(&keys, |i| {
            {
                let mut r = running.lock().unwrap();
                assert!(!r.contains(&keys[i]));
                r.push(keys[i]);
                let mut most = most.lock().unwrap();
                *most = r.len().max(*most);
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
            running.lock().unwrap().retain(|k| *k != keys[i]);
            i
        });
        assert_eq!(out, [0, 1, 2, 3, 4, 5]);
        assert!((2..=3).contains(&*most.lock().unwrap()));
        assert!(in_parallel(&[], |i| i).is_empty());
    }

    #[test]
    fn plans_downloads_and_missing() {
        let plan = plan(&sample(), &[]);
        assert!(matches!(plan[0].plan, Plan::Download { mod_id: 548628, .. }));
        assert!(matches!(plan[1].plan, Plan::Missing));
    }
}
