//! GameBanana API client (public `apiv11`, no login needed).

use anyhow::{bail, ensure, Context, Result};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use std::fs::{File, TryLockError};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Duration;

/// Hyrule Warriors: Age of Calamity on GameBanana.
pub const GAME_ID: u64 = 8483;
const API: &str = "https://gamebanana.com/apiv11";

pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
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

/// How long one request may take, and how long to wait when nothing arrives. A slow download
/// that's still going carries on with another request.
const PATIENCE: Duration = Duration::from_secs(60);

/// Download a file to `dest`, checking GameBanana's MD5 checksum. Carries on where an
/// interrupted download stopped, also one from an earlier try.
/// `progress(received, total)` is called as data arrives.
pub fn download(file: &ModFile, dest: &Path, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
    if !file.url.starts_with("https://gamebanana.com/") {
        bail!("refusing to download from an unexpected address: {}", file.url);
    }
    fetch(file, dest, PATIENCE, progress)
}

fn fetch(file: &ModFile, dest: &Path, patience: Duration, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
    let tmp = dest.with_extension("part");
    let mut out = File::options().read(true).write(true).create(true).truncate(false).open(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
    if matches!(out.try_lock(), Err(TryLockError::WouldBlock)) {
        bail!("{} is already being downloaded", file.name);
    }
    if file.md5.is_empty() {
        out.set_len(0)?; // No telling whether an earlier part belongs to this file.
    }
    let mut resumed = out.metadata()?.len() > 0;
    loop {
        receive(file, &mut out, patience, progress).with_context(|| format!("downloading {}", file.name))?;
        if file.md5.is_empty() || md5_of(&mut out)?.eq_ignore_ascii_case(&file.md5) {
            break;
        }
        out.set_len(0)?;
        // The earlier part may have been of another version: once more from the start.
        if !std::mem::take(&mut resumed) {
            bail!("{} failed its checksum check (download corrupted?). Try again.", file.name);
        }
    }
    drop(out);
    std::fs::rename(&tmp, dest)?;
    Ok(())
}

fn md5_of(f: &mut File) -> Result<String> {
    f.seek(SeekFrom::Start(0))?;
    let mut hasher = Md5::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match f.read(&mut buf)? {
            0 => return Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()),
            n => hasher.update(&buf[..n]),
        }
    }
}

/// Request what `out` still lacks until it's all there. Gives up after two tries in a row that
/// bring nothing new; `out` keeps what it has.
fn receive(file: &ModFile, out: &mut File, patience: Duration, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
    let mut best = out.metadata()?.len();
    let mut failed = false;
    loop {
        let from = out.seek(SeekFrom::End(0))?;
        if file.size > 0 && from == file.size {
            return Ok(());
        }
        let Err(e) = request_from(file, out, from, patience, progress) else { return Ok(()) };
        let now = out.metadata()?.len();
        match e.downcast_ref() {
            // The part is longer than the file.
            Some(ureq::Error::StatusCode(416)) if from > 0 => {
                out.set_len(0)?;
                best = 0;
            }
            Some(ureq::Error::StatusCode(_)) => return Err(e),
            _ if now > best => (best, failed) = (now, false),
            _ if failed => return Err(e),
            _ => {
                failed = true;
                std::thread::sleep(patience.min(Duration::from_secs(1)));
            }
        }
    }
}

fn request_from(file: &ModFile, out: &mut File, mut from: u64, patience: Duration, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
    let mut req = agent().get(&file.url).header("Accept-Encoding", "identity").config().timeout_recv_body(Some(patience)).build();
    if from > 0 {
        req = req.header("Range", format!("bytes={from}-"));
    }
    let mut resp = req.call()?;
    if from > 0 && resp.status() != 206 {
        // The server sends the whole file again.
        out.set_len(0)?;
        out.seek(SeekFrom::Start(0))?;
        from = 0;
    }
    let total = resp.body().content_length().map_or(file.size, |n| from + n);
    let mut reader = resp.body_mut().as_reader();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        from += n as u64;
        progress(from, total);
    }
    ensure!(from >= total, "the connection was cut");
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
    use std::io::{BufRead, BufReader};
    use std::sync::{Arc, Mutex};

    /// What the fake server does with one request.
    #[derive(Clone, Copy)]
    enum Serve {
        /// Send up to this many bytes, then hang up.
        Cut(usize),
        /// Send the rest, a little at a time.
        Slowly,
        /// The whole file, whatever was asked for.
        IgnoreRange,
        Stall,
        Status(u16),
    }

    /// Serves `body`, one [`Serve`] per request and the last one from then on. Returns the
    /// address and the start of the range each request asked for.
    fn server(body: &[u8], plan: Vec<Serve>) -> (String, Arc<Mutex<Vec<usize>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/f.zip", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (body, seen) = (body.to_vec(), asked.clone());
        std::thread::spawn(move || {
            for (i, stream) in listener.incoming().enumerate() {
                let mut stream = stream.unwrap();
                let mut from = 0;
                for line in BufReader::new(&stream).lines() {
                    let line = line.unwrap().to_lowercase();
                    if let Some(r) = line.strip_prefix("range: bytes=") {
                        from = r.trim_end_matches('-').parse().unwrap();
                    }
                    if line.is_empty() {
                        break;
                    }
                }
                seen.lock().unwrap().push(from);
                let serve = plan[i.min(plan.len() - 1)];
                let (code, rest) = match serve {
                    Serve::Status(code) => (code, &[][..]),
                    Serve::IgnoreRange => (200, &body[..]),
                    _ if from > body.len() => (416, &[][..]),
                    _ => (if from > 0 { 206 } else { 200 }, &body[from..]),
                };
                let _ = write!(stream, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", rest.len());
                match serve {
                    Serve::Cut(n) => drop(stream.write_all(&rest[..n.min(rest.len())])),
                    Serve::Slowly => {
                        for chunk in rest.chunks(100) {
                            if stream.write_all(chunk).is_err() {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(50));
                        }
                    }
                    Serve::Stall => std::thread::sleep(Duration::from_secs(2)),
                    _ => drop(stream.write_all(rest)),
                }
            }
        });
        (url, asked)
    }

    fn body() -> Vec<u8> {
        (0..1000u32).map(|i| (i * 7 % 251) as u8).collect()
    }

    /// Download `body()` with an earlier part in place; gives the result, the ranges asked for
    /// and the part that's left.
    fn try_fetch(name: &str, part: &[u8], plan: Vec<Serve>) -> (Result<()>, Vec<usize>, Option<Vec<u8>>) {
        let dir = std::env::temp_dir().join(format!("acmm-dl-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("f.part"), part).unwrap();
        let (url, asked) = server(&body(), plan);
        let md5 = Md5::digest(body()).iter().map(|b| format!("{b:02x}")).collect();
        let file = ModFile { id: 1, name: "f.zip".into(), size: 1000, added: 0, downloads: 0, url, md5, description: String::new() };
        let result = fetch(&file, &dir.join("f.zip"), Duration::from_millis(200), &mut |got, total| assert!(got <= total && total == 1000));
        if result.is_ok() {
            assert_eq!(std::fs::read(dir.join("f.zip")).unwrap(), body());
        }
        let left = std::fs::read(dir.join("f.part")).ok();
        std::fs::remove_dir_all(dir).unwrap();
        let asked = asked.lock().unwrap().clone();
        (result, asked, left)
    }

    #[test]
    fn a_cut_download_carries_on() {
        let (r, asked, left) = try_fetch("cut", b"", vec![Serve::Cut(300), Serve::Cut(300), Serve::Cut(9999)]);
        r.unwrap();
        assert_eq!((asked, left), (vec![0, 300, 600], None));
    }

    #[test]
    fn a_slow_download_outlasts_the_time_limit() {
        let (r, asked, _) = try_fetch("slow", b"", vec![Serve::Slowly]);
        r.unwrap();
        assert!(asked.len() > 1, "took several requests: {asked:?}");
    }

    #[test]
    fn a_stalled_download_fails_and_keeps_its_part() {
        let (r, asked, left) = try_fetch("stall", b"", vec![Serve::Cut(300), Serve::Stall]);
        assert!(r.is_err());
        assert_eq!((asked, left.unwrap()), (vec![0, 300, 300], body()[..300].to_vec()));
    }

    #[test]
    fn an_earlier_part_is_used_only_if_it_fits() {
        let (r, asked, _) = try_fetch("part", &body()[..400], vec![Serve::Cut(9999)]);
        r.unwrap();
        assert_eq!(asked, [400]);
        // Of another version, too long, or complete but damaged: from the start.
        for (name, part, expected) in [("other", vec![1; 400], vec![400, 0]), ("long", vec![1; 1200], vec![1200, 0]), ("bad", vec![1; 1000], vec![0])] {
            let (r, asked, _) = try_fetch(name, &part, vec![Serve::Cut(9999)]);
            r.unwrap();
            assert_eq!(asked, expected, "{name}");
        }
        try_fetch("ignored", &body()[..400], vec![Serve::IgnoreRange]).0.unwrap();
    }

    #[test]
    fn a_refused_download_is_not_repeated() {
        let (r, asked, _) = try_fetch("refused", b"", vec![Serve::Status(404)]);
        assert!(format!("{:#}", r.unwrap_err()).contains("404"));
        assert_eq!(asked.len(), 1);
    }

    /// Talks to the real GameBanana API: `cargo test -p acmm-core -- --ignored`.
    #[test]
    #[ignore]
    fn live_list_page_and_download() {
        let list = list_all(Sort::MostDownloaded).unwrap();
        assert!(list.len() >= 10, "expected the whole AoC catalogue, got {}", list.len());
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
