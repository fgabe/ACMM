//! KTID handling. Raytwo worked out how the game hashes names
//! (https://github.com/Raytwo/rdb_tool).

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
        Some(Ktid(ktid_hash(&format!("R_{ext}［{stem}］"))))
    }
}

/// The game's name hash: the sum of `byte[i] * 31^(i + 1)`, bytes signed, wrapping at 32 bits.
fn ktid_hash(text: &str) -> u32 {
    text.bytes().rev().fold(0u32, |hash, b| hash.wrapping_add(b as i8 as u32).wrapping_mul(31))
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
    fn hashes_names_like_the_game() {
        assert_eq!(Ktid::from_asset_name(Path::new("foo.g1t")), Some(Ktid(0x97b29f1b)));
        assert_eq!(Ktid::from_asset_name(Path::new("リンク_body.g1m")), Some(Ktid(0xaa9fe5e2)));
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(Ktid::from_file_name(Path::new("readme")), None);
        assert_eq!(Ktid::from_file_name(Path::new(".file")), None);
    }
}
