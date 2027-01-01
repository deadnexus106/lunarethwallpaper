<div align="center">
  <img src="assets/brand/lunareth_logo_512.png" width="112" alt="Lunareth Wallpaper">
  <h1>Lunareth Wallpaper</h1>
  <p>Native live wallpapers for Windows, by Lunareth Studios.</p>
  <p><a href="https://github.com/deadnexus106/lunarethwallpaper/releases/latest">Download</a> · <a href="#for-developers">Source code</a> · <a href="https://discord.gg/AjU9quJH3M">Discord support</a></p>
  <a href="https://github.com/deadnexus106/lunarethwallpaper/actions/workflows/windows-build.yml"><img src="https://github.com/deadnexus106/lunarethwallpaper/actions/workflows/windows-build.yml/badge.svg" alt="Windows build"></a>
  <img src="assets/brand/social-preview.png" width="900" alt="Lunareth Wallpaper — Live wallpapers for Windows">
</div>

## For users

### Download and install

- Get **Lunareth-Setup.exe** and its checksum from [GitHub Releases](https://github.com/deadnexus106/lunarethwallpaper/releases).
- For development builds, use the **Lunareth-win-x64** ZIP under [Actions](https://github.com/deadnexus106/lunarethwallpaper/actions), after the Windows job passes.
- Extract the ZIP if applicable, verify the installer checksum with `Get-FileHash .\Lunareth-Setup.exe -Algorithm SHA256`, and run Setup. No administrator account or separate VC++ redistributable is required.
- Open Studio, import an MP4, WebM, MKV or WGSL wallpaper, then apply it to your desktop. Closing Studio does not stop background playback.

If Windows still displays an older Lunareth icon after upgrading, unpin the old taskbar shortcut and pin Lunareth again from Start. Refresh any third-party desktop organizer that caches shortcut artwork. This does not require deleting the system icon cache or restarting Explorer.

### Features

- Hardware-assisted video playback through Windows Media Foundation; supported codecs depend on Windows.
- WGSL shader wallpapers, per-display assignment and spanning; non-destructive per-video speed, fit, zoom and crop controls.
- Searchable local wallpaper library, favorites, thumbnails and optional hover previews.
- Discover an independently refreshed catalog of openly licensed, silent Wikimedia Commons wallpapers, with automatic thumbnails, hover animations and direct, verified full-resolution imports; curated publisher links for MoeWalls, MyLiveWallpapers and WallpaperWaifu remain available. Downloaded videos live in Lunareth’s app-data directory. No scraping or third-party executable installation.
- Timed rotation, shuffle, reusable named playlists and daily local-time schedules.
- Startup, fullscreen, Battery Saver and exact foreground executable pause rules.
- CPU, GPU, daemon and Studio working set/private commit, peak daemon private commit, and adaptive FPS diagnostic readings.

### Performance modes

| Mode | Behaviour |
|---|---|
| Custom | Original adaptive behaviour and manually selected frame rate |
| Eco | Up to 15 FPS, reduced video render target, no hover previews, Battery Saver pausing while active |
| Balanced | Up to 30 FPS, automatic weak-GPU limits |
| Quality | Up to 60 FPS, no weak-GPU target cap |

Actual frame rate and resource usage depend on the source, hardware, codec and runtime GPU governor. Private commit and working set are different metrics; trimming resident pages is not a leak fix. Optional RAM relief trims only the daemon working set after three consecutive samples above 100 MiB, with a two-minute cooldown. It may cause page faults and does not reduce private commit or fix a leak. No new RAM target is claimed until measured on Windows.

### System requirements

Windows 10 (1809+) or Windows 11, x64. Video requires compatible Media Foundation codecs. WGSL requires an appropriate GPU backend (software fallback is available where supported). macOS, Linux and Windows ARM64 are not currently supported.

### Updating without losing your library

Install a new version **over the existing installation**, without uninstalling first. The AppId and data location remain unchanged. Settings are written atomically and Setup backs up existing configuration under `%APPDATA%\Lunareth\update-backups`. A last-known-good `config.json.bak` is also retained.

In Settings → Library data, export or restore a configuration JSON backup. This contains settings and original media paths, not media bytes; keep it private and retain a separate copy of your videos. Restoring validates referenced files and retains the prior configuration.

Original media remains at its existing path; do not delete or move it when updating. The old HLSL migration snapshot remains available, but HLSL playback is no longer supported.

To restore settings if necessary, close Studio, exit the tray daemon, make a copy of the current configuration, then restore a known-good backup. The v0.1.6 updater checks this repository's official stable releases. In **Settings → Updates**, choose Download update, then Open Windows Setup after SHA-256 verification. Setup remains visible and Windows security checks stay enabled. Existing v0.1.4 and v0.1.5 users install v0.1.6 once manually; future updates can be downloaded from Studio. Discord announcements do not supply executable updates.

### Security

See [SECURITY.md](SECURITY.md) for release checksum verification and antivirus reporting. Keep your antivirus enabled and do not install a flagged build until it has been reviewed.

### Support

[Discord community](https://discord.gg/AjU9quJH3M) · [Report a bug](https://github.com/deadnexus106/lunarethwallpaper/issues)

Include Windows version, GPU, wallpaper type and relevant logs. Don't share private paths or personal information. Studio has Config Folder, Logs and Copy Bug Report actions.

---

## For developers

### Source and architecture

Lunareth uses Rust 2024, with separate processes for the wallpaper daemon and Studio UI. Mutations go through the shared local named-pipe protocol.

| Path | Purpose |
|---|---|
| `crates/daemon` | Desktop integration, rendering, playback, tray, resource governor |
| `crates/studio` | Native egui library and settings UI |
| `crates/shared` | Configuration, IPC, update checking and desktop helpers |
| `assets/brand` | Approved logo, multi-size Windows icon, tray and banner |
| `installer` | Inno Setup and Windows integration checks |
| `catalog/product.json` | Product metadata for the future Lunareth Studios catalogue |

### Build from source

Install Rust 1.95 or later, Visual Studio C++ Build Tools and a Windows SDK. Run from an x64 Developer PowerShell:

```powershell
rustup target add x86_64-pc-windows-msvc
cargo fmt --all
cargo check --workspace --locked --target x86_64-pc-windows-msvc
cargo test --workspace --locked --target x86_64-pc-windows-msvc
cargo build --workspace --release --locked --target x86_64-pc-windows-msvc
```

Executables are in `target\x86_64-pc-windows-msvc\release`. Brand artwork is checked in and shared by Studio, daemon and installer. See [brand notes](assets/brand/README.md).

To package, install Inno Setup 6 or 7 and run:

```powershell
.\installer\build.ps1
```

The installer is written to `dist\Lunareth-Setup.exe`. CI runs Windows checks, packaging and install/upgrade/uninstall smoke checks; a version tag prepares a draft GitHub Release with checksum and build manifest. A maintainer publishes only after reviewing the exact candidate and completing the [security release gate](SECURITY.md#release-review-gate).

### Discover catalog and submissions

The app refreshes [catalog/wallpapers.json](catalog/wallpapers.json) from this repository's main branch when Discover opens (at most once every 15 minutes automatically). A validated last-good or bundled catalog is used offline. The manifest is data-only, accepts at most 48 entries, and can be updated independently of the app. See [catalog contribution rules](catalog/README.md) and the [submission form](https://github.com/deadnexus106/lunarethwallpaper/issues/new?template=wallpaper-submission.yml).

### Testing and contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) and [v0.2.0 validation notes](UPDATE-0.2.0.md). Keep the daemon independent, validate a candidate wallpaper before replacing playback, preserve configuration compatibility and measure performance before claiming improvements.

### License and attribution

MIT — [LICENSE](LICENSE). Original project copyright and third-party notices are retained in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) and the license file.

Maintained by [Nexus Amz / Lunareth Studios](https://github.com/deadnexus106). Original upstream: [Minato Dev7](https://github.com/aamir-dev7/Lunareth).
