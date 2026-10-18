//! KTID handling. The hash function is taken from Raytwo's rdb_tool
//! (https://github.com/Raytwo/rdb_tool), via SolidLink95's AoC merger fork.

use std::fmt;
use std::path::Path;

/// A Koei Tecmo ID: the 32-bit identifier the game uses to refer to every asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct Ktid(pub u32);

impl fmt::Display for Ktid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0x{:08x}", self.0)
    }
}

impl Ktid {
    /// File name the game expects for an external asset: `0x1234abcd.file`.
    pub fn external_file_name(self) -> String {
        format!("0x{:08x}.file", self.0)
    }

    /// Parse a KTID out of a mod file name.
    ///
    /// Accepts `0x1234abcd.file`, `0x1234abcd.g1t` (Cethleann keeps extensions),
    /// `1234abcd.file`, and as a last resort a real asset name such as `foo.g1t`,
    /// which is hashed the same way the game does.
    pub fn from_file_name(path: &Path) -> Option<Ktid> {
        let name = path.file_name()?.to_str()?;
        let stem = name.split('.').next().unwrap_or(name);
        let hex = stem
            .strip_prefix("0x")
            .or_else(|| stem.strip_prefix("0X"))
            .unwrap_or(stem);
        if hex.len() == 8 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return u32::from_str_radix(hex, 16).ok().map(Ktid);
        }
        Self::from_asset_name(path)
    }

    /// Hash a real asset name (`stem.ext`) the way the game does: `R_ext［stem］`.
    pub fn from_asset_name(path: &Path) -> Option<Ktid> {
        let ext = path.extension()?.to_str()?;
        let stem = path.file_stem()?.to_str()?;
        if stem.is_empty() {
            return None;
        }
        Some(Ktid(ktid_hash(format!("R_{ext}［{stem}］"), 31)))
    }
}

pub fn ktid_hash<T: AsRef<[u8]>>(text: T, mut key: i32) -> u32 {
    let bytes = text.as_ref();
    if bytes.is_empty() {
        return 0;
    }

    let mut iv = bytes[0] as i32 * 31;

    for cur_char in &bytes[1..] {
        iv = iv.wrapping_add(31i32.wrapping_mul(key.wrapping_mul((*cur_char as i8) as i32)));
        key = key.wrapping_mul(31);
    }

    iv as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_names() {
        let k = Ktid::from_file_name(Path::new("0x1A2b3C4d.file")).unwrap();
        assert_eq!(k, Ktid(0x1a2b3c4d));
        assert_eq!(k.external_file_name(), "0x1a2b3c4d.file");
        assert_eq!(Ktid::from_file_name(Path::new("0x1a2b3c4d.g1t")), Some(Ktid(0x1a2b3c4d)));
        assert_eq!(Ktid::from_file_name(Path::new("1a2b3c4d.file")), Some(Ktid(0x1a2b3c4d)));
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(Ktid::from_file_name(Path::new("readme")), None);
        assert_eq!(Ktid::from_file_name(Path::new(".file")), None);
    }
}
