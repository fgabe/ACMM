//! Just enough of WebM (EBML) to tell a video's codec and size from the start of the file.
//! The game's movie player only plays the format its own videos use, so a mod that swaps
//! in a different one can freeze the game when that video comes up (often at startup).

use std::io::Read;
use std::path::Path;

/// How much of a file to read: the track headers sit before the first frames.
const HEAD: u64 = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoInfo {
    /// Matroska codec id, like `V_VP9`.
    pub codec: String,
    pub width: u32,
    pub height: u32,
}

impl VideoInfo {
    /// "VP9 1280×720"
    pub fn describe(&self) -> String {
        format!("{} {}×{}", self.codec.trim_start_matches("V_"), self.width, self.height)
    }
}

/// The codec every one of the game's own videos uses.
pub const GAME_CODEC: &str = "V_VP9";

pub fn read_info(path: &Path) -> Option<VideoInfo> {
    let mut head = Vec::new();
    std::fs::File::open(path).ok()?.take(HEAD).read_to_end(&mut head).ok()?;
    parse(&head)
}

const SEGMENT: u32 = 0x1853_8067;
const TRACKS: u32 = 0x1654_AE6B;
const TRACK_ENTRY: u32 = 0xAE;
const TRACK_TYPE: u32 = 0x83;
const CODEC_ID: u32 = 0x86;
const VIDEO: u32 = 0xE0;
const PIXEL_WIDTH: u32 = 0xB0;
const PIXEL_HEIGHT: u32 = 0xBA;
const CLUSTER: u32 = 0x1F43_B675;

/// The first video track's codec and size.
pub fn parse(data: &[u8]) -> Option<VideoInfo> {
    let mut found = None;
    walk(data, &mut |id, body| match id {
        SEGMENT | TRACKS => Walk::Enter,
        TRACK_ENTRY => {
            if let Some(v) = track(body) {
                found.get_or_insert(v);
            }
            Walk::Skip
        }
        CLUSTER => Walk::Stop,
        _ => Walk::Skip,
    });
    found
}

fn track(entry: &[u8]) -> Option<VideoInfo> {
    let (mut kind, mut codec, mut width, mut height) = (0, None, 0, 0);
    walk(entry, &mut |id, body| {
        match id {
            TRACK_TYPE => kind = uint(body),
            CODEC_ID => codec = Some(String::from_utf8_lossy(body).trim_end_matches('\0').to_string()),
            VIDEO => return Walk::Enter,
            PIXEL_WIDTH => width = uint(body),
            PIXEL_HEIGHT => height = uint(body),
            _ => {}
        }
        Walk::Skip
    });
    (kind == 1).then_some(())?;
    Some(VideoInfo { codec: codec?, width: width as u32, height: height as u32 })
}

enum Walk {
    Enter,
    Skip,
    Stop,
}

/// Visit the elements in `data` (descending into the ones the visitor enters).
/// Returns false once the visitor stops.
fn walk(data: &[u8], visit: &mut dyn FnMut(u32, &[u8]) -> Walk) -> bool {
    let mut pos = 0;
    while pos < data.len() {
        let Some((id, n)) = vint(&data[pos..], true) else { return true };
        pos += n;
        let Some((size, n)) = vint(&data[pos..], false) else { return true };
        pos += n;
        // An unknown size (all ones) runs to the end of what we have; so does a truncated one.
        let unknown = size == (1u64 << (7 * n)) - 1;
        let end = if unknown { data.len() } else { pos.saturating_add(size as usize).min(data.len()) };
        let body = &data[pos..end];
        match visit(id as u32, body) {
            Walk::Enter => {
                if !walk(body, visit) {
                    return false;
                }
            }
            Walk::Skip => {}
            Walk::Stop => return false,
        }
        pos = end;
    }
    true
}

/// An EBML variable-length integer: (value, length). IDs keep their length marker.
fn vint(data: &[u8], keep_marker: bool) -> Option<(u64, usize)> {
    let first = *data.first()?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || data.len() < len {
        return None;
    }
    let mut v = if keep_marker { first as u64 } else { (first as u64) & ((1u64 << (8 - len)) - 1) };
    for b in &data[1..len] {
        v = (v << 8) | *b as u64;
    }
    Some((v, len))
}

fn uint(b: &[u8]) -> u64 {
    b.iter().take(8).fold(0, |v, x| (v << 8) | *x as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One EBML element: id bytes, 1-byte size, body.
    fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
        let mut v = id.to_vec();
        v.push(0x80 | body.len() as u8);
        v.extend_from_slice(body);
        v
    }

    fn webm(codec: &str, w: u16, h: u16) -> Vec<u8> {
        let video = el(&[0xE0], &[el(&[0xB0], &w.to_be_bytes()), el(&[0xBA], &h.to_be_bytes())].concat());
        let entry = el(&[0xAE], &[el(&[0x83], &[1]), el(&[0x86], codec.as_bytes()), video].concat());
        let tracks = el(&[0x16, 0x54, 0xAE, 0x6B], &entry);
        let mut out = el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"webm"));
        // Segment with an unknown size, as live-written files have.
        out.extend_from_slice(&[0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        out.extend(tracks);
        out
    }

    #[test]
    fn reads_codec_and_size() {
        assert_eq!(parse(&webm("V_VP9", 1280, 720)), Some(VideoInfo { codec: "V_VP9".into(), width: 1280, height: 720 }));
        assert_eq!(parse(&webm("V_VP8", 1920, 1080)).unwrap().describe(), "VP8 1920×1080");
        assert_eq!(parse(b"not a video"), None);
    }

    /// Against the real game videos: `ACMM_ROMFS=<dump>/romfs cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn reads_the_game_videos() {
        let dir = std::path::PathBuf::from(std::env::var("ACMM_ROMFS").unwrap()).join("movie_logo");
        for e in std::fs::read_dir(dir).unwrap() {
            let info = read_info(&e.unwrap().path()).unwrap();
            assert_eq!(info.codec, GAME_CODEC);
            assert_eq!((info.width, info.height), (1280, 720));
        }
    }
}
