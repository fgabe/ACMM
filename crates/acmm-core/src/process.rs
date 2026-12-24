//! Starting other programs.

use std::ffi::OsStr;
use std::process::Command;

/// A command that doesn't inherit the AppImage's own library paths. With them, most programs
/// on a newer system crash at start: they load the older libraries ACMM ships for itself.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(program);
    if let Some(appdir) = std::env::var("APPDIR").ok().filter(|d| d.starts_with('/')) {
        for (name, value) in std::env::vars_os() {
            let Some(value) = value.to_str().filter(|v| v.contains(&appdir)) else { continue };
            match without_appdir(value, &appdir) {
                Some(v) => cmd.env(name, v),
                None => cmd.env_remove(name),
            };
        }
        // Forced by the AppImage's start script, whatever the user's theme is.
        cmd.env_remove("GTK_THEME");
    }
    cmd
}

/// Drop the entries of a path list that point into the AppImage; `None` if nothing is left.
fn without_appdir(value: &str, appdir: &str) -> Option<String> {
    let inside = |p: &str| p.strip_prefix(appdir).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    let kept: Vec<&str> = value.split(':').filter(|p| !p.is_empty() && !inside(p)).collect();
    (!kept.is_empty()).then(|| kept.join(":"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_appimage_paths_are_dropped() {
        let dir = "/tmp/.mount_ACMM_1";
        let clean = |v| without_appdir(v, dir);
        assert_eq!(clean("/tmp/.mount_ACMM_1/usr/bin/:/usr/bin:/home/me/bin").as_deref(), Some("/usr/bin:/home/me/bin"));
        assert_eq!(clean("/tmp/.mount_ACMM_1/usr/lib/:/tmp/.mount_ACMM_1/lib:"), None);
        assert_eq!(clean("/tmp/.mount_ACMM_1"), None);
        assert_eq!(clean("/tmp/.mount_ACMM_12/lib").as_deref(), Some("/tmp/.mount_ACMM_12/lib"));
    }
}
