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
    fn gallery_only_accepts_commons_webm() {
        assert!(allowed("https://upload.wikimedia.org/wikipedia/commons/9/94/DSCOVR_EPIC_Earth_Rotation.webm"));
        assert!(!allowed("https://upload.wikimedia.org.evil.example/wikipedia/commons/a.webm"));
        assert!(!allowed("https://upload.wikimedia.org/wikipedia/commons/a.exe"));
        assert!(!allowed("https://upload.wikimedia.org/wikipedia/commons/../a.webm"));
    }
}
