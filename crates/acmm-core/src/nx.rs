//! Read game files straight from Switch `.xci` / `.nsp` dumps, using the user's own keys.
//!
//! Only what the merger needs: the base game's RomFS, the update's patched RomFS on top
//! of it (BKTR: indirect storage + AES-CTR-EX), the main executable's build id, and the
//! display version. Formats as documented by switchbrew, hactool and LibHac.

use aes::Aes128;
use aes::cipher::{Array, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use anyhow::{bail, ensure, Context, Result};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

// ---------- keys ----------

#[derive(Clone, Default)]
pub struct Keys {
    header_key: Option<[u8; 32]>,
    key_area_app: HashMap<u8, [u8; 16]>,
    titlekek: HashMap<u8, [u8; 16]>,
    /// Rights id -> encrypted title key (from title.keys or tickets).
    title_keys: HashMap<[u8; 16], [u8; 16]>,
}

fn hex_bytes<const N: usize>(s: &str) -> Option<[u8; N]> {
    let s = s.trim();
    if s.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

impl Keys {
    /// Load `prod.keys` and, if present, `title.keys` from the same folder.
    pub fn load(prod_keys: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(prod_keys).with_context(|| format!("reading {}", prod_keys.display()))?;
        let mut k = Keys::default();
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else { continue };
            let name = name.trim();
            if name == "header_key" {
                k.header_key = hex_bytes(value);
            } else if let Some(suffix) = name.strip_prefix("key_area_key_application_") {
                if let (Ok(g), Some(v)) = (u8::from_str_radix(suffix, 16), hex_bytes(value)) {
                    k.key_area_app.insert(g, v);
                }
            } else if let Some(suffix) = name.strip_prefix("titlekek_")
                && let (Ok(g), Some(v)) = (u8::from_str_radix(suffix, 16), hex_bytes(value)) {
                    k.titlekek.insert(g, v);
                }
        }
        ensure!(k.header_key.is_some(), "{} has no header_key", prod_keys.display());
        if let Some(dir) = prod_keys.parent()
            && let Ok(t) = std::fs::read_to_string(dir.join("title.keys")) {
                for line in t.lines() {
                    if let Some((r, v)) = line.split_once('=')
                        && let (Some(r), Some(v)) = (hex_bytes::<16>(r), hex_bytes::<16>(v)) {
                            k.title_keys.insert(r, v);
                        }
                }
            }
        Ok(k)
    }
}

/// Usual places emulators keep `prod.keys`.
pub fn find_prod_keys() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut bases = Vec::new();
    if let Some(d) = dirs::data_dir() {
        for emu in ["citron", "eden", "yuzu", "suyu", "sudachi", "torzu"] {
            bases.push(d.join(emu).join("keys"));
        }
    }
    if let Some(c) = dirs::config_dir() {
        bases.push(c.join("Ryujinx").join("system"));
    }
    if let Some(h) = dirs::home_dir() {
        bases.push(h.join(".switch"));
    }
    for b in bases {
        let p = b.join("prod.keys");
        if p.is_file() {
            out.push(p);
        }
    }
    out
}

// ---------- crypto ----------

fn aes(key: &[u8; 16]) -> Aes128 {
    Aes128::new(&Array::from(*key))
}

fn ecb_decrypt(key: &[u8; 16], data: &[u8; 16]) -> [u8; 16] {
    let mut b = Array::from(*data);
    aes(key).decrypt_block(&mut b);
    b.into()
}

/// Nintendo's AES-XTS: 0x200-byte sectors, big-endian sector number as the tweak.
fn xts_decrypt(key: &[u8; 32], data: &mut [u8], first_sector: u64) {
    let k1 = aes(key[..16].try_into().unwrap());
    let k2 = aes(key[16..].try_into().unwrap());
    for (i, sector) in data.chunks_mut(0x200).enumerate() {
        let mut t = Array::from((first_sector as u128 + i as u128).to_be_bytes());
        k2.encrypt_block(&mut t);
        let mut tweak: [u8; 16] = t.into();
        for block in sector.chunks_mut(16) {
            let mut b = [0u8; 16];
            for j in 0..16 {
                b[j] = block[j] ^ tweak[j];
            }
            let mut a = Array::from(b);
            k1.decrypt_block(&mut a);
            for j in 0..16 {
                block[j] = a[j] ^ tweak[j];
            }
            // Multiply the tweak by x in GF(2^128).
            let carry = tweak[15] >> 7;
            for j in (1..16).rev() {
                tweak[j] = (tweak[j] << 1) | (tweak[j - 1] >> 7);
            }
            tweak[0] <<= 1;
            if carry == 1 {
                tweak[0] ^= 0x87;
            }
        }
    }
}

/// AES-CTR over `data` that starts at absolute NCA offset `offset` (16-byte aligned).
fn ctr_crypt(cipher: &Aes128, upper: u64, offset: u64, data: &mut [u8]) {
    for (block_index, chunk) in (offset >> 4..).zip(data.chunks_mut(16)) {
        let mut ctr = [0u8; 16];
        ctr[..8].copy_from_slice(&upper.to_be_bytes());
        ctr[8..].copy_from_slice(&block_index.to_be_bytes());
        let mut ks = Array::from(ctr);
        cipher.encrypt_block(&mut ks);
        for (d, k) in chunk.iter_mut().zip(ks.iter()) {
            *d ^= k;
        }
    }
}

// ---------- storages ----------

pub trait Storage: Send + Sync {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()>;
    fn size(&self) -> u64;
}

pub struct FileStorage {
    file: Mutex<File>,
    size: u64,
}

impl FileStorage {
    pub fn open(path: &Path) -> Result<Arc<Self>> {
        let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let size = file.metadata()?.len();
        Ok(Arc::new(Self { file: Mutex::new(file), size }))
    }
}

impl Storage for FileStorage {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        let mut f = self.file.lock().unwrap();
        f.seek(SeekFrom::Start(offset))?;
        f.read_exact(buf).with_context(|| format!("reading 0x{:x} bytes at 0x{offset:x}", buf.len()))?;
        Ok(())
    }
    fn size(&self) -> u64 {
        self.size
    }
}

pub struct SubStorage {
    inner: Arc<dyn Storage>,
    offset: u64,
    size: u64,
}

impl SubStorage {
    pub fn new(inner: Arc<dyn Storage>, offset: u64, size: u64) -> Arc<Self> {
        Arc::new(Self { inner, offset, size })
    }
}

impl Storage for SubStorage {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        ensure!(offset + buf.len() as u64 <= self.size, "read past the end of a section");
        self.inner.read_at(self.offset + offset, buf)
    }
    fn size(&self) -> u64 {
        self.size
    }
}

/// Decrypts an AES-CTR section. `nca_offset` is where the section starts in its NCA,
/// since the counter counts from the start of the NCA.
struct CtrStorage {
    raw: Arc<dyn Storage>,
    cipher: Aes128,
    upper: u64,
    nca_offset: u64,
}

impl Storage for CtrStorage {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        // Sections are multiples of 0x200 bytes, so 16-byte alignment never runs past the end.
        let start = offset & !0xF;
        let end = (offset + buf.len() as u64 + 0xF) & !0xF;
        let mut tmp = vec![0u8; (end - start) as usize];
        self.raw.read_at(start, &mut tmp)?;
        ctr_crypt(&self.cipher, self.upper, self.nca_offset + start, &mut tmp);
        let skip = (offset - start) as usize;
        buf.copy_from_slice(&tmp[skip..skip + buf.len()]);
        Ok(())
    }
    fn size(&self) -> u64 {
        self.raw.size()
    }
}

// ---------- PFS0 / HFS0 ----------

#[derive(Debug, Clone)]
pub struct PartEntry {
    pub name: String,
    pub offset: u64,
    pub size: u64,
}

/// List a PFS0 or HFS0 partition. Offsets are absolute within `s`.
pub fn read_partition(s: &dyn Storage, base: u64) -> Result<Vec<PartEntry>> {
    let mut head = [0u8; 16];
    s.read_at(base, &mut head)?;
    let entry_size = match &head[..4] {
        b"PFS0" => 0x18,
        b"HFS0" => 0x40,
        m => bail!("not a PFS0/HFS0 partition (magic {m:02x?})"),
    };
    let count = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
    let strtab = u32::from_le_bytes(head[8..12].try_into().unwrap()) as usize;
    ensure!(count < 10_000, "implausible partition entry count {count}");
    let mut table = vec![0u8; count * entry_size + strtab];
    s.read_at(base + 16, &mut table)?;
    let data_start = base + 16 + table.len() as u64;
    let names = &table[count * entry_size..];
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let e = &table[i * entry_size..];
        let off = u64::from_le_bytes(e[0..8].try_into().unwrap());
        let size = u64::from_le_bytes(e[8..16].try_into().unwrap());
        let name_off = u32::from_le_bytes(e[16..20].try_into().unwrap()) as usize;
        let name_end = names[name_off..].iter().position(|&b| b == 0).map_or(names.len(), |n| name_off + n);
        out.push(PartEntry { name: String::from_utf8_lossy(&names[name_off..name_end]).into_owned(), offset: data_start + off, size });
    }
    Ok(out)
}

// ---------- NCA ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentType {
    Program,
    Meta,
    Control,
    Manual,
    Data,
    PublicData,
    Other(u8),
}

#[derive(Debug, Clone)]
pub struct Section {
    pub index: usize,
    pub start: u64,
    pub end: u64,
    pub fs_type: u8,
    pub encryption: u8,
    pub upper_iv: u64,
    pub fs_header: Vec<u8>,
}

pub struct Nca {
    pub name: String,
    raw: Arc<dyn Storage>,
    pub content_type: ContentType,
    pub title_id: u64,
    pub sections: Vec<Section>,
    key: Option<[u8; 16]>,
}

impl Nca {
    pub fn open(raw: Arc<dyn Storage>, name: &str, keys: &Keys) -> Result<Self> {
        let mut h = vec![0u8; 0xC00];
        raw.read_at(0, &mut h)?;
        xts_decrypt(keys.header_key.as_ref().unwrap(), &mut h, 0);
        ensure!(&h[0x200..0x204] == b"NCA3", "{name}: not an NCA3 (wrong header_key, or not an NCA)");

        let content_type = match h[0x205] {
            0 => ContentType::Program,
            1 => ContentType::Meta,
            2 => ContentType::Control,
            3 => ContentType::Manual,
            4 => ContentType::Data,
            5 => ContentType::PublicData,
            n => ContentType::Other(n),
        };
        let generation = h[0x206].max(h[0x220]);
        let key_gen = generation.saturating_sub(1);
        let title_id = u64::from_le_bytes(h[0x210..0x218].try_into().unwrap());
        let rights_id: [u8; 16] = h[0x230..0x240].try_into().unwrap();

        // The section key: from the title key when the NCA has a rights id, else the key area.
        let key = if rights_id != [0; 16] {
            let enc = keys.title_keys.get(&rights_id);
            let kek = keys.titlekek.get(&key_gen);
            match (enc, kek) {
                (Some(e), Some(k)) => Some(ecb_decrypt(k, e)),
                _ => None,
            }
        } else {
            keys.key_area_app.get(&key_gen).map(|kak| {
                let area: [u8; 16] = h[0x300 + 2 * 16..0x300 + 3 * 16].try_into().unwrap();
                ecb_decrypt(kak, &area)
            })
        };

        let mut sections = Vec::new();
        for i in 0..4 {
            let e = &h[0x240 + i * 0x10..];
            let start = u32::from_le_bytes(e[0..4].try_into().unwrap()) as u64 * 0x200;
            let end = u32::from_le_bytes(e[4..8].try_into().unwrap()) as u64 * 0x200;
            if end <= start {
                continue;
            }
            let fs = h[0x400 + i * 0x200..0x600 + i * 0x200].to_vec();
            sections.push(Section {
                index: i,
                start,
                end,
                fs_type: fs[2],
                encryption: fs[4],
                upper_iv: u64::from_le_bytes(fs[0x140..0x148].try_into().unwrap()),
                fs_header: fs,
            });
        }
        Ok(Nca { name: name.to_string(), raw, content_type, title_id, sections, key })
    }

    pub fn has_key(&self) -> bool {
        self.key.is_some()
    }

    fn section(&self, fs_type: u8) -> Option<&Section> {
        self.sections.iter().find(|s| s.fs_type == fs_type)
    }

    /// The decrypted bytes of a plain (non-BKTR) section.
    fn plain_section(&self, s: &Section) -> Result<Arc<dyn Storage>> {
        let raw = SubStorage::new(self.raw.clone(), s.start, s.end - s.start);
        match s.encryption {
            1 => Ok(raw),
            // 3 AES-CTR, 5 AES-CTR without hash layers; 4/6 (patches) only for their tables.
            3..=6 => {
                let key = self.key.context("missing title key for this NCA")?;
                Ok(Arc::new(CtrStorage { raw, cipher: aes(&key), upper: s.upper_iv, nca_offset: s.start }))
            }
            e => bail!("{}: unsupported section encryption {e}", self.name),
        }
    }

    pub fn is_patch(&self) -> bool {
        self.section(0).is_some_and(|s| matches!(s.encryption, 4 | 6))
    }

    /// The RomFS of a base (non-patch) NCA.
    pub fn romfs(&self) -> Result<RomFs> {
        let s = self.section(0).context("no RomFS section")?;
        ensure!(!self.is_patch(), "{} is an update; open it on top of the base game", self.name);
        RomFs::open(ivfc_data(&self.plain_section(s)?, &s.fs_header)?)
    }

    /// The RomFS of an update NCA, patched over `base`'s RomFS section.
    pub fn patched_romfs(&self, base: &Nca) -> Result<RomFs> {
        let s = self.section(0).context("update has no RomFS section")?;
        ensure!(self.is_patch(), "{} isn't an update", self.name);
        let key = self.key.context("missing title key for the update (is title.keys up to date?)")?;
        let bs = base.section(0).context("base game has no RomFS section")?;
        let original = base.plain_section(bs)?;
        let raw = SubStorage::new(self.raw.clone(), s.start, s.end - s.start);
        let table_reader = CtrStorage { raw: raw.clone(), cipher: aes(&key), upper: s.upper_iv, nca_offset: s.start };

        let fs = &s.fs_header;
        let u64_at = |o: usize| u64::from_le_bytes(fs[o..o + 8].try_into().unwrap());
        let u32_at = |o: usize| u32::from_le_bytes(fs[o..o + 4].try_into().unwrap());
        ensure!(&fs[0x110..0x114] == b"BKTR" && &fs[0x130..0x134] == b"BKTR", "update has no patch tables");
        let relocations = read_bucket_tree(&table_reader, u64_at(0x100), u32_at(0x118) as usize, 0x14, |e| Relocation {
            virt: u64::from_le_bytes(e[0..8].try_into().unwrap()),
            phys: u64::from_le_bytes(e[8..16].try_into().unwrap()),
            from_patch: u32::from_le_bytes(e[16..20].try_into().unwrap()) != 0,
        })?;
        let subsections = read_bucket_tree(&table_reader, u64_at(0x120), u32_at(0x138) as usize, 0x10, |e| Subsection {
            offset: u64::from_le_bytes(e[0..8].try_into().unwrap()),
            generation: u32::from_le_bytes(e[12..16].try_into().unwrap()),
        })?;
        let virtual_size = relocation_end(&table_reader, u64_at(0x100))?;

        let patch = Arc::new(CtrExStorage {
            raw,
            cipher: aes(&key),
            secure_value: (s.upper_iv >> 32) as u32,
            nca_offset: s.start,
            subsections,
        });
        let indirect: Arc<dyn Storage> = Arc::new(IndirectStorage { original, patch, relocations, size: virtual_size });
        RomFs::open(ivfc_data(&indirect, fs)?)
    }

    /// Files in the ExeFS (program NCAs).
    pub fn exefs_file(&self, name: &str) -> Result<Vec<u8>> {
        let s = self.section(1).context("no ExeFS section")?;
        let st = self.plain_section(s)?;
        // HierarchicalSha256: PFS0 region at +0x38 (offset) / +0x40 (size) of the hash data.
        let pfs_off = u64::from_le_bytes(s.fs_header[0x8 + 0x38..0x8 + 0x40].try_into().unwrap());
        let entries = read_partition(&*st, pfs_off)?;
        let e = entries.iter().find(|e| e.name == name).with_context(|| format!("{name} not in ExeFS"))?;
        let mut buf = vec![0u8; e.size as usize];
        st.read_at(e.offset, &mut buf)?;
        Ok(buf)
    }
}

/// The data level of a RomFS section's IVFC hash tree.
fn ivfc_data(section: &Arc<dyn Storage>, fs_header: &[u8]) -> Result<Arc<dyn Storage>> {
    let ivfc = &fs_header[0x8..];
    ensure!(&ivfc[0..4] == b"IVFC", "RomFS section has no IVFC header");
    let levels = u32::from_le_bytes(ivfc[0xC..0x10].try_into().unwrap()) as usize;
    ensure!((2..=7).contains(&levels), "unexpected IVFC level count {levels}");
    let last = 0x10 + (levels - 2) * 0x18;
    let off = u64::from_le_bytes(ivfc[last..last + 8].try_into().unwrap());
    let size = u64::from_le_bytes(ivfc[last + 8..last + 16].try_into().unwrap());
    Ok(SubStorage::new(section.clone(), off, size))
}

// ---------- BKTR (updates) ----------

#[derive(Debug, Clone, Copy)]
struct Relocation {
    virt: u64,
    phys: u64,
    from_patch: bool,
}

#[derive(Debug, Clone, Copy)]
struct Subsection {
    offset: u64,
    generation: u32,
}

const NODE: u64 = 0x4000;

/// Read every entry of a single-level bucket tree: one 0x4000 offset node, then entry sets.
fn read_bucket_tree<T>(s: &dyn Storage, offset: u64, count: usize, entry_size: usize, parse: impl Fn(&[u8]) -> T) -> Result<Vec<T>> {
    let per_set = (NODE as usize - 0x10) / entry_size;
    let sets = count.div_ceil(per_set);
    ensure!(sets <= (NODE as usize - 0x10) / 8, "patch table too large");
    let mut out = Vec::with_capacity(count);
    let mut buf = vec![0u8; NODE as usize];
    for i in 0..sets {
        s.read_at(offset + NODE * (1 + i as u64), &mut buf)?;
        let n = u32::from_le_bytes(buf[4..8].try_into().unwrap()) as usize;
        ensure!(n <= per_set, "corrupt patch table");
        for j in 0..n {
            out.push(parse(&buf[0x10 + j * entry_size..0x10 + (j + 1) * entry_size]));
        }
    }
    ensure!(out.len() == count, "patch table has {} entries, expected {count}", out.len());
    Ok(out)
}

/// The patched section's total size: the end offset in the relocation tree's root node.
fn relocation_end(s: &dyn Storage, offset: u64) -> Result<u64> {
    let mut head = [0u8; 16];
    s.read_at(offset, &mut head)?;
    Ok(u64::from_le_bytes(head[8..16].try_into().unwrap()))
}

/// Patch data, decrypted with a counter whose generation changes per subsection.
struct CtrExStorage {
    raw: Arc<dyn Storage>,
    cipher: Aes128,
    secure_value: u32,
    nca_offset: u64,
    subsections: Vec<Subsection>,
}

impl Storage for CtrExStorage {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        let mut done = 0usize;
        while done < buf.len() {
            let pos = offset + done as u64;
            let i = self.subsections.partition_point(|s| s.offset <= pos).saturating_sub(1);
            let sub = self.subsections.get(i).context("patch read outside the subsection table")?;
            let sub_end = self.subsections.get(i + 1).map_or(self.raw.size(), |n| n.offset);
            let n = ((sub_end - pos) as usize).min(buf.len() - done);
            let upper = ((self.secure_value as u64) << 32) | sub.generation as u64;
            let ctr = CtrStorage { raw: self.raw.clone(), cipher: self.cipher.clone(), upper, nca_offset: self.nca_offset };
            ctr.read_at(pos, &mut buf[done..done + n])?;
            done += n;
        }
        Ok(())
    }
    fn size(&self) -> u64 {
        self.raw.size()
    }
}

/// The update's view of the section: each range comes from the base game or the patch data.
struct IndirectStorage {
    original: Arc<dyn Storage>,
    patch: Arc<dyn Storage>,
    relocations: Vec<Relocation>,
    size: u64,
}

impl Storage for IndirectStorage {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        let mut done = 0usize;
        while done < buf.len() {
            let pos = offset + done as u64;
            let i = self.relocations.partition_point(|r| r.virt <= pos).saturating_sub(1);
            let r = self.relocations.get(i).context("read outside the patch's relocation table")?;
            let end = self.relocations.get(i + 1).map_or(self.size, |n| n.virt);
            let n = ((end - pos) as usize).min(buf.len() - done);
            let phys = r.phys + (pos - r.virt);
            let src = if r.from_patch { &self.patch } else { &self.original };
            src.read_at(phys, &mut buf[done..done + n])?;
            done += n;
        }
        Ok(())
    }
    fn size(&self) -> u64 {
        self.size
    }
}

// ---------- RomFS ----------

pub struct RomFs {
    data: Arc<dyn Storage>,
    dir_meta: Vec<u8>,
    file_meta: Vec<u8>,
    file_data: u64,
}

#[derive(Debug, Clone)]
pub struct RomFile {
    pub name: String,
    pub offset: u64,
    pub size: u64,
}

const NONE: u32 = 0xFFFF_FFFF;

impl RomFs {
    fn open(data: Arc<dyn Storage>) -> Result<Self> {
        let mut h = [0u8; 0x50];
        data.read_at(0, &mut h)?;
        let q = |i: usize| u64::from_le_bytes(h[i * 8..i * 8 + 8].try_into().unwrap());
        ensure!(q(0) == 0x50, "not a RomFS (header size {})", q(0));
        let (dir_off, dir_size, file_off, file_size, file_data) = (q(3), q(4), q(7), q(8), q(9));
        ensure!(dir_size < 64 << 20 && file_size < 64 << 20, "RomFS tables are implausibly large");
        let mut dir_meta = vec![0u8; dir_size as usize];
        data.read_at(dir_off, &mut dir_meta)?;
        let mut file_meta = vec![0u8; file_size as usize];
        data.read_at(file_off, &mut file_meta)?;
        Ok(Self { data, dir_meta, file_meta, file_data })
    }

    fn u32_at(buf: &[u8], o: usize) -> u32 {
        u32::from_le_bytes(buf[o..o + 4].try_into().unwrap())
    }

    fn dir_name(&self, off: u32) -> String {
        let o = off as usize;
        let len = Self::u32_at(&self.dir_meta, o + 0x14) as usize;
        String::from_utf8_lossy(&self.dir_meta[o + 0x18..o + 0x18 + len]).into_owned()
    }

    /// Files directly inside `path` (e.g. "asset").
    pub fn list(&self, path: &str) -> Result<Vec<RomFile>> {
        let mut dir = 0u32;
        for part in path.split('/').filter(|p| !p.is_empty()) {
            let mut child = Self::u32_at(&self.dir_meta, dir as usize + 8);
            loop {
                ensure!(child != NONE, "folder {part} not in RomFS");
                if self.dir_name(child) == part {
                    break;
                }
                child = Self::u32_at(&self.dir_meta, child as usize + 4);
            }
            dir = child;
        }
        let mut out = Vec::new();
        let mut f = Self::u32_at(&self.dir_meta, dir as usize + 0xC);
        while f != NONE {
            let o = f as usize;
            let m = &self.file_meta;
            let offset = u64::from_le_bytes(m[o + 8..o + 16].try_into().unwrap());
            let size = u64::from_le_bytes(m[o + 16..o + 24].try_into().unwrap());
            let len = Self::u32_at(m, o + 0x1C) as usize;
            out.push(RomFile { name: String::from_utf8_lossy(&m[o + 0x20..o + 0x20 + len]).into_owned(), offset, size });
            f = Self::u32_at(m, o + 4);
        }
        Ok(out)
    }

    pub fn read(&self, f: &RomFile) -> Result<Vec<u8>> {
        self.read_range(f, 0, f.size)
    }

    /// `len` bytes at `offset` inside a file.
    pub fn read_range(&self, f: &RomFile, offset: u64, len: u64) -> Result<Vec<u8>> {
        ensure!(offset + len <= f.size, "read past the end of {}", f.name);
        let mut buf = vec![0u8; len as usize];
        self.data.read_at(self.file_data + f.offset + offset, &mut buf)?;
        Ok(buf)
    }
}

// ---------- the game ----------

pub const BASE_TITLE: u64 = 0x0100_2B00_111A_2000;
pub const UPDATE_TITLE: u64 = BASE_TITLE + 0x800;

/// Every NCA in a set of .xci/.nsp files, plus tickets found alongside.
pub struct GameFiles {
    pub ncas: Vec<Nca>,
}

impl GameFiles {
    pub fn open(paths: &[PathBuf], keys: &Keys) -> Result<Self> {
        let mut keys = keys.clone();
        let mut found: Vec<(Arc<dyn Storage>, String)> = Vec::new();
        for p in paths {
            let file: Arc<dyn Storage> = FileStorage::open(p)?;
            let mut magic = [0u8; 4];
            file.read_at(0x100, &mut magic)?;
            let entries = if &magic == b"HEAD" {
                let mut h = [0u8; 16];
                file.read_at(0x130, &mut h)?;
                let root = u64::from_le_bytes(h[0..8].try_into().unwrap());
                let parts = read_partition(&*file, root)?;
                let secure = parts.iter().find(|e| e.name == "secure").context("XCI has no secure partition")?;
                read_partition(&*file, secure.offset)?
            } else {
                read_partition(&*file, 0).with_context(|| format!("{} is neither an XCI nor an NSP", p.display()))?
            };
            for e in entries {
                let lower = e.name.to_ascii_lowercase();
                if lower.ends_with(".tik") && e.size >= 0x2C0 {
                    let mut t = vec![0u8; 0x2C0];
                    file.read_at(e.offset, &mut t)?;
                    // RSA-2048 signed ticket: title key block at 0x180, rights id at 0x2A0.
                    if let (Ok(r), Ok(k)) = (<[u8; 16]>::try_from(&t[0x2A0..0x2B0]), <[u8; 16]>::try_from(&t[0x180..0x190])) {
                        keys.title_keys.entry(r).or_insert(k);
                    }
                } else if lower.ends_with(".nca") {
                    found.push((SubStorage::new(file.clone(), e.offset, e.size), e.name.clone()));
                } else if lower.ends_with(".ncz") {
                    bail!("{} contains compressed NCZ files; decompress it to a normal .nsp/.xci first", p.display());
                }
            }
        }
        let ncas = found.into_iter().filter_map(|(s, n)| Nca::open(s, &n, &keys).ok()).collect();
        Ok(Self { ncas })
    }

    // Update program NCAs keep the base title id; only their Meta NCA uses …2800.
    // What tells them apart is that the update's RomFS is a patch.
    pub fn base_program(&self) -> Option<&Nca> {
        self.ncas.iter().find(|n| n.title_id == BASE_TITLE && n.content_type == ContentType::Program && !n.is_patch())
    }

    pub fn update_program(&self) -> Option<&Nca> {
        self.ncas.iter().find(|n| matches!(n.title_id, BASE_TITLE | UPDATE_TITLE) && n.content_type == ContentType::Program && n.is_patch())
    }

    /// RomFS of each DLC pack present.
    pub fn dlc_romfs(&self) -> Vec<RomFs> {
        self.ncas
            .iter()
            .filter(|n| n.title_id & !0xFFF == BASE_TITLE + 0x1000 && matches!(n.content_type, ContentType::Data | ContentType::PublicData))
            .filter_map(|n| n.romfs().ok())
            .collect()
    }

    /// The RomFS the game actually runs with: the update over the base, or the base alone.
    pub fn romfs(&self) -> Result<RomFs> {
        let base = self.base_program().context("the base game (01002B00111A2000) isn't in these files")?;
        ensure!(base.has_key(), "can't decrypt the base game: missing keys");
        match self.update_program() {
            Some(update) => update.patched_romfs(base),
            None => base.romfs(),
        }
    }

    /// Build id of the executable the game runs (`main` of the update, else the base).
    pub fn main_build_id(&self) -> Result<String> {
        let prog = self.update_program().or(self.base_program()).context("no program found")?;
        let nso = prog.exefs_file("main")?;
        ensure!(nso.len() >= 0x60 && &nso[0..4] == b"NSO0", "main isn't an NSO");
        Ok(nso[0x40..0x54].iter().map(|b| format!("{b:02X}")).collect())
    }

    /// The display version ("1.3.0") from the update's (or base's) control data.
    /// DLC packs among these files: each carries `asset/X.rdb.binN_0` for its pack N.
    pub fn dlc_packs(&self) -> Vec<u8> {
        let mut packs: Vec<u8> = self
            .ncas
            .iter()
            .filter(|n| n.title_id & !0xFFF == BASE_TITLE + 0x1000 && matches!(n.content_type, ContentType::Data | ContentType::PublicData))
            .filter_map(|n| n.romfs().ok())
            .flat_map(|r| r.list("asset").unwrap_or_default())
            .filter_map(|f| {
                let (_, tail) = f.name.split_once(".rdb.bin")?;
                tail.split('_').next()?.parse::<u8>().ok()
            })
            .collect();
        packs.sort_unstable();
        packs.dedup();
        packs
    }

    /// The highest one when both the base game's and the update's control data are present.
    pub fn display_version(&self) -> Option<String> {
        let read = |n: &Nca| -> Option<String> {
            let romfs = n.romfs().ok()?;
            let nacp = romfs.list("").ok()?.into_iter().find(|f| f.name == "control.nacp")?;
            let data = romfs.read(&nacp).ok()?;
            let v = data.get(0x3060..0x3070)?;
            let end = v.iter().position(|&b| b == 0).unwrap_or(v.len());
            Some(String::from_utf8_lossy(&v[..end]).into_owned())
        };
        let key = |v: &String| v.split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
        self.ncas
            .iter()
            .filter(|n| matches!(n.title_id, BASE_TITLE | UPDATE_TITLE) && n.content_type == ContentType::Control)
            .filter_map(read)
            .max_by_key(key)
    }
}

/// What the app keeps from a game dump.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Extracted {
    pub romfs: PathBuf,
    pub version: Option<String>,
    pub build_id: Option<String>,
    pub rdbs: usize,
}

/// Extract the `asset/*.rdb` files the merger needs into `dest/asset/`.
pub fn extract_rdbs(game: &GameFiles, dest: &Path, log: &mut dyn FnMut(String)) -> Result<Extracted> {
    let romfs = game.romfs()?;
    let files: Vec<RomFile> = romfs.list("asset")?.into_iter().filter(|f| f.name.to_ascii_lowercase().ends_with(".rdb")).collect();
    ensure!(!files.is_empty(), "no .rdb files in the game's asset folder");
    let asset = dest.join("asset");
    std::fs::create_dir_all(&asset)?;
    for f in &files {
        log(format!("Extracting {} ({} KB)", f.name, f.size / 1024));
        std::fs::write(asset.join(&f.name), romfs.read(f)?)?;
    }
    Ok(Extracted { romfs: dest.to_path_buf(), version: game.display_version(), build_id: game.main_build_id().ok(), rdbs: files.len() })
}

/// Game files the user picked, and what was read from them.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GameSource {
    pub files: Vec<PathBuf>,
    pub keys: PathBuf,
    /// (size, mtime) of each file when extracted; a change means re-extract.
    pub fingerprint: Vec<(u64, u64)>,
    pub version: Option<String>,
    pub build_id: Option<String>,
    /// DLC packs present (the N of the `X.rdb.binN_0` files they carry).
    #[serde(default)]
    pub dlc_packs: Vec<u8>,
}

fn fingerprint(files: &[PathBuf]) -> Vec<(u64, u64)> {
    files
        .iter()
        .map(|f| {
            let m = std::fs::metadata(f).ok();
            let size = m.as_ref().map_or(0, |m| m.len());
            let mtime = m
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            (size, mtime)
        })
        .collect()
}

impl GameSource {
    /// Where the extracted RDBs live; this is what the merger uses as its "romfs".
    pub fn romfs_dir() -> PathBuf {
        super::config::cache_dir().join("game").join("romfs")
    }

    pub fn is_stale(&self) -> bool {
        fingerprint(&self.files) != self.fingerprint || super::config::resolve_romfs(&Self::romfs_dir()).is_none()
    }

    /// Read the game from `files` and extract what the merger needs into the cache.
    pub fn extract(files: Vec<PathBuf>, keys: PathBuf, log: &mut dyn FnMut(String)) -> Result<Self> {
        let game = GameFiles::open(&files, &Keys::load(&keys)?)?;
        let dir = Self::romfs_dir();
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let x = extract_rdbs(&game, &dir, log)?;
        let dlc_packs = game.dlc_packs();
        if !dlc_packs.is_empty() {
            log(format!("DLC found: pack {}", dlc_packs.iter().map(u8::to_string).collect::<Vec<_>>().join(", ")));
        }
        Ok(Self { fingerprint: fingerprint(&files), files, keys, version: x.version, build_id: x.build_id, dlc_packs })
    }
}

/// `.xci` / `.nsp` files for Age of Calamity in the emulators' game folders.
pub fn find_game_files() -> Vec<PathBuf> {
    let mut dirs_to_scan: Vec<PathBuf> = Vec::new();
    // yuzu forks list game folders in qt-config.ini as `Paths\gamedirs\N\path=…`.
    if let Some(cfg) = dirs::config_dir() {
        for emu in ["citron", "eden", "yuzu", "suyu", "sudachi", "torzu"] {
            if let Ok(text) = std::fs::read_to_string(cfg.join(emu).join("qt-config.ini")) {
                for line in text.lines() {
                    if line.contains("gamedirs") && line.contains("\\path=")
                        && let Some((_, p)) = line.split_once('=')
                            && !p.is_empty() && !p.starts_with("SDMC") && !p.starts_with("UserNAND") && !p.starts_with("SysNAND") {
                                dirs_to_scan.push(PathBuf::from(p));
                            }
                }
            }
        }
    }
    let mut out = Vec::new();
    for d in dirs_to_scan {
        for e in walkdir::WalkDir::new(&d).max_depth(3).into_iter().filter_map(|e| e.ok()) {
            let name = e.file_name().to_string_lossy().to_lowercase();
            let is_container = name.ends_with(".xci") || name.ends_with(".nsp");
            if is_container && (name.contains("01002b00111a2") || name.contains("age of calamity")) && !out.contains(&e.path().to_path_buf()) {
                out.push(e.into_path());
            }
        }
    }
    out
}
