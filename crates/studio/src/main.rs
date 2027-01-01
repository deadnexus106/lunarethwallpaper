#![windows_subsystem = "windows"]

mod discover;
mod live_preview;
mod style;
mod video_preview;
mod views;

use std::{
    collections::HashMap,
    fs,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command as Process, Stdio},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

use eframe::egui::{
    self, Align2, Color32, Context, Image, Key, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
    ViewportCommand, pos2, vec2,
};
use lunareth_shared::{
    Command, Config, Reply, Snapshot, Wallpaper, append_log, config_dir, dpi_awareness, send,
    system_executable, updater, validate_local_file, validate_thumbnail_path,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM},
    Graphics::Dwm::{
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmIsCompositionEnabled,
        DwmSetWindowAttribute,
    },
    System::Threading::{
        CreateMutexW, GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, ReleaseMutex,
    },
    UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::{
            EnumWindows, GetWindowTextW, GetWindowThreadProcessId, MB_ICONERROR, MB_OK,
            MessageBoxW, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow, ShowWindow,
        },
    },
};
use windows::core::{BOOL, PCWSTR, PWSTR, w};

use style::{ACCENT, DANGER, FAINT, MUTED, SUCCESS, TEXT, Tone, WARN, button, child, icon, rect};

fn main() {
    dpi_awareness();
    install_panic_hook();
    if let Err(error) = launch() {
        let message = error.to_string();
        eprintln!("{message}");
        append_log("studio.log", "ERROR", &format!("launch failed: {message}"));
        if let Ok(dir) = config_dir() {
            let _ = fs::create_dir_all(&dir);
            let _ = fs::write(dir.join("studio-error.log"), &message);
        }
        show_fatal_error(&format!(
            "Lunareth Studio could not start.\n\n{message}\n\nCheck %APPDATA%\\Lunareth\\logs\\studio.log for details."
        ));
    }
}

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = format!("panic: {info}");
        append_log("studio.log", "PANIC", &message);
        if let Ok(dir) = config_dir() {
            let _ = fs::create_dir_all(&dir);
            let _ = fs::write(dir.join("studio-error.log"), &message);
        }
        default_hook(info);
    }));
}

fn show_fatal_error(message: &str) {
    let title: Vec<u16> = "Lunareth Studio\0".encode_utf16().collect();
    let mut body: Vec<u16> = message.encode_utf16().collect();
    body.push(0);
    // SAFETY: Both pointers reference null-terminated UTF-16 buffers valid for the call.
    unsafe {
        let _ = MessageBoxW(
            None,
            windows::core::PCWSTR(body.as_ptr()),
            windows::core::PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn dwm_composition_enabled() -> bool {
    // SAFETY: Standard Win32 DWM query with no caller pointers.
    unsafe { DwmIsCompositionEnabled() }
        .map(|enabled| enabled.as_bool())
        .unwrap_or(false)
}

fn poll_ready_future<F: std::future::Future>(future: F) -> F::Output {
    use std::pin::pin;
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

    fn noop(_: *const ()) {}
    fn clone(data: *const ()) -> RawWaker {
        RawWaker::new(data, &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);

    // SAFETY: The raw waker uses static no-op vtable functions and null data.
    let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) };
    let mut cx = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

fn probe_wgpu_backends() -> wgpu::Backends {
    let mut desc =
        eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle().instance_descriptor;
    desc.backends = wgpu::Backends::DX12 | wgpu::Backends::VULKAN;
    let instance = wgpu::Instance::new(desc);
    let adapters = poll_ready_future(
        instance.enumerate_adapters(wgpu::Backends::DX12 | wgpu::Backends::VULKAN),
    );
    if !adapters.is_empty() {
        let has_dx12 = adapters
            .iter()
            .any(|adapter| adapter.get_info().backend == wgpu::Backend::Dx12);
        let has_vulkan = adapters
            .iter()
            .any(|adapter| adapter.get_info().backend == wgpu::Backend::Vulkan);
        if has_dx12 && has_vulkan {
            wgpu::Backends::DX12 | wgpu::Backends::VULKAN
        } else if has_dx12 {
            wgpu::Backends::DX12
        } else {
            wgpu::Backends::VULKAN
        }
    } else {
        append_log(
            "studio.log",
            "WARN",
            "No DX12 or Vulkan adapters found; falling back to all wgpu backends",
        );
        wgpu::Backends::DX12 | wgpu::Backends::VULKAN | wgpu::Backends::GL
    }
}

fn select_best_adapter(
    adapters: &[wgpu::Adapter],
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<wgpu::Adapter, String> {
    let compatible: Vec<&wgpu::Adapter> = adapters
        .iter()
        .filter(|adapter| surface.is_none_or(|surf| adapter.is_surface_supported(surf)))
        .collect();
    let pool = if compatible.is_empty() {
        adapters.iter().collect::<Vec<_>>()
    } else {
        compatible
    };
    let score = |adapter: &&wgpu::Adapter| -> u8 {
        let info = adapter.get_info();
        let hardware_bonus = match info.device_type {
            wgpu::DeviceType::IntegratedGpu => 30,
            wgpu::DeviceType::DiscreteGpu => 25,
            wgpu::DeviceType::VirtualGpu => 15,
            wgpu::DeviceType::Other => 10,
            wgpu::DeviceType::Cpu => 0,
        };
        let backend_bonus = match info.backend {
            wgpu::Backend::Dx12 => 4,
            wgpu::Backend::Vulkan => 2,
            _ => 0,
        };
        hardware_bonus + backend_bonus
    };
    pool.into_iter()
        .max_by_key(score)
        .cloned()
        .ok_or_else(|| "No compatible graphics adapter found for Lunareth Studio".to_string())
}

fn launch() -> eframe::Result {
    let force_opaque = std::env::args().any(|arg| arg == "--opaque");
    // The daemon and Studio use separate singleton mutexes.
    let mutex = match unsafe { CreateMutexW(None, true, w!("Local\\LunarethStudio")) } {
        Ok(handle) => handle,
        Err(error) => {
            eprintln!("Could not enforce one Studio window: {error}");
            return Ok(());
        }
    };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        focus_existing_studio();
        let _ = unsafe { CloseHandle(mutex) };
        return Ok(());
    }

    let dwm_enabled = dwm_composition_enabled();
    // Solid surfaces avoid desktop compositing cost by default.
    let want_transparent = !force_opaque && dwm_enabled && std::env::args().any(|arg| arg == "--acrylic");
    let backends = probe_wgpu_backends();
    append_log(
        "studio.log",
        "INFO",
        &format!(
            "Launching Studio (version={}, transparent={}, dwm_enabled={}, backends={:?})",
            updater::CURRENT_VERSION,
            want_transparent,
            dwm_enabled,
            backends
        ),
    );

    let result = run_studio(want_transparent, backends);
    // SAFETY: Release the singleton mutex before either exiting or spawning an opaque fallback child
    // (winit forbids creating a second EventLoop in the same process).
    unsafe {
        let _ = ReleaseMutex(mutex);
        let _ = CloseHandle(mutex);
    }

    if let Err(ref error) = result
        && want_transparent
    {
        append_log(
            "studio.log",
            "WARN",
            &format!("Transparent Studio launch failed, spawning --opaque fallback: {error}"),
        );
        if let Ok(exe) = std::env::current_exe()
            && std::process::Command::new(exe)
                .arg("--opaque")
                .spawn()
                .is_ok()
        {
            return Ok(());
        }
    }
    result
}

fn build_native_options(transparent: bool, backends: wgpu::Backends) -> eframe::NativeOptions {
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([1040.0, 700.0])
            .with_resizable(true)
            .with_maximize_button(false)
            .with_decorations(false)
            .with_transparent(transparent)
            .with_drag_and_drop(true),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(ref mut create_new) =
        options.wgpu_options.wgpu_setup
    {
        create_new.instance_descriptor.backends = backends;
        create_new.power_preference = wgpu::PowerPreference::LowPower;
        create_new.native_adapter_selector = Some(Arc::new(|adapters, surface| {
            select_best_adapter(adapters, surface)
        }));
    }
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!(
        "../../../assets/brand/lunareth_logo_512.png"
    )) {
        options.viewport = options.viewport.with_icon(icon);
    }
    options
}

fn run_studio(transparent: bool, backends: wgpu::Backends) -> eframe::Result {
    let options = build_native_options(transparent, backends);
    eframe::run_native(
        "Lunareth",
        options,
        Box::new(move |cc| {
            style::style(&cc.egui_ctx);
            egui_extras::install_image_loaders(&cc.egui_ctx);
            if transparent {
                let _ = window_vibrancy::apply_acrylic(cc, Some((6, 12, 24, 216)));
            }
            if let Ok(handle) = cc.window_handle()
                && let RawWindowHandle::Win32(win32) = handle.as_raw()
            {
                // SAFETY: eframe owns this HWND; DWM copies the preference.
                let _ = unsafe {
                    DwmSetWindowAttribute(
                        HWND(win32.hwnd.get() as *mut _),
                        DWMWA_WINDOW_CORNER_PREFERENCE,
                        (&DWMWCP_ROUND
                            as *const windows::Win32::Graphics::Dwm::DWM_WINDOW_CORNER_PREFERENCE)
                            .cast(),
                        4,
                    )
                };
            }
            Ok(Box::new(Studio::new(
                &cc.egui_ctx,
                cc.wgpu_render_state.clone(),
                transparent,
            )))
        }),
    )
}

fn is_existing_studio_process(hwnd: HWND) -> bool {
    let mut pid = 0u32;
    // SAFETY: `pid` and `buf` are valid stack-allocated outputs for process inspection.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return false;
        }
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(process);
        if !ok || len == 0 {
            return false;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit(['\\', '/'])
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case("lunareth-studio.exe"))
    }
}

fn find_existing_studio_window() -> Option<HWND> {
    let mut found = HWND::default();
    unsafe extern "system" fn enum_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let mut buf = [0u16; 64];
        // SAFETY: `buf` is a writable stack buffer of length 64.
        let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
        if len <= 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&buf[..len as usize]);
        if title == "Lunareth" && is_existing_studio_process(hwnd) {
            // SAFETY: `lparam` points to `found` for the duration of `EnumWindows`.
            unsafe {
                *(lparam.0 as *mut HWND) = hwnd;
            }
            return BOOL(0);
        }
        BOOL(1)
    }
    // SAFETY: `found` lives on the stack across the synchronous `EnumWindows` call.
    unsafe {
        let _ = EnumWindows(Some(enum_window), LPARAM(&mut found as *mut HWND as isize));
    }
    (!found.0.is_null()).then_some(found)
}

fn focus_existing_studio() {
    for _ in 0..20 {
        if let Some(window) = find_existing_studio_window() {
            // SAFETY: `window` was verified to belong to another `lunareth-studio.exe` process.
            unsafe {
                let _ = ShowWindow(window, SW_RESTORE);
                let _ = SetForegroundWindow(window);
            }
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

pub(crate) fn open_url(url: &str) -> anyhow::Result<()> {
    if !url.starts_with("https://") {
        anyhow::bail!("Lunareth only opens secure web links.");
    }
    let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: The operation and URL are null-terminated buffers kept live for the call.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as usize <= 32 {
        anyhow::bail!("Windows could not open the Lunareth link.");
    }
    Ok(())
}

fn open_discord() -> anyhow::Result<()> {
    open_url("https://discord.gg/AjU9quJH3M")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Library,
    Shaders,
    Discover,
    Audio,
    Displays,
    Settings,
}

impl Page {
    const ITEMS: [(Self, &'static str, &'static str); 5] = [
        (Self::Library, "Library", "library"),
        (Self::Discover, "Discover", "external"),
        (Self::Shaders, "Shaders", "shaders"),
        (Self::Audio, "Audio", "audio"),
        (Self::Displays, "Displays", "displays"),
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Library => "Library",
            Self::Shaders => "Shaders",
            Self::Discover => "Discover",
            Self::Audio => "Audio Reactive",
            Self::Displays => "Displays",
            Self::Settings => "Settings",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Videos,
    Shaders,
    Favorites,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortOrder {
    Default,
    Name,
    Favorites,
}

enum Dialog {
    Rename {
        id: String,
        title: String,
        focus: bool,
    },
    Remove {
        id: String,
        title: String,
    },
    ResetPreferences,
}

enum UpdateState {
    Idle,
    Checking,
    Downloading {
        version: String,
        downloaded: u64,
        total: u64,
    },
    Installing {
        version: String,
    },
    UpToDate,
    PortableAvailable {
        version: String,
    },
    Failed(String),
}

enum UpdateEvent {
    Checking,
    Downloading {
        version: String,
        downloaded: u64,
        total: u64,
    },
    ReadyToInstall {
        version: String,
        installer_path: PathBuf,
    },
    UpToDate {
        manual: bool,
    },
    PortableAvailable {
        version: String,
    },
    Failed {
        manual: bool,
        message: String,
    },
}

struct PreviewCache {
    uri: String,
    path: PathBuf,
    stamp: u128,
    checked: Instant,
    last_used: Instant,
    bytes: Arc<[u8]>,
}

struct Studio {
    page: Page,
    filter: Filter,
    sort: SortOrder,
    search: String,
    discover_search: String,
    discover_source: usize,
    discover_category: usize,
    focus_search: bool,
    selected: String,
    target: String,
    snapshot: Snapshot,
    connected: bool,
    connection_error: Option<String>,
    importing: bool,
    notice: Option<(String, bool, Instant)>,
    dialog: Option<Dialog>,
    previews: HashMap<String, PreviewCache>,
    live: Option<live_preview::Preview>,
    requests: mpsc::Sender<Command>,
    replies: mpsc::Receiver<(bool, anyhow::Result<Reply>)>,
    update_cmds: mpsc::Sender<(bool, bool)>,
    update_events: mpsc::Receiver<UpdateEvent>,
    update_state: UpdateState,
    auto_check_sent: bool,
    pending_install: Option<(String, PathBuf, Instant)>,
    volume: u8,
    gain: f32,
    speed: f32,
    color: [u8; 3],
    transparent: bool,
    status_poll: Instant,
}

impl Studio {
    fn new(
        ctx: &Context,
        render: Option<eframe::egui_wgpu::RenderState>,
        transparent: bool,
    ) -> Self {
        updater::cleanup_old_updates();
        let config = Config::default();
        let (requests, input) = mpsc::channel();
        let (output, replies) = mpsc::channel();
        let conn_ctx = ctx.clone();
        thread::spawn(move || connection(input, output, conn_ctx));
        let (update_cmds, update_rx) = mpsc::channel();
        let (update_tx, update_events) = mpsc::channel();
        let update_ctx = ctx.clone();
        thread::spawn(move || update_worker(update_rx, update_tx, update_ctx));
        Self {
            page: Page::Library,
            filter: Filter::All,
            sort: SortOrder::Default,
            search: String::new(),
            discover_search: String::new(),
            discover_source: 0,
            discover_category: 0,
            focus_search: false,
            selected: config.current.clone(),
            target: String::new(),
            volume: config.volume,
            gain: config.audio_gain,
            speed: config.shader_speed,
            color: config.shader_color,
            snapshot: Snapshot {
                config,
                ..Default::default()
            },
            connected: false,
            connection_error: None,
            importing: false,
            notice: None,
            dialog: None,
            previews: HashMap::new(),
            live: render.map(live_preview::Preview::new),
            requests,
            replies,
            update_cmds,
            update_events,
            update_state: UpdateState::Idle,
            auto_check_sent: false,
            pending_install: None,
            transparent,
            status_poll: Instant::now(),
        }
    }

    fn status_meta(&self) -> (String, Color32, String) {
        if !self.connected {
            return if let Some(error) = &self.connection_error {
                ("Offline".into(), DANGER, error.clone())
            } else {
                (
                    "Connecting".into(),
                    MUTED,
                    "Connecting to the wallpaper daemon…".into(),
                )
            };
        }
        let raw = self.snapshot.telemetry.status.clone();
        let (label, color) = match raw.as_str() {
            "Wallpaper playing" => ("Playing", SUCCESS),
            "Paused" => ("Paused", WARN),
            "No wallpaper selected" => ("Idle", MUTED),
            "Playback unavailable" => ("Playback error", DANGER),
            other if other.starts_with("Paused for") => ("On hold", WARN),
            other if other.is_empty() => ("Ready", ACCENT),
            other => (other, ACCENT),
        };
        let tip = if let Some(error) = &self.snapshot.telemetry.error {
            format!("{raw}\n{error}")
        } else {
            raw.clone()
        };
        (label.to_string(), color, tip)
    }

    fn trigger_update_check(&mut self, manual: bool, auto_update: bool) {
        if matches!(
            self.update_state,
            UpdateState::Checking
                | UpdateState::Downloading { .. }
                | UpdateState::Installing { .. }
        ) {
            return;
        }
        if self.update_cmds.send((manual, auto_update)).is_err() && manual {
            self.update_state = UpdateState::Failed("Update worker stopped".into());
        }
    }

    fn draw_update_overlay(&self, ctx: &Context) {
        let UpdateState::Installing { version } = &self.update_state else {
            return;
        };
        let screen = ctx.content_rect();
        let _ = egui::Area::new(egui::Id::unique("lunareth-update-scrim"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(screen.size(), Sense::hover());
                ui.painter()
                    .rect_filled(r, 0.0, Color32::from_black_alpha(168));
            });
        let card = rect(
            screen.center().x - 205.0,
            screen.center().y - 78.0,
            410.0,
            156.0,
        );
        let _ = egui::Area::new(egui::Id::unique("lunareth-update-card"))
            .order(egui::Order::Foreground)
            .fixed_pos(card.min)
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(card.size(), Sense::hover());
                style::soft_shadow(ui.painter(), r, 18);
                style::panel(ui.painter(), r, 18);
                style::spinner(ui, pos2(r.left() + 48.0, r.top() + 62.0), 12.0, ACCENT);
                style::text_sb(
                    ui.painter(),
                    pos2(r.left() + 78.0, r.top() + 50.0),
                    Align2::LEFT_CENTER,
                    &format!("Installing Lunareth v{version}"),
                    16.5,
                    TEXT,
                );
                style::text(
                    ui.painter(),
                    pos2(r.left() + 78.0, r.top() + 79.0),
                    Align2::LEFT_CENTER,
                    "Applying the verified update.",
                    12.0,
                    MUTED,
                );
                style::text(
                    ui.painter(),
                    pos2(r.left() + 78.0, r.top() + 101.0),
                    Align2::LEFT_CENTER,
                    "Studio will reopen automatically.",
                    12.0,
                    MUTED,
                );
            });
    }

    fn command(&mut self, command: Command) {
        if !self.connected {
            self.notice = Some((
                "Waiting for the wallpaper daemon".into(),
                true,
                Instant::now(),
            ));
            return;
        }
        if matches!(command, Command::Import(_)) {
            self.importing = true;
        }
        if self.requests.send(command).is_err() {
            self.importing = false;
            self.notice = Some(("The daemon connection closed".into(), true, Instant::now()));
        }
    }

    fn pick(&mut self, shaders: bool) {
        if self.importing {
            return;
        }
        let picker = rfd::FileDialog::new().set_title("Add wallpaper");
        let picker = if shaders {
            picker.add_filter("Shaders", &["wgsl"])
        } else {
            picker.add_filter("Wallpapers", &["mp4", "webm", "mkv", "wgsl"])
        };
        if let Some(paths) = picker.pick_files() {
            self.command(Command::Import(paths));
        }
    }

    fn select_or_apply(&mut self, id: String, apply: bool) {
        self.selected = id.clone();
        if apply {
            self.command(Command::Apply {
                id,
                display: self.target.clone(),
            });
        }
    }

    fn open_item_location(&mut self, item: &Wallpaper) {
        let Some(path) = &item.path else {
            return;
        };
        let result = system_executable("explorer.exe").and_then(|explorer| {
            let safe_path = validate_local_file(path, None)?;
            let arg = safe_path
                .to_str()
                .filter(|s| !s.contains('"'))
                .ok_or_else(|| anyhow::anyhow!("Invalid file path"))?;
            Process::new(explorer)
                .arg(format!("/select,{arg}"))
                .spawn()
                .map_err(anyhow::Error::from)
        });
        if let Err(error) = result {
            self.external_error(error.to_string());
        }
    }

    fn receive(&mut self, ctx: &Context, ui_active: bool) {
        while let Ok((import, reply)) = self.replies.try_recv() {
            if import {
                self.importing = false;
            }
            match reply {
                Ok(reply) => {
                    let config = &reply.snapshot.config;
                    let stale: Vec<String> = self
                        .previews
                        .keys()
                        .filter(|id| config.wallpaper(id).is_none())
                        .cloned()
                        .collect();
                    for id in stale {
                        if let Some(entry) = self.previews.remove(&id) {
                            ctx.forget_image(&entry.uri);
                        }
                    }
                    if config.library.is_empty()
                        && let Some(live) = &mut self.live
                    {
                        live.clear();
                    }
                    if config.wallpaper(&self.selected).is_none() {
                        self.selected = if config.wallpaper(&config.current).is_some() {
                            config.current.clone()
                        } else {
                            config
                                .library
                                .first()
                                .map_or_else(String::new, |item| item.id.clone())
                        };
                    }
                    if !self.target.is_empty()
                        && !reply
                            .snapshot
                            .displays
                            .iter()
                            .any(|display| display.id == self.target)
                    {
                        self.target.clear();
                    }
                    if !self.connected || !ui_active {
                        self.volume = config.volume;
                        self.gain = config.audio_gain;
                        self.speed = config.shader_speed;
                        self.color = config.shader_color;
                    }
                    self.connected = true;
                    self.connection_error = None;
                    let auto_update = reply.snapshot.config.auto_update;
                    self.snapshot = reply.snapshot;
                    if !self.auto_check_sent {
                        self.auto_check_sent = true;
                        if auto_update {
                            self.trigger_update_check(false, true);
                        }
                    }
                    if let Some(error) = reply.error {
                        self.notice = Some((error, true, Instant::now()));
                    } else if let Some(message) = reply.message {
                        self.notice = Some((message, false, Instant::now()));
                    }
                }
                Err(error) => {
                    let message = format!("Wallpaper daemon offline. {error}");
                    if self.connected || import {
                        self.notice = Some((message.clone(), true, Instant::now()));
                    }
                    self.connection_error = Some(message);
                    self.connected = false;
                }
            }
        }
    }

    fn preview(&mut self, ui: &Ui, r: Rect, item: &Wallpaper, radius: egui::CornerRadius) {
        ui.painter()
            .rect_filled(r, radius, Color32::from_rgb(23, 25, 30));
        // Do not canonicalize/stat every thumbnail on every animation frame.
        let recheck = self.previews.get(&item.id).is_none_or(|entry| {
            entry.checked.elapsed() >= Duration::from_secs(3)
        });
        if recheck {
            let thumb = item.thumbnail.as_deref().and_then(|path| {
                let safe = validate_thumbnail_path(path)?;
                let meta = fs::metadata(&safe).ok()?;
                if !meta.is_file() || meta.len() == 0 || meta.len() > 2 * 1024 * 1024 {
                    return None;
                }
                let stamp = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
                Some((safe, stamp))
            });
            let up_to_date = match (&thumb, self.previews.get(&item.id)) {
                (Some((path, stamp)), Some(entry)) => entry.path == *path && entry.stamp == *stamp,
                (None, None) => true,
                _ => false,
            };
            if !up_to_date {
                if let Some(old) = self.previews.remove(&item.id) {
                    ui.ctx().forget_image(&old.uri);
                }
                if let Some((path, stamp)) = thumb
                    && let Ok(bytes) = fs::read(&path)
                {
                    if self.previews.len() >= 48
                        && let Some(id) = self.previews.iter()
                            .min_by_key(|(_, entry)| entry.last_used)
                            .map(|(id, _)| id.clone())
                        && let Some(old) = self.previews.remove(&id)
                    {
                        ui.ctx().forget_image(&old.uri);
                    }
                    let uri = format!("bytes://lunareth-preview-{}-{stamp}.png", item.id);
                    self.previews.insert(
                        item.id.clone(),
                        PreviewCache {
                            uri,
                            path,
                            stamp,
                            checked: Instant::now(),
                            last_used: Instant::now(),
                            bytes: Arc::from(bytes),
                        },
                    );
                }
            }
            if let Some(entry) = self.previews.get_mut(&item.id) {
                entry.checked = Instant::now();
            }
        }
        if let Some(entry) = self.previews.get_mut(&item.id) {
            entry.last_used = Instant::now();
        }
        if let Some(entry) = self.previews.get(&item.id) {
            let ratio = r.width() / r.height().max(1.0);
            let source_ratio = if item.kind.shader() {
                16.0 / 9.0
            } else {
                item.width as f32 / item.height.max(1) as f32
            };
            let factor = ratio / source_ratio.max(0.01);
            let uv = Rect::from_center_size(
                pos2(0.5, 0.5),
                vec2(factor.min(1.0), factor.recip().min(1.0)),
            );
            Image::from_bytes(entry.uri.clone(), entry.bytes.clone())
                .uv(uv)
                .corner_radius(radius)
                .paint_at(ui, r);
        } else {
            let center = r.center();
            let size = (r.height() * 0.32).clamp(22.0, 40.0);
            ui.painter()
                .circle_filled(center, size * 0.85, Color32::from_white_alpha(10));
            icon(
                ui,
                Rect::from_center_size(center, Vec2::splat(size)),
                if item.kind.shader() {
                    "shaders"
                } else {
                    "play"
                },
            );
        }
    }

    fn header(&mut self, ui: &mut Ui, r: Rect) {
        let mark_size = 36.0;
        let mark = rect(
            r.left() + 18.0,
            r.center().y - mark_size * 0.5,
            mark_size,
            mark_size,
        );
        ui.put(
            mark,
            Image::from_bytes(
                "bytes://lunareth-brand.png",
                include_bytes!("../../../assets/brand/lunareth_logo_512.png"),
            )
            .fit_to_exact_size(mark.size())
            .corner_radius(8),
        );
        let brand_x = mark.right() + 11.0;
        style::text_sb(
            ui.painter(),
            pos2(brand_x, r.center().y),
            Align2::LEFT_CENTER,
            "Lunareth Wallpaper",
            17.0,
            TEXT,
        );
        let controls_w = 3.0 * 44.0;
        let controls_left = r.right() - controls_w;
        let (status_label, status_color, status_tip) = self.status_meta();
        let chip_w = 80.0;
        let status_w = 112.0;
        let pill_w = 12.0 + status_w + 4.0 * chip_w + 6.0;
        let pill = rect(
            controls_left - 14.0 - pill_w,
            r.center().y - 18.0,
            pill_w,
            36.0,
        );
        if pill.left() > brand_x + 172.0 {
            style::glass(ui.painter(), pill, 18);
            let dot = pos2(pill.left() + 19.0, pill.center().y);
            ui.painter().circle_filled(
                dot,
                7.0,
                Color32::from_rgba_unmultiplied(
                    status_color.r(),
                    status_color.g(),
                    status_color.b(),
                    38,
                ),
            );
            ui.painter().circle_filled(dot, 3.4, status_color);
            style::text_sb(
                ui.painter(),
                pos2(pill.left() + 32.0, pill.center().y),
                Align2::LEFT_CENTER,
                &status_label,
                11.5,
                status_color,
            );
            let fmt = |value: Option<f64>, unit: &str| {
                value.map_or("—".into(), |v| format!("{v:.0}{unit}"))
            };
            let fmt_mem = |value: Option<f64>| {
                value.map_or("—".into(), |v| {
                    if v >= 1024.0 {
                        format!("{:.1} GB", v / 1024.0)
                    } else {
                        format!("{v:.0} MB")
                    }
                })
            };
            let t = &self.snapshot.telemetry;
            let stats = [
                ("CPU", fmt(t.cpu, "%")),
                ("GPU", fmt(t.gpu, "%")),
                ("VRAM", fmt_mem(t.vram_mb)),
                ("RAM", fmt_mem(t.ram_mb)),
            ];
            let mut x = pill.left() + 12.0 + status_w;
            for (label, value) in stats {
                ui.painter().line_segment(
                    [
                        pos2(x - 6.0, pill.top() + 9.0),
                        pos2(x - 6.0, pill.bottom() - 9.0),
                    ],
                    Stroke::new(1.0, Color32::from_white_alpha(18)),
                );
                let cx = x + 6.0;
                style::text(
                    ui.painter(),
                    pos2(cx, pill.top() + 11.0),
                    Align2::LEFT_CENTER,
                    label,
                    8.6,
                    FAINT,
                );
                style::text_sb(
                    ui.painter(),
                    pos2(cx, pill.top() + 24.5),
                    Align2::LEFT_CENTER,
                    &value,
                    12.0,
                    TEXT,
                );
                x += chip_w;
            }
            let status_rect = rect(
                pill.left() + 8.0,
                pill.top() + 4.0,
                status_w - 4.0,
                pill.height() - 8.0,
            );
            ui.interact(
                status_rect,
                ui.scope_id().with("status-tip"),
                Sense::hover(),
            )
            .on_hover_text(status_tip);
        }

        let drag = style::drag_region(
            ui,
            rect(
                r.left(),
                r.top(),
                (controls_left - r.left()).max(0.0),
                r.height(),
            ),
        );
        let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        if drag.double_clicked() {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }
        let symbols = [
            "win_minimize",
            if maximized {
                "win_restore"
            } else {
                "win_maximize"
            },
            "win_close",
        ];
        for (index, symbol) in symbols.into_iter().enumerate() {
            let cr = rect(
                controls_left + index as f32 * 44.0 + 2.0,
                r.top() + 10.0,
                40.0,
                r.height() - 20.0,
            );
            if style::window_control(ui, cr, symbol, symbol == "win_close").clicked() {
                match symbol {
                    "win_minimize" => ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true)),
                    "win_close" => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
                    _ => ui
                        .ctx()
                        .send_viewport_cmd(ViewportCommand::Maximized(!maximized)),
                }
            }
        }
    }

    fn now_playing_card(&mut self, ui: &mut Ui, r: Rect) {
        style::soft_shadow(ui.painter(), r, 14);
        style::panel(ui.painter(), r, 14);
        let target_id = self.snapshot.config.assigned(&self.target).to_string();
        let item = self
            .snapshot
            .config
            .wallpaper(&target_id)
            .or_else(|| {
                self.snapshot
                    .config
                    .wallpaper(&self.snapshot.config.current)
            })
            .or_else(|| {
                self.snapshot
                    .config
                    .assignments
                    .values()
                    .find_map(|id| self.snapshot.config.wallpaper(id))
            })
            .cloned();
        let (status_label, status_color, _) = self.status_meta();
        {
            let p = ui.painter();
            let dot = pos2(r.left() + 17.0, r.top() + 18.0);
            p.circle_filled(
                dot,
                6.0,
                Color32::from_rgba_unmultiplied(
                    status_color.r(),
                    status_color.g(),
                    status_color.b(),
                    36,
                ),
            );
            p.circle_filled(dot, 3.0, status_color);
            style::text_sb(
                p,
                pos2(r.left() + 28.0, r.top() + 18.0),
                Align2::LEFT_CENTER,
                &status_label,
                11.2,
                status_color,
            );
            style::text(
                p,
                pos2(r.right() - 12.0, r.top() + 18.0),
                Align2::RIGHT_CENTER,
                "NOW PLAYING",
                8.6,
                FAINT,
            );
        }
        if let Some(item) = item {
            {
                let p = ui.painter();
                style::clipped_text_sb(
                    p,
                    rect(r.left() + 12.0, r.top() + 33.0, r.width() - 24.0, 22.0),
                    &item.title,
                    14.2,
                    TEXT,
                );
                let meta = format!("{} · {}", item.kind.label(), item.resolution());
                style::clipped_text(
                    p,
                    rect(r.left() + 12.0, r.top() + 55.0, r.width() - 24.0, 18.0),
                    &meta,
                    10.8,
                    MUTED,
                );
            }
            let paused = self.snapshot.config.paused;
            let btn_y = r.bottom() - 42.0;
            if button(
                ui,
                rect(r.left() + 12.0, btn_y, 34.0, 28.0),
                "",
                Some(if paused { "play" } else { "pause" }),
                Tone::Selected,
            )
            .on_hover_text(if paused {
                "Resume wallpaper (Space)"
            } else {
                "Pause wallpaper (Space)"
            })
            .clicked()
            {
                self.command(Command::Pause(!paused));
            }
            if button(
                ui,
                rect(r.left() + 50.0, btn_y, 34.0, 28.0),
                "",
                Some("next"),
                Tone::Neutral,
            )
            .on_hover_text("Next wallpaper (Ctrl+Right)")
            .clicked()
            {
                self.command(Command::Next);
            }
            let muted = self.snapshot.config.muted;
            if button(
                ui,
                rect(r.left() + 88.0, btn_y, 34.0, 28.0),
                "",
                Some(if muted { "volume_mute" } else { "volume_high" }),
                Tone::Ghost,
            )
            .on_hover_text(if muted { "Unmute" } else { "Mute (Ctrl+M)" })
            .clicked()
            {
                self.command(Command::SetMuted(!muted));
            }
            if item.path.is_some()
                && button(
                    ui,
                    rect(r.right() - 46.0, btn_y, 34.0, 28.0),
                    "",
                    Some("folder_open"),
                    Tone::Ghost,
                )
                .on_hover_text("Open file location")
                .clicked()
            {
                self.open_item_location(&item);
            }
            ui.interact(
                rect(r.left() + 12.0, r.top() + 31.0, r.width() - 24.0, 24.0),
                ui.scope_id().with("np-title"),
                Sense::hover(),
            )
            .on_hover_text(&item.title);
        } else {
            {
                let p = ui.painter();
                style::clipped_text_sb(
                    p,
                    rect(r.left() + 12.0, r.top() + 34.0, r.width() - 24.0, 22.0),
                    "No wallpaper playing",
                    14.0,
                    TEXT,
                );
                style::text(
                    p,
                    pos2(r.left() + 12.0, r.top() + 58.0),
                    Align2::LEFT_CENTER,
                    "Add a wallpaper to begin.",
                    10.8,
                    MUTED,
                );
            }
            if button(
                ui,
                rect(r.left() + 12.0, r.bottom() - 42.0, r.width() - 24.0, 28.0),
                "Add Wallpaper",
                Some("plus"),
                Tone::Primary,
            )
            .clicked()
            {
                self.pick(false);
            }
        }
    }

    fn drop_overlay(&mut self, ui: &mut Ui, root: Rect) {
        let hovering = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
        if !hovering {
            return;
        }
        let overlay = child(ui, root, "drop-overlay");
        overlay
            .painter()
            .rect_filled(root, 0.0, Color32::from_rgba_unmultiplied(11, 12, 13, 208));
        let card = Rect::from_center_size(root.center(), vec2(420.0, 196.0));
        style::soft_shadow(overlay.painter(), card, 20);
        style::panel(overlay.painter(), card, 20);
        overlay.painter().rect_stroke(
            card.shrink(8.0),
            15,
            Stroke::new(1.5, Color32::from_rgba_unmultiplied(124, 204, 255, 130)),
            StrokeKind::Inside,
        );
        let icon_center = pos2(card.center().x, card.top() + 58.0);
        overlay.painter().circle_filled(
            icon_center,
            27.0,
            Color32::from_rgba_unmultiplied(124, 204, 255, 28),
        );
        icon(
            &overlay,
            Rect::from_center_size(icon_center, Vec2::splat(30.0)),
            "plus",
        );
        style::text_sb(
            overlay.painter(),
            pos2(card.center().x, card.top() + 112.0),
            Align2::CENTER_CENTER,
            "Drop to add to Lunareth",
            18.0,
            TEXT,
        );
        style::text(
            overlay.painter(),
            pos2(card.center().x, card.top() + 140.0),
            Align2::CENTER_CENTER,
            "MP4, WebM, MKV, and WGSL files",
            12.0,
            MUTED,
        );
    }

    fn handle_shortcuts(&mut self, ctx: &Context) {
        if self.dialog.is_some() {
            return;
        }
        let (search, next, mute, pause, page_key) = ctx.input(|i| {
            let ctrl = i.modifiers.ctrl && !i.modifiers.alt;
            let page = if ctrl {
                if i.key_pressed(Key::Num1) {
                    Some(0)
                } else if i.key_pressed(Key::Num2) {
                    Some(1)
                } else if i.key_pressed(Key::Num3) {
                    Some(2)
                } else if i.key_pressed(Key::Num4) {
                    Some(3)
                } else if i.key_pressed(Key::Num5) {
                    Some(4)
                } else if i.key_pressed(Key::Num6) {
                    Some(5)
                } else {
                    None
                }
            } else {
                None
            };
            (
                ctrl && i.key_pressed(Key::F),
                ctrl && i.key_pressed(Key::ArrowRight),
                ctrl && i.key_pressed(Key::M),
                !i.modifiers.ctrl
                    && !i.modifiers.alt
                    && !i.modifiers.shift
                    && i.key_pressed(Key::Space),
                page,
            )
        });
        if search {
            if self.page != Page::Shaders && self.page != Page::Discover {
                self.page = Page::Library;
            }
            self.focus_search = true;
        }
        if let Some(index) = page_key {
            self.page = match index {
                0 => Page::Library,
                1 => Page::Discover,
                2 => Page::Shaders,
                3 => Page::Audio,
                4 => Page::Displays,
                _ => Page::Settings,
            };
        }
        if next && self.page != Page::Settings && !self.snapshot.config.library.is_empty() {
            self.command(Command::Next);
        }
        if mute {
            self.command(Command::SetMuted(!self.snapshot.config.muted));
        }
        if pause
            && !ctx.egui_wants_keyboard_input()
            && !egui::Popup::is_any_open(ctx)
            && !self.snapshot.config.library.is_empty()
        {
            self.command(Command::Pause(!self.snapshot.config.paused));
        }
    }
}

impl eframe::App for Studio {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        if self.transparent {
            [0.0; 4]
        } else {
            [7.0 / 255.0, 12.0 / 255.0, 22.0 / 255.0, 1.0]
        }
    }

    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        if ctx.input(|i| !i.focused || i.pointer.hover_pos().is_none() || i.viewport().minimized == Some(true))
            && let Some(live) = &mut self.live
        {
            live.clear();
        }
        self.receive(ctx, ctx.input(|i| i.pointer.any_down()));
        self.handle_shortcuts(ctx);
        while let Ok(event) = self.update_events.try_recv() {
            match event {
                UpdateEvent::Checking => {
                    self.update_state = UpdateState::Checking;
                }
                UpdateEvent::Downloading {
                    version,
                    downloaded,
                    total,
                } => {
                    self.update_state = UpdateState::Downloading {
                        version,
                        downloaded,
                        total,
                    };
                }
                UpdateEvent::ReadyToInstall {
                    version,
                    installer_path,
                } => {
                    self.update_state = UpdateState::Installing {
                        version: version.clone(),
                    };
                    self.pending_install = Some((version, installer_path, Instant::now()));
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
                UpdateEvent::UpToDate { manual } => {
                    self.update_state = UpdateState::UpToDate;
                    if manual {
                        self.notice =
                            Some(("Lunareth is up to date.".into(), false, Instant::now()));
                    }
                }
                UpdateEvent::PortableAvailable { version } => {
                    self.update_state = UpdateState::PortableAvailable { version };
                }
                UpdateEvent::Failed { manual, message } => {
                    if manual {
                        self.update_state = UpdateState::Failed(message.clone());
                        self.notice = Some((
                            format!("Update check failed: {message}"),
                            true,
                            Instant::now(),
                        ));
                    } else {
                        // Keep automatic offline/network failures silent in the UI; they are logged.
                        self.update_state = UpdateState::Idle;
                    }
                }
            }
        }
        if let Some((version, installer_path, queued_at)) = self.pending_install.clone() {
            if queued_at.elapsed() >= Duration::from_millis(180) {
                self.pending_install = None;
                append_log(
                    "studio.log",
                    "INFO",
                    &format!("Handing off to silent installer for v{version}"),
                );
                match updater::launch_silent_installer(&installer_path) {
                    Ok(()) => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    Err(error) => {
                        let message = format!("Could not start update installer: {error}");
                        append_log("studio.log", "ERROR", &message);
                        self.update_state = UpdateState::Failed(message.clone());
                        self.notice = Some((message, true, Instant::now()));
                    }
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
        let drops = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_owned())
                .collect::<Vec<_>>()
        });
        if !drops.is_empty() && !self.importing {
            self.command(Command::Import(drops));
        }
        if self.page == Page::Audio && self.connected {
            if self.status_poll.elapsed() >= Duration::from_millis(250) {
                self.status_poll = Instant::now();
                let _ = self.requests.send(Command::Status);
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if let Some((_, error, time)) = &self.notice {
            let life = Duration::from_secs(if *error { 14 } else { 4 });
            if time.elapsed() >= life {
                self.notice = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let root = ui.max_rect();
        let nav_width = (root.width() * 0.165).clamp(188.0, 232.0);
        let show_inspector = self.page != Page::Discover;
        let inspector_width = if show_inspector { (root.width() * 0.265).clamp(300.0, 360.0) } else { 0.0 };
        let header_h = 60.0;
        let header = rect(root.left(), root.top(), root.width(), header_h);
        let nav = rect(
            root.left(),
            header.bottom(),
            nav_width,
            root.height() - header.height(),
        );
        let inspector = rect(
            root.right() - inspector_width,
            nav.top(),
            inspector_width,
            nav.height(),
        );
        let content = Rect::from_min_max(
            pos2(nav.right(), nav.top()),
            pos2(inspector.left(), root.bottom()),
        );
        style::background(ui.painter(), root, nav, inspector, header);
        self.header(&mut child(ui, header, "header"), header);

        let mut nav_ui = child(ui, nav, "nav");
        for (index, (page, label, symbol)) in Page::ITEMS.into_iter().enumerate() {
            let item = rect(
                nav.left() + 10.0,
                nav.top() + 16.0 + index as f32 * 44.0,
                nav.width() - 20.0,
                40.0,
            );
            let badge = if self.connected {
                match page {
                    Page::Library => Some(self.snapshot.config.library.len().to_string()),
                    Page::Shaders => Some(
                        self.snapshot
                            .config
                            .library
                            .iter()
                            .filter(|item| item.kind.shader())
                            .count()
                            .to_string(),
                    ),
                    Page::Audio => self.snapshot.config.audio_reactive.then(|| "On".into()),
                    Page::Displays => Some(self.snapshot.displays.len().to_string()),
                    Page::Settings | Page::Discover => None,
                }
            } else {
                None
            };
            if style::navigation(
                &mut nav_ui,
                item,
                label,
                symbol,
                self.page == page,
                badge.as_deref(),
            )
            .clicked()
            {
                self.page = page;
            }
        }
        let settings = rect(
            nav.left() + 10.0,
            nav.bottom() - 92.0,
            nav.width() - 20.0,
            40.0,
        );
        let card = rect(
            nav.left() + 10.0,
            settings.top() - 14.0 - 134.0,
            nav.width() - 20.0,
            134.0,
        );
        self.now_playing_card(&mut nav_ui, card);
        if style::navigation(
            &mut nav_ui,
            settings,
            "Settings",
            "settings",
            self.page == Page::Settings,
            None,
        )
        .clicked()
        {
            self.page = Page::Settings;
        }
        let footer_y = nav.bottom() - 26.0;
        style::text(
            nav_ui.painter(),
            pos2(nav.left() + 22.0, footer_y),
            Align2::LEFT_CENTER,
            &format!("Lunareth v{}", updater::CURRENT_VERSION),
            10.5,
            FAINT,
        );
        let discord = rect(nav.right() - 40.0, footer_y - 14.0, 28.0, 28.0);
        let discord_resp = nav_ui
            .interact(
                discord,
                nav_ui.scope_id().with("discord-invite"),
                Sense::click(),
            )
            .on_hover_text("Join the Lunareth Discord");
        discord_resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, "Join the Lunareth Discord")
        });
        let dhover = nav_ui.ctx().animate_bool_with_time(
            discord_resp.id.with("hover"),
            discord_resp.hovered(),
            0.12,
        );
        let dfill = egui::lerp(
            egui::Rgba::from(Color32::from_rgba_unmultiplied(88, 101, 242, 36))
                ..=egui::Rgba::from(Color32::from_rgb(88, 101, 242)),
            dhover,
        );
        nav_ui
            .painter()
            .circle_filled(discord.center(), 14.0, Color32::from(dfill));
        nav_ui.put(
            rect(
                discord.center().x - 7.5,
                discord.center().y - 5.5,
                15.0,
                11.0,
            ),
            Image::from_bytes(
                "bytes://discord-official-brand.svg",
                include_bytes!("../../../assets/icons/discord.svg"),
            )
            .fit_to_exact_size(vec2(15.0, 11.0)),
        );
        if discord_resp.clicked()
            && let Err(error) = open_discord()
        {
            self.external_error(error.to_string());
        }

        let center = Rect::from_min_max(
            pos2(content.left() + 24.0, content.top() + 20.0),
            pos2(content.right() - 24.0, content.bottom() - 20.0),
        );
        self.content(&mut child(ui, center, self.page.title()), center);
        if let Some(live) = &mut self.live {
            live.finish_frame();
        }
        let right = inspector.shrink2(vec2(16.0, 18.0));
        if show_inspector {
            self.inspector(&mut child(ui, right, "inspector"), right);
        }
        self.draw_dialog(ui.ctx());
        self.draw_update_overlay(ui.ctx());
        self.notifications(ui, center);
        if !ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false)) {
            resize_borders(ui, root);
        }
        self.drop_overlay(ui, root);
    }
}

fn resize_borders(ui: &mut Ui, root: Rect) {
    let edge = 4.0;
    let corner = 10.0;
    let strip = |r: Rect, direction: egui::ResizeDirection, cursor: egui::CursorIcon| {
        let response = ui
            .interact(
                r,
                ui.scope_id().with(("resize", direction as u8)),
                Sense::drag(),
            )
            .on_hover_cursor(cursor);
        if response.drag_started() {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    };
    strip(
        rect(
            root.left(),
            root.top() + corner,
            edge,
            root.height() - corner * 2.0,
        ),
        egui::ResizeDirection::West,
        egui::CursorIcon::ResizeWest,
    );
    strip(
        rect(
            root.right() - edge,
            root.top() + corner,
            edge,
            root.height() - corner * 2.0,
        ),
        egui::ResizeDirection::East,
        egui::CursorIcon::ResizeEast,
    );
    strip(
        rect(
            root.left() + corner,
            root.bottom() - edge,
            root.width() - corner * 2.0,
            edge,
        ),
        egui::ResizeDirection::South,
        egui::CursorIcon::ResizeSouth,
    );
    strip(
        rect(root.left(), root.top(), root.width(), edge),
        egui::ResizeDirection::North,
        egui::CursorIcon::ResizeNorth,
    );
    strip(
        rect(root.left(), root.top(), corner, corner),
        egui::ResizeDirection::NorthWest,
        egui::CursorIcon::ResizeNorthWest,
    );
    strip(
        rect(root.right() - corner, root.top(), corner, corner),
        egui::ResizeDirection::NorthEast,
        egui::CursorIcon::ResizeNorthEast,
    );
    strip(
        rect(root.left(), root.bottom() - corner, corner, corner),
        egui::ResizeDirection::SouthWest,
        egui::CursorIcon::ResizeSouthWest,
    );
    strip(
        rect(
            root.right() - corner,
            root.bottom() - corner,
            corner,
            corner,
        ),
        egui::ResizeDirection::SouthEast,
        egui::CursorIcon::ResizeSouthEast,
    );
}

fn connection(
    commands: mpsc::Receiver<Command>,
    replies: mpsc::Sender<(bool, anyhow::Result<Reply>)>,
    ctx: Context,
) {
    let mut first = true;
    let mut poll_at = Instant::now();
    let mut restart_at = Instant::now();
    loop {
        let command = match commands.recv_timeout(poll_at.saturating_duration_since(Instant::now()))
        {
            Ok(command) => command,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                poll_at = Instant::now() + Duration::from_secs(2);
                Command::Status
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let importing = matches!(command, Command::Import(_));
        let mut reply = send(&command);
        // Restart the daemon whenever it is unreachable, not just once, so a
        // crashed wallpaper engine comes back on its own. Cooldown prevents
        // process-spawn spam while it is starting up.
        if reply.is_err() && (first || restart_at.elapsed() >= Duration::from_secs(5)) {
            restart_at = Instant::now();
            reply = start_daemon().and_then(|mut child| {
                let until = Instant::now() + Duration::from_secs(8);
                loop {
                    match send(&Command::Status) {
                        Ok(status) => {
                            if matches!(command, Command::Status) {
                                break Ok(status);
                            }
                            break send(&command);
                        }
                        Err(_) => {
                            if let Ok(Some(exit)) = child.try_wait() {
                                let detail = last_daemon_log()
                                    .map(|line| format!(": {line}"))
                                    .unwrap_or_default();
                                anyhow::bail!("Wallpaper daemon exited ({exit}){detail}");
                            }
                            if Instant::now() >= until {
                                anyhow::bail!("Timed out waiting for the wallpaper daemon.");
                            }
                            thread::sleep(Duration::from_millis(150));
                        }
                    }
                }
            });
        }
        first = false;
        if replies.send((importing, reply)).is_err() {
            break;
        }
        ctx.request_repaint();
    }
}

fn start_daemon() -> anyhow::Result<Child> {
    let exe = std::env::current_exe()?.with_file_name("lunareth-daemon.exe");
    let child = Process::new(exe)
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(child)
}

fn last_daemon_log() -> Option<String> {
    let path: PathBuf = config_dir().ok()?.join("lunareth.log");
    let contents = fs::read_to_string(path).ok()?;
    contents
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .map(|line| line.trim().to_owned())
}

fn update_worker(
    commands: mpsc::Receiver<(bool, bool)>,
    events: mpsc::Sender<UpdateEvent>,
    ctx: Context,
) {
    while let Ok((mut manual, mut auto_update)) = commands.recv() {
        while let Ok((next_manual, next_auto)) = commands.try_recv() {
            manual |= next_manual;
            auto_update |= next_auto;
        }
        if !manual && !auto_update {
            continue;
        }
        let _ = events.send(UpdateEvent::Checking);
        ctx.request_repaint();

        match updater::check_latest() {
            Ok(None) => {
                let _ = events.send(UpdateEvent::UpToDate { manual });
            }
            Ok(Some(info)) => {
                append_log(
                    "studio.log",
                    "INFO",
                    &format!("Found GitHub release update v{}", info.version),
                );
                if !updater::is_installed_copy() {
                    let _ = events.send(UpdateEvent::PortableAvailable {
                        version: info.version,
                    });
                    ctx.request_repaint();
                    continue;
                }
                if !manual && updater::recently_failed(&info.version) {
                    append_log(
                        "studio.log",
                        "WARN",
                        &format!(
                            "Skipping auto-update to v{} due to recent failed attempt",
                            info.version
                        ),
                    );
                    let _ = events.send(UpdateEvent::UpToDate { manual: false });
                    ctx.request_repaint();
                    continue;
                }

                updater::record_attempt(&info.version);
                let _ = events.send(UpdateEvent::Downloading {
                    version: info.version.clone(),
                    downloaded: 0,
                    total: info.installer_size,
                });
                ctx.request_repaint();

                let mut last_report = Instant::now();
                let mut last_bytes = 0u64;
                let download_result = updater::download_and_verify(&info, |downloaded, total| {
                    if downloaded.saturating_sub(last_bytes) >= 128 * 1024
                        || last_report.elapsed() >= Duration::from_millis(120)
                        || (total > 0 && downloaded >= total)
                    {
                        last_bytes = downloaded;
                        last_report = Instant::now();
                        let _ = events.send(UpdateEvent::Downloading {
                            version: info.version.clone(),
                            downloaded,
                            total,
                        });
                        ctx.request_repaint();
                    }
                });

                match download_result {
                    Ok(installer_path) => {
                        append_log(
                            "studio.log",
                            "INFO",
                            &format!(
                                "Downloaded and verified installer for v{} at {}",
                                info.version,
                                installer_path.display()
                            ),
                        );
                        let _ = events.send(UpdateEvent::ReadyToInstall {
                            version: info.version,
                            installer_path,
                        });
                    }
                    Err(error) => {
                        append_log(
                            "studio.log",
                            "ERROR",
                            &format!("Update download/verification failed: {error:#}"),
                        );
                        let _ = events.send(UpdateEvent::Failed {
                            manual,
                            message: error.to_string(),
                        });
                    }
                }
            }
            Err(error) => {
                append_log(
                    "studio.log",
                    "WARN",
                    &format!("Update check failed: {error:#}"),
                );
                let _ = events.send(UpdateEvent::Failed {
                    manual,
                    message: error.to_string(),
                });
            }
        }
        ctx.request_repaint();
    }
}
