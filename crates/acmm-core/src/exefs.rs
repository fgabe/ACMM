//! Executable patches in IPSwitch text format (`.pchtxt`), as used by yuzu forks and
//! Ryujinx. Mods that each ship `exefs/1.3.0.pchtxt` would overwrite each other, so the
//! merger parses them and writes one combined file per executable instead.

use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

/// The NSO header the IPS convention counts in; `@flag offset_shift 0x100` adds it.
pub const NSO_HEADER: u32 = 0x100;

/// One write: `bytes` at `offset` in the executable, counted from the start of the NSO
/// file (header included), like IPS offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Write {
    pub offset: u32,
    pub bytes: Vec<u8>,
    pub comment: String,
}

/// The enabled patches of one `.pchtxt`, grouped by executable build id.
#[derive(Debug, Clone, Default)]
pub struct Pchtxt {
    pub by_build: BTreeMap<String, Vec<Write>>,
}

impl Pchtxt {
    /// A patch file's text. Comments may be in any encoding, so odd bytes are fine.
    pub fn read_text(path: &Path) -> Result<String> {
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn parse(text: &str) -> Result<Self> {
        let mut out = Pchtxt::default();
        let mut build: Option<String> = None;
        let mut shift: i64 = 0;
        let mut enabled = false;
        let mut in_block = false;

        for (n, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
                continue;
            }
            if let Some(rest) = line.strip_prefix('@') {
                let lower = rest.to_ascii_lowercase();
                if let Some(id) = lower.strip_prefix("nsobid-") {
                    build = Some(id.trim().to_ascii_uppercase());
                } else if let Some(flag) = lower.strip_prefix("flag ") {
                    let mut parts = flag.split_whitespace();
                    if parts.next() == Some("offset_shift") {
                        let v = parts.next().context("offset_shift without a value")?;
                        shift = parse_int(v).with_context(|| format!("line {}: bad offset_shift", n + 1))?;
                    }
                } else if lower == "enabled" {
                    enabled = true;
                    in_block = true;
                } else if lower == "disabled" {
                    enabled = false;
                    in_block = true;
                } else if lower == "stop" {
                    // Emulators stop reading the whole file here, not just the block.
                    break;
                }
                // Other `@` lines (author tags…) are ignored, like the emulators do.
                continue;
            }
            if !in_block || !enabled {
                continue;
            }
            let (code, comment) = match line.find("//") {
                Some(i) => (line[..i].trim(), line[i + 2..].trim()),
                None => (line, ""),
            };
            let mut parts = code.splitn(2, char::is_whitespace);
            let (Some(addr), Some(value)) = (parts.next(), parts.next()) else { continue };
            let addr = i64::from_str_radix(addr.trim_start_matches("0x"), 16).with_context(|| format!("line {}: bad address {addr}", n + 1))?;
            let bytes = parse_value(value.trim()).with_context(|| format!("line {}: bad value", n + 1))?;
            let build = build.clone().context("patch before any @nsobid line")?;
            let offset = u32::try_from(addr + shift).with_context(|| format!("line {}: offset out of range", n + 1))?;
            out.by_build.entry(build).or_default().push(Write { offset, bytes, comment: comment.to_string() });
        }
        Ok(out)
    }
}

fn parse_int(s: &str) -> Result<i64> {
    Ok(match s.strip_prefix("0x") {
        Some(h) => i64::from_str_radix(h, 16)?,
        None => s.parse()?,
    })
}

fn parse_value(v: &str) -> Result<Vec<u8>> {
    if let Some(s) = v.strip_prefix('"') {
        let s = s.strip_suffix('"').context("unterminated string")?;
        let mut b = s.replace("\\n", "\n").replace("\\0", "\0").into_bytes();
        b.push(0);
        return Ok(b);
    }
    let hex: String = v.chars().filter(|c| !c.is_whitespace()).collect();
    if hex.is_empty() || !hex.is_ascii() || !hex.len().is_multiple_of(2) {
        bail!("value {v} isn't whole bytes of hex");
    }
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(Into::into)).collect()
}

/// Patches gathered from several sources for one executable, highest priority first.
#[derive(Debug, Default)]
pub struct Combined {
    /// (source label, writes) in priority order.
    pub sections: Vec<(String, Vec<Write>)>,
    /// Writes dropped because a higher-priority source already patches those bytes.
    pub dropped: Vec<(String, String, Write)>,
}

impl Combined {
    /// Add a source's writes, skipping any that overlap bytes already claimed.
    pub fn add(&mut self, label: &str, writes: Vec<Write>) {
        let mut kept = Vec::new();
        for w in writes {
            // Exactly the same write is already there (e.g. the same patch from two sources).
            if self.sections.iter().any(|(_, ws)| ws.iter().any(|o| o.offset == w.offset && o.bytes == w.bytes)) {
                continue;
            }
            let end = w.offset as u64 + w.bytes.len() as u64;
            let clash = self.sections.iter().find_map(|(l, ws)| {
                ws.iter()
                    .any(|o| (o.offset as u64) < end && (w.offset as u64) < o.offset as u64 + o.bytes.len() as u64)
                    .then(|| l.clone())
            });
            match clash {
                Some(winner) => self.dropped.push((label.to_string(), winner, w)),
                None => kept.push(w),
            }
        }
        if !kept.is_empty() {
            self.sections.push((label.to_string(), kept));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.sections.is_empty()
    }

    /// Render as an IPS32 patch for Atmosphere (`exefs_patches/<name>/<build id>.ips`).
    /// Offsets count from the start of the NSO, header included, like ours.
    pub fn to_ips32(&self) -> Vec<u8> {
        let mut writes: Vec<&Write> = self.sections.iter().flat_map(|(_, w)| w).collect();
        writes.sort_by_key(|w| w.offset);
        let mut out = b"IPS32".to_vec();
        for w in writes {
            for (i, chunk) in w.bytes.chunks(0xFFFF).enumerate() {
                let offset = w.offset + (i * 0xFFFF) as u32;
                // A record can't start at the bytes that spell the end marker.
                debug_assert_ne!(offset, u32::from_be_bytes(*b"EEOF"));
                out.extend_from_slice(&offset.to_be_bytes());
                out.extend_from_slice(&(chunk.len() as u16).to_be_bytes());
                out.extend_from_slice(chunk);
            }
        }
        out.extend_from_slice(b"EEOF");
        out
    }

    /// Render as one `.pchtxt` with a block per source.
    pub fn to_pchtxt(&self, build_id: &str) -> String {
        let mut s = String::new();
        let _ = writeln!(s, "@nsobid-{build_id}");
        let _ = writeln!(s);
        let _ = writeln!(s, "# Merged by ACMM");
        let _ = writeln!(s);
        let _ = writeln!(s, "@flag offset_shift 0x{NSO_HEADER:x}");
        for (label, writes) in &self.sections {
            let _ = writeln!(s);
            let _ = writeln!(s, "// {}", label.replace('\n', " "));
            let _ = writeln!(s, "@enabled");
            for w in writes {
                let hex: String = w.bytes.iter().map(|b| format!("{b:02X}")).collect();
                // The header isn't part of the running game, and this format can't point there.
                let Some(off) = w.offset.checked_sub(NSO_HEADER) else { continue };
                if w.comment.is_empty() {
                    let _ = writeln!(s, "{off:08x} {hex}");
                } else {
                    let _ = writeln!(s, "{off:08x} {hex} // {}", w.comment);
                }
            }
        }
        // Only once, at the end: emulators ignore everything after the first `@stop`.
        let _ = writeln!(s);
        let _ = writeln!(s, "@stop");
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RES_1080: &str = "@nsobid-C3CF52BF2B05D7310884971B50BCCCB8974577BC\n\n# AoC 1.3.0 - 1920x1080\n\n@flag print_values\n@flag offset_shift 0x100\n\n// 1920x1080 Docked\n\n@enabled\n008d94d0 08F080D2 // width\n008d94d4 0887C0F2 // height\n@stop\n\n@Fl4sh_#9174\n";

    #[test]
    fn parses_fl4sh_resolution_patch() {
        let p = Pchtxt::parse(RES_1080).unwrap();
        let w = &p.by_build["C3CF52BF2B05D7310884971B50BCCCB8974577BC"];
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].offset, 0x8d94d0 + 0x100);
        assert_eq!(w[0].bytes, vec![0x08, 0xF0, 0x80, 0xD2]);
        assert_eq!(w[1].comment, "height");
    }

    #[test]
    fn odd_patches_do_not_crash() {
        assert!(Pchtxt::parse("@nsobid-AB\n@enabled\n00000100 €1\n").is_err());
        let p = Pchtxt::parse("@nsobid-AB\n@enabled\n00000010 01\n00000100 02\n").unwrap();
        let mut c = Combined::default();
        c.add("a", p.by_build["AB"].clone());
        assert_eq!(Pchtxt::parse(&c.to_pchtxt("AB")).unwrap().by_build["AB"], p.by_build["AB"][1..]);
    }

    #[test]
    fn writes_ips32() {
        let a = Pchtxt::parse(RES_1080).unwrap().by_build.into_values().next().unwrap();
        let mut c = Combined::default();
        c.add("Resolution", a);
        let ips = c.to_ips32();
        assert_eq!(&ips[..5], b"IPS32");
        assert_eq!(&ips[ips.len() - 4..], b"EEOF");
        // First record: offset 0x8d94d0 + 0x100 header, 4 bytes, the MOVZ.
        assert_eq!(&ips[5..9], &(0x8d95d0u32).to_be_bytes());
        assert_eq!(&ips[9..11], &[0, 4]);
        assert_eq!(&ips[11..15], &[0x08, 0xF0, 0x80, 0xD2]);
        assert_eq!(ips.len(), 5 + 2 * (4 + 2 + 4) + 4);
    }

    #[test]
    fn disabled_blocks_are_skipped() {
        let p = Pchtxt::parse("@nsobid-AB\n@disabled\n00000010 00\n@enabled\n00000020 01\n@stop\n").unwrap();
        assert_eq!(p.by_build["AB"].len(), 1);
        assert_eq!(p.by_build["AB"][0].offset, 0x20);
    }

    #[test]
    fn nothing_after_stop_is_read() {
        // Like Eden, yuzu and Ryujinx: the first `@stop` ends the file.
        let p = Pchtxt::parse("@nsobid-AB\n@enabled\n00000010 00\n@stop\n@enabled\n00000020 01\n").unwrap();
        assert_eq!(p.by_build["AB"].iter().map(|w| w.offset).collect::<Vec<_>>(), [0x10]);
    }

    #[test]
    fn merged_file_keeps_every_section_readable() {
        let mut c = Combined::default();
        for (label, off) in [("A", 0x110u32), ("B", 0x210), ("C", 0x310)] {
            c.add(label, vec![Write { offset: off, bytes: vec![1, 2, 3, 4], comment: String::new() }]);
        }
        let text = c.to_pchtxt("AB");
        assert_eq!(text.matches("@stop").count(), 1);
        assert!(text.trim_end().ends_with("@stop"));
        let back = Pchtxt::parse(&text).unwrap();
        assert_eq!(back.by_build["AB"].iter().map(|w| w.offset).collect::<Vec<_>>(), [0x110, 0x210, 0x310]);
    }

    #[test]
    fn overlaps_keep_the_higher_priority_write_and_round_trip() {
        let a = Pchtxt::parse(RES_1080).unwrap().by_build.into_values().next().unwrap();
        let b = Pchtxt::parse("@nsobid-C3CF52BF2B05D7310884971B50BCCCB8974577BC\n@flag offset_shift 0x100\n@enabled\n008d94d0 884281D2\n0189ea34 0870201E\n@stop\n")
            .unwrap()
            .by_build
            .into_values()
            .next()
            .unwrap();
        let mut c = Combined::default();
        c.add("Resolution", a);
        c.add("Ultrawide", b);
        assert_eq!(c.dropped.len(), 1, "the ultrawide width write clashes with the resolution one");
        assert_eq!(c.sections[1].1.len(), 1, "the HUD write survives");

        let text = c.to_pchtxt("C3CF52BF2B05D7310884971B50BCCCB8974577BC");
        let back = Pchtxt::parse(&text).unwrap();
        assert_eq!(back.by_build.values().next().unwrap().len(), 3);
    }
}
