#![windows_subsystem = "windows"]

mod audio;
mod governor;
mod proxy;
mod shader;
mod shell;
mod telemetry;
mod video;

use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::{Cursor, Write},
    path::{Path, PathBuf},
    process::{Command as Process, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use lunareth_shared::{
    ALL_DISPLAYS, Command, Config, Display, Fps, Kind, PerformanceProfile, RESUME_MESSAGE, Reply, Scaling, Snapshot,
    Wallpaper, append_log, config_dir, displays, dpi_awareness, listen, read_message,
    redact_user_paths, send, set_startup,
    shaders::MAX_SHADER_BYTES,
    startup_enabled, validate_local_file, validate_safe_id, validate_thumbnail_path, write_message,
};
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use windows::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, CreateMutexW, GetCurrentProcess, GetCurrentThread,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, ReleaseMutex, SetPriorityClass,
    SetProcessInformation, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
    THREAD_MODE_BACKGROUND_END,
};
use windows::Win32::{
    Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{
            MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_RIGHT,
        },
        WindowsAndMessaging::*,
    },
};
use windows::core::w;

const HOTKEY: i32 = 1;

fn main() {
    std::panic::set_hook(Box::new(|info| {
        append_log("daemon.log", "PANIC", &info.to_string());
    }));
    dpi_awareness();
    if let Err(error) = run() {
        eprintln!("{error:#}");
        log_error(&format!("{error:#}"));
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(|arg| arg.to_str()) {
        Some("--enable-startup") => {
            set_startup(Some(std::env::current_exe()?.as_path()))?;
            return Ok(());
        }
        Some("--disable-startup") => {
            set_startup(None)?;
            return Ok(());
        }
        Some("--status") => {
            println!(
                "{}",
                serde_json::to_string_pretty(&send(&Command::Status)?)?
            );
            return Ok(());
        }
        Some("--command-file") => {
            let path = args.next().context("A JSON command file is required")?;
            let validated = validate_local_file(Path::new(&path), Some(2 * 1024 * 1024))?;
            let cmd = serde_json::from_slice(&fs::read(validated)?)?;
            println!("{}", serde_json::to_string_pretty(&send(&cmd)?)?);
            return Ok(());
        }
        Some("--exit") => {
            let _ = send(&Command::Exit);
            return Ok(());
        }
        Some(_) => bail!("Unknown Lunareth command"),
        None => {}
    }
    // Enforce a single daemon instance cleanly so logon + Studio launches never race on the pipe.
    // SAFETY: Creates or opens a per-session named mutex for the daemon lifetime.
    let mutex = unsafe { CreateMutexW(None, true, w!("Local\\LunarethDaemon")) }
        .context("Create Lunareth daemon singleton")?;
    struct MutexGuard(windows::Win32::Foundation::HANDLE);
    impl Drop for MutexGuard {
        fn drop(&mut self) {
            // SAFETY: Releases and closes the mutex acquired above.
            unsafe {
                let _ = ReleaseMutex(self.0);
                let _ = CloseHandle(self.0);
            }
        }
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let _ = unsafe { CloseHandle(mutex) };
        let wait_until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < wait_until {
            if send(&Command::Status).is_ok() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }
        return Ok(());
    }
    let _mutex_guard = MutexGuard(mutex);
    let listener = match listen() {
        Ok(listener) => listener,
        Err(_) if send(&Command::Status).is_ok() => return Ok(()),
        Err(error) => return Err(error).context("Start Lunareth named pipe"),
    };
    let _media = video::MediaRuntime::start()
        .map_err(|error| log_error(&format!("Video startup: {error:#}")))
        .ok();
    // Run the whole daemon below normal priority so wallpaper decode and
    // rendering always yield to whatever the user is actually doing.
    // SAFETY: Lowers this process's own scheduling priority.
    let _ = unsafe { SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS) };
    // EcoQoS: tell Windows this is background work so it schedules the daemon
    // on efficiency cores and keeps thermal headroom for the foreground.
    let throttling = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    };
    // SAFETY: Opts this process in to Windows' background QoS level.
    let _ = unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            &throttling as *const PROCESS_POWER_THROTTLING_STATE as *const core::ffi::c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    };
    lunareth_shared::playback_cache::cleanup_cache();
    let config = Config::load()?;
    // Re-write the logon task when it already exists so upgraded installs
    // pick up new task settings without reinstalling.
    if startup_enabled()
        && let Err(error) = set_startup(Some(std::env::current_exe()?.as_path()))
    {
        log_error(&format!("Could not refresh the logon task: {error:#}"));
    }
    let events = shell::Events::new()?;
    let hwnd = events.window.0;
    let (tx, rx) = mpsc::channel();
    let endpoint = Endpoint {
        target: hwnd.0 as isize,
        tx,
    };
    let tray = Tray::new(endpoint.clone(), !config.library.is_empty())?;
    let proxy_endpoint = endpoint.clone();
    let startup_endpoint = endpoint.clone();
    thread::spawn(move || pipe_loop(listener, endpoint));
    let (proxy_tx, proxy_rx) = mpsc::channel();
    thread::Builder::new()
        .name("Lunareth proxy".into())
        .spawn(move || {
            while let Ok(job) = proxy_rx.recv() {
                // Debounce a burst of jobs once, then build the whole batch
                // back to back instead of waiting again for every job.
                let mut batch = vec![job];
                let deadline = Instant::now() + Duration::from_secs(10);
                loop {
                    match proxy_rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    {
                        Ok(job) => batch.push(job),
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
                for job in batch {
                    // SAFETY: This worker changes only its own scheduling priority.
                    let background = unsafe {
                        SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN).is_ok()
                    };
                    let result = proxy::build(&job).map_err(|error| format!("{error:#}"));
                    if background {
                        // SAFETY: Ends the background mode started above on this thread.
                        let _ = unsafe {
                            SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END)
                        };
                    }
                    proxy_endpoint.post(Request::ProxyReady(job, result));
                }
            }
        })?;
    let mut daemon = Daemon::new(config, hwnd, proxy_tx);
    daemon.schedule_rotation();
    daemon.update_hotkey();
    daemon.refresh();
    thread::spawn(move || startup_endpoint.post(Request::Startup(startup_enabled())));
    let mut running = true;
    let mut tray_paused = false;
    let mut tray_tooltip = String::new();
    let mut tray_has_wallpapers = !daemon.config.library.is_empty();
    // Logon storms Explorer with setting/display changes; coalesce the burst
    // into a single engine refresh instead of rebuilding over and over.
    let mut refresh_at: Option<Instant> = None;
    while running {
        let mut message = MSG::default();
        // SAFETY: This process owns the message queue and its windows.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                match message.message {
                    WM_QUIT => running = false,
                    shell::REFRESH => {
                        refresh_at
                            .get_or_insert_with(|| Instant::now() + Duration::from_millis(800));
                    }
                    WM_HOTKEY if message.wParam.0 == HOTKEY as usize => {
                        let _ = daemon.run_command(Command::Next);
                    }
                    _ => {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                }
            }
        }
        if let Some(at) = refresh_at
            && Instant::now() >= at
        {
            refresh_at = None;
            daemon.refresh();
        }
        for request in rx.try_iter() {
            match request {
                Request::Pipe(command, reply) => {
                    let result = daemon.run_command(command);
                    let _ = reply.send(daemon.reply(result));
                }
                Request::Stop => running = false,
                Request::Import(result, reply) => {
                    let result =
                        result.and_then(|(items, errors)| daemon.save_import(items, errors));
                    let _ = reply.send(daemon.reply(result));
                }
                Request::ProxyReady(job, result) => daemon.proxy_finished(job, result),
                Request::Startup(enabled) => daemon.startup = enabled,
                Request::Tray(action) => {
                    let result = match action {
                        TrayAction::Open => open_studio(),
                        TrayAction::Toggle => daemon
                            .run_command(Command::Pause(!daemon.config.paused))
                            .map(|_| ()),
                        TrayAction::Next => daemon.run_command(Command::Next).map(|_| ()),
                        TrayAction::Exit => {
                            running = false;
                            Ok(())
                        }
                    };
                    if let Err(error) = result {
                        log_error(&format!("{error:#}"));
                    }
                }
            }
        }
        let has_wallpapers = !daemon.config.library.is_empty();
        if tray_has_wallpapers != has_wallpapers {
            tray_has_wallpapers = has_wallpapers;
            tray.toggle.set_enabled(has_wallpapers);
            tray.next.set_enabled(has_wallpapers);
        }
        daemon.draw();
        if tray_paused != daemon.config.paused {
            tray_paused = daemon.config.paused;
            tray.toggle
                .set_text(if tray_paused { "Resume" } else { "Pause" });
        }
        let active_title = daemon
            .config
            .wallpaper(&daemon.config.current)
            .or_else(|| {
                daemon
                    .config
                    .assignments
                    .values()
                    .find_map(|id| daemon.config.wallpaper(id))
            })
            .map(|item| item.title.as_str())
            .unwrap_or("Lunareth");
        let tooltip = if tray_paused {
            format!("Lunareth — {active_title} (Paused)")
        } else {
            format!("Lunareth — {active_title}")
        };
        if tooltip != tray_tooltip {
            tray_tooltip.clone_from(&tooltip);
            let _ = tray.icon.set_tooltip(Some(tooltip.as_str()));
        }
        if running {
            let mut timeout = daemon.wait();
            if let Some(at) = refresh_at {
                let until_refresh =
                    u32::try_from(at.saturating_duration_since(Instant::now()).as_millis())
                        .unwrap_or(u32::MAX);
                timeout = timeout.min(until_refresh);
            }
            // SAFETY: No handles are passed; the call wakes on input or timeout.
            unsafe {
                MsgWaitForMultipleObjectsEx(None, timeout, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
    }
    drop(daemon);
    drop(tray);
    tray_icon::TrayIconEvent::set_event_handler(None::<fn(tray_icon::TrayIconEvent)>);
    MenuEvent::set_event_handler(None::<fn(MenuEvent)>);
    Ok(())
}

fn log_error(error: &str) {
    append_log("daemon.log", "ERROR", error);
    if let Ok(dir) = config_dir() {
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("lunareth.log");
        // Keep the log bounded so it can never grow without limit.
        if fs::metadata(&path).is_ok_and(|meta| meta.len() > 1_000_000) {
            let _ = fs::rename(&path, dir.join("lunareth.log.old"));
        }
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(file, "{}", redact_user_paths(error));
        }
    }
}

type PipeReply = mpsc::SyncSender<Reply>;

enum Request {
    Pipe(Command, PipeReply),
    Import(Result<(Vec<Wallpaper>, Vec<String>)>, PipeReply),
    ProxyReady(proxy::Job, std::result::Result<(), String>),
    Startup(bool),
    Tray(TrayAction),
    Stop,
}

#[derive(Clone)]
struct Endpoint {
    target: isize,
    tx: mpsc::Sender<Request>,
}

impl Endpoint {
    fn post(&self, request: Request) {
        if self.tx.send(request).is_ok() {
            // SAFETY: This is the daemon event window; a stale HWND fails at shutdown.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(self.target as *mut _)),
                    shell::WAKE,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    }
}

fn pipe_loop(listener: interprocess::local_socket::Listener, endpoint: Endpoint) {
    use interprocess::local_socket::prelude::*;
    const MAX_CONCURRENT_CLIENTS: usize = 16;
    let active = Arc::new(AtomicUsize::new(0));
    struct ActiveGuard(Arc<AtomicUsize>);
    impl Drop for ActiveGuard {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::AcqRel);
        }
    }
    for stream in listener.incoming() {
        // A failed accept must never end IPC; keep serving the next client.
        let Ok(stream) = stream else {
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        if active.load(Ordering::Acquire) >= MAX_CONCURRENT_CLIENTS {
            drop(stream);
            thread::sleep(Duration::from_millis(20));
            continue;
        }
        active.fetch_add(1, Ordering::AcqRel);
        let active_clone = active.clone();
        let endpoint = endpoint.clone();
        thread::spawn(move || {
            let _guard = ActiveGuard(active_clone);
            let Ok(command) = read_message(&stream) else {
                return;
            };
            let exit = matches!(command, Command::Exit);
            let is_import = matches!(command, Command::Import(_));
            let (tx, rx) = mpsc::sync_channel(1);
            match command {
                Command::Import(paths) => {
                    // Importing scans media and decodes thumbnails; run off-thread.
                    let import_endpoint = endpoint.clone();
                    thread::spawn(move || {
                        import_endpoint.post(Request::Import(import_files(paths), tx));
                    });
                }
                command => endpoint.post(Request::Pipe(command, tx)),
            }
            let wait = if is_import {
                Duration::from_secs(120)
            } else {
                Duration::from_secs(30)
            };
            if let Ok(reply) = rx.recv_timeout(wait) {
                let _ = write_message(&stream, &reply);
            }
            if exit {
                endpoint.post(Request::Stop);
            }
        });
    }
}

#[derive(Clone, Copy)]
enum TrayAction {
    Open,
    Toggle,
    Next,
    Exit,
}

struct Tray {
    icon: TrayIcon,
    toggle: MenuItem,
    next: MenuItem,
}

impl Tray {
    fn new(endpoint: Endpoint, has_wallpapers: bool) -> Result<Self> {
        let menu = Menu::new();
        let open = MenuItem::new("Open Lunareth", true, None);
        let toggle = MenuItem::new("Pause", has_wallpapers, None);
        let next = MenuItem::new("Next Wallpaper", has_wallpapers, None);
        let exit = MenuItem::new("Exit", true, None);
        menu.append_items(&[
            &open,
            &toggle,
            &next,
            &PredefinedMenuItem::separator(),
            &exit,
        ])?;
        let actions = [
            (open.id().clone(), TrayAction::Open),
            (toggle.id().clone(), TrayAction::Toggle),
            (next.id().clone(), TrayAction::Next),
            (exit.id().clone(), TrayAction::Exit),
        ];
        let menu_target = endpoint.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if let Some((_, action)) = actions.iter().find(|(id, _)| id == &event.id) {
                menu_target.post(Request::Tray(*action));
            }
        }));
        tray_icon::TrayIconEvent::set_event_handler(Some(move |event| {
            if matches!(
                event,
                tray_icon::TrayIconEvent::DoubleClick {
                    button: tray_icon::MouseButton::Left,
                    ..
                }
            ) {
                endpoint.post(Request::Tray(TrayAction::Open));
            }
        }));
        let mut reader = png::Decoder::new(Cursor::new(include_bytes!(
            "../../../assets/brand/lunareth_tray.png"
        )))
        .read_info()?;
        let mut bytes = vec![0; reader.output_buffer_size().context("Invalid tray icon")?];
        let info = reader.next_frame(&mut bytes)?;
        let icon = Icon::from_rgba(bytes, info.width, info.height)?;
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Lunareth")
            .with_icon(icon)
            .build()?;
        Ok(Self { icon, toggle, next })
    }
}

fn open_studio() -> Result<()> {
    Process::new(std::env::current_exe()?.with_file_name("lunareth-studio.exe"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("Launch Lunareth Studio")?;
    Ok(())
}

struct Daemon {
    config: Config,
    display_list: Vec<Display>,
    engine: Option<Engine>,
    audio: Option<audio::Audio>,
    sampler: telemetry::Sampler,
    memory_trim: telemetry::MemoryTrim,
    governor: governor::Governor,
    error: Option<String>,
    status: &'static str,
    retry: Option<Instant>,
    retry_failures: u32,
    rotation_at: Option<Instant>,
    last_daily_check: Option<Instant>,
    last_daily_slot: Option<(u32, u16, String)>,
    last_watchdog: Instant,
    shell_request: Option<Instant>,
    legacy_shell_request: bool,
    hwnd: HWND,
    hotkey_registered: bool,
    startup: bool,
    proxy_tx: mpsc::Sender<proxy::Job>,
    proxy_pending: HashSet<PathBuf>,
    proxy_failed: HashMap<PathBuf, Instant>,
}

impl Daemon {
    fn new(config: Config, hwnd: HWND, proxy_tx: mpsc::Sender<proxy::Job>) -> Self {
        Self {
            config,
            display_list: Vec::new(),
            engine: None,
            audio: None,
            sampler: telemetry::Sampler::new(),
            memory_trim: telemetry::MemoryTrim::default(),
            governor: governor::Governor::new(),
            error: None,
            status: "Starting",
            retry: None,
            retry_failures: 0,
            rotation_at: None,
            last_daily_check: None,
            last_daily_slot: None,
            last_watchdog: Instant::now(),
            shell_request: None,
            legacy_shell_request: false,
            hwnd,
            hotkey_registered: false,
            startup: false,
            proxy_tx,
            proxy_pending: HashSet::new(),
            proxy_failed: HashMap::new(),
        }
    }

    fn refresh(&mut self) {
        let current = displays();
        let layout_changed = current != self.display_list;
        self.display_list = current;
        let status = if self.config.paused {
            "Paused"
        } else {
            RESUME_MESSAGE
        };
        let changed = self.status != status;
        self.status = status;
        if status != RESUME_MESSAGE || !self.config.has_selection(&self.display_list) {
            self.engine.take();
            self.audio.take();
            self.retry = None;
            self.retry_failures = 0;
            self.error = None;
            return;
        }
        if layout_changed {
            self.retry_failures = 0;
        }
        // Watchdog: re-attach when a wallpaper window ends up outside the
        // desktop slot, hidden, or out of Z-order (Explorer restarts, sleep/resume, DPI changes).
        let unhealthy = self.engine.as_ref().is_some_and(|e| !e.healthy());
        if layout_changed || unhealthy {
            self.engine.take();
        }
        if self.engine.is_none()
            && (changed || layout_changed || self.retry.is_none_or(|at| Instant::now() >= at))
        {
            match Engine::new(&self.config, &self.display_list, self.hwnd) {
                Ok(mut engine) => {
                    self.queue_proxy_jobs(engine.take_proxy_jobs());
                    self.engine = Some(engine);
                    self.retry = None;
                    self.retry_failures = 0;
                    self.error = None;
                }
                Err(error) => {
                    let detail = format!("{error:#}");
                    if self.error.as_ref() != Some(&detail) {
                        log_error(&detail);
                    }
                    self.error = Some(detail.clone());
                    let now = Instant::now();
                    let delay = if detail.contains("Explorer") && !detail.contains("elevated") {
                        if self
                            .shell_request
                            .is_none_or(|at| now - at >= Duration::from_secs(2))
                        {
                            shell::request_desktop(self.legacy_shell_request);
                            self.legacy_shell_request = !self.legacy_shell_request;
                            self.shell_request = Some(now);
                        }
                        Duration::from_millis(350)
                    } else {
                        self.retry_failures = self.retry_failures.saturating_add(1);
                        let secs = match self.retry_failures {
                            1 => 3,
                            2 => 8,
                            3 => 20,
                            _ => 60,
                        };
                        Duration::from_secs(secs)
                    };
                    self.retry = Some(Instant::now() + delay);
                }
            }
        }
        let has_shader = self.engine.as_ref().is_some_and(Engine::has_shader);
        if self.config.audio_reactive && has_shader {
            self.audio.get_or_insert_with(audio::Audio::start);
        } else {
            self.audio.take();
        }
    }

    fn queue_proxy_jobs(&mut self, jobs: Vec<proxy::Job>) {
        self.proxy_failed.retain(|_, until| *until > Instant::now());
        for job in jobs {
            // Avoid building an unbounded proxy backlog when switching quickly.
            if self.proxy_pending.len() >= 4 { break; }
            let cache = job.cache.clone();
            if let Some(retry_at) = self.proxy_failed.get(&cache) {
                if Instant::now() < *retry_at {
                    continue;
                }
                self.proxy_failed.remove(&cache);
            }
            if !self.proxy_pending.insert(cache.clone()) {
                continue;
            }
            let wallpaper_id = job.wallpaper_id.clone();
            if self.proxy_tx.send(job).is_err() {
                self.proxy_pending.remove(&cache);
                let retry_at = Instant::now() + Duration::from_secs(600);
                self.proxy_failed.insert(cache.clone(), retry_at);
                log_error(&format!(
                    "Could not queue playback proxy for wallpaper {}.",
                    wallpaper_id
                ));
            }
        }
    }

    fn proxy_finished(&mut self, job: proxy::Job, result: std::result::Result<(), String>) {
        self.proxy_pending.remove(&job.cache);
        if let Err(error) = result {
            // Retry the same proxy after a cooldown instead of giving up forever.
            self.proxy_failed
                .insert(job.cache.clone(), Instant::now() + Duration::from_secs(600));
            log_error(&format!(
                "Playback proxy for wallpaper {} failed; original video remains active: {error}",
                job.wallpaper_id
            ));
            return;
        }
        lunareth_shared::playback_cache::prune_cache();
        if !self.proxy_active(&job.wallpaper_id) || self.status != RESUME_MESSAGE {
            return;
        }

        let result = match self.engine.as_mut() {
            Some(engine) => engine.replace_proxy_layer(&job, &self.config),
            None => return,
        };
        match result {
            Ok(true) => {
                self.retry = None;
                self.error = None;
            }
            Ok(false) => {}
            Err(error) => {
                self.proxy_failed
                    .insert(job.cache, Instant::now() + Duration::from_secs(600));
                log_error(&format!(
                    "Verified playback proxy could not be applied; keeping the current wallpaper: {error:#}"
                ));
            }
        }
    }

    fn proxy_active(&self, wallpaper_id: &str) -> bool {
        if self.config.scaling == Scaling::Span {
            return self.config.current == wallpaper_id;
        }
        self.display_list.iter().any(|display| {
            self.config
                .wallpaper(self.config.assigned(&display.id))
                .is_some_and(|item| item.id == wallpaper_id)
        })
    }

    fn schedule_rotation(&mut self) {
        self.rotation_at = (self.config.daily_schedule.is_empty() && self.config.rotation_minutes > 0 && self.config.rotation_count() > 1)
            .then(|| {
                Instant::now() + Duration::from_secs(u64::from(self.config.rotation_minutes) * 60)
            });
    }

    fn rotate_if_due(&mut self, now: Instant) -> bool {
        let Some(at) = self.rotation_at else {
            return false;
        };
        if now < at {
            return false;
        }
        self.rotation_at = None;
        if self.config.rotation_minutes == 0
            || self.config.rotation_count() < 2
            || self.config.paused
            || self.status != RESUME_MESSAGE
            || self.governor.fullscreen
            || self.governor.battery
            || self.governor.app_rule
            || !self.config.daily_schedule.is_empty()
        {
            self.schedule_rotation();
            return false;
        }
        if let Err(error) = self.run_command(Command::Next) {
            log_error(&format!("Could not rotate wallpaper: {error:#}"));
            self.schedule_rotation();
        }
        true
    }

    fn apply_daily_schedule(&mut self, now: Instant) -> bool {
        if self.config.daily_schedule.is_empty() || self.config.paused
            || self.last_daily_check.is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(20)) {
            return false;
        }
        self.last_daily_check = Some(now);
        if self.governor.should_hold(self.config.pause_fullscreen,
            self.config.pause_battery || self.config.performance == PerformanceProfile::Eco, &self.config.pause_apps) {
            return false;
        }
        // SAFETY: GetLocalTime returns a POD Windows local-clock value.
        let time = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let minute = time.wHour * 60 + time.wMinute;
        let Some((at, id)) = self.config.scheduled_wallpaper(minute) else { return false; };
        // Key by the date on which the active interval began, including midnight wrap.
        let (mut year, mut month, mut day) = (u32::from(time.wYear), u32::from(time.wMonth), u32::from(time.wDay));
        if minute < at {
            if day > 1 { day -= 1; }
            else {
                if month > 1 { month -= 1; } else { year -= 1; month = 12; }
                day = match month {
                    4 | 6 | 9 | 11 => 30,
                    2 if year % 400 == 0 || (year % 4 == 0 && year % 100 != 0) => 29,
                    2 => 28,
                    _ => 31,
                };
            }
        }
        let slot = (year * 10000 + month * 100 + day, at, id.to_owned());
        if self.last_daily_slot.as_ref() == Some(&slot) { return false; }
        let already_active = self.config.current == slot.2 && self.config.assignments.is_empty();
        if already_active {
            self.last_daily_slot = Some(slot);
            return false;
        }
        match self.run_command(Command::Apply { id: slot.2.clone(), display: ALL_DISPLAYS.into() }) {
            Ok(_) => { self.last_daily_slot = Some(slot); true }
            Err(error) => { log_error(&format!("Daily schedule could not apply wallpaper: {error:#}")); self.last_daily_slot = Some(slot); false }
        }
    }

    fn draw(&mut self) {
        let now = Instant::now();
        self.memory_trim.tick(self.config.auto_trim_memory, now);
        if self.apply_daily_schedule(now) || self.rotate_if_due(now) {
            return;
        }
        if self.retry.is_some_and(|at| now >= at) {
            self.refresh();
        } else if now.duration_since(self.last_watchdog) >= Duration::from_secs(2) {
            self.last_watchdog = now;
            if self.engine.as_ref().is_some_and(|e| !e.healthy()) {
                self.refresh();
            }
        }
        let Some(engine) = &mut self.engine else {
            return;
        };
        // Hold the last frame while a fullscreen app owns the screen or the
        // battery policy says so — media engines park, GPU work drops to zero.
        let hold = self
            .governor
            .should_hold(self.config.pause_fullscreen, self.config.pause_battery || self.config.performance == PerformanceProfile::Eco, &self.config.pause_apps);
        if hold {
            engine.hold_until(now + Duration::from_millis(500));
            for layer in &mut engine.layers {
                if let LayerKind::Video(video, _) = &mut layer.kind {
                    video.set_paused(true);
                }
            }
            return;
        }
        for layer in &mut engine.layers {
            if let LayerKind::Video(video, _) = &mut layer.kind {
                video.set_paused(false);
            }
        }
        if now < engine.next_frame() {
            return;
        }
        let audio = self
            .audio
            .as_ref()
            .map_or([0.0; 4], |audio| audio.levels(self.config.audio_gain));
        let started = Instant::now();
        let draw_result = engine.draw(now, &self.config, audio, self.governor.scale());
        let frame_period = engine.frame_period(&self.config, self.governor.scale());
        let stats = self.sampler.update();
        let (gpu, cpu) = (stats.gpu, stats.cpu);
        match draw_result {
            Ok(true) => self.governor.feed(gpu, cpu, started.elapsed(), frame_period),
            Ok(false) => {}
            Err(error) => {
                let detail = format!("{error:#}");
                log_error(&detail);
                self.error = Some(detail);
                self.engine.take();
                self.retry = Some(now + Duration::from_secs(3));
            }
        }
    }

    fn wait(&self) -> u32 {
        let mut at = self.engine.as_ref().map(Engine::next_frame).or(self.retry);
        if !self.config.daily_schedule.is_empty() && !self.config.paused {
            let daily = self.last_daily_check.map_or_else(Instant::now, |check| check + Duration::from_secs(20));
            at = Some(at.map_or(daily, |current| current.min(daily)));
        }
        if let Some(rotation) = self.rotation_at {
            at = Some(at.map_or(rotation, |current| current.min(rotation)));
        }
        at.map_or(u32::MAX, |at| {
            (at.saturating_duration_since(Instant::now())
                .as_micros()
                .div_ceil(1000))
            .min(u128::from(u32::MAX - 1)) as u32
        })
    }

    fn update_hotkey(&mut self) {
        // SAFETY: Hotkey changes run on this window's owning thread.
        unsafe {
            if self.config.hotkey && !self.hotkey_registered {
                self.hotkey_registered = RegisterHotKey(
                    Some(self.hwnd),
                    HOTKEY,
                    MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                    u32::from(VK_RIGHT.0),
                )
                .is_ok();
                if !self.hotkey_registered {
                    log_error("Could not register Ctrl+Alt+Right; another application may own it.");
                }
            } else if !self.config.hotkey && self.hotkey_registered {
                let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY);
                self.hotkey_registered = false;
            }
        }
    }

    fn reply(&mut self, result: Result<Option<String>>) -> Reply {
        let mut telemetry = self.sampler.update().clone();
        telemetry.memory_trims = self.memory_trim.successful;
        telemetry.adaptive_scale = Some(self.governor.scale());
        telemetry.status = if !self.config.has_selection(&self.display_list) {
            "No wallpaper selected"
        } else if self.config.paused {
            "Paused"
        } else if self.governor.fullscreen {
            "Paused for fullscreen app"
        } else if self.governor.app_rule && !self.config.pause_apps.is_empty() {
            "Paused for application rule"
        } else if self.governor.battery {
            "Paused for Battery Saver"
        } else if self.error.is_some() && self.engine.is_none() {
            "Playback unavailable"
        } else {
            self.status
        }
        .into();
        telemetry.error = self
            .error
            .clone()
            .or_else(|| self.audio.as_ref().and_then(audio::Audio::error));
        telemetry.audio = self
            .audio
            .as_ref()
            .map_or([0.0; 4], |audio| audio.levels(self.config.audio_gain));
        let (message, error) = match result {
            Ok(message) => (message, None),
            Err(error) => (None, Some(format!("{error:#}"))),
        };
        Reply {
            snapshot: Snapshot {
                config: self.config.clone(),
                displays: self.display_list.clone(),
                telemetry,
                startup: self.startup,
            },
            message,
            error,
        }
    }

    fn run_command(&mut self, command: Command) -> Result<Option<String>> {
        let mut config = self.config.clone();
        let mut rebuild = false;
        let mut reset_rotation = false;
        let mut hotkey_added = false;
        let mut deleted_thumbnail = None;
        let notice = match command {
            Command::Status | Command::Exit => return Ok(None),
            Command::Import(_) => bail!("Import must be prepared by the media worker"),
            Command::Apply { id, display } => {
                if !validate_safe_id(&id) {
                    bail!("Invalid wallpaper identifier");
                }
                config
                    .wallpaper(&id)
                    .context("Wallpaper no longer exists")?;
                if display == ALL_DISPLAYS {
                    config.current = id;
                    config.assignments.clear();
                } else {
                    if !self.display_list.iter().any(|item| item.id == display) {
                        bail!("Display is disconnected");
                    }
                    if config.scaling == Scaling::Span {
                        config.scaling = Scaling::Fill;
                    }
                    config.assignments.insert(display, id);
                }
                config.paused = false;
                rebuild = config.current != self.config.current
                    || config.assignments != self.config.assignments
                    || config.scaling != self.config.scaling
                    || self.engine.is_none();
                reset_rotation = true;
                Some("Wallpaper applied".into())
            }
            Command::Rename { id, title } => {
                if !validate_safe_id(&id) {
                    bail!("Invalid wallpaper identifier");
                }
                let title = title.trim();
                if title.is_empty() || title.chars().count() > 100 {
                    bail!("Enter a name between 1 and 100 characters.");
                }
                item_mut(&mut config, &id)?.title = title.into();
                None
            }
            Command::Favorite(id) => {
                if !validate_safe_id(&id) {
                    bail!("Invalid wallpaper identifier");
                }
                let wallpaper = item_mut(&mut config, &id)?;
                wallpaper.favorite = !wallpaper.favorite;
                None
            }
            Command::Remove(id) => {
                if !validate_safe_id(&id) {
                    bail!("Invalid wallpaper identifier");
                }
                let index = config
                    .library
                    .iter()
                    .position(|item| item.id == id)
                    .context("Wallpaper no longer exists")?;
                let removed = config.library.remove(index);
                config.video_preferences.remove(&id);
                config.daily_schedule.retain(|_, scheduled| scheduled != &id);
                config.saved_playlists.retain(|_, ids| { ids.retain(|saved| saved != &id); !ids.is_empty() });
                deleted_thumbnail = removed.thumbnail;
                rebuild =
                    config.current == id || config.assignments.values().any(|item| item == &id);
                reset_rotation |= rebuild;
                config.assignments.retain(|_, selected| selected != &id);
                if config.current == id {
                    config.current = config
                        .library
                        .first()
                        .map(|item| item.id.clone())
                        .unwrap_or_default();
                }
                Some("Wallpaper removed from library".into())
            }
            Command::Pause(paused) => {
                config.paused = paused;
                reset_rotation = true;
                None
            }
            Command::Next => {
                if config.library.is_empty() {
                    bail!("The library is empty");
                }
                let seed = rotation_seed();
                let current_next = config
                    .next_after(&config.current, config.shuffle, seed)
                    .context("The library is empty")?;
                if config.scaling != Scaling::Span {
                    let displays = self.display_list.clone();
                    let mut updates = Vec::new();
                    for (index, display) in displays.iter().enumerate() {
                        if let Some(assigned) = config.assignments.get(&display.id)
                            && let Some(next) = config.next_after(
                                assigned,
                                config.shuffle,
                                seed.wrapping_add(index as u64 + 1),
                            )
                        {
                            updates.push((display.id.clone(), next));
                        }
                    }
                    for (display, next) in updates {
                        config.assignments.insert(display, next);
                    }
                }
                config.current = current_next;
                config.paused = false;
                rebuild = config.current != self.config.current
                    || config.assignments != self.config.assignments
                    || config.scaling != self.config.scaling
                    || self.engine.is_none();
                reset_rotation = true;
                Some("Wallpaper applied".into())
            }
            Command::SetVolume(value) => {
                config.volume = value.min(100);
                None
            }
            Command::SetMuted(value) => {
                config.muted = value;
                None
            }
            Command::SetFps(value) => {
                rebuild = config.performance != PerformanceProfile::Custom;
                config.performance = PerformanceProfile::Custom;
                config.fps = value;
                None
            }
            Command::SetPerformance(value) => {
                rebuild = config.performance != value;
                config.performance = value;
                None
            }
            Command::SetPlaylist(ids) => {
                let mut seen = HashSet::new();
                let playlist = ids.into_iter().filter(|id| config.library.iter().any(|item| item.id == *id) && seen.insert(id.clone())).collect();
                config.playlist = playlist;
                reset_rotation = true;
                None
            }
            Command::SetSchedule(schedule) => {
                config.daily_schedule = config.clean_schedule(schedule);
                reset_rotation = true;
                None
            }
            Command::RestoreBackup(path) => {
                config = Config::read_backup(&path)?;
                rebuild = true;
                reset_rotation = true;
                Some("Backup restored; previous configuration retained in config.json.bak".into())
            }
            Command::SavePlaylist(name) => {
                let name = name.trim().to_owned();
                anyhow::ensure!(lunareth_shared::valid_playlist_name(&name), "Invalid playlist name");
                anyhow::ensure!(config.saved_playlists.contains_key(&name) || config.saved_playlists.len() < 32, "Playlist limit reached");
                let ids = if config.playlist.is_empty() { config.library.iter().map(|item| item.id.clone()).collect() } else { config.playlist.clone() };
                anyhow::ensure!(!ids.is_empty(), "Add wallpapers before saving a playlist");
                config.saved_playlists.insert(name, ids);
                Some("Playlist saved".into())
            }
            Command::LoadPlaylist(name) => {
                config.playlist = config.saved_playlists.get(&name).context("Playlist no longer exists")?.clone();
                reset_rotation = true;
                Some("Playlist loaded".into())
            }
            Command::DeletePlaylist(name) => {
                config.saved_playlists.remove(&name);
                Some("Saved playlist removed".into())
            }
            Command::SetVideoPreferences { id, settings } => {
                anyhow::ensure!(config.wallpaper(&id).is_some_and(|item| item.kind.video()), "Select a video wallpaper");
                let settings = settings.cleaned();
                if settings == lunareth_shared::VideoPreferences::default() { config.video_preferences.remove(&id); }
                else { config.video_preferences.insert(id, settings); }
                Some("Wallpaper preferences saved".into())
            }
            Command::SetScaling(value) => {
                rebuild = (config.scaling == Scaling::Span) != (value == Scaling::Span);
                if value == Scaling::Span
                    && config.current.is_empty()
                    && let Some(id) = self
                        .display_list
                        .iter()
                        .find_map(|d| config.assignments.get(&d.id))
                {
                    config.current.clone_from(id);
                }
                config.scaling = value;
                None
            }
            Command::SetAudio(value) => {
                if value {
                    self.audio.take();
                }
                config.audio_reactive = value;
                None
            }
            Command::SetAudioGain(value) => {
                if !value.is_finite() {
                    bail!("Audio reactivity gain must be a finite number.");
                }
                config.audio_gain = value.clamp(0.0, 3.0);
                None
            }
            Command::SetShaderSpeed(value) => {
                if !value.is_finite() {
                    bail!("Shader speed must be a finite number.");
                }
                config.shader_speed = value.clamp(0.1, 3.0);
                None
            }
            Command::SetShaderColor(value) => {
                config.shader_color = value;
                None
            }
            Command::SetFullscreenPause(value) => {
                config.pause_fullscreen = value;
                None
            }
            Command::SetBatteryPause(value) => {
                config.pause_battery = value;
                None
            }
            Command::SetHoverPreviews(value) => {
                config.hover_previews = value;
                None
            }
            Command::SetAutoTrimMemory(value) => {
                config.auto_trim_memory = value;
                None
            }
            Command::SetPauseApps(apps) => {
                config.pause_apps = lunareth_shared::normalize_pause_apps(apps);
                None
            }
            Command::SetAutoUpdate(value) => {
                config.auto_update = value;
                None
            }
            Command::SetRotation(value) => {
                config.rotation_minutes = value.min(1440);
                reset_rotation = true;
                None
            }
            Command::SetShuffle(value) => {
                config.shuffle = value;
                reset_rotation = true;
                None
            }
            Command::ResetSettings => {
                let defaults = Config::default();
                let was_span = config.scaling == Scaling::Span;
                config.paused = defaults.paused;
                config.muted = defaults.muted;
                config.volume = defaults.volume;
                let previous_profile = config.performance;
                config.fps = defaults.fps;
                config.performance = defaults.performance;
                config.playlist.clear();
                config.daily_schedule.clear();
                config.scaling = defaults.scaling;
                config.audio_reactive = defaults.audio_reactive;
                config.audio_gain = defaults.audio_gain;
                config.shader_speed = defaults.shader_speed;
                config.shader_color = defaults.shader_color;
                config.hotkey = defaults.hotkey;
                config.hover_previews = defaults.hover_previews;
                config.pause_fullscreen = defaults.pause_fullscreen;
                config.pause_battery = defaults.pause_battery;
                config.pause_apps.clear();
                config.auto_update = defaults.auto_update;
                config.auto_trim_memory = defaults.auto_trim_memory;
                config.rotation_minutes = defaults.rotation_minutes;
                config.shuffle = defaults.shuffle;
                rebuild = was_span != (defaults.scaling == Scaling::Span) || previous_profile != defaults.performance;
                reset_rotation = true;
                Some("Preferences reset to defaults".into())
            }
            Command::SetStartup(value) => {
                set_startup(value.then(std::env::current_exe).transpose()?.as_deref())?;
                self.startup = value;
                return Ok(None);
            }
            Command::SetHotkey(value) => {
                if value && !self.hotkey_registered {
                    // SAFETY: This daemon owns and dispatches the window.
                    unsafe {
                        RegisterHotKey(
                            Some(self.hwnd),
                            HOTKEY,
                            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                            u32::from(VK_RIGHT.0),
                        )
                    }
                    .context("Ctrl+Alt+Right is unavailable")?;
                    hotkey_added = true;
                }
                config.hotkey = value;
                None
            }
            Command::ClearAssignment(value) => {
                rebuild = config.assignments.remove(&value).is_some();
                reset_rotation |= rebuild;
                None
            }
        };
        config.playlist.retain(|id| config.library.iter().any(|item| item.id == *id));
        reset_rotation |= config.playlist != self.config.playlist;
        let mut replacement_jobs = Vec::new();
        let replacement = if rebuild && !config.paused && config.has_selection(&self.display_list) {
            let mut engine = Engine::new(&config, &self.display_list, self.hwnd)?;
            replacement_jobs = engine.take_proxy_jobs();
            Some(engine)
        } else {
            None
        };
        if let Err(error) = config.save() {
            if hotkey_added {
                // SAFETY: Rolls back this command's hotkey on the owning thread.
                let _ = unsafe { UnregisterHotKey(Some(self.hwnd), HOTKEY) };
            }
            return Err(error);
        }
        self.hotkey_registered |= hotkey_added;
        if self.config.daily_schedule != config.daily_schedule {
            self.last_daily_check = None;
            self.last_daily_slot = None;
            reset_rotation = true;
        }
        self.config = config;
        if rebuild {
            self.engine = replacement;
            self.retry = None;
            self.retry_failures = 0;
            self.error = None;
        }
        self.queue_proxy_jobs(replacement_jobs);
        if let Some(path) = deleted_thumbnail
            && let Some(safe) = validate_thumbnail_path(&path)
        {
            let _ = fs::remove_file(safe);
        }
        if reset_rotation {
            self.schedule_rotation();
        }
        self.update_hotkey();
        self.refresh();
        Ok(notice)
    }

    fn save_import(
        &mut self,
        items: Vec<Wallpaper>,
        errors: Vec<String>,
    ) -> Result<Option<String>> {
        let mut config = self.config.clone();
        let mut accepted = Vec::new();
        for item in items {
            if library_contains_path(&config.library, item.path.as_deref()) {
                if let Some(path) = item.thumbnail {
                    let _ = fs::remove_file(path);
                }
            } else {
                accepted.push(item.clone());
                config.library.push(item);
            }
        }
        if let Err(error) = config.save() {
            clear_thumbnails(&accepted);
            return Err(error);
        }
        self.config = config;
        if self.config.rotation_minutes > 0 {
            self.schedule_rotation();
        }
        if accepted.is_empty() && !errors.is_empty() {
            bail!("{}", errors.join("\n"));
        }
        Ok(Some(if accepted.is_empty() {
            "Already in your library".into()
        } else if errors.is_empty() {
            format!("Added {} wallpaper(s)", accepted.len())
        } else {
            format!(
                "Added {} wallpaper(s); {} failed: {}",
                accepted.len(),
                errors.len(),
                errors.join("; ")
            )
        }))
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if self.hotkey_registered {
            // SAFETY: This process registered this window's hotkey.
            let _ = unsafe { UnregisterHotKey(Some(self.hwnd), HOTKEY) };
        }
    }
}

fn rotation_seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64
}

fn item_mut<'a>(config: &'a mut Config, id: &str) -> Result<&'a mut Wallpaper> {
    config
        .library
        .iter_mut()
        .find(|item| item.id == id)
        .context("Wallpaper no longer exists")
}

fn library_contains_path(library: &[Wallpaper], candidate: Option<&Path>) -> bool {
    let Some(candidate) = candidate else {
        return false;
    };
    let candidate = candidate.to_string_lossy();
    library.iter().any(|existing| {
        existing
            .path
            .as_ref()
            .is_some_and(|path| path.to_string_lossy().eq_ignore_ascii_case(&candidate))
    })
}

fn clear_thumbnails(items: &[Wallpaper]) {
    for path in items.iter().filter_map(|item| item.thumbnail.as_deref()) {
        let _ = fs::remove_file(path);
    }
}

fn import_files(paths: Vec<PathBuf>) -> Result<(Vec<Wallpaper>, Vec<String>)> {
    if paths.is_empty() || paths.len() > 30 {
        bail!("Add between 1 and 30 wallpapers at a time.");
    }
    let directory = config_dir()?.join("thumbnails");
    fs::create_dir_all(&directory)?;
    let mut media: Option<std::result::Result<video::MediaRuntime, String>> = None;
    let mut items = Vec::new();
    let mut errors = Vec::new();
    for path in paths {
        if Kind::from_path(&path).is_ok_and(Kind::video) {
            let state = media.get_or_insert_with(|| {
                video::MediaRuntime::start()
                    .context(
                        "Windows Media Foundation is unavailable. Install the Windows Media Feature Pack to use video wallpapers.",
                    )
                    .map_err(|error| format!("{error:#}"))
            });
            if let Err(msg) = state {
                errors.push(format!("Import {}: {msg}", path.display()));
                continue;
            }
        }
        match prepare_item(&path, &directory).with_context(|| format!("Import {}", path.display()))
        {
            Ok(item) => items.push(item),
            Err(error) => errors.push(format!("{error:#}")),
        }
    }
    if items.is_empty() {
        bail!("{}", errors.join("\n"));
    }
    Ok((items, errors))
}

fn prepare_item_metadata(path: &Path, directory: &Path) -> Result<(Wallpaper, tempfile::TempPath)> {
    const MAX_VIDEO_BYTES: u64 = 4 * 1024 * 1024 * 1024;
    let kind = Kind::from_path(path)?;
    let max_bytes = if kind.shader() {
        MAX_SHADER_BYTES
    } else {
        MAX_VIDEO_BYTES
    };
    let path = validate_local_file(path, Some(max_bytes))?;
    let title: String = path
        .file_stem()
        .context("The wallpaper needs a filename")?
        .to_string_lossy()
        .trim()
        .chars()
        .take(100)
        .collect();
    if title.is_empty() {
        bail!("The wallpaper needs a filename");
    }
    let thumbnail = tempfile::Builder::new()
        .prefix("wall-")
        .suffix(".png")
        .tempfile_in(directory)?
        .into_temp_path();
    let id = thumbnail
        .file_stem()
        .context("Missing generated ID")?
        .to_string_lossy()
        .into_owned();
    let item = Wallpaper {
        id,
        title,
        kind,
        path: Some(path),
        favorite: false,
        width: 3840,
        height: 2160,
        fps: None,
        thumbnail: None,
    };
    Ok((item, thumbnail))
}

fn prepare_item(path: &Path, directory: &Path) -> Result<Wallpaper> {
    let (mut item, thumbnail) = prepare_item_metadata(path, directory)?;
    let source = item
        .path
        .as_deref()
        .context("Wallpaper source file is unavailable")?;
    if item.kind.shader() {
        shader::thumbnail(&item, &thumbnail)?;
    } else {
        (item.width, item.height, item.fps) = video::thumbnail(source, &thumbnail)?;
    }
    item.thumbnail = Some(thumbnail.keep()?);
    Ok(item)
}

enum LayerKind {
    Shader(Box<shader::DesktopShader>),
    Video(Box<video::DesktopVideo>, Option<f32>),
}

struct Layer {
    kind: LayerKind,
    window: shell::Window,
    next_frame: Instant,
    bounds: shell::Bounds,
    wallpaper_id: String,
    proxy_cache: Option<PathBuf>,
    audio: bool,
}

struct Engine {
    slot: shell::DesktopSlot,
    host: HWND,
    layers: Vec<Layer>,
    proxy_jobs: Vec<proxy::Job>,
    /// Weak-GPU profile: lower proxy ceiling and a 30 FPS cap.
    lite: bool,
}

impl Engine {
    fn new(config: &Config, displays: &[Display], host: HWND) -> Result<Self> {
        let slot = shell::ensure_desktop_slot()?;
        let slot_desc = match slot {
            shell::DesktopSlot::WorkerW(_) => "WorkerW",
            shell::DesktopSlot::Raised {
                expect_worker: true,
                ..
            } => "Raised(WorkerW)",
            shell::DesktopSlot::Raised {
                expect_worker: false,
                ..
            } => "Raised(Fallback)",
        };
        append_log(
            "daemon.log",
            "INFO",
            &format!(
                "Attaching engine using desktop slot {slot_desc} across {} display(s)",
                displays.len()
            ),
        );
        let lite = match config.performance {
            PerformanceProfile::Eco => true,
            PerformanceProfile::Quality => false,
            _ => video::dedicated_vram_mb().is_some_and(|mb| mb < 2048),
        };
        let mut layers = Vec::new();
        let mut proxy_jobs = Vec::new();
        let mut shared_gpu: Option<Arc<shader::Gpu>> = None;
        if config.scaling == Scaling::Span {
            let bounds = shell::span(displays).context("No connected display")?;
            let item = config
                .wallpaper(&config.current)
                .context("No wallpaper selected")?;
            let (layer, job) = Self::layer(
                host,
                slot,
                bounds,
                config,
                item,
                true,
                lite,
                &mut shared_gpu,
            )?;
            layers.push(layer);
            proxy_jobs.extend(job);
        } else {
            let mut sound = false;
            for display in displays {
                if let Some(item) = config.wallpaper(config.assigned(&display.id)) {
                    let audio = item.kind.video() && !sound;
                    let (layer, job) = Self::layer(
                        host,
                        slot,
                        display.into(),
                        config,
                        item,
                        audio,
                        lite,
                        &mut shared_gpu,
                    )?;
                    layers.push(layer);
                    proxy_jobs.extend(job);
                    sound |= audio;
                }
            }
        }
        if layers.is_empty() {
            bail!("No wallpaper or display is available");
        }
        for layer in &layers {
            // SAFETY: All layers are attached, rendered, and own their child windows.
            let _ = unsafe { ShowWindow(layer.window.0, SW_SHOWNOACTIVATE) };
        }
        Ok(Self {
            slot,
            host,
            layers,
            proxy_jobs,
            lite,
        })
    }

    fn healthy(&self) -> bool {
        self.layers
            .iter()
            .all(|layer| shell::slot_healthy(self.slot, &layer.window, layer.bounds))
    }

    #[allow(clippy::too_many_arguments)]
    fn layer(
        host: HWND,
        slot: shell::DesktopSlot,
        bounds: shell::Bounds,
        config: &Config,
        item: &Wallpaper,
        audio: bool,
        lite: bool,
        shared_gpu: &mut Option<Arc<shader::Gpu>>,
    ) -> Result<(Layer, Option<proxy::Job>)> {
        let raw_source = item.path.as_deref().context(if item.kind.shader() {
            "Wallpaper source file is unavailable"
        } else {
            "Video has no file path"
        })?;
        let max_bytes = item.kind.shader().then_some(MAX_SHADER_BYTES);
        let source = validate_local_file(raw_source, max_bytes)?;

        // Create and attach the hidden child window before constructing the
        // DXGI/wgpu swapchain so DWM/DPI bounds are settled prior to surface init.
        let window = shell::wallpaper_window(host, bounds)?;
        shell::attach(&window, slot, bounds)?;

        let (kind, proxy_job) = if item.kind.shader() {
            let (desktop_shader, gpu) =
                shader::DesktopShader::new(shared_gpu.as_ref(), window.0, bounds, item, lite)?;
            if shared_gpu.is_none() {
                *shared_gpu = Some(gpu);
            }
            (LayerKind::Shader(Box::new(desktop_shader)), None)
        } else {
            // Weak GPUs get a lower proxy ceiling so decode stays cheap.
            let (plan_w, plan_h) = if lite {
                proxy::fit_bounds(bounds.width, bounds.height, 1280, 720)
            } else {
                (bounds.width, bounds.height)
            };
            let plan = proxy::plan(
                &item.id,
                &source,
                item.width,
                item.height,
                plan_w,
                plan_h,
                item.fps,
            );
            let (playback_path, proxy_job) = plan.map_or_else(
                || (source.clone(), None),
                |plan| (plan.playback_path, plan.job),
            );
            let open = |path: &Path| {
                video::DesktopVideo::new(
                    window.0,
                    bounds.width,
                    bounds.height,
                    item,
                    path,
                    config,
                    audio,
                )
            };
            let video = match open(&playback_path) {
                Err(_) if playback_path != source => {
                    // The cached proxy is unreadable; remove it so it is rebuilt
                    // from the source instead of stalling every retry.
                    let _ = fs::remove_file(&playback_path);
                    open(&source)?
                }
                result => result?,
            };
            (LayerKind::Video(Box::new(video), item.fps), proxy_job)
        };
        let proxy_cache = proxy_job.as_ref().map(|job| job.cache.clone());
        Ok((
            Layer {
                kind,
                window,
                next_frame: Instant::now(),
                bounds,
                wallpaper_id: item.id.clone(),
                proxy_cache,
                audio: audio && item.kind.video(),
            },
            proxy_job,
        ))
    }

    fn replace_proxy_layer(&mut self, job: &proxy::Job, config: &Config) -> Result<bool> {
        let Some(item) = config.wallpaper(&job.wallpaper_id) else {
            return Ok(false);
        };
        if !item.kind.video() {
            return Ok(false);
        }
        let mut replacements = Vec::new();
        for (index, layer) in self.layers.iter().enumerate() {
            if layer.wallpaper_id != job.wallpaper_id
                || layer.proxy_cache.as_deref() != Some(job.cache.as_path())
            {
                continue;
            }
            let window = shell::wallpaper_window(self.host, layer.bounds)?;
            shell::attach(&window, self.slot, layer.bounds)?;
            let video = video::DesktopVideo::new(
                window.0,
                layer.bounds.width,
                layer.bounds.height,
                item,
                &job.cache,
                config,
                layer.audio,
            )?;
            replacements.push((index, window, video));
        }
        if replacements.is_empty() {
            return Ok(false);
        }
        for (index, window, video) in replacements {
            let layer = &mut self.layers[index];
            layer.kind = LayerKind::Video(Box::new(video), item.fps);
            layer.window = window;
            layer.next_frame = Instant::now();
            layer.proxy_cache = None;
            // SAFETY: The new window is attached to the desktop slot and owned by this layer.
            let _ = unsafe { ShowWindow(layer.window.0, SW_SHOWNOACTIVATE) };
        }
        Ok(true)
    }

    fn take_proxy_jobs(&mut self) -> Vec<proxy::Job> {
        std::mem::take(&mut self.proxy_jobs)
    }

    fn next_frame(&self) -> Instant {
        self.layers
            .iter()
            .map(|layer| layer.next_frame)
            .min()
            .unwrap_or_else(Instant::now)
    }

    /// Push the next due frame out while the wallpaper is held, so the
    /// message loop sleeps instead of spinning.
    fn hold_until(&mut self, at: Instant) {
        for layer in &mut self.layers {
            layer.next_frame = at.max(layer.next_frame);
        }
    }

    fn has_shader(&self) -> bool {
        self.layers
            .iter()
            .any(|layer| matches!(layer.kind, LayerKind::Shader(_)))
    }

    fn layer_period(&self, layer: &Layer, config: &Config, scale: f32) -> Duration {
        let fps = match if config.performance == PerformanceProfile::Custom { config.fps } else { Fps::Auto } {
            Fps::Thirty => 30.0,
            Fps::Sixty => 60.0,
            Fps::Auto => match layer.kind {
                LayerKind::Shader(_) => 30.0,
                LayerKind::Video(_, fps) => f64::from(fps.unwrap_or(30.0).clamp(1.0, 60.0)),
            },
        }
        .min(config.performance.fps_cap(self.lite))
            * f64::from(scale.max(1.0 / 6.0));
        Duration::from_secs_f64(fps.clamp(1.0, 60.0).recip())
    }

    fn frame_period(&self, config: &Config, scale: f32) -> Duration {
        self.layers
            .iter()
            .map(|layer| self.layer_period(layer, config, scale))
            .min()
            .unwrap_or_else(|| Duration::from_secs_f64(1.0 / 30.0))
    }

    fn draw(&mut self, now: Instant, config: &Config, audio: [f32; 4], scale: f32) -> Result<bool> {
        let mut drew = false;
        let lite = self.lite;
        for layer in &mut self.layers {
            if now < layer.next_frame {
                continue;
            }
            let fps = match if config.performance == PerformanceProfile::Custom { config.fps } else { Fps::Auto } {
                Fps::Thirty => 30.0,
                Fps::Sixty => 60.0,
                Fps::Auto => match layer.kind {
                    LayerKind::Shader(_) => 30.0,
                    LayerKind::Video(_, fps) => f64::from(fps.unwrap_or(30.0).clamp(1.0, 60.0)),
                },
            }
            .min(config.performance.fps_cap(lite))
                * f64::from(scale.max(1.0 / 6.0));
            let period = Duration::from_secs_f64(fps.clamp(1.0, 60.0).recip());
            let next = layer.next_frame + period;
            layer.next_frame = if next > now { next } else { now + period };
            drew = true;
            match &mut layer.kind {
                LayerKind::Shader(shader) => shader.draw(config, audio)?,
                LayerKind::Video(video, _) => video.draw(config)?,
            }
        }
        Ok(drew)
    }
}
