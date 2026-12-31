use crate::config_dir;
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_CACHE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_CACHE_FILES: usize = 64;

pub fn proxy_path(
    source: &Path,
    [source_width, source_height]: [u32; 2],
    [target_width, target_height]: [u32; 2],
) -> Option<(PathBuf, u32, u32)> {
    if source_width == 0
        || source_height == 0
        || target_width == 0
        || target_height == 0
        || (source_width <= target_width && source_height <= target_height)
    {
        return None;
    }

    let metadata = fs::metadata(source).ok()?;
    if !metadata.is_file() {
        return None;
    }
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let (width, height) = fit_dimensions(source_width, source_height, target_width, target_height);
    if width < 2 || height < 2 {
        return None;
    }

    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    metadata.len().hash(&mut hasher);
    modified.hash(&mut hasher);
    width.hash(&mut hasher);
    height.hash(&mut hasher);
    let key = hasher.finish();
    let directory = config_dir().ok()?.join("playback-cache");
    let cache = directory.join(format!("{key:016x}-{width}x{height}.mp4"));
    Some((cache, width, height))
}

fn fit_dimensions(
    source_width: u32,
    source_height: u32,
    target_width: u32,
    target_height: u32,
) -> (u32, u32) {
    let scale = (target_width as f64 / source_width as f64)
        .min(target_height as f64 / source_height as f64)
        .min(1.0);
    let width = ((source_width as f64 * scale).floor() as u32) & !1;
    let height = ((source_height as f64 * scale).floor() as u32) & !1;
    (width, height)
}

fn cache_directory() -> Option<PathBuf> {
    config_dir().ok().map(|dir| dir.join("playback-cache"))
}

/// Remove stale partial downloads and enforce the cache limit on daemon startup.
pub fn cleanup_cache() {
    let Some(directory) = cache_directory() else {
        return;
    };
    let Ok(entries) = fs::read_dir(&directory) else {
        return;
    };
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if name.contains(".partial-") && name.ends_with(".mp4") {
            let _ = fs::remove_file(&path);
        } else if name.ends_with(".mp4") {
            files.push((
                metadata.modified().unwrap_or(UNIX_EPOCH),
                metadata.len(),
                path,
            ));
        }
    }
    prune_entries(files, MAX_CACHE_BYTES, MAX_CACHE_FILES);
}

/// Enforce the cache limit without touching in-progress encoder files.
pub fn prune_cache() {
    let Some(directory) = cache_directory() else {
        return;
    };
    let Ok(entries) = fs::read_dir(&directory) else {
        return;
    };
    let files = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            if name.contains(".partial-") || !name.ends_with(".mp4") {
                return None;
            }
            let metadata = entry.metadata().ok()?;
            metadata.is_file().then(|| {
                (
                    metadata.modified().unwrap_or(UNIX_EPOCH),
                    metadata.len(),
                    path,
                )
            })
        })
        .collect();
    prune_entries(files, MAX_CACHE_BYTES, MAX_CACHE_FILES);
}

fn prune_entries(files: Vec<(SystemTime, u64, PathBuf)>, max_bytes: u64, max_files: usize) {
    let mut files = files;
    files.sort_by_key(|left| left.0);
    let mut total = files.iter().map(|(_, size, _)| *size).sum::<u64>();
    let mut count = files.len();
    for (_, size, path) in files {
        if total <= max_bytes && count <= max_files {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
            count -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::prune_entries;
    use std::{
        fs,
        time::{Duration, UNIX_EPOCH},
    };

    #[test]
    fn prune_entries_enforces_size_and_file_count_limits() {
        let dir = tempfile::tempdir().unwrap();
        let mut files = Vec::new();
        for index in 0..3u64 {
            let path = dir.path().join(format!("{index}.mp4"));
            fs::write(&path, vec![0u8; 10]).unwrap();
            files.push((UNIX_EPOCH + Duration::from_secs(index), 10, path));
        }
        prune_entries(files, 25, 64);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);

        let dir = tempfile::tempdir().unwrap();
        let mut files = Vec::new();
        for index in 0..3u64 {
            let path = dir.path().join(format!("{index}.mp4"));
            fs::write(&path, vec![0u8; 10]).unwrap();
            files.push((UNIX_EPOCH + Duration::from_secs(index), 10, path));
        }
        prune_entries(files, 1_000, 2);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
