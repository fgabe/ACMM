//! Is there a newer ACMM? Only looks; getting it is up to the user.

use anyhow::{Context, Result};
use serde::Deserialize;

const API: &str = "https://api.github.com/repos/fgabe/ACMM/releases?per_page=30";
const PAGE: &str = "https://github.com/fgabe/ACMM/releases/tag/";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
}

/// A newer release: its version and its page.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct NewVersion {
    pub version: String,
    pub url: String,
}

pub fn check(current: &str) -> Result<Option<NewVersion>> {
    let text = super::gamebanana::agent().get(API).call().context("couldn't reach GitHub")?.body_mut().read_to_string()?;
    Ok(newest(&serde_json::from_str::<Vec<Release>>(&text)?, current))
}

/// `v1.2.3` or `v1.2.3-alpha` as something to compare; a finished version beats its alpha.
fn parse(tag: &str) -> Option<([u32; 3], bool)> {
    let v = tag.strip_prefix('v').unwrap_or(tag);
    let (numbers, pre) = v.split_once('-').map_or((v, None), |(n, p)| (n, Some(p)));
    // It becomes part of a link.
    if pre.is_some_and(|p| !p.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')) {
        return None;
    }
    let n = numbers.split('.').map(|p| p.parse().ok()).collect::<Option<Vec<u32>>>()?;
    Some((n.try_into().ok()?, pre.is_none()))
}

fn newest(releases: &[Release], current: &str) -> Option<NewVersion> {
    let mine = parse(current)?;
    let (_, tag) = releases
        .iter()
        .filter(|r| !r.draft)
        .filter_map(|r| Some((parse(&r.tag_name)?, &r.tag_name)))
        // Someone on a finished version isn't sent to an alpha.
        .filter(|(v, _)| *v > mine && (v.1 || !mine.1))
        .max()?;
    Some(NewVersion { version: tag.trim_start_matches('v').to_string(), url: format!("{PAGE}{tag}") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_newest_release_that_suits() {
        let list = |tags: &[&str]| tags.iter().map(|t| Release { tag_name: t.to_string(), draft: false }).collect::<Vec<_>>();
        let found = |tags: &[&str], current: &str| newest(&list(tags), current).map(|n| n.version);
        assert_eq!(found(&["v0.2.5-alpha", "v0.2.4-alpha"], "0.2.5-alpha"), None);
        assert_eq!(found(&["v0.2.9-alpha", "v0.2.10-alpha"], "0.2.5-alpha").as_deref(), Some("0.2.10-alpha"));
        assert_eq!(found(&["v0.2.5"], "0.2.5-alpha").as_deref(), Some("0.2.5"));
        assert_eq!(found(&["v1.1.0-beta", "v1.0.0"], "1.0.0"), None);
        assert_eq!(found(&["v1.1.0-beta", "v1.0.1"], "1.0.0").as_deref(), Some("1.0.1"));
        assert_eq!(found(&["nightly", "v2", "v9.9.9-a/../../x"], "1.0.0-alpha"), None);
        assert_eq!(newest(&[Release { tag_name: "v3.0.0".into(), draft: true }], "1.0.0"), None);
        assert_eq!(newest(&list(&["v1.0.0"]), "0.9.0").unwrap().url, "https://github.com/fgabe/ACMM/releases/tag/v1.0.0");
    }
}
