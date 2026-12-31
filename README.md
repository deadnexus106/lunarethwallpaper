<div align="center">

<img src="assets/brand/lunareth_logo_512.png" width="128" alt="Lunareth logo">

# ✨ Lunareth

**Your desktop, alive.**&nbsp; Videos and shaders as lightweight live wallpapers — native Rust, Direct3D 12, zero bloat.

<p>
  <a href="https://github.com/aamir-dev7/Lunareth/actions/workflows/windows-build.yml">
    <img src="https://github.com/aamir-dev7/Lunareth/actions/workflows/windows-build.yml/badge.svg" alt="Windows build">
  </a>
  <img src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0078D6?style=flat-square&logo=windows" alt="Windows 10 / 11 x64">
  <img src="https://img.shields.io/badge/Rust-2024-DEA584?style=flat-square&logo=rust" alt="Rust 2024">
  <img src="https://img.shields.io/badge/License-MIT-green?style=flat-square" alt="MIT License">
</p>

<a href="https://github.com/aamir-dev7">GitHub</a> ·
<a href="https://www.youtube.com/@Minatodev7">YouTube</a> ·
<a href="https://discord.gg/wKncq53GpF"><img src="assets/icons/discord-blurple.svg" width="18" alt=""> Discord</a>

</div>

---

Lunareth plays your own **videos and shaders** as desktop wallpapers. A tiny always-on daemon handles playback and the tray icon; **Studio** is a separate app for your library and settings — closing Studio never stops the wallpaper.

## 🌟 Features

| | |
|:--|:--|
| <img src="assets/icons/play.svg" width="20" alt=""> **Any video** | MP4, WebM and MKV via Windows Media Foundation hardware decoding |
| <img src="assets/icons/shaders.svg" width="20" alt=""> **Live shaders** | WGSL only wallpapers that react to your mouse — position, clicks, on-display state |
| <img src="assets/icons/displays.svg" width="20" alt=""> **Per-display** | A different wallpaper on every monitor, or one spanned across all of them |
| <img src="assets/icons/bolt.svg" width="20" alt=""> **Feather-light** | Display-sized H.264 proxies are built in the background, so a 4K source sips resources instead of chugging |
| <img src="assets/icons/pause.svg" width="20" alt=""> **Never gets in the way** | Pauses for fullscreen apps and Windows Battery Saver when enabled; pause/resume from tray or Studio in one click |
| <img src="assets/icons/displays.svg" width="20" alt=""> **Automatic rotation** | Change wallpapers on a timer, in library order or shuffled, with per-monitor assignments preserved |
| <img src="assets/icons/audio.svg" width="20" alt=""> **Audio-reactive** | Shader uniforms fed by a live WASAPI loopback spectrum — auto-reconnects if your output device changes |
| <img src="assets/icons/settings.svg" width="20" alt=""> **Safe by design** | Broken media or shaders can never replace the wallpaper that's playing |
| <img src="assets/icons/check.svg" width="20" alt=""> **Starts with Windows** | Per-user scheduled task at sign-in, no admin rights needed |

Library cards use static thumbnails by default. Enable Animated Library Previews in Settings for muted hover playback after a short delay. Preview rendering is limited to approximately 15 updates per second and stops when Studio loses focus. Discover lists curated video wallpaper pages from MoeWalls, MyLiveWallpapers and WallpaperWaifu. Download the desktop video on the source website and import it into your library. No scraper, background streaming, or third-party installer is required.

<div align="center">
  <img src="assets/brand/social-preview.png" width="860" alt="Lunareth — live wallpapers for Windows">
</div>

## ⚡ Performance (measured on real hardware)

Windows 11 · RTX 3050 · 1920×1080 · 4K/30 FPS source played through its cached 1080p proxy:

| Metric | Result |
|:--|:--|
| Playback | **29.6 FPS** average (30 FPS source) |
| Daemon CPU | **~0.4 %** (normalized across 12 logical processors) |
| RAM working set | **~85 MiB** average, ~101 MiB peak |
| Dedicated VRAM | **~91 MiB** |
| Paused CPU | **~0.1 %** — the render loop fully sleeps |

Older reference (GTX 1660 SUPER): 4K direct peaked at 312 MiB VRAM; through the proxy it dropped to ~91–103 MiB. Verification covers one Windows PC so far — treat these as real measurements on that machine, not universal guarantees.

## 📥 Download & install

Grab the finished installer:

```
dist\Lunareth-Setup.exe
```

Per-user install (no admin), Start-menu shortcut, automatic start at sign-in, clean uninstall. Idhar se seedha chalao — **Install** → Studio khulta hai → apna video import karo → wallpaper set ho gaya. 🎉

## 🚀 Quick start

1. Run `Lunareth-Setup.exe` (or start `lunareth-studio.exe` from a release folder).
2. Click **Add Wallpaper** or **Add Shader** and pick files from your disk.
3. Hover a card for a live preview, click it to apply. Use the inspector for frame rate, scaling, tint, favorite and next-wallpaper controls.
4. Close Studio whenever — the daemon keeps playing. Stop it anytime from the tray icon (**Exit**).

### Studio highlights

- **Search, filter and sort** your library; favorites stay first when you choose.
- **Keyboard shortcuts:** `Ctrl+F` search, `Space` pause/resume, `Ctrl+→` next wallpaper, `Ctrl+M` mute, `Ctrl+1…5` switch pages.
- **Live system chips** in the header for daemon status, CPU, GPU, VRAM and RAM.
- **Audio page** with live Bass, Mid, Treble and Level meters.
- **Reset Preferences** restores playback and layout defaults without touching your library.
- Resizable custom window with quick **Config Folder**, **Logs** and **Copy Bug Report** actions.

Settings, library and thumbnails live in `%APPDATA%\Lunareth`. Oversized videos are converted to a display-sized proxy in the background at Windows background priority; playback switches only after the proxy passes a first-frame decode check, and the original file is never touched.

## 🖥️ Requirements

- **Windows 10 (1809+) / Windows 11 x64**
- Direct3D 12, Vulkan, or OpenGL-capable GPU for shaders (with software fallback)
- Media Foundation codecs for video (support varies with installed codecs)
- **Standalone binary** — statically linked C runtime, no Microsoft VC++ Redistributable install needed

Windows ARM64, macOS and Linux are not supported.

## 🔨 Build from source

Needs Rust 1.95+, Visual Studio C++ Build Tools and a Windows SDK. In an x64 Developer PowerShell:

```powershell
rustup target add x86_64-pc-windows-msvc
cargo fmt --all -- --check
cargo check --workspace --locked --target x86_64-pc-windows-msvc
cargo build --workspace --release --locked --target x86_64-pc-windows-msvc
```

Executables land in `target\x86_64-pc-windows-msvc\release`. The logo, tray icon and multi-size app icon are generated reproducibly from `assets\brand\lunareth_mark.svg` during the build.

### Build the installer

Install [Inno Setup 6 or 7](https://jrsoftware.org/inno-setup/downloads), then run:

```powershell
.\installer\build.ps1
```

The build script auto-locates Inno Setup (or accepts -InnoCompiler) and produces dist\Lunareth-Setup.exe within the 13 MiB size budget. No separate shader compiler or precompiled shader examples are required.

## 🗂️ Project layout

```
crates/
  daemon/   wallpaper engine, tray, Media Foundation playback, shaders, audio
  studio/   library & settings UI (separate process, talks over named pipe)
  shared/   config, display helpers, IPC protocol
assets/     brand artwork + UI icons (all local, reproducible)
installer/  per-user Windows setup (Inno Setup)
```

Closing Studio leaves the daemon alive; all mutations go through the shared named-pipe protocol.

## 🤝 Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Short version: keep playback + tray in the daemon, Studio separate, validate media before it can replace the active wallpaper, and don't claim resource numbers without measuring through the shipped executables.

## Updating and protecting your library

Install the updated setup over the existing installation without uninstalling first. The installer retains the original AppId and backs up config.json in %APPDATA%\Lunareth\update-backups (or LUNARETH_CONFIG_DIR). Settings are saved atomically with a last-known-good config.json.bak. Migration removes legacy HLSL entries and invalid assignments while retaining video/WGSL entries and preferences; a pre-migration snapshot is preserved in config.json.pre-hlsl-removal. Original video files are referenced at their existing paths, so keep them outside the application installation folder.

If recovery is necessary, close Studio and exit the tray daemon, back up the current config.json, then copy a known-good backup into its place before restarting. Restoring the old configuration will not enable legacy HLSL playback.

## 📄 License

MIT — see [LICENSE](LICENSE). Third-party libraries keep their own licenses: [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

<div align="center">
  <br>
  Made by <a href="https://github.com/aamir-dev7">Minato Dev7</a> · <a href="https://www.youtube.com/@Minatodev7">YouTube</a>
</div>
