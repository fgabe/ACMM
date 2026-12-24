//! The log file kept between runs, and the cleaning a report gets before it's shared.

use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BYTES: u64 = 1 << 20;

static FILE: Mutex<Option<File>> = Mutex::new(None);

pub fn path() -> PathBuf {
    acmm_core::config::app_dir().join("acmm.log")
}

/// Open the log file and have crashes written to it. A full one becomes `acmm.old.log`.
pub fn start() {
    let path = path();
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&path, path.with_extension("old.log"));
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    *FILE.lock().unwrap_or_else(|p| p.into_inner()) = File::options().create(true).append(true).open(&path).ok();
    append("info", &format!("---- ACMM {} started ----", env!("CARGO_PKG_VERSION")));

    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        append("error", &format!("Crash: {info}"));
        default(info);
    }));
}

pub fn append(level: &str, text: &str) {
    if let Some(f) = FILE.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = f.write_all(format!("{} {level:7} {text}\n", utc(secs)).as_bytes());
    }
}

/// The last `lines` lines, from this run and earlier ones.
pub fn tail(lines: usize) -> String {
    let text = String::from_utf8_lossy(&std::fs::read(path()).unwrap_or_default()).into_owned();
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// `2026-12-24 03:15:00Z`, from days-to-date arithmetic for the Gregorian calendar.
fn utc(secs: u64) -> String {
    let (days, s) = (secs / 86400, secs % 86400);
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("{year}-{month:02}-{:02} {:02}:{:02}:{:02}Z", doy - (153 * mp + 2) / 5 + 1, s / 3600, s / 60 % 60, s % 60)
}

/// Names that identify the person: their account and home folder.
pub fn user_names() -> Vec<String> {
    let home = dirs::home_dir().and_then(|h| h.file_name().map(|n| n.to_string_lossy().into_owned()));
    ["USER", "USERNAME", "LOGNAME"].iter().filter_map(|v| std::env::var(v).ok()).chain(home).filter(|n| !n.is_empty()).collect()
}

/// Take out what shouldn't be posted in public: the person's name, whoever's home folder a
/// path goes through, and anything long enough to be a key.
pub fn clean(text: &str, names: &[String]) -> String {
    const HOMES: [&str; 5] = ["/home/", "/Users/", "\\Users\\", "/run/media/", "/media/"];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let after_word = out.chars().next_back().is_some_and(char::is_alphanumeric);
        if !after_word {
            let hex = rest.bytes().take_while(u8::is_ascii_hexdigit).count();
            if hex >= 32 {
                out.push_str("<removed>");
                rest = &rest[hex..];
                continue;
            }
            if let Some(n) = names.iter().filter_map(|n| starts_with_word(rest, n)).max() {
                out.push_str("<user>");
                rest = &rest[n..];
                continue;
            }
        }
        // `C:\\Users\\` in quoted paths too.
        if HOMES.iter().any(|h| ends_with_ignore_case(&out, h) || ends_with_ignore_case(&out, &h.replace('\\', "\\\\"))) {
            let end = rest.find(['/', '\\', '"', '\n']).unwrap_or(rest.len());
            if end > 0 {
                out.push_str("<user>");
                rest = &rest[end..];
                continue;
            }
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

fn ends_with_ignore_case(text: &str, end: &str) -> bool {
    text.len().checked_sub(end.len()).and_then(|i| text.get(i..)).is_some_and(|t| t.eq_ignore_ascii_case(end))
}

/// How many bytes `word` takes at the start of `text`, if it's there as a whole word.
fn starts_with_word(text: &str, word: &str) -> Option<usize> {
    let mut chars = text.char_indices();
    for w in word.chars() {
        let (_, c) = chars.next()?;
        if !c.to_lowercase().eq(w.to_lowercase()) {
            return None;
        }
    }
    let next = chars.next();
    (!next.is_some_and(|(_, c)| c.is_alphanumeric())).then(|| next.map_or(text.len(), |(i, _)| i))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(utc(0), "1970-01-01 00:00:00Z");
        assert_eq!(utc(951_782_399), "2000-02-28 23:59:59Z");
        assert_eq!(utc(951_782_400), "2000-02-29 00:00:00Z");
        assert_eq!(utc(1_798_078_262), "2026-12-24 02:11:02Z");
    }

    #[test]
    fn reports_leave_out_names_and_keys() {
        let names = ["jo.dupont".to_string(), "José".to_string()];
        for (from, to) in [
            ("/home/jo.dupont/mods", "/home/<user>/mods"),
            (r"C:\Users\Jo.Dupont\AppData", r"C:\Users\<user>\AppData"),
            (r#""C:\\Users\\JODUPO~1\\Temp""#, r#""C:\\Users\\<user>\\Temp""#),
            ("reading /home/other person/x: denied", "reading /home/<user>/x: denied"),
            ("/run/media/JOSÉ/SD", "/run/media/<user>/SD"),
            ("/mnt/josé-games by jo.dupont", "/mnt/<user>-games by <user>"),
            ("Joséphine's mod", "Joséphine's mod"),
            ("header_key = 00112233445566778899AABBCCDDEEFF0", "header_key = <removed>"),
            ("0x0041f7cb.file, build C3CF52BF2B05D731", "0x0041f7cb.file, build C3CF52BF2B05D731"),
            ("/home/", "/home/"),
        ] {
            assert_eq!(clean(from, &names), to);
        }
    }
}
