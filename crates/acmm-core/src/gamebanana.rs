//! GameBanana API client (public `apiv11`, no login needed).

use anyhow::{bail, Context, Result};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

/// Hyrule Warriors: Age of Calamity on GameBanana.
pub const GAME_ID: u64 = 8483;
const API: &str = "https://gamebanana.com/apiv11";

pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_body(Some(Duration::from_secs(120)))
        .user_agent(concat!("acmm/", env!("CARGO_PKG_VERSION"), " (+https://github.com/fgabe/acmm)"))
        .build()
        .into()
}

fn get_json<T: serde::de::DeserializeOwned>(url: &str) -> Result<T> {
    let text = agent()
        .get(url)
        .call()
        .with_context(|| format!("couldn't reach GameBanana ({url})"))?
        .body_mut()
        .read_to_string()
        .context("reading GameBanana's reply")?;
    serde_json::from_str(&text).with_context(|| format!("unexpected reply from GameBanana: {}", text.chars().take(200).collect::<String>()))
}

// ---------- raw API shapes ----------

#[derive(Deserialize)]
struct RawIndex {
    #[serde(rename = "_aMetadata")]
    metadata: RawMeta,
    #[serde(rename = "_aRecords", default)]
    records: Vec<RawMod>,
}

#[derive(Deserialize)]
struct RawMeta {
    #[serde(rename = "_bIsComplete", default)]
    complete: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawMod {
    #[serde(rename = "_idRow")]
    id: u64,
    #[serde(rename = "_sName")]
    name: String,
    #[serde(rename = "_sProfileUrl")]
    url: String,
    #[serde(rename = "_tsDateAdded")]
    added: i64,
    #[serde(rename = "_tsDateModified")]
    modified: i64,
    #[serde(rename = "_tsDateUpdated")]
    updated: i64,
    #[serde(rename = "_sVersion")]
    version: String,
    #[serde(rename = "_nLikeCount")]
    likes: u64,
    #[serde(rename = "_nViewCount")]
    views: u64,
    #[serde(rename = "_nDownloadCount")]
    downloads: u64,
    #[serde(rename = "_bIsObsolete")]
    obsolete: bool,
    #[serde(rename = "_aSubmitter")]
    submitter: RawUser,
    #[serde(rename = "_aPreviewMedia")]
    media: RawMedia,
    #[serde(rename = "_sText")]
    text: String,
    #[serde(rename = "_aFiles")]
    files: Vec<RawFile>,
    #[serde(rename = "_aCategory")]
    category: RawCategory,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawUser {
    #[serde(rename = "_sName")]
    name: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawCategory {
    #[serde(rename = "_sName")]
    name: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawMedia {
    #[serde(rename = "_aImages")]
    images: Vec<RawImage>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawImage {
    #[serde(rename = "_sBaseUrl")]
    base: String,
    #[serde(rename = "_sFile")]
    file: String,
    #[serde(rename = "_sFile220")]
    file220: Option<String>,
    #[serde(rename = "_sFile530")]
    file530: Option<String>,
    #[serde(rename = "_sFile800")]
    file800: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawFile {
    #[serde(rename = "_idRow")]
    id: u64,
    #[serde(rename = "_sFile")]
    name: String,
    #[serde(rename = "_nFilesize")]
    size: u64,
    #[serde(rename = "_tsDateAdded")]
    added: i64,
    #[serde(rename = "_nDownloadCount")]
    downloads: u64,
    #[serde(rename = "_sDownloadUrl")]
    url: String,
    #[serde(rename = "_sMd5Checksum")]
    md5: String,
    #[serde(rename = "_sDescription")]
    description: String,
}

// ---------- clean types for the app ----------

#[derive(Debug, Clone, Serialize)]
pub struct Image {
    pub thumb: String,
    pub medium: String,
    pub large: String,
}

impl From<&RawImage> for Image {
    fn from(i: &RawImage) -> Self {
        let at = |f: &Option<String>| format!("{}/{}", i.base, f.as_deref().unwrap_or(&i.file));
        Image { thumb: at(&i.file220), medium: at(&i.file530), large: at(&i.file800) }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ModSummary {
    pub id: u64,
    pub name: String,
    pub author: String,
    pub version: String,
    pub url: String,
    pub added: i64,
    /// Last time the page or its files changed.
    pub modified: i64,
    pub likes: u64,
    pub views: u64,
    pub obsolete: bool,
    pub thumb: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModFile {
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub added: i64,
    pub downloads: u64,
    pub url: String,
    pub md5: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModPage {
    pub summary: ModSummary,
    pub downloads: u64,
    pub category: String,
    /// The page description as GameBanana's HTML. The UI sanitises it before display.
    pub html: String,
    pub images: Vec<Image>,
    pub files: Vec<ModFile>,
}

impl RawMod {
    fn summary(&self) -> ModSummary {
        ModSummary {
            id: self.id,
            name: self.name.clone(),
            author: self.submitter.name.clone(),
            version: self.version.clone(),
            url: self.url.clone(),
            added: self.added,
            modified: self.modified.max(self.updated),
            likes: self.likes,
            views: self.views,
            obsolete: self.obsolete,
            thumb: self.media.images.first().map(|i| Image::from(i).thumb),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Sort {
    MostDownloaded,
    Newest,
    LatestUpdated,
    MostLiked,
    MostViewed,
}

impl Sort {
    fn alias(self) -> &'static str {
        match self {
            Sort::MostDownloaded => "Generic_MostDownloaded",
            Sort::Newest => "Generic_Newest",
            Sort::LatestUpdated => "Generic_LatestUpdated",
            Sort::MostLiked => "Generic_MostLiked",
            Sort::MostViewed => "Generic_MostViewed",
        }
    }
}

/// Every Age of Calamity mod, in the given order. The game has few enough mods that one
/// or two pages cover them all, which lets the app search and check updates locally.
pub fn list_all(sort: Sort) -> Result<Vec<ModSummary>> {
    let mut out = Vec::new();
    for page in 1..=20 {
        let url = format!(
            "{API}/Mod/Index?_nPage={page}&_nPerpage=50&_aFilters%5BGeneric_Game%5D={GAME_ID}&_sSort={}",
            sort.alias()
        );
        let idx: RawIndex = get_json(&url)?;
        let done = idx.metadata.complete || idx.records.is_empty();
        out.extend(idx.records.iter().map(RawMod::summary));
        if done {
            break;
        }
    }
    Ok(out)
}

pub fn mod_page(id: u64) -> Result<ModPage> {
    let raw: RawMod = get_json(&format!("{API}/Mod/{id}/ProfilePage"))?;
    if raw.id == 0 {
        bail!("GameBanana mod {id} not found");
    }
    Ok(ModPage {
        summary: raw.summary(),
        downloads: raw.downloads,
        category: raw.category.name.clone(),
        html: raw.text.clone(),
        images: raw.media.images.iter().map(Image::from).collect(),
        files: raw
            .files
            .iter()
            .map(|f| ModFile {
                id: f.id,
                name: f.name.clone(),
                size: f.size,
                added: f.added,
                downloads: f.downloads,
                url: f.url.clone(),
                md5: f.md5.clone(),
                description: f.description.clone(),
            })
            .collect(),
    })
}

/// Download a file to `dest`, checking GameBanana's MD5 checksum.
/// `progress(received, total)` is called as data arrives.
pub fn download(file: &ModFile, dest: &Path, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
    if !file.url.starts_with("https://gamebanana.com/") {
        bail!("refusing to download from an unexpected address: {}", file.url);
    }
    let mut resp = agent().get(&file.url).call().with_context(|| format!("downloading {}", file.name))?;
    let total = resp.body().content_length().unwrap_or(file.size);
    let mut reader = resp.body_mut().as_reader();
    let tmp = dest.with_extension("part");
    let mut out = std::fs::File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
    let mut hasher = Md5::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut received = 0u64;
    loop {
        let n = reader.read(&mut buf).with_context(|| format!("downloading {}", file.name))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
        received += n as u64;
        progress(received, total);
    }
    out.flush()?;
    drop(out);
    let digest: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !file.md5.is_empty() && !digest.eq_ignore_ascii_case(&file.md5) {
        let _ = std::fs::remove_file(&tmp);
        bail!("{} failed its checksum check (download corrupted?). Try again.", file.name);
    }
    std::fs::rename(&tmp, dest)?;
    Ok(())
}

/// Download an image (for a mod's preview). Only GameBanana's image host is allowed.
pub fn download_image(url: &str, dest: &Path) -> Result<()> {
    if !url.starts_with("https://images.gamebanana.com/") {
        bail!("unexpected image address {url}");
    }
    let bytes = agent()
        .get(url)
        .call()?
        .body_mut()
        .with_config()
        .limit(16 * 1024 * 1024)
        .read_to_vec()?;
    std::fs::write(dest, bytes)?;
    Ok(())
}

/// Download a mod file (cached) and prepare it for installing, with the mod's name,
/// author, version, link, description, category and first screenshot filled in.
/// `progress(file name, received, total)` reports the download. Also returns the page's
/// last-modified time, for update checks.
pub fn prepare_install(mod_id: u64, file_id: u64, progress: &mut dyn FnMut(&str, u64, u64)) -> Result<(super::mods::PreparedInstall, i64)> {
    let page = mod_page(mod_id)?;
    let file = page.files.iter().find(|f| f.id == file_id).context("that file is no longer on the mod page")?;
    let dir = super::config::cache_dir().join("downloads").join(file.id.to_string());
    std::fs::create_dir_all(&dir)?;
    let safe_name: String = file.name.chars().map(|c| if c.is_ascii_alphanumeric() || ".-_".contains(c) { c } else { '_' }).collect();
    let dest = dir.join(safe_name);
    if !dest.is_file() {
        let mut last = 0u64;
        download(file, &dest, &mut |received, total| {
            if received - last > 256 * 1024 || received == total {
                last = received;
                progress(&file.name, received, total);
            }
        })?;
    }
    let mut prepared = super::mods::prepare_install(&dest)?;
    let meta = &mut prepared.meta;
    meta.name = page.summary.name.clone();
    meta.author = page.summary.author.clone();
    meta.version = page.summary.version.clone();
    meta.url = page.summary.url.clone();
    meta.source = format!("GameBanana · {}", file.name);
    let text = html_to_text(&page.html);
    if !text.is_empty() {
        meta.description = text;
    }
    meta.category = super::category::guess(&meta.name, &meta.description, None);
    if let Some(img) = page.images.first() {
        let img_path = dir.join("preview.jpg");
        if img_path.is_file() || download_image(&img.large, &img_path).is_ok() {
            prepared.preview = Some(img_path);
        }
    }
    Ok((prepared, page.summary.modified))
}

/// GameBanana's HTML description as plain text for the mod's info.
pub fn html_to_text(html: &str) -> String {
    let with_breaks = html.replace("<br>", "\n").replace("<br/>", "\n").replace("<br />", "\n").replace("</p>", "\n").replace("</li>", "\n");
    let mut out = String::new();
    let mut in_tag = false;
    for ch in with_breaks.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&nbsp;", " ");
    out.lines().map(str::trim).collect::<Vec<_>>().join("\n").trim().chars().take(4000).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Talks to the real GameBanana API: `cargo test -p acmm-core -- --ignored`.
    #[test]
    #[ignore]
    fn live_list_page_and_download() {
        let list = list_all(Sort::MostDownloaded).unwrap();
        assert!(list.len() >= 30, "expected the whole AoC catalogue, got {}", list.len());
        let page = mod_page(505375).unwrap();
        assert!(page.files.len() >= 5 && !page.html.is_empty() && !page.images.is_empty());
        let file = page.files.iter().find(|f| f.name.contains("1920x1080")).unwrap();
        let dest = std::env::temp_dir().join(format!("acmm-gb-{}.zip", file.id));
        let mut calls = 0;
        download(file, &dest, &mut |_, _| calls += 1).unwrap();
        assert!(calls > 0 && std::fs::metadata(&dest).unwrap().len() == file.size);
        std::fs::remove_file(dest).unwrap();
    }
}
