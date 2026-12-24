//! Extract original game assets by KTID, from a RomFS dump folder or straight from the
//! user's .xci/.nsp (base game, update and DLC).

use anyhow::{bail, ensure, Context, Result};
use flate2::read::ZlibDecoder;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::config::Settings;
use super::ktid::Ktid;
use super::nx::{GameFiles, Keys, RomFile, RomFs};
use super::rdb::{unwrap_idrk, Rdb, RdbEntry};

const FLAG_EXTERNAL: u32 = 1 << 16;
const FLAG_ZLIB: u32 = 1 << 20;
const FLAG_LZ4: u32 = 1 << 21;

/// Somewhere the game's `asset/` files can be read from.
pub enum GameData {
    Dir(PathBuf),
    Nx { romfs: RomFs, dlc: Vec<RomFs>, files: HashMap<(usize, String), RomFile> },
}

impl GameData {
    /// Open whatever the user configured: their .xci/.nsp if set, else the dump folder.
    pub fn open(settings: &Settings) -> Result<Self> {
        if let Some(src) = &settings.game_source {
            let game = GameFiles::open(&src.files, &Keys::load(&src.keys)?)?;
            let romfs = game.romfs()?;
            let dlc = game.dlc_romfs();
            let mut files = HashMap::new();
            for (i, r) in std::iter::once(&romfs).chain(dlc.iter()).enumerate() {
                for dir in ["asset", "asset/data"] {
                    for f in r.list(dir).unwrap_or_default() {
                        files.insert((i, format!("{dir}/{}", f.name)), f);
                    }
                }
            }
            return Ok(GameData::Nx { romfs, dlc, files });
        }
        let romfs = settings.romfs.clone().context("set your game files in Settings first")?;
        Ok(GameData::Dir(romfs))
    }

    /// Read `len` bytes (or the whole file when `None`) of `asset/...` from any layer.
    fn read(&self, rel: &str, offset: u64, len: Option<u64>) -> Result<Option<Vec<u8>>> {
        match self {
            GameData::Dir(root) => {
                let p = root.join(rel);
                if !p.is_file() {
                    return Ok(None);
                }
                let mut f = std::fs::File::open(&p)?;
                let mut buf = Vec::new();
                use std::io::{Seek, SeekFrom};
                f.seek(SeekFrom::Start(offset))?;
                match len {
                    Some(n) => {
                        buf.resize(n as usize, 0);
                        f.read_exact(&mut buf)?;
                    }
                    None => {
                        f.read_to_end(&mut buf)?;
                    }
                }
                Ok(Some(buf))
            }
            GameData::Nx { romfs, dlc, files } => {
                for (i, r) in std::iter::once(romfs).chain(dlc.iter()).enumerate() {
                    if let Some(f) = files.get(&(i, rel.to_string())) {
                        let len = len.unwrap_or(f.size - offset);
                        return Ok(Some(r.read_range(f, offset, len)?));
                    }
                }
                Ok(None)
            }
        }
    }

    fn asset_rdb(&self, name: &str) -> Result<Rdb> {
        let bytes = self.read(&format!("asset/{name}"), 0, None)?.with_context(|| format!("{name} not found in your game files"))?;
        Rdb::parse(&bytes)
    }
}

/// One extracted asset.
pub struct Asset {
    pub ktid: Ktid,
    pub rdb: String,
    pub entry_type: u32,
    /// The decompressed file, exactly what a mod's `0x<ktid>.file` would contain.
    pub data: Vec<u8>,
}

impl Asset {
    /// File extension guessed from the data's magic.
    pub fn extension(&self) -> &'static str {
        let m = self.data.get(..4).unwrap_or(&[]);
        match m {
            b"_M1G" => "g1m",
            b"GT1G" => "g1t",
            b"_A1G" => "g1a",
            b"_S1G" => "g1s",
            b"_E1G" => "g1e",
            b"_N1G" => "g1n",
            b"_H1G" => "g1h",
            b"_P1G" => "g1p",
            b"KTSR" | b"TSRS" => "ktsl2stbin",
            b"KTSC" => "ktsl2asbin",
            b"MDLK" => "mdlk",
            b"DDS " => "dds",
            _ if self.data.first() == Some(&b'{') => "json",
            _ => "bin",
        }
    }
}

/// Undo KT's chunked zlib: `[u32 compressed size][zlib stream]` repeated.
fn decompress_chunked(data: &[u8], expected: usize) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(expected.min(64 << 20)); // The size comes from the file, which may be damaged.
    let mut p = 0usize;
    while out.len() < expected && p + 4 <= data.len() {
        let size = u32::from_le_bytes(data[p..p + 4].try_into().unwrap()) as usize;
        p += 4;
        ensure!(size > 0 && p + size <= data.len(), "corrupt compressed chunk");
        ZlibDecoder::new(&data[p..p + size]).read_to_end(&mut out).context("decompressing")?;
        p += size;
    }
    ensure!(out.len() == expected, "decompressed {} bytes, expected {expected}", out.len());
    Ok(out)
}

/// Where a packed entry's record lives: `X.rdb.bin`, `X.rdb.binN` or a DLC's `X.rdb.binN_M`.
fn packed_location(rdb_name: &str, entry_name: &[u8]) -> Result<(String, u64, u64)> {
    let name = std::str::from_utf8(entry_name)?.trim_end_matches('\0');
    let (pos, rest) = name.split_once('#').map_or((name, None), |(a, b)| (a, Some(b)));
    let (off, size) = pos.split_once('@').context("entry has no offset@size")?;
    let off = u64::from_str_radix(off, 16)?;
    let size = u64::from_str_radix(size, 16)?;
    let file = match rest {
        None => format!("{rdb_name}.bin"),
        Some(r) => match r.split_once('&') {
            Some((n, m)) => format!("{rdb_name}.bin{n}_{m}"),
            None => format!("{rdb_name}.bin{r}"),
        },
    };
    Ok((file, off, size))
}

pub fn extract(game: &GameData, rdb_name: &str, ktid: Ktid) -> Result<Asset> {
    let rdb = game.asset_rdb(rdb_name)?;
    let entry: &RdbEntry = rdb.find(ktid).with_context(|| format!("{ktid} isn't in {rdb_name}"))?;

    if entry.flags & FLAG_EXTERNAL != 0 {
        let rel = format!("asset/data/{}", ktid.external_file_name());
        let bytes = game.read(&rel, 0, None)?.with_context(|| {
            format!("{ktid} is stored as a separate file that isn't in your game files (DLC not installed, or a RomFS dump without DLC?)")
        })?;
        let raw = unwrap_idrk(&bytes)?.map(<[u8]>::to_vec).unwrap_or(bytes);
        return Ok(Asset { ktid, rdb: rdb_name.into(), entry_type: entry.entry_type, data: raw });
    }

    let (file, off, size) = packed_location(rdb_name, &entry.name)?;
    let rec = game.read(&format!("asset/{file}"), off, Some(size))?.with_context(|| {
        if file.contains('_') {
            format!("{ktid} comes from DLC data ({file}) that isn't in your game files")
        } else {
            format!("{file} not found in your game files")
        }
    })?;
    ensure!(rec.len() >= 0x30 && &rec[..4] == b"IDRK", "{ktid}: no asset record at that position in {file}");
    let entry_size = u32::from_le_bytes(rec[8..12].try_into().unwrap()) as usize;
    let stored = u32::from_le_bytes(rec[0x10..0x14].try_into().unwrap()) as usize;
    let real_size = u64::from_le_bytes(rec[0x18..0x20].try_into().unwrap()) as usize;
    let flags = u32::from_le_bytes(rec[0x2c..0x30].try_into().unwrap());
    let start = entry_size.checked_sub(stored).context("corrupt asset record")?;
    ensure!(start + stored <= rec.len(), "asset record is truncated");
    let payload = &rec[start..start + stored];
    let data = if flags & FLAG_ZLIB != 0 && flags & FLAG_LZ4 == 0 {
        decompress_chunked(payload, real_size)?
    } else if flags & (FLAG_ZLIB | FLAG_LZ4) == 0 {
        payload.to_vec()
    } else {
        bail!("{ktid} uses a compression the app can't read yet (flags {flags:#x})");
    };
    Ok(Asset { ktid, rdb: rdb_name.into(), entry_type: entry.entry_type, data })
}

/// Extract several assets, using the index to find which RDB lists each.
pub fn extract_many(game: &GameData, index: &super::index::GameIndex, ktids: &[Ktid]) -> Vec<(Ktid, Result<Asset>)> {
    ktids
        .iter()
        .map(|&k| {
            let r = match index.rdbs_for(k).next() {
                Some(rdb) => extract(game, rdb, k),
                None => Err(anyhow::anyhow!("{k} isn't an asset of your game version")),
            };
            (k, r)
        })
        .collect()
}

/// Write assets as `0x<ktid>.<ext>` into `dir`; returns the files written.
pub fn write_assets(assets: &[Asset], dir: &Path) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    assets
        .iter()
        .map(|a| {
            let p = dir.join(format!("0x{:08x}.{}", a.ktid.0, a.extension()));
            std::fs::write(&p, &a.data)?;
            Ok(p)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_locations() {
        assert_eq!(packed_location("CharacterEditor.rdb", b"5f4451e@54").unwrap(), ("CharacterEditor.rdb.bin".into(), 0x5f4451e, 0x54));
        assert_eq!(packed_location("X.rdb", b"0@f4#1&0").unwrap(), ("X.rdb.bin1_0".into(), 0, 0xf4));
        assert_eq!(packed_location("X.rdb", b"10@20#3\0").unwrap(), ("X.rdb.bin3".into(), 0x10, 0x20));
    }

    #[test]
    fn chunked_zlib_round_trip() {
        use flate2::{write::ZlibEncoder, Compression};
        use std::io::Write;
        let mut packed = Vec::new();
        let mut original = Vec::new();
        for part in [b"hello ".repeat(100), b"world".repeat(50)] {
            let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
            e.write_all(&part).unwrap();
            let z = e.finish().unwrap();
            packed.extend_from_slice(&(z.len() as u32).to_le_bytes());
            packed.extend_from_slice(&z);
            original.extend_from_slice(&part);
        }
        assert_eq!(decompress_chunked(&packed, original.len()).unwrap(), original);
    }
}
