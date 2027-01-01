use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Component, Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use interprocess::local_socket::{
    GenericNamespaced, ListenerOptions, Stream, ToNsName, prelude::*,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

mod desktop;
pub use desktop::{Display, displays, dpi_awareness, set_startup, startup_enabled};
pub mod gallery;
pub mod playback_cache;
pub mod shaders;
pub mod updater;

const CONFIG_SCHEMA_VERSION: u32 = 1;
const MAX_CONFIG_BYTES: u64 = 16 * 1024 * 1024;

pub const PIPE_NAME: &str = "lunareth_ipc";
pub const ALL_DISPLAYS: &str = "";
pub const RESUME_MESSAGE: &str = "Wallpaper playing";
const MAX_MESSAGE: u64 = 2 * 1024 * 1024;
const REMOVED_STARTER_WALLPAPERS: [&str; 8] = [
    "cyber_grid",
    "aurora_borealis",
    "rain_on_glass",
    "synthwave_drive",
    "starfield",
    "pixel-cat-neighbourhood",
    "painted-little-things",
    "windowlight",
];

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Fps {
    #[default]
    Auto,
    Thirty,
    Sixty,
}

impl Fps {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Thirty, Self::Sixty];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Thirty => "30 FPS",
            Self::Sixty => "60 FPS",
        }
    }
}

/// Custom preserves the previous per-wallpaper FPS and adaptive GPU settings.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum PerformanceProfile {
    #[default]
    Custom,
    Eco,
    Balanced,
    Quality,
}

impl PerformanceProfile {
    pub const ALL: [Self; 4] = [Self::Custom, Self::Eco, Self::Balanced, Self::Quality];
    pub fn label(self) -> &'static str {
        match self {
            Self::Custom => "Custom",
            Self::Eco => "Eco",
            Self::Balanced => "Balanced",
            Self::Quality => "Quality",
        }
    }
    pub fn fps_cap(self, lite: bool) -> f64 {
        match self {
            Self::Eco => 15.0,
            Self::Balanced => 30.0,
            Self::Quality => 60.0,
            Self::Custom => if lite { 30.0 } else { 60.0 },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Scaling {
    #[default]
    Fill,
    Fit,
    Stretch,
    Span,
}

impl Scaling {
    pub const ALL: [Self; 4] = [Self::Fill, Self::Fit, Self::Stretch, Self::Span];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fill => "Fill",
            Self::Fit => "Fit",
            Self::Stretch => "Stretch",
            Self::Span => "Span",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Kind {
    Builtin,
    Wgsl,
    // Legacy value: decoded only so old settings can be migrated.
    Hlsl,
    Mp4,
    Webm,
    Mkv,
}

impl Kind {
    pub fn from_path(path: &Path) -> Result<Self> {
        Ok(
            match path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str()
            {
                "wgsl" => Self::Wgsl,
                "mp4" => Self::Mp4,
                "webm" => Self::Webm,
                "mkv" => Self::Mkv,
                _ => bail!("Choose an MP4, WebM, MKV, or WGSL file."),
            },
        )
    }

    pub fn shader(self) -> bool {
        matches!(self, Self::Wgsl)
    }

    pub fn video(self) -> bool {
        matches!(self, Self::Mp4 | Self::Webm | Self::Mkv)
    }

    pub fn builtin(self) -> bool {
        matches!(self, Self::Builtin)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Builtin => "Built-in",
            Self::Wgsl => "WGSL",
            Self::Hlsl => "HLSL",
            Self::Mp4 => "MP4",
            Self::Webm => "WebM",
            Self::Mkv => "MKV",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Wallpaper {
    pub id: String,
    pub title: String,
    pub kind: Kind,
    pub path: Option<PathBuf>,
    pub favorite: bool,
    pub width: u32,
    pub height: u32,
    pub fps: Option<f32>,
    pub thumbnail: Option<PathBuf>,
}

impl Wallpaper {
    pub fn resolution(&self) -> String {
        format!("{} × {}", self.width, self.height)
    }

    pub fn frame_rate(&self) -> String {
        self.fps
            .map_or_else(|| "Auto".into(), |fps| format!("{fps:.0} FPS"))
    }
}

/// Non-destructive video-specific settings; original files are never rewritten.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct VideoPreferences {
    pub scaling: Option<Scaling>,
    pub speed: f64,
    pub zoom: f32,
    pub focus_x: f32,
    pub focus_y: f32,
}
impl Default for VideoPreferences {
    fn default() -> Self { Self { scaling: None, speed: 1.0, zoom: 1.0, focus_x: 0.5, focus_y: 0.5 } }
}
impl VideoPreferences {
    pub fn cleaned(mut self) -> Self {
        if self.scaling == Some(Scaling::Span) { self.scaling = None; }
        self.speed = if self.speed.is_finite() { self.speed.clamp(0.5, 2.0) } else { 1.0 };
        self.zoom = if self.zoom.is_finite() { self.zoom.clamp(1.0, 2.5) } else { 1.0 };
        self.focus_x = if self.focus_x.is_finite() { self.focus_x.clamp(0.0, 1.0) } else { 0.5 };
        self.focus_y = if self.focus_y.is_finite() { self.focus_y.clamp(0.0, 1.0) } else { 0.5 };
        self
    }
    pub fn effective_scaling(self, global: Scaling) -> Scaling {
        if global == Scaling::Span { Scaling::Span } else { self.scaling.unwrap_or(global) }
    }
    pub fn crop(self, left: f32, top: f32, right: f32, bottom: f32) -> (f32, f32, f32, f32) {
        let p = self.cleaned();
        let w = (right - left) / p.zoom;
        let h = (bottom - top) / p.zoom;
        // Pan across the remaining source bounds; default focus is centered.
        let x = left + (right - left - w) * p.focus_x;
        let y = top + (bottom - top - h) * p.focus_y;
        (x, y, x + w, y + h)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    pub library: Vec<Wallpaper>,
    pub current: String,
    pub assignments: BTreeMap<String, String>,
    pub paused: bool,
    pub muted: bool,
    pub volume: u8,
    pub fps: Fps,
    pub performance: PerformanceProfile,
    /// Empty means rotate through the entire library.
    pub playlist: Vec<String>,
    pub saved_playlists: BTreeMap<String, Vec<String>>,
    /// Local time minutes since midnight mapped to a wallpaper ID.
    pub daily_schedule: BTreeMap<u16, String>,
    pub video_preferences: BTreeMap<String, VideoPreferences>,
    pub scaling: Scaling,
    pub audio_reactive: bool,
    pub audio_gain: f32,
    pub shader_speed: f32,
    pub shader_color: [u8; 3],
    pub hotkey: bool,
    /// Enable animated previews in Studio. Static cards are the low-overhead default.
    #[serde(default)]
    pub hover_previews: bool,
    /// Hold the wallpaper while a fullscreen app is in the foreground.
    pub pause_fullscreen: bool,
    /// Hold the wallpaper while Windows Battery Saver is active.
    pub pause_battery: bool,
    /// Executable basenames that hold playback while in the foreground.
    pub pause_apps: Vec<String>,
    /// Persisted configuration format. Missing values in older releases deserialize as zero.
    #[serde(default)]
    pub schema_version: u32,
    /// Check GitHub releases on launch; downloads and setup require explicit user action.
    #[serde(default = "default_true")]
    pub auto_update: bool,
    /// Opt-in trimming of the wallpaper daemon working set only.
    #[serde(default)]
    pub auto_trim_memory: bool,
    /// Automatically change the wallpaper every N minutes. Zero disables rotation.
    #[serde(default)]
    pub rotation_minutes: u32,
    /// Pick a random next wallpaper instead of library order.
    #[serde(default)]
    pub shuffle: bool,
}

/// Normalize exact foreground application rules; no paths or wildcard matching.
pub fn normalize_pause_apps(apps: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    apps.into_iter().map(|name| name.trim().to_ascii_lowercase())
        .filter(|name| name.len() <= 128 && name.ends_with(".exe") && name.len() > 4
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b" _-.".contains(&b))
            && !matches!(name.as_str(), "lunareth-studio.exe" | "lunareth-daemon.exe" | "explorer.exe")
            && seen.insert(name.clone()))
        .take(32).collect()
}

/// Read only the current process's memory counters (MiB).
pub fn process_memory_mib() -> Option<(f64, f64)> {
    use windows::Win32::System::{ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX}, Threading::GetCurrentProcess};
    let mut memory = PROCESS_MEMORY_COUNTERS_EX::default();
    // SAFETY: The pseudo-handle refers to this process; buffer matches the EX layout.
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&mut memory as *mut PROCESS_MEMORY_COUNTERS_EX).cast(), std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32).ok()?; }
    Some((memory.WorkingSetSize as f64 / 1048576.0, memory.PrivateUsage as f64 / 1048576.0))
}

pub fn valid_playlist_name(name: &str) -> bool {
    !name.is_empty() && name == name.trim() && name.chars().count() <= 48
        && !name.chars().any(char::is_control)
}

fn default_true() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Self {
            library: Vec::new(),
            current: String::new(),
            assignments: BTreeMap::new(),
            paused: false,
            muted: false,
            volume: 80,
            fps: Fps::Auto,
            performance: PerformanceProfile::Custom,
            playlist: Vec::new(),
            saved_playlists: BTreeMap::new(),
            daily_schedule: BTreeMap::new(),
            video_preferences: BTreeMap::new(),
            scaling: Scaling::Fill,
            audio_reactive: false,
            audio_gain: 1.0,
            shader_speed: 1.0,
            shader_color: [255; 3],
            hotkey: true,
            hover_previews: false,
            pause_fullscreen: true,
            pause_battery: false,
            pause_apps: Vec::new(),
            schema_version: CONFIG_SCHEMA_VERSION,
            auto_update: true,
            auto_trim_memory: false,
            rotation_minutes: 0,
            shuffle: false,
        }
    }
}

impl Config {
    pub fn scheduled_wallpaper(&self, minute: u16) -> Option<(u16, &str)> {
        if minute >= 1440 { return None; }
        self.daily_schedule.range(..=minute).next_back()
            .or_else(|| self.daily_schedule.last_key_value()).map(|(at, id)| (*at, id.as_str()))
    }

    pub fn clean_schedule(&self, mut schedule: BTreeMap<u16, String>) -> BTreeMap<u16, String> {
        schedule.retain(|at, id| *at < 1440 && self.wallpaper(id).is_some());
        while schedule.len() > 24 { schedule.pop_last(); }
        schedule
    }

    pub fn video_preferences(&self, id: &str) -> VideoPreferences {
        self.video_preferences.get(id).copied().unwrap_or_default().cleaned()
    }

    pub fn wallpaper(&self, id: &str) -> Option<&Wallpaper> {
        self.library.iter().find(|item| item.id == id)
    }

    pub fn assigned(&self, monitor: &str) -> &str {
        if self.scaling != Scaling::Span {
            return self
                .assignments
                .get(monitor)
                .map_or(&self.current, String::as_str);
        }
        &self.current
    }

    pub fn has_selection(&self, displays: &[Display]) -> bool {
        displays.iter().any(|d| !self.assigned(&d.id).is_empty())
    }

    pub fn next(&self) -> Option<String> {
        self.next_after(&self.current, false, 0)
    }

    /// Return the next wallpaper after `current`, in library order or shuffled.
    pub fn next_after(&self, current: &str, shuffle: bool, seed: u64) -> Option<String> {
        let candidates: Vec<_> = if self.playlist.is_empty() {
            self.library.iter().collect()
        } else {
            self.playlist.iter().filter_map(|id| self.wallpaper(id)).collect()
        };
        let len = candidates.len();
        if len == 0 {
            return None;
        }
        let current_index = candidates.iter().position(|item| item.id == current);
        let index = if shuffle && len > 1 {
            let step = 1 + (seed % (len as u64 - 1)) as usize;
            match current_index {
                Some(index) => (index + step) % len,
                None => (seed % len as u64) as usize,
            }
        } else {
            current_index.map_or(0, |index| (index + 1) % len)
        };
        Some(candidates[index].id.clone())
    }

    pub fn rotation_count(&self) -> usize {
        if self.playlist.is_empty() { self.library.len() }
        else { self.playlist.iter().filter(|id| self.wallpaper(id).is_some()).count() }
    }

    pub fn load() -> Result<Self> {
        Self::load_from(&config_path()?)
    }

    fn load_from(path: &Path) -> Result<Self> {
        let previous = path.with_extension("json.bak");
        let (mut config, recovered) = match read_config(path) {
            Ok(config) => (config, false),
            Err(error) if error.is::<UnsupportedSchema>() => return Err(error),
            Err(error)
                if error.downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                if previous.exists() {
                    (read_config(&previous)?, true)
                } else {
                    (Self::default(), false)
                }
            }
            Err(error) => {
                // Do not replace unreadable settings with an empty library.
                if !previous.exists() {
                    return Err(error);
                }
                let recovered = read_config(&previous)?;
                let archive = path.with_extension("json.corrupt");
                if !archive.exists() {
                    atomic_copy(path, &archive)?;
                }
                (recovered, true)
            }
        };
        let migration = config.schema_version < CONFIG_SCHEMA_VERSION
            || config.library.iter().any(|item| item.kind == Kind::Hlsl);
        if migration {
            // An immutable snapshot preserves removed records and preferences.
            let backup = path.with_extension("json.pre-hlsl-removal");
            let source = if recovered { &previous } else { path };
            if source.exists() && !backup.exists() {
                atomic_copy(source, &backup)?;
            }
        }
        config.schema_version = CONFIG_SCHEMA_VERSION;
        let sanitized = config.sanitize();
        let changed = config.remove_starter_wallpapers() || sanitized;
        if migration || changed || recovered {
            config.save_to(path)?;
        }
        Ok(config)
    }

    /// Normalize and validate persisted settings to guard against tampered or
    /// non-finite values without discarding offline external-drive items.
    fn sanitize(&mut self) -> bool {
        let mut changed = false;
        let clamped_volume = self.volume.min(100);
        if clamped_volume != self.volume {
            self.volume = clamped_volume;
            changed = true;
        }
        let clean_gain = if self.audio_gain.is_finite() {
            self.audio_gain.clamp(0.0, 3.0)
        } else {
            1.0
        };
        if (clean_gain - self.audio_gain).abs() > f32::EPSILON || !self.audio_gain.is_finite() {
            self.audio_gain = clean_gain;
            changed = true;
        }
        let clean_speed = if self.shader_speed.is_finite() {
            self.shader_speed.clamp(0.1, 3.0)
        } else {
            1.0
        };
        if (clean_speed - self.shader_speed).abs() > f32::EPSILON || !self.shader_speed.is_finite()
        {
            self.shader_speed = clean_speed;
            changed = true;
        }
        let clean_apps = normalize_pause_apps(self.pause_apps.clone());
        if clean_apps != self.pause_apps { self.pause_apps = clean_apps; changed = true; }
        let clean_rotation = self.rotation_minutes.min(1440);
        if clean_rotation != self.rotation_minutes {
            self.rotation_minutes = clean_rotation;
            changed = true;
        }
        let before_lib = self.library.len();
        self.library.retain_mut(|item| {
            if item.kind == Kind::Hlsl || !validate_safe_id(&item.id) {
                return false;
            }
            let trimmed: String = item.title.trim().chars().take(100).collect();
            if trimmed.is_empty() {
                return false;
            }
            if trimmed != item.title {
                item.title = trimmed;
                changed = true;
            }
            let valid_fps = item
                .fps
                .filter(|fps| fps.is_finite() && *fps > 0.0 && *fps <= 240.0);
            if valid_fps != item.fps {
                item.fps = valid_fps;
                changed = true;
            }
            if item.kind == Kind::Builtin {
                if item.path.is_some() {
                    item.path = None;
                    changed = true;
                }
            } else {
                let Some(path) = item.path.as_deref() else {
                    return false;
                };
                if !is_safe_syntactic_local_path(path)
                    || Kind::from_path(path).ok() != Some(item.kind)
                {
                    return false;
                }
            }
            if let Some(thumb) = item.thumbnail.as_deref()
                && validate_thumbnail_path(thumb).is_none()
            {
                item.thumbnail = None;
                changed = true;
            }
            true
        });
        if self.library.len() != before_lib {
            changed = true;
        }
        let before_playlist = self.playlist.len();
        let mut seen = std::collections::HashSet::new();
        self.playlist.retain(|id| self.library.iter().any(|item| item.id == *id) && seen.insert(id.clone()));
        changed |= before_playlist != self.playlist.len();
        let clean_schedule = self.clean_schedule(self.daily_schedule.clone());
        if clean_schedule != self.daily_schedule { self.daily_schedule = clean_schedule; changed = true; }
        let old_video = self.video_preferences.clone();
        self.video_preferences.retain(|id, p| {
            *p = p.cleaned();
            self.library.iter().any(|item| item.id == *id && item.kind.video()) && *p != VideoPreferences::default()
        });
        changed |= old_video != self.video_preferences;
        let old_lists = self.saved_playlists.clone();
        self.saved_playlists.retain(|name, ids| {
            let mut seen = std::collections::HashSet::new();
            ids.retain(|id| self.library.iter().any(|item| item.id == *id) && seen.insert(id.clone()));
            !ids.is_empty() && valid_playlist_name(name)
        });
        while self.saved_playlists.len() > 32 { self.saved_playlists.pop_last(); }
        changed |= old_lists != self.saved_playlists;
        let before_assign = self.assignments.len();
        self.assignments.retain(|display, id| {
            !display.is_empty()
                && display.len() <= 128
                && !display.contains('\0')
                && validate_safe_id(id)
                && self.library.iter().any(|item| item.id == *id)
        });
        if self.assignments.len() != before_assign {
            changed = true;
        }
        if !self.current.is_empty()
            && (!validate_safe_id(&self.current)
                || !self.library.iter().any(|item| item.id == self.current))
        {
            self.current.clear();
            changed = true;
        }
        changed
    }

    fn remove_starter_wallpapers(&mut self) -> bool {
        let old_len = self.library.len();
        let old_current = self.current.clone();
        let old_assignments = self.assignments.len();
        self.library.retain(|item| {
            !(item.path.is_none() && REMOVED_STARTER_WALLPAPERS.contains(&item.id.as_str()))
        });
        self.assignments
            .retain(|_, id| self.library.iter().any(|item| item.id == *id));
        if !self.current.is_empty()
            && !self.library.iter().any(|item| item.id == self.current)
            && REMOVED_STARTER_WALLPAPERS.contains(&self.current.as_str())
        {
            self.current.clear();
        }
        old_len != self.library.len()
            || old_current != self.current
            || old_assignments != self.assignments.len()
    }

    /// User-initiated export; never overwrite arbitrary existing files.
    pub fn export_backup(&self, path: &Path) -> Result<()> {
        anyhow::ensure!(path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")), "Choose a .json backup filename");
        let directory = path.parent().context("Choose a backup folder")?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer_pretty(&mut file, self)?;
        anyhow::ensure!(file.as_file().metadata()?.len() <= MAX_CONFIG_BYTES, "Settings are too large");
        file.as_file().sync_all()?;
        file.persist_noclobber(path).context("Backup file already exists; choose a new name")?;
        Ok(())
    }

    /// Parse a backup without writing to it, rejecting missing media rather than silently losing entries.
    pub fn read_backup(path: &Path) -> Result<Self> {
        let safe = validate_local_file(path, Some(MAX_CONFIG_BYTES))?;
        let file = File::open(&safe)?;
        let value: serde_json::Value = serde_json::from_reader(file.take(MAX_CONFIG_BYTES + 1))?;
        anyhow::ensure!(value.get("library").is_some_and(serde_json::Value::is_array), "Not a Lunareth configuration backup");
        let version = value.get("schema_version").and_then(serde_json::Value::as_u64).context("Missing backup schema")?;
        anyhow::ensure!(version <= u64::from(CONFIG_SCHEMA_VERSION), "Backup is from a newer version");
        let mut config: Self = serde_json::from_value(value)?;
        let before = config.library.len();
        config.sanitize();
        anyhow::ensure!(config.library.len() == before, "Backup contains invalid or unsupported wallpapers");
        for item in &config.library {
            if let Some(path) = &item.path { validate_local_file(path, None).context("An original wallpaper file in this backup is missing")?; }
        }
        config.schema_version = CONFIG_SCHEMA_VERSION;
        Ok(config)
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&config_path()?)
    }

    fn save_to(&self, path: &Path) -> Result<()> {
        let directory = path.parent().context("Missing settings directory")?;
        fs::create_dir_all(directory)?;
        // Rotate only a readable previous configuration, never damaged bytes.
        match read_config(path) {
            Ok(_) => atomic_copy(path, &path.with_extension("json.bak"))?,
            Err(error) if error.is::<UnsupportedSchema>() => return Err(error),
            Err(_) => {}
        }
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer_pretty(&mut file, self)?;
        anyhow::ensure!(
            file.as_file().metadata()?.len() <= MAX_CONFIG_BYTES,
            "Settings are too large"
        );
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
}

#[derive(Debug)]
struct UnsupportedSchema;

impl std::fmt::Display for UnsupportedSchema {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Settings were created by a newer Lunareth version. Update before opening them.")
    }
}

impl std::error::Error for UnsupportedSchema {}

fn read_config(path: &Path) -> Result<Config> {
    let file = File::open(path)?;
    anyhow::ensure!(file.metadata()?.len() <= MAX_CONFIG_BYTES, "Settings are too large");
    let value: serde_json::Value = serde_json::from_reader(file)?;
    if value.get("schema_version").and_then(serde_json::Value::as_u64)
        .is_some_and(|version| version > u64::from(CONFIG_SCHEMA_VERSION))
    {
        return Err(UnsupportedSchema.into());
    }
    Ok(serde_json::from_value(value)?)
}

fn atomic_copy(source: &Path, destination: &Path) -> Result<()> {
    let mut input = File::open(source)?;
    let directory = destination.parent().context("Missing backup directory")?;
    let mut output = tempfile::NamedTempFile::new_in(directory)?;
    std::io::copy(&mut input, &mut output)?;
    output.as_file().sync_all()?;
    output.persist(destination)?;
    Ok(())
}

pub fn config_dir() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("LUNARETH_CONFIG_DIR") {
        anyhow::ensure!(
            !path.is_empty() && !has_control_or_nul(&path),
            "Invalid LUNARETH_CONFIG_DIR"
        );
        return Ok(path.into());
    }
    Ok(
        PathBuf::from(std::env::var_os("APPDATA").context("APPDATA is unavailable")?)
            .join("Lunareth"),
    )
}

pub fn config_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("config.json"))
}

pub fn logs_dir() -> Result<PathBuf> {
    Ok(config_dir()?.join("logs"))
}

/// Append a bounded diagnostic log line (`<= 1 MiB` before `.old` rotation).
pub fn append_log(file_name: &str, level: &str, message: &str) {
    if file_name.is_empty() || file_name.contains(['\\', '/', ':', '\0']) {
        return;
    }
    let Ok(dir) = logs_dir() else {
        return;
    };
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join(file_name);
    if fs::metadata(&path).is_ok_and(|meta| meta.len() > 1_000_000) {
        let _ = fs::rename(&path, dir.join(format!("{file_name}.old")));
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let clean: String = redact_user_paths(message)
        .chars()
        .map(|ch| if ch == '\r' || ch == '\n' { ' ' } else { ch })
        .take(2000)
        .collect();
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "[{secs}] [{level}] {clean}");
    }
}

/// Redact Windows paths, account names, and `%USERPROFILE%` paths before logging or sharing.
pub fn redact_user_paths(text: &str) -> String {
    let mut out = redact_windows_paths(text);
    if let Ok(profile) = std::env::var("USERPROFILE")
        && !profile.is_empty()
    {
        out = replace_ascii_case_insensitive(&out, &profile, "%USERPROFILE%");
    }
    if let Ok(username) = std::env::var("USERNAME")
        && username.len() >= 2
    {
        out = replace_ascii_case_insensitive(&out, &username, "<user>");
    }
    out
}

fn is_path_boundary(bytes: &[u8], index: usize) -> bool {
    index == 0 || (!bytes[index - 1].is_ascii_alphanumeric() && bytes[index - 1] != b'_')
}

fn starts_windows_path(bytes: &[u8], index: usize) -> bool {
    if !is_path_boundary(bytes, index) {
        return false;
    }
    if index + 2 < bytes.len()
        && bytes[index].is_ascii_alphabetic()
        && bytes[index + 1] == b':'
        && matches!(bytes[index + 2], b'\\' | b'/')
    {
        return true;
    }
    if index + 2 < bytes.len()
        && bytes[index] == b'\\'
        && bytes[index + 1] == b'\\'
        && !bytes[index + 2].is_ascii_whitespace()
    {
        return true;
    }
    for variable in ["%USERPROFILE%", "%APPDATA%", "%LOCALAPPDATA%"] {
        let variable = variable.as_bytes();
        let after = index + variable.len();
        if bytes.len() > after
            && bytes[index..after].eq_ignore_ascii_case(variable)
            && matches!(bytes[after], b'\\' | b'/')
        {
            return true;
        }
    }
    false
}

fn redact_windows_paths(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < bytes.len() {
        if starts_windows_path(bytes, index) {
            let mut end = index;
            while end < bytes.len() {
                let ch = text[end..].chars().next().unwrap();
                if ch == '\r' || ch == '\n' || matches!(ch, '"' | '\'' | '<' | '>' | '|' | '*') {
                    break;
                }
                end += ch.len_utf8();
            }
            let mut trimmed = end;
            while trimmed > index {
                let ch = text[..trimmed].chars().next_back().unwrap();
                if matches!(ch, '.' | ',' | ';' | ':' | ')' | ']' | '}' | '!') {
                    trimmed -= ch.len_utf8();
                } else {
                    break;
                }
            }
            out.push_str("<path>");
            out.push_str(&text[trimmed..end]);
            index = end;
            continue;
        }
        let ch = text[index..].chars().next().unwrap();
        out.push(ch);
        index += ch.len_utf8();
    }
    out
}

fn replace_ascii_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() || !needle.is_ascii() {
        return haystack.replace(needle, replacement);
    }
    let hay_bytes = haystack.as_bytes();
    let needle_bytes = needle.as_bytes();
    if hay_bytes.len() < needle_bytes.len() {
        return haystack.to_owned();
    }
    let mut result = String::with_capacity(haystack.len());
    let mut i = 0;
    while i <= hay_bytes.len() - needle_bytes.len() {
        if haystack.is_char_boundary(i)
            && haystack.is_char_boundary(i + needle_bytes.len())
            && hay_bytes[i..i + needle_bytes.len()].eq_ignore_ascii_case(needle_bytes)
        {
            result.push_str(replacement);
            i += needle_bytes.len();
        } else {
            let ch = haystack[i..].chars().next().unwrap();
            result.push(ch);
            i += ch.len_utf8();
        }
    }
    result.push_str(&haystack[i..]);
    result
}

fn read_windows_reg_string(subkey: &[u16], value_name: &[u16]) -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::PCWSTR;

    let mut size = 0u32;
    // SAFETY: Querying registry buffer size with null output pointer.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value_name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
    };
    if status.is_err() || size < 2 {
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    // SAFETY: Buffer is sized to `size` bytes returned by RegGetValueW.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value_name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status.is_err() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let val = String::from_utf16_lossy(&buf[..len]).trim().to_owned();
    (!val.is_empty()).then_some(val)
}

fn read_windows_reg_dword(subkey: &[u16], value_name: &[u16]) -> Option<u32> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::PCWSTR;

    let mut value = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `value` is a valid 4-byte stack buffer matching RRF_RT_REG_DWORD.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value_name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(value)
}

fn windows_version_summary() -> String {
    let subkey: Vec<u16> = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\0"
        .encode_utf16()
        .collect();
    let product_name =
        read_windows_reg_string(&subkey, &"ProductName\0".encode_utf16().collect::<Vec<_>>())
            .unwrap_or_else(|| "Windows".to_owned());
    let display_ver = read_windows_reg_string(
        &subkey,
        &"DisplayVersion\0".encode_utf16().collect::<Vec<_>>(),
    );
    let build = read_windows_reg_string(
        &subkey,
        &"CurrentBuildNumber\0".encode_utf16().collect::<Vec<_>>(),
    )
    .or_else(|| {
        read_windows_reg_string(
            &subkey,
            &"CurrentBuild\0".encode_utf16().collect::<Vec<_>>(),
        )
    });
    let ubr = read_windows_reg_dword(&subkey, &"UBR\0".encode_utf16().collect::<Vec<_>>());
    let build_str = match (build, ubr) {
        (Some(b), Some(u)) => format!("build {b}.{u}"),
        (Some(b), None) => format!("build {b}"),
        _ => "unknown build".to_owned(),
    };
    match display_ver {
        Some(ver) => format!(
            "{product_name} {ver} ({build_str}, {})",
            std::env::consts::ARCH
        ),
        None => format!("{product_name} ({build_str}, {})", std::env::consts::ARCH),
    }
}

fn tail_lines_from_text(text: &str, limit: usize) -> Vec<String> {
    let mut lines: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(redact_user_paths)
        .collect();
    if lines.len() > limit {
        lines.drain(0..lines.len() - limit);
    }
    lines
}

fn tail_log_lines(path: &Path, limit: usize) -> Vec<String> {
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    tail_lines_from_text(&String::from_utf8_lossy(&bytes), limit)
}

fn latest_setup_log() -> Option<(String, Vec<String>)> {
    const MAX_SETUP_LOG_BYTES: u64 = 2 * 1024 * 1024;
    let temp_dir = std::env::temp_dir();
    let entries = fs::read_dir(&temp_dir).ok()?;
    let mut candidates: Vec<(SystemTime, PathBuf, String)> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("Setup Log ") || !name.ends_with(".txt") {
                return None;
            }
            let metadata = entry.metadata().ok()?;
            if !metadata.is_file() || metadata.len() > MAX_SETUP_LOG_BYTES {
                return None;
            }
            Some((metadata.modified().ok()?, entry.path(), name))
        })
        .collect();
    candidates.sort_by_key(|left| std::cmp::Reverse(left.0));
    for (_, path, name) in candidates {
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        if !text.to_ascii_lowercase().contains("lunareth") {
            continue;
        }
        let lines = tail_lines_from_text(&text, 15);
        if !lines.is_empty() {
            return Some((name, lines));
        }
    }
    None
}

/// Build a privacy-safe diagnostic report (redacting usernames/paths and omitting library files)
/// ready to paste into Discord or GitHub Issues.
pub fn build_support_report(version: &str, snapshot: Option<&Snapshot>) -> String {
    let mut out = String::new();
    out.push_str("Lunareth Diagnostic Report\n");
    out.push_str("===========================\n");
    out.push_str(&format!(
        "App Version : v{version} (installed: {})\n",
        updater::is_installed_copy()
    ));
    out.push_str(&format!("OS          : {}\n", windows_version_summary()));

    if let Some(snap) = snapshot {
        let err = snap
            .telemetry
            .error
            .as_deref()
            .map(redact_user_paths)
            .unwrap_or_else(|| "none".to_owned());
        out.push_str(&format!(
            "Daemon      : {} (error: {err})\n",
            snap.telemetry.status
        ));
        out.push_str(&format!(
            "Settings    : fps={:?}, scaling={:?}, paused={}, audio_reactive={}, rotation_minutes={}, shuffle={}, auto_update={}, startup={}, library_items={}\n",
            snap.config.fps,
            snap.config.scaling,
            snap.config.paused,
            snap.config.audio_reactive,
            snap.config.rotation_minutes,
            snap.config.shuffle,
            snap.config.auto_update,
            snap.startup,
            snap.config.library.len()
        ));
        if snap.displays.is_empty() {
            out.push_str("Displays    : none reported\n");
        } else {
            let summary: Vec<String> = snap
                .displays
                .iter()
                .map(|d| {
                    format!(
                        "{}x{} @ {} DPI{}",
                        d.width,
                        d.height,
                        d.dpi,
                        if d.primary { " (primary)" } else { "" }
                    )
                })
                .collect();
            out.push_str(&format!("Displays    : {}\n", summary.join(", ")));
        }
    } else {
        out.push_str("Daemon      : not connected\n");
    }

    if let Ok(dir) = logs_dir() {
        for file_name in ["studio.log", "daemon.log"] {
            let lines = tail_log_lines(&dir.join(file_name), 25);
            out.push_str(&format!(
                "\n--- {file_name} (last {} lines) ---\n",
                lines.len()
            ));
            if lines.is_empty() {
                out.push_str("(empty)\n");
            } else {
                for line in lines {
                    out.push_str(&line);
                    out.push('\n');
                }
            }
        }
    }

    if let Some((name, lines)) = latest_setup_log() {
        out.push_str(&format!("\n--- {name} (last {} lines) ---\n", lines.len()));
        for line in lines {
            out.push_str(&line);
            out.push('\n');
        }
    }

    redact_user_paths(&out)
}

/// Strip Windows verbatim (`\\?\`) and verbatim UNC prefixes for clean paths.
pub fn regular_path(path: &Path) -> PathBuf {
    let units: Vec<_> = path.as_os_str().encode_wide().collect();
    const UNC: &[u16] = &[92, 92, 63, 92, 85, 78, 67, 92];
    const VERBATIM: &[u16] = &[92, 92, 63, 92];
    if let Some(rest) = units.strip_prefix(UNC) {
        let name: Vec<_> = [92, 92].into_iter().chain(rest.iter().copied()).collect();
        PathBuf::from(std::ffi::OsString::from_wide(&name))
    } else if let Some(rest) = units.strip_prefix(VERBATIM)
        && rest.get(1) == Some(&(b':' as u16))
    {
        PathBuf::from(std::ffi::OsString::from_wide(rest))
    } else {
        path.to_owned()
    }
}

pub fn validate_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn has_control_or_nul(value: &std::ffi::OsStr) -> bool {
    value.encode_wide().any(|unit| unit < 0x20 || unit == 0x7F)
}

fn has_ads_colon(path: &Path) -> bool {
    let units: Vec<_> = path.as_os_str().encode_wide().collect();
    let skip = if units.len() >= 2
        && units[0] < 128
        && (units[0] as u8).is_ascii_alphabetic()
        && units[1] == u16::from(b':')
    {
        2
    } else {
        0
    };
    units[skip..].contains(&u16::from(b':'))
}

fn is_drive_rooted(path: &Path) -> bool {
    let units: Vec<_> = path.as_os_str().encode_wide().collect();
    units.len() >= 3
        && units[0] < 128
        && (units[0] as u8).is_ascii_alphabetic()
        && units[1] == u16::from(b':')
        && (units[2] == u16::from(b'\\') || units[2] == u16::from(b'/'))
}

fn is_safe_syntactic_local_path(path: &Path) -> bool {
    if path.as_os_str().is_empty() || has_control_or_nul(path.as_os_str()) {
        return false;
    }
    let clean = regular_path(path);
    if !is_drive_rooted(&clean) || has_ads_colon(&clean) {
        return false;
    }
    !clean
        .components()
        .any(|component| matches!(component, Component::ParentDir))
}

/// Canonicalize and validate that `path` points to a non-empty local regular
/// file (no UNC shares, Windows device namespaces, or Alternate Data Streams).
pub fn validate_local_file(path: &Path, max_bytes: Option<u64>) -> Result<PathBuf> {
    if path.as_os_str().is_empty() {
        bail!("File path is empty");
    }
    if has_control_or_nul(path.as_os_str()) {
        bail!("File path contains invalid control characters");
    }
    let units: Vec<_> = path.as_os_str().encode_wide().collect();
    const DEVICE: &[u16] = &[92, 92, 46, 92];
    const VERBATIM_UNC: &[u16] = &[92, 92, 63, 92, 85, 78, 67, 92];
    const DOUBLE_SLASH: &[u16] = &[92, 92];
    if units.starts_with(DEVICE)
        || units.starts_with(VERBATIM_UNC)
        || units.starts_with(DOUBLE_SLASH) && !units.starts_with(&[92, 92, 63, 92])
    {
        bail!("Network and device paths are not supported");
    }
    let stripped_input = regular_path(path);
    if has_ads_colon(&stripped_input) {
        bail!("Alternate data streams are not allowed");
    }
    let canonical = fs::canonicalize(path)
        .with_context(|| format!("The file is unavailable: {}", path.display()))?;
    let canon_units: Vec<_> = canonical.as_os_str().encode_wide().collect();
    if canon_units.starts_with(VERBATIM_UNC) {
        bail!("Network (UNC) paths are not supported");
    }
    let clean = regular_path(&canonical);
    if !is_drive_rooted(&clean) || has_ads_colon(&clean) {
        bail!("Only local drive file paths are supported");
    }
    let meta = fs::metadata(&clean)?;
    if !meta.is_file() {
        bail!("The selected path is not a regular file");
    }
    if meta.len() == 0 {
        bail!("The file is empty");
    }
    if let Some(limit) = max_bytes
        && meta.len() > limit
    {
        bail!("File exceeds the maximum allowed size of {limit} bytes");
    }
    Ok(clean)
}

/// Validate that a thumbnail path stays strictly inside `<config_dir>/thumbnails`.
pub fn validate_thumbnail_path(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() || has_control_or_nul(path.as_os_str()) {
        return None;
    }
    let thumb_dir = config_dir().ok()?.join("thumbnails");
    let file_name = path.file_name()?;
    let ext = path.extension().and_then(|e| e.to_str())?;
    if !ext.eq_ignore_ascii_case("png") {
        return None;
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    let candidate = thumb_dir.join(file_name);
    if path != candidate {
        return None;
    }
    if candidate.exists() {
        let canon_dir = fs::canonicalize(&thumb_dir).ok()?;
        let canon_file = fs::canonicalize(&candidate).ok()?;
        if canon_file.parent()? != canon_dir.as_path() || !fs::metadata(&canon_file).ok()?.is_file()
        {
            return None;
        }
    }
    Some(candidate)
}

/// Resolve a trusted Windows executable inside `%SystemRoot%\System32` or `%SystemRoot%`.
pub fn system_executable(name: &str) -> Result<PathBuf> {
    if name.is_empty() || name.contains(['\\', '/', ':', '\0']) || name == "." || name == ".." {
        bail!("Invalid system executable name");
    }
    let root = std::env::var_os("SystemRoot").context("SystemRoot is unavailable")?;
    let root_path = PathBuf::from(&root);
    if !root_path.is_dir() {
        bail!("SystemRoot directory is invalid");
    }
    for candidate in [root_path.join("System32").join(name), root_path.join(name)] {
        if let Ok(validated) = validate_local_file(&candidate, None) {
            return Ok(validated);
        }
    }
    bail!("Windows system executable {name} is unavailable")
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Telemetry {
    pub cpu: Option<f64>,
    pub gpu: Option<f64>,
    pub vram_mb: Option<f64>,
    pub ram_mb: Option<f64>,
    #[serde(default)]
    pub private_mb: Option<f64>,
    #[serde(default)]
    pub memory_trims: u64,
    #[serde(default)]
    pub peak_private_mb: Option<f64>,
    #[serde(default)]
    pub adaptive_scale: Option<f32>,
    pub audio: [f32; 4],
    pub status: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Snapshot {
    pub config: Config,
    pub displays: Vec<Display>,
    pub telemetry: Telemetry,
    pub startup: bool,
}

#[derive(Debug, Deserialize, Serialize)]
pub enum Command {
    Status,
    Apply { id: String, display: String },
    Import(Vec<PathBuf>),
    Rename { id: String, title: String },
    Favorite(String),
    Remove(String),
    Pause(bool),
    Next,
    SetVolume(u8),
    SetMuted(bool),
    SetFps(Fps),
    SetPerformance(PerformanceProfile),
    SetPlaylist(Vec<String>),
    SetSchedule(BTreeMap<u16, String>),
    RestoreBackup(PathBuf),
    SavePlaylist(String),
    LoadPlaylist(String),
    DeletePlaylist(String),
    SetVideoPreferences { id: String, settings: VideoPreferences },
    SetScaling(Scaling),
    SetAudio(bool),
    SetAudioGain(f32),
    SetShaderSpeed(f32),
    SetShaderColor([u8; 3]),
    SetStartup(bool),
    SetHotkey(bool),
    SetFullscreenPause(bool),
    SetBatteryPause(bool),
    SetPauseApps(Vec<String>),
    SetAutoUpdate(bool),
    SetAutoTrimMemory(bool),
    SetHoverPreviews(bool),
    SetRotation(u32),
    SetShuffle(bool),
    ResetSettings,
    ClearAssignment(String),
    Exit,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Reply {
    pub snapshot: Snapshot,
    pub message: Option<String>,
    pub error: Option<String>,
}

fn pipe_name() -> Result<String> {
    let name = std::env::var("LUNARETH_PIPE_NAME").unwrap_or_else(|_| PIPE_NAME.to_string());
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
        || name.contains("..")
    {
        bail!("Invalid LUNARETH_PIPE_NAME");
    }
    Ok(name)
}

pub fn listen() -> Result<interprocess::local_socket::Listener> {
    Ok(ListenerOptions::new()
        .name(pipe_name()?.to_ns_name::<GenericNamespaced>()?)
        .create_sync()?)
}

pub fn send(command: &Command) -> Result<Reply> {
    let name = pipe_name()?.to_ns_name::<GenericNamespaced>()?;
    let deadline = Instant::now() + Duration::from_millis(1500);
    let stream = loop {
        match Stream::connect(name.clone()) {
            Ok(stream) => break stream,
            Err(error)
                if (error.raw_os_error() == Some(231)
                    || error.kind() == std::io::ErrorKind::WouldBlock)
                    && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(error.into()),
        }
    };
    write_message(&stream, command)?;
    read_message(&stream)
}

pub fn read_message<T: DeserializeOwned>(stream: &Stream) -> Result<T> {
    let mut line = Vec::new();
    BufReader::new(stream.take(MAX_MESSAGE)).read_until(b'\n', &mut line)?;
    if line.last() != Some(&b'\n') {
        bail!("Incomplete or oversized IPC message");
    }
    Ok(serde_json::from_slice(&line)?)
}

pub fn write_message<T: Serialize>(mut stream: &Stream, message: &T) -> Result<()> {
    let mut data = serde_json::to_vec(message)?;
    if data.len() as u64 >= MAX_MESSAGE {
        bail!("IPC message exceeds the size limit");
    }
    data.push(b'\n');
    stream.write_all(&data)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn performance_and_playlist_are_backward_compatible() {
        let config: Config = serde_json::from_str(r#"{"volume":42,"fps":"Sixty"}"#).unwrap();
        assert_eq!(config.performance, PerformanceProfile::Custom);
        assert_eq!(config.fps, Fps::Sixty);
        assert!(config.playlist.is_empty());
        assert_eq!(config.volume, 42);
        assert_eq!(PerformanceProfile::Eco.fps_cap(false), 15.0);
        assert_eq!(PerformanceProfile::Balanced.fps_cap(false), 30.0);
        assert_eq!(PerformanceProfile::Quality.fps_cap(true), 60.0);
        let roundtrip: Config = serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        assert_eq!(roundtrip.fps, Fps::Sixty);
    }

    #[test]
    fn rotation_playlist_limits_next_and_shuffle() {
        let mut config = Config::default();
        for id in ["a", "b", "c"] {
            config.library.push(Wallpaper {
                id: id.into(), title: id.into(), kind: Kind::Mp4,
                path: Some(PathBuf::from(format!("C:/Wallpapers/{id}.mp4"))),
                favorite: false, width: 1920, height: 1080, fps: Some(30.0), thumbnail: None,
            });
        }
        config.playlist = vec!["c".into(), "a".into()];
        assert_eq!(config.rotation_count(), 2);
        assert_eq!(config.next_after("c", false, 0).as_deref(), Some("a"));
        assert_eq!(config.next_after("a", true, 123).as_deref(), Some("c"));
        assert_eq!(config.next_after("b", false, 0).as_deref(), Some("c"));
    }

    #[test]
    fn safe_id_and_regular_path() {
        assert!(validate_safe_id("wall-123_abc"));
        assert!(!validate_safe_id(""));
        assert!(!validate_safe_id("../evil"));
        assert!(!validate_safe_id("a/b"));
        assert!(!validate_safe_id("a\\b"));
        assert_eq!(
            regular_path(Path::new(r"\\?\C:\Wallpapers\a.mp4")),
            PathBuf::from(r"C:\Wallpapers\a.mp4")
        );
    }

    #[test]
    fn validate_local_file_rejects_device_unc_and_ads() {
        assert!(validate_local_file(Path::new(""), None).is_err());
        assert!(validate_local_file(Path::new(r"\\.\NUL"), None).is_err());
        assert!(validate_local_file(Path::new(r"\\server\share\a.mp4"), None).is_err());
        assert!(validate_local_file(Path::new(r"C:\test.mp4:stream"), None).is_err());

        let mut tmp = tempfile::NamedTempFile::new().unwrap();
        writeln!(tmp, "hello").unwrap();
        let ok = validate_local_file(tmp.path(), Some(1024)).unwrap();
        assert!(ok.is_file());
        assert!(validate_local_file(tmp.path(), Some(1)).is_err());
    }

    #[test]
    fn config_sanitize_clamps_nan_and_drops_bad_items() {
        let mut config = Config {
            volume: 250,
            audio_gain: f32::NAN,
            shader_speed: f32::INFINITY,
            current: "../bad".into(),
            library: vec![
                Wallpaper {
                    id: "../bad".into(),
                    title: "bad".into(),
                    kind: Kind::Wgsl,
                    path: Some(PathBuf::from(r"C:\good.wgsl")),
                    favorite: false,
                    width: 1920,
                    height: 1080,
                    fps: None,
                    thumbnail: None,
                },
                Wallpaper {
                    id: "good-1".into(),
                    title: "  Valid  ".into(),
                    kind: Kind::Wgsl,
                    path: Some(PathBuf::from(r"C:\good.wgsl")),
                    favorite: true,
                    width: 1920,
                    height: 1080,
                    fps: Some(f32::NAN),
                    thumbnail: Some(PathBuf::from(r"C:\Windows\System32\evil.png")),
                },
            ],
            ..Default::default()
        };
        assert!(config.sanitize());
        assert_eq!(config.volume, 100);
        assert_eq!(config.audio_gain, 1.0);
        assert_eq!(config.shader_speed, 1.0);
        assert!(config.current.is_empty());
        assert_eq!(config.library.len(), 1);
        assert_eq!(config.library[0].title, "Valid");
        assert_eq!(config.library[0].fps, None);
        assert_eq!(config.library[0].thumbnail, None);
    }

    #[test]
    fn legacy_hlsl_is_removed_without_losing_video_settings() {
        let legacy = serde_json::json!({
            "library": [
                {"id":"old","title":"Old","kind":"Hlsl","path":"C:\\old.hlsl","favorite":true,"width":1920,"height":1080,"fps":null,"thumbnail":null},
                {"id":"keep","title":"Keep","kind":"Mp4","path":"C:\\keep.mp4","favorite":true,"width":1920,"height":1080,"fps":30,"thumbnail":null}
            ],
            "current":"old", "assignments":{"display1":"old","display2":"keep"},
            "volume":42, "rotation_minutes":15
        });
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let old_bytes = serde_json::to_vec(&legacy).unwrap();
        fs::write(&path, &old_bytes).unwrap();
        let config = Config::load_from(&path).unwrap();
        assert_eq!(config.schema_version, CONFIG_SCHEMA_VERSION);
        assert_eq!(fs::read(path.with_extension("json.pre-hlsl-removal")).unwrap(), old_bytes);
        assert_eq!(read_config(&path).unwrap().library.len(), 1);
        assert_eq!(config.library.len(), 1);
        assert!(config.library[0].favorite);
        assert_eq!(config.library[0].id, "keep");
        assert!(config.current.is_empty());
        assert!(!config.assignments.contains_key("display1"));
        assert_eq!(config.assignments["display2"], "keep");
        assert_eq!(config.volume, 42);
        assert_eq!(config.rotation_minutes, 15);
        assert!(Kind::from_path(Path::new("old.hlsl")).is_err());
    }

    #[test]
    fn recovery_restores_last_good_config_and_preserves_corrupt_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut config = Config::default();
        config.volume = 44;
        config.save_to(&path).unwrap();
        config.volume = 65;
        config.save_to(&path).unwrap();
        fs::write(&path, b"broken").unwrap();
        let recovered = Config::load_from(&path).unwrap();
        assert_eq!(recovered.volume, 44);
        assert_eq!(read_config(&path).unwrap().volume, 44);
        assert_eq!(fs::read(path.with_extension("json.corrupt")).unwrap(), b"broken");
    }

    #[test]
    fn future_schema_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let raw = r#"{"schema_version":999,"library":[{"kind":"NewFormat"}]}"#;
        fs::write(&path, raw).unwrap();
        assert!(Config::load_from(&path).is_err());
        assert!(Config::default().save_to(&path).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), raw);
    }

    #[test]
    fn next_after_rotates_and_shuffles_without_repeating_current() {
        let item = |id: &str| Wallpaper {
            id: id.into(),
            title: id.into(),
            kind: Kind::Builtin,
            path: None,
            favorite: false,
            width: 1920,
            height: 1080,
            fps: None,
            thumbnail: None,
        };
        let mut config = Config {
            library: vec![item("a"), item("b"), item("c")],
            current: "a".into(),
            ..Default::default()
        };
        assert_eq!(config.next_after("a", false, 0).as_deref(), Some("b"));
        assert_eq!(config.next_after("c", false, 0).as_deref(), Some("a"));
        assert_eq!(config.next_after("a", true, 0).as_deref(), Some("b"));
        assert_eq!(config.next_after("a", true, 1).as_deref(), Some("c"));
        assert_eq!(config.next_after("b", true, 0).as_deref(), Some("c"));
        config.rotation_minutes = 99_999;
        assert!(config.sanitize());
        assert_eq!(config.rotation_minutes, 1440);
    }

    #[test]
    fn config_defaults_and_config_path() {
        let cfg = Config::default();
        assert_eq!(cfg.schema_version, CONFIG_SCHEMA_VERSION);
        let parsed: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(parsed.schema_version, 0);
        let path = config_path().unwrap();
        assert_eq!(
            path.file_name().and_then(|n| n.to_str()),
            Some("config.json")
        );
    }

    #[test]
    fn redact_user_paths_hides_drive_unc_and_env_paths() {
        let drive = redact_user_paths(r"proxy failed for D:\Private Folder\Secret Movie.mp4");
        assert!(!drive.contains("Private"));
        assert!(!drive.contains("Secret"));
        assert!(drive.contains("<path>"));

        let unc = redact_user_paths(r"open \\server\share\Private\film.mp4 failed");
        assert!(!unc.contains("Private"));
        assert!(!unc.contains("film.mp4"));

        let env = redact_user_paths(r"cache %LOCALAPPDATA%\Lunareth\Private.mp4");
        assert!(!env.contains("Private"));
    }

    #[test]
    fn support_report_redacts_username_and_userprofile() {
        let mut snap = Snapshot::default();
        snap.config.library.push(Wallpaper {
            id: "secret-id".into(),
            title: "MyPrivateVideoTitle".into(),
            kind: Kind::Mp4,
            path: Some(PathBuf::from("C:\\SecretFolder\\PrivateMovie.mp4")),
            favorite: false,
            width: 1920,
            height: 1080,
            fps: Some(60.0),
            thumbnail: None,
        });
        snap.telemetry.status = "Wallpaper playing".into();
        let report = build_support_report("0.1.3", Some(&snap));
        assert!(report.contains("App Version : v0.1.3"));
        assert!(!report.contains("MyPrivateVideoTitle"));
        assert!(!report.contains("PrivateMovie.mp4"));
        if let Ok(user) = std::env::var("USERNAME")
            && user.len() >= 2
        {
            assert!(!report.to_lowercase().contains(&user.to_lowercase()));
        }
    }
}

#[cfg(test)]
mod pause_rule_tests {
    use super::*;
    #[test]
    fn rules_are_exact_bounded_and_deduplicated() {
        assert_eq!(normalize_pause_apps(vec![" Game.EXE ".into(), "game.exe".into(), "a/b.exe".into(), "*.exe".into(), "explorer.exe".into(), "foo".into()]), vec!["game.exe".to_string()]);
        assert_eq!(normalize_pause_apps((0..50).map(|i| format!("game{i}.exe")).collect()).len(), 32);
    }
}

#[cfg(test)]
mod editor_tests {
    use super::*;
    #[test]
    fn editor_bounds_old_settings_and_crop() {
        let p = VideoPreferences { scaling: Some(Scaling::Span), speed: f64::NAN, zoom: 2.0, focus_x: 1.0, focus_y: 0.0 };
        assert_eq!(p.cleaned().speed, 1.0);
        assert_eq!(p.cleaned().scaling, None);
        assert_eq!(p.crop(0.0, 0.0, 1.0, 1.0), (0.5, 0.0, 1.0, 0.5));
        assert_eq!(p.effective_scaling(Scaling::Span), Scaling::Span);
        assert!(valid_playlist_name("Evening"));
        assert!(!valid_playlist_name("  "));
    }
}

#[cfg(test)]
mod schedule_tests {
    use super::*;
    #[test]
    fn schedule_wraps_midnight_and_uses_latest_slot() {
        let mut cfg = Config::default();
        cfg.daily_schedule.insert(360, "morning".into());
        cfg.daily_schedule.insert(1200, "night".into());
        assert_eq!(cfg.scheduled_wallpaper(0), Some((1200, "night")));
        assert_eq!(cfg.scheduled_wallpaper(360), Some((360, "morning")));
        assert_eq!(cfg.scheduled_wallpaper(1199), Some((360, "morning")));
        assert_eq!(cfg.scheduled_wallpaper(1440), None);
    }
}
