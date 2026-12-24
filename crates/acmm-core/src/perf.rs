//! The Performance panel: FPS, resolution and graphics patches built on Fl4sh_#9174's
//! GameBanana mods. Their files are downloaded on the user's machine when needed (never
//! bundled) and cached; the resolution patch is re-encoded for any size.

use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::PathBuf;

use super::config::{cache_dir, read_json, write_json};
use super::exefs::{Pchtxt, Write, NSO_HEADER};
use super::gamebanana as gb;

/// GameBanana pages the panel draws on.
pub const FPS_MOD: u64 = 505372;
pub const GFX_MOD: u64 = 505375;
pub const WIDE_MOD: u64 = 505373;
pub const SOURCE_MODS: [u64; 3] = [FPS_MOD, GFX_MOD, WIDE_MOD];

/// The single quality choice of earlier versions; read only to migrate old settings.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Default,
    Sharper,
    Improved,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PerfSettings {
    pub enabled: bool,
    pub preset: String,
    /// 60 FPS gameplay (cutscenes stay at 30).
    pub fps60: bool,
    /// Fl4sh's companion patch to the SDK's frame pacing, shipped with the 60 FPS one.
    pub dynamic_fps: bool,
    /// Docked rendering resolution; `None` keeps the game's own.
    pub resolution: Option<(u32, u32)>,
    /// HUD aspect fix for 21:9 resolutions.
    pub wide_hud: bool,
    pub fxaa_off: bool,
    /// Sharper distant textures (LOD / mipmap bias).
    pub sharper_textures: bool,
    pub no_depth_of_field: bool,
    pub no_bloom: bool,
    pub no_motion_blur: bool,
    /// Longer draw distance, better LOD and dynamic shadows. Costs GPU and memory.
    pub far_draw: bool,
    #[serde(skip_serializing)]
    pub quality: Option<Quality>,
}

impl Default for PerfSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: "balanced".into(),
            fps60: true,
            dynamic_fps: true,
            resolution: Some((1920, 1080)),
            wide_hud: false,
            fxaa_off: true,
            sharper_textures: true,
            no_depth_of_field: false,
            no_bloom: false,
            no_motion_blur: false,
            far_draw: false,
            quality: None,
        }
    }
}

impl PerfSettings {
    /// Turn an old single quality choice into the matching individual toggles.
    pub fn migrate(&mut self) {
        let Some(q) = self.quality.take() else { return };
        let (fxaa, sharp, effects, far) = match q {
            Quality::Default => (false, false, false, false),
            // Fl4sh's "Disable FXAA" file also switched off DoF, bloom and motion blur.
            Quality::Sharper => (true, true, true, false),
            Quality::Improved => (true, true, false, true),
        };
        self.fxaa_off = fxaa;
        self.sharper_textures = sharp;
        self.no_depth_of_field = effects;
        self.no_bloom = effects;
        self.no_motion_blur = effects;
        self.far_draw = far;
    }
}

// Lines of Fl4sh's graphics files, by what they do (offsets as written in his .pchtxt).
// The last three overwrite the names of post effects in .rodata so the game can't find them.
const FXAA_LINES: [u32; 2] = [0x0160_362C, 0x012B_CF08];
const LOD_LINES: [u32; 1] = [0x0000_8FA4];
const DOF_LINE: u32 = 0x01EE_CEDD;
const BLOOM_LINE: u32 = 0x01EE_CEEA;
const MOTION_BLUR_LINE: u32 = 0x01EB_4D13;
/// Build id prefix of the SDK module that the "dynamic FPS" patch targets.
const SDK_BUILD: &str = "95832210";

/// One downloadable piece the settings can need.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Fps,
    ResTemplate,
    Sharper,
    Improved,
    WideHud,
}

impl Source {
    fn key(self) -> &'static str {
        match self {
            Source::Fps => "fps",
            Source::ResTemplate => "resolution",
            Source::Sharper => "sharper",
            Source::Improved => "improved",
            Source::WideHud => "widehud",
        }
    }
    fn mod_id(self) -> u64 {
        match self {
            Source::Fps => FPS_MOD,
            Source::ResTemplate | Source::Sharper | Source::Improved => GFX_MOD,
            Source::WideHud => WIDE_MOD,
        }
    }
    /// Which file on the page holds this piece.
    fn matches(self, file_name: &str) -> bool {
        let n = file_name.to_ascii_lowercase();
        match self {
            Source::Fps => n.contains("fps"),
            Source::ResTemplate => n.contains("1920x1080"),
            Source::Sharper => n.contains("disable_fxaa"),
            Source::Improved => n.contains("improved_quality"),
            Source::WideHud => n.contains("adjusted_hud"),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct CachedSource {
    file_id: u64,
    file_name: String,
    /// When GameBanana was last asked for a newer file (unix seconds).
    #[serde(default)]
    checked_at: u64,
}

const RECHECK_SECS: u64 = 24 * 60 * 60;

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn perf_cache() -> PathBuf {
    cache_dir().join("perf")
}

/// Fetch (or reuse) the zip for a source and return the patches inside it.
fn load_source(src: Source, log: &mut dyn FnMut(String)) -> Result<Vec<Pchtxt>> {
    let dir = perf_cache();
    std::fs::create_dir_all(&dir)?;
    let zip_path = dir.join(format!("{}.zip", src.key()));
    let meta_path = dir.join(format!("{}.json", src.key()));

    // Ask GameBanana for author updates at most once a day; otherwise use the cache.
    let cached: Option<CachedSource> = read_json(&meta_path).ok();
    let fresh = cached.as_ref().is_some_and(|c| now_secs().saturating_sub(c.checked_at) < RECHECK_SECS);
    if fresh && zip_path.is_file() {
        return read_patches(&zip_path, src);
    }
    match gb::mod_page(src.mod_id()) {
        Ok(page) => {
            let file = page
                .files
                .iter()
                .find(|f| src.matches(&f.name))
                .with_context(|| format!("the expected file is no longer on GameBanana mod {}", src.mod_id()))?;
            if cached.is_none_or(|c| c.file_id != file.id) || !zip_path.is_file() {
                log(format!("Downloading {} from GameBanana…", file.name));
                gb::download(file, &zip_path, &mut |_, _| {})?;
            }
            write_json(&meta_path, &CachedSource { file_id: file.id, file_name: file.name.clone(), checked_at: now_secs() })?;
        }
        Err(e) if zip_path.is_file() => log(format!("GameBanana unreachable, using the cached {} patch ({e:#})", src.key())),
        Err(e) => return Err(e.context("the Performance panel needs to download its patches from GameBanana once")),
    }
    read_patches(&zip_path, src)
}

/// A download that can't be read is deleted, so the next try fetches it again.
fn read_patches(zip_path: &std::path::Path, src: Source) -> Result<Vec<Pchtxt>> {
    parse_patches(zip_path, src).inspect_err(|_| {
        let _ = std::fs::remove_file(zip_path);
    })
}

fn parse_patches(zip_path: &std::path::Path, src: Source) -> Result<Vec<Pchtxt>> {
    let file = std::fs::File::open(zip_path)?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).context("cached patch archive is damaged; it will be downloaded again")?;
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name()?.to_string();
        if !name.to_ascii_lowercase().ends_with(".pchtxt") {
            continue;
        }
        let mut text = String::new();
        entry.read_to_string(&mut text)?;
        out.push(Pchtxt::parse(&text).with_context(|| format!("parsing {name}"))?);
    }
    ensure!(!out.is_empty(), "no patch files in the {} download", src.key());
    Ok(out)
}

const MOVZ_X: u32 = 0xD280_0000; // MOVZ Xd, #imm16
const MOVK_X_LSL32: u32 = 0xF2C0_0000; // MOVK Xd, #imm16, LSL #32
const OP_MASK: u32 = 0xFFE0_0000;

fn word(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn encode(op: u32, imm: u32, rd: u32) -> Vec<u8> {
    (op | (imm & 0xFFFF) << 5 | (rd & 0x1F)).to_le_bytes().to_vec()
}

/// Rewrite Fl4sh's 1080p patch for another resolution. The game builds the size in one
/// register: `MOVZ Xd, #width` then `MOVK Xd, #height, LSL #32`.
fn resolution_writes(template: &[Write], width: u32, height: u32) -> Result<Vec<Write>> {
    ensure!((640..=7680).contains(&width) && (360..=4320).contains(&height), "resolution {width}×{height} is out of range");
    let find = |op: u32| template.iter().find(|w| word(&w.bytes).is_some_and(|v| v & OP_MASK == op));
    let (Some(w), Some(h)) = (find(MOVZ_X), find(MOVK_X_LSL32)) else {
        bail!("the resolution patch on GameBanana changed shape; the app needs an update");
    };
    let rd = word(&w.bytes).unwrap() & 0x1F;
    Ok(vec![
        Write { offset: w.offset, bytes: encode(MOVZ_X, width, rd), comment: format!("width {width}") },
        Write { offset: h.offset, bytes: encode(MOVK_X_LSL32, height, rd), comment: format!("height {height}") },
    ])
}

/// A generated patch set: (build id, label, writes).
pub type Generated = Vec<(String, String, Vec<Write>)>;

/// Build the patches for the current settings, downloading sources as needed.
/// `console`: the output is a real Switch, where the 60 FPS patch can't run (its added code
/// sits in read-only data, which the console won't execute), so it's left out.
pub fn generate(s: &PerfSettings, console: bool, log: &mut dyn FnMut(String)) -> Result<Generated> {
    let mut out: Generated = Vec::new();
    if !s.enabled {
        return Ok(out);
    }
    let mut push = |label: &str, files: Vec<Pchtxt>| {
        for p in files {
            for (build, writes) in p.by_build {
                out.push((build, label.to_string(), writes));
            }
        }
    };

    if let Some((w, h)) = s.resolution {
        let template = load_source(Source::ResTemplate, log)?;
        let mut resized = Pchtxt::default();
        for p in template {
            for (build, writes) in p.by_build {
                resized.by_build.insert(build, resolution_writes(&writes, w, h)?);
            }
        }
        push(&format!("Resolution {w}×{h}"), vec![resized]);
    }
    if s.wide_hud {
        // Only the HUD line: the size comes from the resolution setting.
        let mut hud = load_source(Source::WideHud, log)?;
        for p in &mut hud {
            for writes in p.by_build.values_mut() {
                writes.retain(|w| word(&w.bytes).is_none_or(|v| v & OP_MASK != MOVZ_X && v & OP_MASK != MOVK_X_LSL32));
            }
        }
        push("21:9 HUD fix", hud);
    }
    // Graphics: pick individual lines out of Fl4sh's two graphics files.
    let wanted: Vec<(&str, Vec<u32>)> = [
        (s.fxaa_off, "FXAA off", FXAA_LINES.to_vec()),
        (s.sharper_textures, "Sharper textures (LOD bias)", LOD_LINES.to_vec()),
        (s.no_depth_of_field, "Depth of field off", vec![DOF_LINE]),
        (s.no_bloom, "Bloom off", vec![BLOOM_LINE]),
        (s.no_motion_blur, "Motion blur off", vec![MOTION_BLUR_LINE]),
    ]
    .into_iter()
    .filter(|(on, _, _)| *on)
    .map(|(_, label, lines)| (label, lines))
    .collect();
    if !wanted.is_empty() {
        let sharper = load_source(Source::Sharper, log)?;
        for (label, lines) in wanted {
            push(label, vec![pick_lines(&sharper, &lines, label)?]);
        }
    }
    if s.far_draw {
        // Everything in "Improved quality" except the lines the toggles above cover.
        let shared: Vec<u32> = FXAA_LINES.iter().chain(&LOD_LINES).copied().collect();
        let mut improved = load_source(Source::Improved, log)?;
        for p in &mut improved {
            for writes in p.by_build.values_mut() {
                writes.retain(|w| !shared.contains(&w.offset.saturating_sub(NSO_HEADER)));
            }
        }
        push("Longer draw distance and better shadows", improved);
    }
    if s.fps60 && console {
        log("60 FPS left out: it only works on emulators (it crashes a real Switch)".into());
    }
    if s.fps60 && !console {
        let mut fps = load_source(Source::Fps, log)?;
        if !s.dynamic_fps {
            for p in &mut fps {
                p.by_build.retain(|build, _| !build.starts_with(SDK_BUILD));
            }
        }
        push(if s.dynamic_fps { "60 FPS gameplay, 30 FPS cutscenes, dynamic frame pacing" } else { "60 FPS gameplay, 30 FPS cutscenes" }, fps);
    }
    Ok(out)
}

/// The given lines (pchtxt offsets) out of a source's patches; errors if the file changed.
fn pick_lines(files: &[Pchtxt], lines: &[u32], label: &str) -> Result<Pchtxt> {
    let mut out = Pchtxt::default();
    for p in files {
        for (build, writes) in &p.by_build {
            let picked: Vec<Write> = writes.iter().filter(|w| lines.contains(&w.offset.saturating_sub(NSO_HEADER))).cloned().collect();
            if !picked.is_empty() {
                out.by_build.entry(build.clone()).or_default().extend(picked);
            }
        }
    }
    let found: usize = out.by_build.values().map(Vec::len).sum();
    ensure!(found == lines.len(), "\"{label}\": Fl4sh's graphics patch changed on GameBanana; the app needs an update");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn re_encodes_resolution() {
        let t = Pchtxt::parse("@nsobid-AA\n@flag offset_shift 0x100\n@enabled\n008d94d0 08F080D2\n008d94d4 0887C0F2\n@stop\n").unwrap();
        let tmpl = &t.by_build["AA"];
        // Same size gives Fl4sh's exact bytes back.
        let same = resolution_writes(tmpl, 1920, 1080).unwrap();
        assert_eq!(same[0].bytes, tmpl[0].bytes);
        assert_eq!(same[1].bytes, tmpl[1].bytes);
        // His 21:9 patch uses 2580×1080: 884281D2.
        assert_eq!(resolution_writes(tmpl, 2580, 1080).unwrap()[0].bytes, vec![0x88, 0x42, 0x81, 0xD2]);
        assert!(resolution_writes(tmpl, 100, 100).is_err());
    }

    #[test]
    fn a_damaged_download_is_deleted() {
        let zip = std::env::temp_dir().join(format!("acmm-perf-{}.zip", std::process::id()));
        std::fs::write(&zip, b"not a zip").unwrap();
        assert!(read_patches(&zip, Source::ResTemplate).is_err());
        assert!(!zip.exists());
    }

    #[test]
    fn migrates_old_quality_choice() {
        let mut s: PerfSettings = serde_json::from_str(r#"{"enabled":true,"quality":"sharper"}"#).unwrap();
        s.migrate();
        assert!(s.fxaa_off && s.sharper_textures && s.no_depth_of_field && s.no_bloom && s.no_motion_blur && !s.far_draw);
        assert!(s.quality.is_none());
        assert!(!serde_json::to_string(&s).unwrap().contains("quality"));
    }

    /// Downloads from GameBanana: `cargo test -p acmm-core -- --ignored`.
    #[test]
    #[ignore]
    fn live_generate_everything() {
        let s = PerfSettings {
            enabled: true,
            resolution: Some((2560, 1440)),
            wide_hud: true,
            no_depth_of_field: true,
            no_bloom: true,
            no_motion_blur: true,
            far_draw: true,
            ..Default::default()
        };
        let g = generate(&s, false, &mut |m| eprintln!("{m}")).unwrap();
        assert!(!generate(&s, true, &mut |_| {}).unwrap().iter().any(|(_, l, _)| l.starts_with("60 FPS")), "no 60 FPS on console");
        let labels: Vec<&str> = g.iter().map(|(_, l, _)| l.as_str()).collect();
        assert!(labels.iter().any(|l| l.starts_with("Resolution 2560")), "{labels:?}");
        assert!(labels.iter().any(|l| l.starts_with("60 FPS")));
        for l in ["FXAA off", "Sharper textures", "Depth of field off", "Bloom off", "Motion blur off", "Longer draw distance"] {
            assert!(labels.iter().any(|x| x.starts_with(l)), "{l} missing from {labels:?}");
        }
        // The SDK patch is part of 60 FPS when dynamic pacing is on.
        assert!(g.iter().any(|(b, _, _)| b.starts_with(SDK_BUILD)));
        assert!(labels.iter().any(|l| l.starts_with("21:9")));
    }
}
