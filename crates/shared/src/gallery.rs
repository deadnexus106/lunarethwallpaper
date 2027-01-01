//! Direct download of fixed, licensed Commons video assets. No page scripts,
//! executable downloads, scraping, or redirects to unrelated domains.
use std::{fs, io::Read, path::{Path, PathBuf}};
use anyhow::{Context, Result};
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
    anyhow::ensure!(allowed(url), "Untrusted wallpaper media URL");
    anyhow::ensure!(filename.ends_with(".webm") && filename.len() <= 100
        && filename.bytes().all(|b| b.is_ascii_alphanumeric() || b" -_.".contains(&b)),
        "Invalid gallery filename");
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
    let count = stream_https_to_writer(url, temp.as_file_mut(), size, allowed,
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
