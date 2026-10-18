//! "Add ACMM to the app menu": a menu entry for copies that weren't installed by a package
//! (the AppImage, the portable exe, a local build). The Windows installer and the .deb add
//! their own.

use anyhow::{Context, Result};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Serialize)]
pub struct LauncherStatus {
    /// This platform can have one added from the app.
    pub supported: bool,
    /// ACMM's own entry exists.
    pub installed: bool,
    /// It starts this copy of ACMM (not one that moved or another copy).
    pub current: bool,
    /// An installer added ACMM to the menu already.
    pub system: bool,
    pub path: Option<PathBuf>,
}

/// The program the entry should start: the AppImage file itself rather than its mount.
fn this_program() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("APPIMAGE") {
        return Ok(PathBuf::from(p));
    }
    std::env::current_exe().context("finding the ACMM program")
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;

    /// The white logo from the README, which suits dark launchers and bars.
    const ICONS: [(&str, &[u8]); 2] = [("256x256", include_bytes!("../icons/menu-256.png")), ("512x512", include_bytes!("../icons/menu-512.png"))];

    /// Named after the window class so docks and task bars match the window to it.
    fn entry_path() -> Option<PathBuf> {
        dirs::data_dir().map(|d| d.join("applications/acmm.desktop"))
    }

    fn system_entry() -> bool {
        ["/usr/share/applications/ACMM.desktop", "/usr/local/share/applications/ACMM.desktop"].iter().any(|p| std::path::Path::new(p).is_file())
    }

    fn quote(p: &std::path::Path) -> String {
        format!("\"{}\"", p.display().to_string().replace('\\', "\\\\").replace('"', "\\\"").replace('`', "\\`").replace('$', "\\$"))
    }

    /// The program in an entry's `Exec=` line, undoing [`quote`].
    fn exec_of(entry: &str) -> Option<PathBuf> {
        let line = entry.lines().find_map(|l| l.strip_prefix("Exec="))?;
        let Some(quoted) = line.strip_prefix('"') else { return line.split(' ').next().map(PathBuf::from) };
        let mut out = String::new();
        let mut chars = quoted.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => out.extend(chars.next()),
                '"' => break,
                c => out.push(c),
            }
        }
        Some(PathBuf::from(out))
    }

    #[test]
    fn exec_round_trip() {
        let p = std::path::Path::new("/home/x/My \"Apps\"/ACMM $1 `x`.AppImage");
        assert_eq!(exec_of(&format!("[Desktop Entry]\nExec={}\n", quote(p))).as_deref(), Some(p));
        assert_eq!(exec_of("Exec=/usr/bin/acmm %U").as_deref(), Some(std::path::Path::new("/usr/bin/acmm")));
    }

    pub fn status() -> LauncherStatus {
        let path = entry_path();
        let entry = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok());
        let current = entry.as_deref().and_then(exec_of).zip(this_program().ok()).is_some_and(|(a, b)| a == b);
        LauncherStatus { supported: true, installed: entry.is_some(), current, system: system_entry(), path }
    }

    pub fn install() -> Result<PathBuf> {
        let path = entry_path().context("no applications folder on this system")?;
        let data = path.parent().and_then(|p| p.parent()).context("no applications folder on this system")?.to_path_buf();
        for (size, png) in ICONS {
            let dir = data.join("icons/hicolor").join(size).join("apps");
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join("acmm.png"), png)?;
        }
        std::fs::create_dir_all(path.parent().unwrap_or(&data))?;
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=ACMM\nGenericName=Mod manager\nComment=Age of Calamity Mod Manager\nExec={}\nIcon=acmm\nTerminal=false\nCategories=Game;\nKeywords=mods;age of calamity;hyrule warriors;zelda;\nStartupWMClass=acmm\n",
            quote(&this_program()?)
        );
        std::fs::write(&path, entry)?;
        Ok(path)
    }

    pub fn remove() -> Result<()> {
        if let Some(path) = entry_path() {
            if path.exists() {
                std::fs::remove_file(&path)?;
            }
            if let Some(data) = path.parent().and_then(|p| p.parent()) {
                for (size, _) in ICONS {
                    let _ = std::fs::remove_file(data.join("icons/hicolor").join(size).join("apps/acmm.png"));
                }
            }
        }
        Ok(())
    }

    /// The entry starts a program that's gone (the AppImage was moved or replaced by a
    /// newer one): point it at this copy instead.
    pub fn refresh() {
        let Some(entry) = entry_path().and_then(|p| std::fs::read_to_string(p).ok()) else { return };
        if exec_of(&entry).is_some_and(|old| !old.exists()) {
            let _ = install();
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;

    fn entry_path() -> Option<PathBuf> {
        dirs::data_dir().map(|d| d.join(r"Microsoft\Windows\Start Menu\Programs\ACMM.lnk"))
    }

    pub fn status() -> LauncherStatus {
        let path = entry_path();
        let installed = path.as_ref().is_some_and(|p| p.is_file());
        // The installer's shortcut has the same name; reading a shortcut's target isn't worth it.
        LauncherStatus { supported: true, installed, current: installed, system: false, path }
    }

    pub fn install() -> Result<PathBuf> {
        let path = entry_path().context("no Start menu folder")?;
        let exe = this_program()?;
        let ps = |s: &std::path::Path| s.display().to_string().replace('\'', "''");
        let script = format!(
            "$s = (New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $s.TargetPath = '{}'; $s.WorkingDirectory = '{}'; $s.Description = 'Age of Calamity Mod Manager'; $s.Save()",
            ps(&path),
            ps(&exe),
            ps(exe.parent().unwrap_or(&exe))
        );
        let out = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script]).output().context("running PowerShell")?;
        anyhow::ensure!(out.status.success() && path.is_file(), "couldn't create the shortcut: {}", String::from_utf8_lossy(&out.stderr).trim());
        Ok(path)
    }

    pub fn remove() -> Result<()> {
        if let Some(p) = entry_path().filter(|p| p.exists()) {
            std::fs::remove_file(p)?;
        }
        Ok(())
    }

    pub fn refresh() {}
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    use super::*;

    pub fn status() -> LauncherStatus {
        LauncherStatus { supported: false, installed: false, current: false, system: false, path: None }
    }
    pub fn install() -> Result<PathBuf> {
        anyhow::bail!("not supported on this system")
    }
    pub fn remove() -> Result<()> {
        Ok(())
    }
    pub fn refresh() {}
}

pub use imp::{install, refresh, remove, status};
