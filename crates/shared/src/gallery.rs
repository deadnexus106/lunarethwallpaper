//! Direct download of fixed, licensed Commons video assets. No page scripts,
//! executable downloads, scraping, or redirects to unrelated domains.
use std::{fs, io::{Read, Write}, path::{Path, PathBuf}};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use crate::updater::{sha1_file_cng, stream_https_to_writer};

const MAX_VIDEO_BYTES: u64 = 80 * 1024 * 1024;
const PREFIX: &str = "https://upload.wikimedia.org/wikipedia/commons/";

fn allowed(url: &str) -> bool {
    url.strip_prefix(PREFIX).is_some_and(|path| {
        path.ends_with(".webm") && !path.contains("..") && !path.contains(['?', '#', '\\', '%', ':'])
    })
}

// Wikimedia serves low-resolution derivatives separately from original media.
// Only the exact derived URL (or the same path on the other Wikimedia CDN)
// is accepted, and all preview transfers have independent hard size limits.
const THUMB_CDN: &str = "https://thumb.wikimedia.org/wikipedia/commons/";
const MAX_THUMB_BYTES: u64 = 512 * 1024;
const MAX_PREVIEW_BYTES: u64 = 4 * 1024 * 1024;

fn derivative_paths(original: &str) -> Result<(String, String)> {
    anyhow::ensure!(allowed(original), "Untrusted wallpaper media URL");
    let path = original.strip_prefix(PREFIX).unwrap();
    let (hash, name) = path.rsplit_once('/').context("Invalid media path")?;
    let (one, two) = hash.split_once('/').context("Invalid media hash")?;
    anyhow::ensure!(one.len() == 1 && two.len() == 2 && two.starts_with(one)
        && two.bytes().all(|b| b.is_ascii_hexdigit())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_().".contains(&b)),
        "Invalid media path");
    Ok((format!("thumb/{path}/330px-{name}.jpg"),
        format!("transcoded/{path}/{name}.240p.vp9.webm")))
}

fn exact_derivative(url: &str, path: &str) -> bool {
    url.strip_prefix(PREFIX).or_else(|| url.strip_prefix(THUMB_CDN)) == Some(path)
}

pub fn thumbnail(original: &str) -> Result<Vec<u8>> {
    let (path, _) = derivative_paths(original)?;
    let mut bytes = Vec::new();
    stream_https_to_writer(&format!("{THUMB_CDN}{path}"), &mut bytes, MAX_THUMB_BYTES,
        |url| exact_derivative(url, &path), "Accept: image/jpeg\r\n", |_| Ok(()))?;
    anyhow::ensure!(bytes.starts_with(&[0xff, 0xd8, 0xff]), "Invalid JPEG preview");
    Ok(bytes)
}

pub fn preview(original: &str) -> Result<tempfile::TempPath> {
    let (_, path) = derivative_paths(original)?;
    let mut temp = tempfile::Builder::new().prefix("lunareth-preview-").suffix(".webm").tempfile()?;
    let count = stream_https_to_writer(&format!("{PREFIX}{path}"), temp.as_file_mut(), MAX_PREVIEW_BYTES,
        |url| exact_derivative(url, &path), "Accept: video/webm\r\n", |_| Ok(()))?;
    anyhow::ensure!(count >= 4, "Empty video preview");
    let mut header = [0u8; 4];
    fs::File::open(temp.path())?.read_exact(&mut header)?;
    anyhow::ensure!(header == [0x1a, 0x45, 0xdf, 0xa3], "Invalid WebM preview");
    Ok(temp.into_temp_path())
}

/// The manifest is data only, retrieved from the project's exact HTTPS endpoint.
pub const CATALOG_URL: &str = "https://raw.githubusercontent.com/deadnexus106/lunarethwallpaper/main/catalog/wallpapers.json";
const MAX_CATALOG_BYTES: u64 = 128 * 1024;
const MAX_CATALOG_ITEMS: usize = 48;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogItem {
    pub title: String,
    pub category: String,
    pub creator: String,
    pub license: String,
    pub license_url: String,
    pub source: String,
    pub url: String,
    pub filename: String,
    pub size: u64,
    pub sha1: String,
    pub width: u32,
    pub height: u32,
    pub silent: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub schema_version: u32,
    pub wallpapers: Vec<CatalogItem>,
}

fn safe_text(value: &str, limit: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= limit && !value.chars().any(char::is_control)
}
fn safe_filename(filename: &str) -> bool {
    let Some(stem) = filename.strip_suffix(".webm") else { return false; };
    !stem.is_empty() && stem.len() <= 95
        && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b" -_.".contains(&b))
        && stem.as_bytes()[0].is_ascii_alphanumeric() && stem.as_bytes().last().is_some_and(u8::is_ascii_alphanumeric)
        && !stem.contains("..") && !matches!(stem.split('.').next().unwrap_or("").to_ascii_uppercase().as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9" |
            "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9")
}
fn approved_license(name: &str, url: &str) -> bool {
    matches!((name, url),
        ("CC0", "https://creativecommons.org/publicdomain/zero/1.0/") |
        ("CC BY 2.0", "https://creativecommons.org/licenses/by/2.0/") |
        ("CC BY 3.0", "https://creativecommons.org/licenses/by/3.0/") |
        ("CC BY 4.0", "https://creativecommons.org/licenses/by/4.0/") |
        ("CC BY-SA 3.0", "https://creativecommons.org/licenses/by-sa/3.0/") |
        ("CC BY-SA 4.0", "https://creativecommons.org/licenses/by-sa/4.0/") |
        ("Public domain (US)", "https://www.nasa.gov/nasa-brand-center/images-and-media/"))
}
impl Catalog {
    pub fn bundled() -> Result<Self> {
        Self::parse(include_bytes!("../../../catalog/wallpapers.json"))
    }
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        anyhow::ensure!(bytes.len() as u64 <= MAX_CATALOG_BYTES, "Catalog too large");
        let catalog: Self = serde_json::from_slice(bytes).context("Invalid catalog JSON")?;
        anyhow::ensure!(catalog.schema_version == 1 && (1..=MAX_CATALOG_ITEMS).contains(&catalog.wallpapers.len()), "Unsupported catalog version or length");
        let mut filenames = std::collections::HashSet::new();
        let mut urls = std::collections::HashSet::new();
        for item in &catalog.wallpapers {
            derivative_paths(&item.url)?;
            let name = item.url.rsplit('/').next().context("Missing source filename")?;
            anyhow::ensure!(item.url.len() <= 400 && item.source == format!("https://commons.wikimedia.org/wiki/File:{name}"), "Invalid source page");
            anyhow::ensure!(safe_text(&item.title, 80) && safe_text(&item.creator, 96) && safe_text(&item.category, 48), "Invalid catalog text");
            anyhow::ensure!(safe_filename(&item.filename) && filenames.insert(item.filename.to_ascii_lowercase()) && urls.insert(&item.url), "Invalid or duplicate media");
            anyhow::ensure!(item.silent && approved_license(&item.license, &item.license_url), "Unapproved license or audio track");
            anyhow::ensure!((1..=MAX_VIDEO_BYTES).contains(&item.size) && item.sha1.len() == 40 && item.sha1.bytes().all(|b| b.is_ascii_hexdigit()), "Invalid media digest or size");
            anyhow::ensure!((1..=7680).contains(&item.width) && (1..=7680).contains(&item.height), "Invalid video dimensions");
        }
        Ok(catalog)
    }
}

fn catalog_cache_path() -> Result<PathBuf> {
    Ok(crate::config_dir()?.join("discover-catalog.json"))
}

pub fn cached_catalog() -> Result<Catalog> {
    let mut bytes = Vec::new();
    fs::File::open(catalog_cache_path()?)?.take(MAX_CATALOG_BYTES + 1).read_to_end(&mut bytes)?;
    Catalog::parse(&bytes)
}

pub fn fetch_catalog() -> Result<Catalog> {
    let mut bytes = Vec::new();
    stream_https_to_writer(CATALOG_URL, &mut bytes, MAX_CATALOG_BYTES,
        |url| url == CATALOG_URL, "Accept: application/json\r\n", |_| Ok(()))?;
    let catalog = Catalog::parse(&bytes)?;
    // Last-good fallback is best-effort; a read-only data directory need not block browsing.
    let _ = (|| -> Result<()> {
        let path = catalog_cache_path()?;
        let directory = path.parent().context("Invalid cache directory")?;
        fs::create_dir_all(directory)?;
        let mut temp = tempfile::NamedTempFile::new_in(directory)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    })();
    Ok(catalog)
}

fn verify(path: &Path, size: u64, digest: &str) -> Result<PathBuf> {
    let safe = crate::validate_local_file(path, Some(MAX_VIDEO_BYTES))?;
    anyhow::ensure!(fs::metadata(&safe)?.len() == size, "Video size differs from the catalog");
    let mut header = [0u8; 4];
    fs::File::open(&safe)?.read_exact(&mut header)?;
    anyhow::ensure!(header == [0x1a, 0x45, 0xdf, 0xa3], "Invalid WebM container");
    anyhow::ensure!(sha1_file_cng(&safe)?.eq_ignore_ascii_case(digest), "Video checksum differs from the catalog");
    Ok(safe)
}

pub fn download(
    url: &str, filename: &str, size: u64, digest: &str,
    mut progress: impl FnMut(u64) -> Result<()>,
) -> Result<PathBuf> {
    derivative_paths(url)?;
    anyhow::ensure!(safe_filename(filename), "Invalid gallery filename");
    anyhow::ensure!((1..=MAX_VIDEO_BYTES).contains(&size) && digest.len() == 40
        && digest.bytes().all(|b| b.is_ascii_hexdigit()), "Invalid gallery metadata");
    let directory = crate::config_dir()?.join("discover-media");
    fs::create_dir_all(&directory)?;
    let final_path = directory.join(filename);
    if final_path.exists() {
        let safe = verify(&final_path, size, digest).context("Cached gallery video failed verification; remove the damaged file before retrying")?;
        progress(size)?;
        return Ok(safe);
    }
    let mut temp = tempfile::Builder::new().suffix(".part").tempfile_in(&directory)?;
    let count = stream_https_to_writer(url, temp.as_file_mut(), size, |candidate| candidate == url,
        "Accept: video/webm\r\n", &mut progress)?;
    anyhow::ensure!(count == size, "Incomplete video download");
    temp.as_file().sync_all()?;
    verify(temp.path(), size, digest)?;
    temp.persist_noclobber(&final_path).context("Save gallery video")?;
    verify(&final_path, size, digest)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_catalog_validates_and_rejects_unsafe_changes() {
        let bundled = Catalog::bundled().unwrap();
        assert!(bundled.wallpapers.len() >= 10);
        let mut item = bundled.wallpapers[0].clone();
        item.url = "https://example.com/wallpaper.webm".into();
        let bad = Catalog { schema_version: 1, wallpapers: vec![item] };
        assert!(Catalog::parse(&serde_json::to_vec(&bad).unwrap()).is_err());
        let mut item = bundled.wallpapers[0].clone();
        item.filename = "CON.webm".into();
        let bad = Catalog { schema_version: 1, wallpapers: vec![item] };
        assert!(Catalog::parse(&serde_json::to_vec(&bad).unwrap()).is_err());
        let mut item = bundled.wallpapers[0].clone();
        item.silent = false;
        let bad = Catalog { schema_version: 1, wallpapers: vec![item] };
        assert!(Catalog::parse(&serde_json::to_vec(&bad).unwrap()).is_err());
        assert!(Catalog::parse(&vec![b' '; MAX_CATALOG_BYTES as usize + 1]).is_err());
    }
    #[test]
    fn derivatives_are_exact_and_bounded() {
        let (thumb, preview) = derivative_paths("https://upload.wikimedia.org/wikipedia/commons/e/ef/Sunset_6-18-2017_1080p.webm").unwrap();
        assert_eq!(thumb, "thumb/e/ef/Sunset_6-18-2017_1080p.webm/330px-Sunset_6-18-2017_1080p.webm.jpg");
        assert_eq!(preview, "transcoded/e/ef/Sunset_6-18-2017_1080p.webm/Sunset_6-18-2017_1080p.webm.240p.vp9.webm");
        assert!(exact_derivative(&format!("{THUMB_CDN}{thumb}"), &thumb));
        assert!(!exact_derivative(&format!("{THUMB_CDN}{thumb}?x=1"), &thumb));
        assert!(!exact_derivative("https://thumb.wikimedia.org.evil.example/x", &thumb));
        assert!(derivative_paths("https://upload.wikimedia.org/wikipedia/commons/../a.webm").is_err());
        assert!(MAX_THUMB_BYTES < MAX_PREVIEW_BYTES && MAX_PREVIEW_BYTES < MAX_VIDEO_BYTES);
    }

    #[test]
    fn gallery_only_accepts_commons_webm() {
        assert!(allowed("https://upload.wikimedia.org/wikipedia/commons/9/94/DSCOVR_EPIC_Earth_Rotation.webm"));
        assert!(!allowed("https://upload.wikimedia.org.evil.example/wikipedia/commons/a.webm"));
        assert!(!allowed("https://upload.wikimedia.org/wikipedia/commons/a.exe"));
        assert!(!allowed("https://upload.wikimedia.org/wikipedia/commons/../a.webm"));
    }
}
