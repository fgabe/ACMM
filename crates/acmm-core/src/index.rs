//! Index of the user's game dump: which vanilla `.rdb` files list each KTID, and which
//! assets come from DLC.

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

/// Bump when the cached index layout changes.
const INDEX_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameIndex {
    #[serde(default)]
    version: u32,
    fingerprint: Fingerprint,
    pub rdb_names: Vec<String>,
    /// KTID -> indices into `rdb_names`.
    map: HashMap<u32, Vec<u16>>,
    /// KTID -> DLC pack whose data holds it (from `#N` in the entry name).
    #[serde(default)]
    dlc: HashMap<u32, u8>,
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

    /// DLC pack (1, 2, 3…) holding this asset's packed data, if it isn't base-game data.
    pub fn dlc_pack(&self, ktid: Ktid) -> Option<u8> {
        self.dlc.get(&ktid.0).copied()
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
        if !force
            && let Ok(idx) = read_json::<GameIndex>(&cache)
                && idx.version == INDEX_VERSION
                && idx.fingerprint == fingerprint {
                    return Ok(idx);
                }
        log(format!("Indexing {} RDB files from the game dump (only needed once)…", fingerprint.files.len()));

        let asset = romfs.join("asset");
        let mut rdb_names = Vec::new();
        let mut map: HashMap<u32, Vec<u16>> = HashMap::new();
        let mut dlc: HashMap<u32, u8> = HashMap::new();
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
                if let Some(pack) = dlc_pack_of(&entry.name) {
                    dlc.insert(entry.file_ktid.0, pack);
                }
            }
        }
        let index = GameIndex { version: INDEX_VERSION, fingerprint, rdb_names, map, dlc };
        if let Err(e) = write_json(&cache, &index) {
            log(format!("Warning: could not save index cache: {e:#}"));
        }
        log(format!("Indexed {} assets.", index.map.len()));
        Ok(index)
    }
}

/// Packed entries are named `<offset>@<size>`, plus `#N` (and `&…`) when the data sits in
/// `X.rdb.binN`, which DLC pack N provides.
fn dlc_pack_of(name: &[u8]) -> Option<u8> {
    let name = std::str::from_utf8(name).ok()?.trim_end_matches('\0');
    let after = name.split_once('#')?.1;
    let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|&n| n > 0)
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

#[cfg(test)]
mod tests {
    use super::dlc_pack_of;

    #[test]
    fn reads_dlc_pack_from_entry_names() {
        assert_eq!(dlc_pack_of(b"0@f4#1&0"), Some(1));
        assert_eq!(dlc_pack_of(b"2a@1f3#3\0"), Some(3));
        assert_eq!(dlc_pack_of(b"5f4451e@54"), None);
        assert_eq!(dlc_pack_of(b""), None);
    }

    /// Needs a RomFS dump: `ACMM_TEST_ROMFS=<romfs> cargo test -p acmm-core -- --ignored`.
    #[test]
    #[ignore]
    fn real_dump_tags_dlc_assets() {
        let Some(romfs) = std::env::var_os("ACMM_TEST_ROMFS") else { return };
        let idx = super::GameIndex::load_or_build(std::path::Path::new(&romfs), true, &mut |_| {}).unwrap();
        let mut per_pack = std::collections::BTreeMap::new();
        for &k in idx.dlc.values() {
            *per_pack.entry(k).or_insert(0usize) += 1;
        }
        eprintln!("DLC-tagged assets per pack: {per_pack:?}");
        assert_eq!(per_pack.keys().copied().collect::<Vec<_>>(), vec![1, 2, 3]);
    }
}
