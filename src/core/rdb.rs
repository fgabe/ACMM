//! Reader/writer for Koei Tecmo `.rdb` resource databases and `IDRK` external files.
//!
//! The layout comes from Raytwo's rdb_tool and SolidLink95's AoC merger fork.
//! The header is kept byte-for-byte so a parsed RDB can be written back unchanged.

use anyhow::{bail, ensure, Context, Result};
use std::path::Path;

use super::ktid::Ktid;

pub const IDRK_MAGIC: &[u8; 4] = b"IDRK";
const VERSION_0000: u32 = 0x3030_3030;
const ENTRY_FIXED_SIZE: usize = 0x30;

const FLAG_EXTERNAL: u32 = 1 << 16;
const FLAG_INTERNAL: u32 = 1 << 17;
const FLAG_ZLIB: u32 = 1 << 20;
const FLAG_LZ4: u32 = 1 << 21;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RdbEntry {
    pub magic: u32,
    pub version: u32,
    pub entry_size: u32,
    pub unk: u32,
    pub string_size: u32,
    pub unk2: u32,
    pub file_size: u64,
    pub entry_type: u32,
    pub file_ktid: Ktid,
    pub type_info_ktid: u32,
    pub flags: u32,
    pub unk_content: Vec<u8>,
    pub name: Vec<u8>,
}

impl RdbEntry {
    fn parse(buf: &[u8], pos: usize) -> Result<(Self, usize)> {
        ensure!(pos + ENTRY_FIXED_SIZE <= buf.len(), "entry at 0x{pos:x} runs past end of file");
        let u32_at = |o: usize| u32::from_le_bytes(buf[pos + o..pos + o + 4].try_into().unwrap());
        let version = u32_at(0x04);
        ensure!(version == VERSION_0000, "entry at 0x{pos:x} has unexpected version 0x{version:08x}");
        let entry_size = u32_at(0x08);
        let string_size = u32_at(0x10);
        let unk_len = (entry_size as usize)
            .checked_sub(string_size as usize)
            .and_then(|n| n.checked_sub(ENTRY_FIXED_SIZE))
            .with_context(|| format!("entry at 0x{pos:x} has inconsistent sizes"))?;
        let unk_start = pos + ENTRY_FIXED_SIZE;
        let name_start = unk_start + unk_len;
        let end = name_start + string_size as usize;
        ensure!(end <= buf.len(), "entry at 0x{pos:x} runs past end of file");

        let entry = Self {
            magic: u32_at(0x00),
            version,
            entry_size,
            unk: u32_at(0x0c),
            string_size,
            unk2: u32_at(0x14),
            file_size: u64::from_le_bytes(buf[pos + 0x18..pos + 0x20].try_into().unwrap()),
            entry_type: u32_at(0x20),
            file_ktid: Ktid(u32_at(0x24)),
            type_info_ktid: u32_at(0x28),
            flags: u32_at(0x2c),
            unk_content: buf[unk_start..name_start].to_vec(),
            name: buf[name_start..end].to_vec(),
        };
        Ok((entry, align4(end)))
    }

    fn write_header(&self, out: &mut Vec<u8>) {
        for v in [self.magic, self.version, self.entry_size, self.unk, self.string_size, self.unk2] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&self.file_size.to_le_bytes());
        for v in [self.entry_type, self.file_ktid.0, self.type_info_ktid, self.flags] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&self.unk_content);
    }

    pub fn is_external(&self) -> bool {
        self.flags & FLAG_EXTERNAL != 0
    }

    #[cfg(test)]
    pub fn is_compressed(&self) -> bool {
        self.flags & (FLAG_ZLIB | FLAG_LZ4) != 0
    }

    /// Point this entry at an uncompressed external file of `data_len` bytes
    /// (`romfs/asset/data/0x<ktid>.file`). Matches the game's own external entries:
    /// no name (internal entries use it for `<offset>@<packed size>`), external flag only.
    pub fn make_external(&mut self, data_len: u64) {
        self.flags = (self.flags | FLAG_EXTERNAL) & !(FLAG_INTERNAL | FLAG_ZLIB | FLAG_LZ4);
        self.file_size = data_len;
        self.name.clear();
        self.string_size = 0;
        self.entry_size = (ENTRY_FIXED_SIZE + self.unk_content.len()) as u32;
    }

    /// Build the external `IDRK` file the game loads for this entry.
    pub fn build_idrk_file(&self, data: &[u8]) -> Vec<u8> {
        let header_len = ENTRY_FIXED_SIZE + self.unk_content.len();
        let mut header = self.clone();
        header.name.clear();
        header.flags = 0;
        header.entry_size = (header_len + data.len()) as u32;
        header.file_size = data.len() as u64;
        header.string_size = data.len() as u32;
        // The game's external files carry a CRC32 of the payload in the first metadata word.
        if header.unk_content.len() >= 4 {
            header.unk_content[..4].copy_from_slice(&crc32fast::hash(data).to_le_bytes());
        }

        let mut out = Vec::with_capacity(header_len + data.len());
        header.write_header(&mut out);
        out.extend_from_slice(data);
        out
    }
}

/// If `bytes` is already an `IDRK`-wrapped external file, return the raw payload.
pub fn unwrap_idrk(bytes: &[u8]) -> Result<Option<&[u8]>> {
    if bytes.len() < 4 || &bytes[..4] != IDRK_MAGIC {
        return Ok(None);
    }
    ensure!(bytes.len() >= ENTRY_FIXED_SIZE, "IDRK file too small");
    let u32_at = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap()) as usize;
    // In an external file the payload takes the place of the name.
    let (entry_size, string_size) = (u32_at(0x08), u32_at(0x10));
    let file_size = u64::from_le_bytes(bytes[0x18..0x20].try_into().unwrap()) as usize;
    let start = entry_size
        .checked_sub(string_size)
        .filter(|&s| s >= ENTRY_FIXED_SIZE)
        .context("IDRK file has inconsistent sizes")?;
    let end = start
        .checked_add(file_size)
        .filter(|&e| e <= bytes.len())
        .context("IDRK file is truncated")?;
    Ok(Some(&bytes[start..end]))
}

#[derive(Debug, Clone)]
pub struct Rdb {
    /// Raw header bytes up to `header_size`, kept verbatim.
    header: Vec<u8>,
    pub entries: Vec<RdbEntry>,
    /// Bytes after the last entry, if any.
    trailer: Vec<u8>,
}

impl Rdb {
    pub fn open(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&bytes).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn parse(buf: &[u8]) -> Result<Self> {
        ensure!(buf.len() >= 0x18, "file too small to be an RDB");
        let u32_at = |o: usize| u32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
        if u32_at(0x04) != VERSION_0000 {
            bail!("not an RDB file (bad version)");
        }
        let header_size = u32_at(0x08) as usize;
        let file_count = u32_at(0x10) as usize;
        ensure!(header_size >= 0x18 && header_size <= buf.len(), "bad RDB header size");

        let mut entries = Vec::with_capacity(file_count);
        let mut pos = header_size;
        for _ in 0..file_count {
            let (entry, next) = RdbEntry::parse(buf, pos)?;
            entries.push(entry);
            pos = next.min(buf.len());
        }
        Ok(Self {
            header: buf[..header_size].to_vec(),
            entries,
            trailer: buf[pos..].to_vec(),
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = self.header.clone();
        out[0x10..0x14].copy_from_slice(&(self.entries.len() as u32).to_le_bytes());
        for entry in &self.entries {
            entry.write_header(&mut out);
            out.extend_from_slice(&entry.name);
            out.resize(align4(out.len()), 0);
        }
        out.extend_from_slice(&self.trailer);
        out
    }

    pub fn find(&self, ktid: Ktid) -> Option<&RdbEntry> {
        self.entries.iter().find(|e| e.file_ktid == ktid)
    }

    pub fn find_mut(&mut self, ktid: Ktid) -> Option<&mut RdbEntry> {
        self.entries.iter_mut().find(|e| e.file_ktid == ktid)
    }

    /// Replace the entry with the same KTID, or append it.
    pub fn upsert(&mut self, entry: RdbEntry) {
        match self.find_mut(entry.file_ktid) {
            Some(existing) => *existing = entry,
            None => self.entries.push(entry),
        }
    }
}

fn align4(n: usize) -> usize {
    (n + 3) & !3
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn entry(ktid: u32, name: &str, unk_len: usize) -> RdbEntry {
        RdbEntry {
            magic: u32::from_le_bytes(*IDRK_MAGIC),
            version: VERSION_0000,
            entry_size: (ENTRY_FIXED_SIZE + unk_len + name.len()) as u32,
            unk: 0,
            string_size: name.len() as u32,
            unk2: 0,
            file_size: 0x1234,
            entry_type: 8,
            file_ktid: Ktid(ktid),
            type_info_ktid: 0xdead_beef,
            flags: FLAG_INTERNAL | FLAG_ZLIB | 0x5,
            unk_content: (0..unk_len as u8).collect(),
            name: name.as_bytes().to_vec(),
        }
    }

    pub fn sample_rdb(entries: Vec<RdbEntry>) -> Vec<u8> {
        let mut header = Vec::new();
        header.extend_from_slice(b"_DRK");
        header.extend_from_slice(&VERSION_0000.to_le_bytes());
        header.extend_from_slice(&0x20u32.to_le_bytes());
        header.extend_from_slice(&0u32.to_le_bytes());
        header.extend_from_slice(&0u32.to_le_bytes());
        header.extend_from_slice(&0x1111_2222u32.to_le_bytes());
        header.extend_from_slice(b"data\0\0\0\0");
        Rdb { header, entries, trailer: vec![] }.to_bytes()
    }

    #[test]
    fn round_trip_is_identical() {
        let bytes = sample_rdb(vec![entry(1, "a.g1t@1234", 0x28), entry(2, "odd", 0x8), entry(3, "x@ff\0", 0x18)]);
        let rdb = Rdb::parse(&bytes).unwrap();
        assert_eq!(rdb.entries.len(), 3);
        assert_eq!(rdb.entries[1].name, b"odd");
        assert_eq!(rdb.to_bytes(), bytes);
    }

    #[test]
    fn make_external_matches_vanilla_layout() {
        let mut e = entry(1, "225a2ec@1e3f5\0", 0x28);
        e.make_external(0xabcdef);
        assert!(e.name.is_empty() && e.string_size == 0);
        assert_eq!(e.entry_size as usize, ENTRY_FIXED_SIZE + 0x28);
        assert!(e.is_external() && !e.is_compressed());
        assert_eq!(e.flags & FLAG_INTERNAL, 0);
        assert_eq!(e.flags & 0xffff, 0x5, "unknown bits must be kept");
        assert_eq!(e.file_size, 0xabcdef);
    }

    #[test]
    fn idrk_wrap_unwrap() {
        let e = entry(7, "x@1", 0x28);
        let data = b"hello texture".to_vec();
        let file = e.build_idrk_file(&data);
        assert_eq!(&file[..4], IDRK_MAGIC);
        assert_eq!(file.len(), 0x30 + 0x28 + data.len());
        assert_eq!(file[0x30..0x34], crc32fast::hash(&data).to_le_bytes());
        assert_eq!(unwrap_idrk(&file).unwrap(), Some(&data[..]));
        assert_eq!(unwrap_idrk(&data).unwrap(), None);
    }

    #[test]
    fn upsert_appends_and_updates_count() {
        let mut rdb = Rdb::parse(&sample_rdb(vec![entry(1, "a", 8)])).unwrap();
        rdb.upsert(entry(2, "b", 8));
        let reparsed = Rdb::parse(&rdb.to_bytes()).unwrap();
        assert_eq!(reparsed.entries.len(), 2);
    }
}
