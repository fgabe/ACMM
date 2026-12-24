//! Package an installed mod as a clean zip to share or upload.
//!
//! Layout: `Name/romfs/…` (or `Name/<Option>/romfs/…` per variant) with assets as raw
//! `0x<ktid>.file`, plus `acmm.json` (read back by ACMM's installer), the preview image and
//! a README. Optionally a second "ready to play" zip: the mod merged on its own, for
//! people who drop it straight into their emulator.

use anyhow::{Context, Result};
use std::io::Write;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::mods::{scan_mod, InstalledMod, ModContents};
use super::rdb::unwrap_idrk;

#[derive(Debug, serde::Serialize)]
pub struct PackageReport {
    pub zip: PathBuf,
    pub standalone: Option<PathBuf>,
    pub files: usize,
    pub bytes: u64,
}

/// A name that is safe as a file or folder name on Windows and Linux.
pub fn safe_name(s: &str) -> String {
    let cleaned: String = s.chars().map(|c| if r#"/\:*?"<>|"#.contains(c) || c.is_control() { '_' } else { c }).collect();
    let trimmed = cleaned.trim().trim_end_matches('.').to_string();
    if trimmed.is_empty() { "mod".into() } else { trimmed }
}

/// Written beside `dest` and renamed when complete, so a failure can't leave half a zip there.
struct Zip {
    /// None once finished.
    w: Option<ZipWriter<std::fs::File>>,
    files: usize,
    tmp: PathBuf,
    dest: PathBuf,
}

impl Drop for Zip {
    fn drop(&mut self) {
        self.w = None; // Windows can't delete an open file.
        let _ = std::fs::remove_file(&self.tmp); // Already renamed if it was finished.
    }
}

impl Zip {
    fn create(path: &Path) -> Result<Self> {
        let tmp = path.with_added_extension("part");
        let f = std::fs::File::create(&tmp).with_context(|| format!("creating {}", path.display()))?;
        Ok(Self { w: Some(ZipWriter::new(f)), files: 0, tmp, dest: path.to_path_buf() })
    }

    fn add(&mut self, name: &str, data: &[u8]) -> Result<()> {
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let w = self.w.as_mut().context("the zip is already finished")?;
        w.start_file(name, opts)?;
        w.write_all(data)?;
        self.files += 1;
        Ok(())
    }

    fn finish(mut self) -> Result<usize> {
        if let Some(w) = self.w.take() {
            w.finish()?;
        }
        std::fs::rename(&self.tmp, &self.dest).with_context(|| format!("writing {}", self.dest.display()))?;
        Ok(self.files)
    }
}

/// Add one content root (romfs/exefs/cheats) under `prefix/`, with assets normalised.
fn add_contents(zip: &mut Zip, prefix: &str, c: &ModContents) -> Result<()> {
    for (ktid, path) in &c.data {
        let bytes = std::fs::read(path)?;
        let raw = unwrap_idrk(&bytes)?.map(<[u8]>::to_vec).unwrap_or(bytes);
        zip.add(&format!("{prefix}/romfs/asset/data/{}", ktid.external_file_name()), &raw)?;
    }
    for (name, path) in &c.rdbs {
        zip.add(&format!("{prefix}/romfs/asset/{name}"), &std::fs::read(path)?)?;
    }
    for (rel, path) in &c.files {
        zip.add(&format!("{prefix}/{rel}"), &std::fs::read(path)?)?;
    }
    Ok(())
}

fn readme(m: &InstalledMod) -> String {
    let meta = &m.meta;
    let mut s = format!("{}\n{}\n\n", meta.name, "=".repeat(meta.name.chars().count().max(3)));
    for (k, v) in [("Version", &meta.version), ("Author", &meta.author), ("Category", &meta.category), ("Link", &meta.url)] {
        if !v.is_empty() {
            s.push_str(&format!("{k}: {v}\n"));
        }
    }
    if !meta.options.is_empty() {
        s.push_str(&format!("Options: {}\n", meta.options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>().join(", ")));
    }
    if !meta.description.is_empty() {
        s.push_str(&format!("\n{}\n", meta.description));
    }
    s.push_str(
        "\nInstalling\n----------\n\
         With ACMM (Age of Calamity Mod Manager): drop this zip onto the window, or Install… → this zip.\n\
         ACMM merges it with your other mods.\n\n\
         Without ACMM: use the \"ready to play\" zip if there is one, and extract it into your emulator's mod\n\
         folder for Age of Calamity (01002B00111A2000). That version can't be combined with other mods that\n\
         change the same game files.\n",
    );
    s
}

/// Write `<out_dir>/<Name>.zip` (and the ready-to-play zip when `standalone_from` points to
/// a merged output folder for this mod alone).
pub fn package(m: &InstalledMod, out_dir: &Path, standalone_from: Option<&Path>) -> Result<PackageReport> {
    std::fs::create_dir_all(out_dir)?;
    let name = safe_name(&m.meta.name);
    let zip_path = out_dir.join(format!("{name}.zip"));
    let mut zip = Zip::create(&zip_path)?;

    if m.meta.options.is_empty() {
        add_contents(&mut zip, &name, &m.contents)?;
    } else {
        let mut used = std::collections::HashSet::new();
        for opt in &m.meta.options {
            let c = scan_mod(&m.dir.join("options").join(&opt.dir));
            let label = safe_name(&opt.label);
            // Windows sees names that differ only in case as the same.
            let folder = (1..).map(|n| if n == 1 { label.clone() } else { format!("{label} ({n})") }).find(|f| used.insert(f.to_lowercase())).unwrap_or(label.clone());
            add_contents(&mut zip, &format!("{name}/{folder}"), &c)?;
        }
    }

    // Metadata the installer reads back; local details (paths, links to this library) left out.
    let mut meta = m.meta.clone();
    meta.preview = None;
    meta.source = String::new();
    meta.installed_at = 0;
    meta.options.clear();
    meta.active_option = 0;
    meta.gamebanana = None;
    zip.add(&format!("{name}/acmm.json"), &serde_json::to_vec_pretty(&meta)?)?;
    if let Some(p) = m.preview_path() {
        let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        zip.add(&format!("{name}/preview.{ext}"), &std::fs::read(&p)?)?;
    }
    zip.add(&format!("{name}/README.txt"), readme(m).as_bytes())?;
    let mut files = zip.finish()?;

    let standalone = match standalone_from {
        Some(dir) => {
            let path = out_dir.join(format!("{name} (ready to play).zip"));
            let folder = format!("{name} (ready to play)");
            let mut z = Zip::create(&path)?;
            for e in WalkDir::new(dir).into_iter().filter_map(|e| e.ok()).filter(|e| e.file_type().is_file()) {
                let rel = e.path().strip_prefix(dir)?.to_string_lossy().replace('\\', "/");
                if rel == super::merger::MANIFEST_FILE {
                    continue;
                }
                z.add(&format!("{folder}/{rel}"), &std::fs::read(e.path())?)?;
            }
            files += z.finish()?;
            Some(path)
        }
        None => None,
    };

    let bytes = std::fs::metadata(&zip_path)?.len() + standalone.as_ref().and_then(|p| std::fs::metadata(p).ok()).map_or(0, |m| m.len());
    Ok(PackageReport { zip: zip_path, standalone, files, bytes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_then_install_round_trip() {
        use crate::ktid::Ktid;
        use crate::mods::{commit_install, load_library, prepare_install, InstallTarget};
        let tmp = std::env::temp_dir().join(format!("acmm-pkg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        // A mod with two variants, each replacing one asset.
        for (opt, byte) in [("720p", 1u8), ("1080p", 2)] {
            let d = tmp.join("src/Res Mod").join(opt).join("romfs/asset/data");
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("0x00000010.file"), [byte; 8]).unwrap();
        }
        let prep = prepare_install(&tmp.join("src/Res Mod")).unwrap();
        let mut meta = prep.meta.clone();
        meta.name = "Res Mod".into();
        meta.author = "Someone".into();
        meta.category = "Graphics".into();
        let id = commit_install(&prep, &[0, 1], meta, InstallTarget::New, None).unwrap();
        let m = load_library().into_iter().find(|m| m.id == id).unwrap();

        let mut same_names = m.clone();
        same_names.meta.options.iter_mut().for_each(|o| o.label = "Red".into());
        let twins = package(&same_names, &tmp.join("twins"), None).unwrap();
        assert_eq!(prepare_install(&twins.zip).unwrap().candidates.len(), 2, "variants with the same name both make it");

        let report = package(&m, &tmp.join("out"), None).unwrap();
        assert!(report.zip.ends_with("Res Mod.zip"));
        // A second try that fails leaves the first zip whole and nothing else.
        let good = std::fs::read(&report.zip).unwrap();
        let mut broken = m.clone();
        broken.meta.options.clear();
        broken.contents.files.insert("romfs/gone".into(), tmp.join("gone"));
        assert!(package(&broken, &tmp.join("out"), None).is_err());
        assert_eq!(std::fs::read(&report.zip).unwrap(), good);
        assert_eq!(std::fs::read_dir(tmp.join("out")).unwrap().count(), 1);

        let back = prepare_install(&report.zip).unwrap();
        assert_eq!(back.candidates.len(), 2, "each variant is an option");
        assert_eq!((back.meta.name.as_str(), back.meta.author.as_str(), back.meta.category.as_str()), ("Res Mod", "Someone", "Graphics"));
        let id2 = commit_install(&back, &[0, 1], back.meta.clone(), InstallTarget::New, None).unwrap();
        let m2 = load_library().into_iter().find(|m| m.id == id2).unwrap();
        assert_eq!(m2.meta.options.len(), 2);
        let data = std::fs::read(&m2.contents.data[&Ktid(0x10)]).unwrap();
        assert!(data == [1; 8] || data == [2; 8]);
        crate::mods::remove_mod(&m).unwrap();
        crate::mods::remove_mod(&m2).unwrap();
        std::fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn safe_names() {
        assert_eq!(safe_name("Impa: Uchiha / Armor?"), "Impa_ Uchiha _ Armor_");
        assert_eq!(safe_name("  ...  "), "mod");
    }
}
