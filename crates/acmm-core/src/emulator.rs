//! Per-game emulator settings for Age of Calamity: read them to warn about costly or
//! crash-prone combinations, and write a Low / Mid / High profile matched to the PC.
//!
//! Only Eden is written to: its setting numbers come from its own `settings_enums.h`, and
//! other yuzu forks number some of the same settings differently. The game's per-game file
//! (`custom/<title>.ini`) is backed up before the first change and can be restored.

use anyhow::{Context, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};

use super::config::{app_dir, TITLE_ID};
use super::perf::PerfSettings;

/// Height of the frame the game hands the emulator when docked; menus and HUD are drawn
/// at this size whatever the 3D resolution patch says.
const DOCKED_OUTPUT_HEIGHT: u32 = 1080;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Low,
    Mid,
    High,
}

impl Tier {
    /// The Performance panel preset each tier goes with.
    pub fn from_preset(id: &str) -> Option<Self> {
        match id {
            "handheld" => Some(Tier::Low),
            "balanced" => Some(Tier::Mid),
            "high" => Some(Tier::High),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tier::Low => "Low",
            Tier::Mid => "Mid",
            Tier::High => "High",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Hardware {
    pub gpu: Option<String>,
    pub vram_mb: Option<u64>,
    pub ram_mb: u64,
    pub threads: usize,
}

/// What this PC has, as far as can be told without extra tools.
pub fn hardware() -> Hardware {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let ram_mb = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|m| m.lines().find_map(|l| l.strip_prefix("MemTotal:").map(|v| v.trim().trim_end_matches("kB").trim().parse::<u64>().ok())))
        .flatten()
        .map_or(0, |kb| kb / 1024);
    let (gpu, vram_mb) = nvidia_gpu().or_else(amd_gpu).unwrap_or((None, None));
    Hardware { gpu, vram_mb, ram_mb, threads }
}

fn nvidia_gpu() -> Option<(Option<String>, Option<u64>)> {
    let mut cmd = std::process::Command::new("nvidia-smi");
    cmd.args(["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let out = cmd.output().ok().filter(|o| o.status.success())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (name, mem) = text.lines().next()?.rsplit_once(',')?;
    Some((Some(name.trim().to_string()), mem.trim().parse().ok()))
}

/// AMD (and Intel discrete) cards on Linux report their memory in sysfs.
fn amd_gpu() -> Option<(Option<String>, Option<u64>)> {
    let cards = std::fs::read_dir("/sys/class/drm").ok()?;
    cards
        .flatten()
        .filter_map(|c| std::fs::read_to_string(c.path().join("device/mem_info_vram_total")).ok())
        .filter_map(|b| b.trim().parse::<u64>().ok())
        .max()
        .map(|bytes| (None, Some(bytes / (1024 * 1024))))
}

/// The tier this PC can hold at a steady frame rate.
pub fn recommend(hw: &Hardware) -> Tier {
    let vram = hw.vram_mb.unwrap_or(4096);
    if vram >= 7 * 1024 && hw.threads >= 12 {
        Tier::High
    } else if vram >= 4 * 1024 && hw.threads >= 8 {
        Tier::Mid
    } else {
        Tier::Low
    }
}

/// An emulator whose AoC settings ACMM knows how to read (and maybe write).
#[derive(Debug, Clone)]
pub struct Emulator {
    pub name: String,
    pub config_dir: PathBuf,
    /// Its setting numbers are known, so ACMM may write them.
    pub writable: bool,
}

impl Emulator {
    pub fn per_game(&self) -> PathBuf {
        self.config_dir.join("custom").join(format!("{TITLE_ID}.ini"))
    }

    fn global(&self) -> PathBuf {
        self.config_dir.join("qt-config.ini")
    }

    fn backup(&self) -> PathBuf {
        app_dir().join("backups").join(format!("{}-{TITLE_ID}.ini", self.name.to_lowercase()))
    }

    /// Marks a backup of a per-game file that didn't exist (restoring deletes it).
    fn backup_absent(&self) -> PathBuf {
        self.backup().with_extension("absent")
    }

    pub fn has_backup(&self) -> bool {
        self.backup().is_file() || self.backup_absent().is_file()
    }
}

/// The emulator whose mod folder the merged output goes to, if ACMM knows its settings.
pub fn for_output(output: &Path) -> Option<Emulator> {
    let out = output.to_string_lossy().replace('\\', "/").to_lowercase();
    // yuzu forks keep data in …/<emu>/load/<title>/…; their config sits beside it.
    let (fork, data) = ["eden", "citron", "sudachi", "suyu", "torzu", "yuzu"].into_iter().find_map(|f| {
        let marker = format!("/{f}/load/");
        out.find(&marker).map(|i| (f, PathBuf::from(&output.to_string_lossy()[..i + f.len() + 1])))
    })?;
    let config_dir = config_dir_for(fork, &data)?;
    let mut name = fork.to_string();
    name[..1].make_ascii_uppercase();
    Some(Emulator { name, config_dir, writable: fork == "eden" })
}

fn config_dir_for(fork: &str, data: &Path) -> Option<PathBuf> {
    // Windows and portable builds: config/ inside the data folder.
    let inside = data.join("config");
    if inside.join("qt-config.ini").is_file() {
        return Some(inside);
    }
    // Flatpak: ~/.var/app/<id>/data/<emu> → ~/.var/app/<id>/config/<emu>
    if let Some(app) = data.parent().filter(|p| p.ends_with("data")).and_then(|p| p.parent()) {
        let c = app.join("config").join(fork);
        if c.join("qt-config.ini").is_file() {
            return Some(c);
        }
    }
    dirs::config_dir().map(|c| c.join(fork)).filter(|c| c.join("qt-config.ini").is_file())
}

/// One setting in the QSettings ini: `[section]` `key=value`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Setting {
    pub section: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    /// The value as written to the file.
    pub value: String,
    /// The value as the emulator's menus name it.
    pub shown: String,
}

fn setting(section: &'static str, key: &'static str, label: &'static str, value: impl ToString, shown: impl ToString) -> Setting {
    Setting { section, key, label, value: value.to_string(), shown: shown.to_string() }
}

// Eden's numbering, from src/common/settings_enums.h.
const RES: [&str; 13] = ["0.25x", "0.5x", "0.75x", "1x", "1.25x", "1.5x", "2x", "3x", "4x", "5x", "6x", "7x", "8x"];
const FILTERS: [&str; 15] = ["Nearest Neighbor", "Bilinear", "Bicubic", "Gaussian", "Lanczos", "ScaleForce", "FSR", "Area", "Zero-Tangent", "B-Spline", "Mitchell", "Spline-1", "MMPX", "SGSR", "SGSR Edge"];
const CPU_ACCURACY: [&str; 5] = ["Auto", "Accurate", "Unsafe", "Paranoid", "Debugging"];
const GPU_ACCURACY: [&str; 2] = ["Low", "High"];
const MEMORY: [&str; 5] = ["4 GB", "6 GB", "8 GB", "10 GB", "12 GB"];
const PACING: [&str; 5] = ["Auto", "30 FPS", "60 FPS", "90 FPS", "120 FPS"];
const RES_1X: usize = 3;
const RES_1_5X: usize = 5;
const RES_2X: usize = 6;
const FILTER_NEAREST: usize = 0;
const FILTER_FSR: usize = 6;
const FILTER_AREA: usize = 7;
const MEMORY_8GB: usize = 2;

/// Eden's settings for a tier. `screen_height` picks the scale: the game draws menus at
/// 1080p, so on a bigger screen Eden scales the whole frame up (sharp menus) rather than the
/// resolution patch raising only the 3D.
pub fn eden_profile(tier: Tier, perf: &PerfSettings, hw: &Hardware, screen_height: Option<u32>) -> Vec<Setting> {
    let screen = screen_height.unwrap_or(DOCKED_OUTPUT_HEIGHT);
    // A patch already above 1080p raises the 3D itself; scaling on top would multiply.
    let patched_high = perf.resolution.is_some_and(|(_, h)| h > DOCKED_OUTPUT_HEIGHT);
    let scale = match tier {
        _ if patched_high => RES_1X,
        Tier::High if screen >= 2 * DOCKED_OUTPUT_HEIGHT => RES_2X,
        Tier::High if screen > DOCKED_OUTPUT_HEIGHT => RES_1_5X,
        _ => RES_1X,
    };
    // Rendering above the screen size is then scaled down (Area keeps it clean); below it, up (FSR).
    let rendered = DOCKED_OUTPUT_HEIGHT as f32 * [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0][scale.min(6)];
    let filter = if rendered >= screen as f32 { FILTER_AREA } else { FILTER_FSR };
    let gpu = if tier == Tier::High { 1 } else { 0 };
    let memory = if hw.ram_mb >= 15 * 1024 { MEMORY_8GB } else { 1 };
    let pacing = if perf.fps60 { 2 } else { 1 };
    vec![
        setting("Renderer", "resolution_setup", "Resolution", scale, RES[scale]),
        setting("Renderer", "scaling_filter", "Window scaling filter", filter, FILTERS[filter]),
        setting("Cpu", "cpu_accuracy", "CPU accuracy", 0, CPU_ACCURACY[0]),
        setting("Renderer", "gpu_accuracy", "GPU accuracy", gpu, GPU_ACCURACY[gpu]),
        setting("Core", "memory_layout_mode", "Memory layout", memory, MEMORY[memory]),
        setting("Renderer", "frame_pacing_mode", "Frame pacing", pacing, PACING[pacing]),
        setting("Renderer", "use_asynchronous_shaders", "Asynchronous shaders", "true", "On"),
        setting("Renderer", "use_disk_shader_cache", "Disk shader cache", "true", "On"),
    ]
}

/// The game resolution patch that goes with a tier: 1080p matches the frame the game
/// outputs; Low leaves the game's own (dynamic) resolution.
pub fn patch_resolution(tier: Tier) -> Option<(u32, u32)> {
    match tier {
        Tier::Low => None,
        Tier::Mid | Tier::High => Some((1920, 1080)),
    }
}

// ---------- reading and writing the ini ----------

fn read_ini(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// `key`'s value in `[section]`, if set.
fn ini_get(text: &str, section: &str, key: &str) -> Option<String> {
    let mut current = "";
    for line in text.lines() {
        let l = line.trim();
        if let Some(s) = l.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            current = s;
        } else if current == section
            && let Some(v) = l.strip_prefix(key).and_then(|r| r.strip_prefix('='))
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

/// The value the emulator uses for AoC: the per-game one when it overrides, else the global.
pub fn effective(emu: &Emulator, section: &str, key: &str) -> Option<String> {
    let game = read_ini(&emu.per_game());
    if ini_get(&game, section, &format!("{key}\\use_global")).as_deref() == Some("false") {
        return ini_get(&game, section, key);
    }
    ini_get(&read_ini(&emu.global()), section, key)
}

/// Set each setting as a per-game override, keeping every other line as it was.
fn with_overrides(text: &str, settings: &[Setting]) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    // (section name, lines) in file order; lines before any section go under "".
    let mut sections: Vec<(String, Vec<String>)> = vec![(String::new(), Vec::new())];
    for line in text.lines() {
        match line.trim().strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            Some(name) => sections.push((name.to_string(), Vec::new())),
            None => sections.last_mut().expect("there's always a section").1.push(line.to_string()),
        }
    }
    for s in settings {
        let idx = match sections.iter().position(|(n, _)| n == s.section) {
            Some(i) => i,
            None => {
                sections.push((s.section.to_string(), Vec::new()));
                sections.len() - 1
            }
        };
        let lines = &mut sections[idx].1;
        let ours = |l: &String| {
            let l = l.trim();
            l.starts_with(&format!("{}\\use_global=", s.key)) || l.starts_with(&format!("{}\\default=", s.key)) || l.starts_with(&format!("{}=", s.key))
        };
        let at = lines.iter().position(ours).unwrap_or_else(|| {
            // Before the blank line that ends the section, if there is one.
            let mut end = lines.len();
            while end > 0 && lines[end - 1].trim().is_empty() {
                end -= 1;
            }
            end
        });
        lines.retain(|l| !ours(l));
        let at = at.min(lines.len());
        let new = [format!("{}\\use_global=false", s.key), format!("{}\\default=false", s.key), format!("{}={}", s.key, s.value)];
        lines.splice(at..at, new);
    }
    let mut out = String::new();
    for (name, lines) in sections {
        if !name.is_empty() {
            out.push_str(&format!("[{name}]{newline}"));
        }
        for l in lines {
            out.push_str(&l);
            out.push_str(newline);
        }
    }
    out
}

/// Write `settings` into the game's per-game file, backing the file up the first time.
pub fn write(emu: &Emulator, settings: &[Setting]) -> Result<()> {
    anyhow::ensure!(emu.writable, "ACMM can't change {}'s settings yet", emu.name);
    let path = emu.per_game();
    // Settings that can't be read must not be replaced by only ours.
    let old = match std::fs::read_to_string(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e).with_context(|| format!("reading {}", path.display())),
        text => text.unwrap_or_default(),
    };
    if !emu.has_backup() {
        std::fs::create_dir_all(emu.backup().parent().context("no backup folder")?)?;
        if path.is_file() {
            std::fs::copy(&path, emu.backup()).context("backing up the emulator's settings")?;
        } else {
            std::fs::write(emu.backup_absent(), b"")?;
        }
    }
    let text = with_overrides(&old, settings);
    std::fs::create_dir_all(path.parent().context("no config folder")?)?;
    let tmp = path.with_extension("ini.acmm-tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path).with_context(|| format!("writing {}", path.display()))
}

/// Put the per-game file back as it was before ACMM first changed it.
pub fn restore(emu: &Emulator) -> Result<()> {
    let path = emu.per_game();
    if emu.backup().is_file() {
        std::fs::copy(emu.backup(), &path).context("restoring the emulator's settings")?;
        std::fs::remove_file(emu.backup())?;
    } else if emu.backup_absent().is_file() {
        if path.is_file() {
            std::fs::remove_file(&path)?;
        }
        std::fs::remove_file(emu.backup_absent())?;
    } else {
        anyhow::bail!("there's no backup of {}'s settings to restore", emu.name);
    }
    Ok(())
}

/// Settings that differ from what the emulator uses now: (setting, current value shown).
pub fn changes(emu: &Emulator, wanted: &[Setting]) -> Vec<(Setting, Option<String>)> {
    wanted
        .iter()
        .filter_map(|s| {
            let now = effective(emu, s.section, s.key);
            (now.as_deref() != Some(s.value.as_str())).then(|| (s.clone(), now.map(|v| show(s.key, &v))))
        })
        .collect()
}

/// An ini value as the emulator's menus name it.
fn show(key: &str, value: &str) -> String {
    let table: &[&str] = match key {
        "resolution_setup" => &RES,
        "scaling_filter" => &FILTERS,
        "cpu_accuracy" => &CPU_ACCURACY,
        "gpu_accuracy" => &GPU_ACCURACY,
        "memory_layout_mode" => &MEMORY,
        "frame_pacing_mode" => &PACING,
        _ => return if value == "true" { "On".into() } else if value == "false" { "Off".into() } else { value.into() },
    };
    value.parse::<usize>().ok().and_then(|i| table.get(i)).map_or_else(|| value.to_string(), |s| s.to_string())
}

/// Settings that cost a lot or are known to cause trouble with these patches.
pub fn warnings(emu: &Emulator, perf: &PerfSettings, screen_height: Option<u32>) -> Vec<String> {
    let mut out = Vec::new();
    if !emu.writable {
        return out; // Can't name values reliably for this fork.
    }
    let num = |section: &str, key: &str| effective(emu, section, key).and_then(|v| v.parse::<usize>().ok());
    let patch_h = perf.enabled.then_some(perf.resolution).flatten().map(|(_, h)| h);
    let scale = num("Renderer", "resolution_setup").unwrap_or(RES_1X);
    if let Some(h) = patch_h
        && h > DOCKED_OUTPUT_HEIGHT
        && scale > RES_1X
    {
        let (w, _) = perf.resolution.unwrap_or_default();
        let f = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0][scale.min(8)];
        out.push(format!(
            "{} scales the game {} on top of the {w}×{h} patch: the 3D renders at about {}×{}. That's heavy on the GPU and its memory, a common cause of crashes and dropped frames. Use 1x, or the 1080p patch with {} scaling.",
            emu.name,
            RES[scale],
            (w as f32 * f) as u32,
            (h as f32 * f) as u32,
            emu.name
        ));
    }
    if let Some(c) = num("Cpu", "cpu_accuracy").filter(|&c| c == 1 || c >= 3) {
        out.push(format!("CPU accuracy is {}: much slower than Auto, and it makes 60 FPS hard to hold.", CPU_ACCURACY[c]));
    }
    if num("Renderer", "scaling_filter") == Some(FILTER_NEAREST) && screen_height.is_some_and(|s| s != DOCKED_OUTPUT_HEIGHT) {
        out.push("The window scaling filter is Nearest Neighbor: the game's 1080p frame is stretched by copying pixels, so menus and edges look jagged. FSR or Area look clean.".into());
    }
    let big = patch_h.is_some_and(|h| h > DOCKED_OUTPUT_HEIGHT) || (perf.enabled && perf.far_draw) || scale > RES_1X;
    if big && num("Core", "memory_layout_mode").is_some_and(|m| m < MEMORY_8GB) {
        out.push("Memory layout is under 8 GB: at high resolution the blood moon cutscene in \"All Hyrule, United\" can crash.".into());
    }
    if perf.enabled && perf.fps60 && num("Renderer", "frame_pacing_mode") == Some(1) {
        out.push("Frame pacing is set to 30 FPS, which holds the 60 FPS patch back.".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "[Renderer]\nresolution_setup\\use_global=true\nresolution_setup\\default=true\nresolution_setup=3\nuse_vsync\\use_global=true\n\n[Cpu]\ncpu_accuracy\\use_global=true\n";

    #[test]
    fn overrides_replace_in_place_and_keep_the_rest() {
        let s = vec![setting("Renderer", "resolution_setup", "Resolution", 5, "1.5x"), setting("Core", "memory_layout_mode", "Memory", 2, "8 GB")];
        let out = with_overrides(SAMPLE, &s);
        assert!(out.contains("[Renderer]\nresolution_setup\\use_global=false\nresolution_setup\\default=false\nresolution_setup=5\nuse_vsync\\use_global=true\n"), "{out}");
        assert!(out.contains("[Cpu]\ncpu_accuracy\\use_global=true\n"));
        assert!(out.contains("[Core]\nmemory_layout_mode\\use_global=false\nmemory_layout_mode\\default=false\nmemory_layout_mode=2\n"));
        assert_eq!(ini_get(&out, "Renderer", "resolution_setup").as_deref(), Some("5"));
        // Applying again changes nothing.
        assert_eq!(with_overrides(&out, &s), out);
    }

    #[test]
    fn high_scales_to_the_screen() {
        let hw = Hardware { gpu: None, vram_mb: Some(8192), ram_mb: 31 * 1024, threads: 12 };
        assert_eq!(recommend(&hw), Tier::High);
        let p = eden_profile(Tier::High, &PerfSettings::default(), &hw, Some(1440));
        let get = |k: &str| p.iter().find(|s| s.key == k).unwrap().shown.clone();
        assert_eq!((get("resolution_setup").as_str(), get("scaling_filter").as_str()), ("1.5x", "Area"));
        let old_high = PerfSettings { resolution: Some((2560, 1440)), ..Default::default() };
        let p2 = eden_profile(Tier::High, &old_high, &hw, Some(1440));
        assert_eq!(p2.iter().find(|s| s.key == "resolution_setup").unwrap().shown, "1x", "no scaling on top of a 1440p patch");
        let m = eden_profile(Tier::Mid, &PerfSettings::default(), &hw, Some(1440));
        assert_eq!(m.iter().find(|s| s.key == "scaling_filter").unwrap().shown, "FSR");
    }

    #[test]
    fn settings_that_cannot_be_read_are_left_alone() {
        let dir = std::env::temp_dir().join(format!("acmm-emu-bad-{}", std::process::id()));
        let emu = Emulator { name: format!("Test{}", std::process::id()), config_dir: dir.clone(), writable: true };
        let path = emu.per_game();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"[Core]\nname=\xe9\n").unwrap();
        assert!(write(&emu, &[]).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"[Core]\nname=\xe9\n");
        assert!(!emu.has_backup());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn finds_eden_from_its_load_folder() {
        let home = std::env::temp_dir().join(format!("acmm-emu-cfg-{}", std::process::id()));
        let data = home.join("eden");
        std::fs::create_dir_all(data.join("config")).unwrap();
        std::fs::write(data.join("config/qt-config.ini"), "[Renderer]\nresolution_setup=6\n").unwrap();
        let emu = for_output(&data.join("load").join(TITLE_ID).join("ACMM")).unwrap();
        assert_eq!((emu.name.as_str(), emu.writable), ("Eden", true));
        assert_eq!(effective(&emu, "Renderer", "resolution_setup").as_deref(), Some("6"));
        std::fs::remove_dir_all(home).unwrap();
    }
}
