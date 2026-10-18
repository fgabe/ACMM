//! Index of the user's game dump: which vanilla `.rdb` files list each KTID.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::config::{cache_dir, read_json, write_json};
use super::ktid::Ktid;
use super::rdb::Rdb;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct Fingerprint {
    romfs: PathBuf,
    files: Vec<(String, u64, u64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameIndex {
    fingerprint: Fingerprint,
    pub rdb_names: Vec<String>,
    /// KTID -> indices into `rdb_names`.
    map: HashMap<u32, Vec<u16>>,
}

impl GameIndex {
    pub fn asset_dir(&self) -> PathBuf {
        self.fingerprint.romfs.join("asset")
    }

    pub fn rdbs_for(&self, ktid: Ktid) -> impl Iterator<Item = &str> {
        self.map
            .get(&ktid.0)
            .into_iter()
            .flatten()
            .map(|&i| self.rdb_names[i as usize].as_str())
    }

    pub fn contains(&self, ktid: Ktid) -> bool {
        self.map.contains_key(&ktid.0)
    }

    pub fn is_vanilla_rdb(&self, name: &str) -> bool {
        self.rdb_names.iter().any(|n| n.eq_ignore_ascii_case(name))
    }

    pub fn ktid_count(&self) -> usize {
        self.map.len()
    }

    /// Load the cached index, rebuilding it if the dump changed.
    pub fn load_or_build(romfs: &Path, force: bool, log: &mut dyn FnMut(String)) -> Result<Self> {
        let fingerprint = fingerprint(romfs)?;
        let cache = cache_dir().join("game_index.json");
        if !force {
            if let Ok(idx) = read_json::<GameIndex>(&cache) {
                if idx.fingerprint == fingerprint {
                    return Ok(idx);
                }
            }
        }
        log(format!("Indexing {} RDB files from the game dump (only needed once)…", fingerprint.files.len()));

        let asset = romfs.join("asset");
        let mut rdb_names = Vec::new();
        let mut map: HashMap<u32, Vec<u16>> = HashMap::new();
        for (name, _, _) in &fingerprint.files {
            let rdb = match Rdb::open(&asset.join(name)) {
                Ok(r) => r,
                Err(e) => {
                    log(format!("Warning: skipping {name}: {e:#}"));
                    continue;
                }
            };
            let idx = rdb_names.len() as u16;
            rdb_names.push(name.clone());
            for entry in &rdb.entries {
                let list = map.entry(entry.file_ktid.0).or_default();
                if !list.contains(&idx) {
                    list.push(idx);
                }
            }
        }
        let index = GameIndex { fingerprint, rdb_names, map };
        if let Err(e) = write_json(&cache, &index) {
            log(format!("Warning: could not save index cache: {e:#}"));
        }
        log(format!("Indexed {} assets.", index.map.len()));
        Ok(index)
    }
}

fn fingerprint(romfs: &Path) -> Result<Fingerprint> {
    let asset = romfs.join("asset");
    if !asset.is_dir() {
        bail!("{} has no asset folder; is this the game's romfs?", romfs.display());
    }
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&asset).with_context(|| format!("reading {}", asset.display()))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.to_lowercase().ends_with(".rdb") || !entry.file_type()?.is_file() {
            continue;
        }
        let meta = entry.metadata()?;
        let mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        files.push((name, meta.len(), mtime));
    }
    files.sort();
    if files.is_empty() {
        bail!("no .rdb files found in {}", asset.display());
    }
    Ok(Fingerprint { romfs: romfs.to_path_buf(), files })
}
