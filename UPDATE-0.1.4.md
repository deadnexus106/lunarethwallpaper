# Lunareth 0.1.4 — source revision

## Changes

- Removed HLSL imports, compiler discovery/execution, passthrough code, HLSL preview/playback, and three bundled HLSL examples. Installer removes only known obsolete example and compiler files from its install directory. The legacy Hlsl enum is retained exclusively for backward-compatible settings migration. WGSL and video playback remain available.
- Discover is a searchable offline catalog of 17 desktop wallpaper listings from MoeWalls, MyLiveWallpapers, and WallpaperWaifu. Source pages provide previews and downloads; Studio imports videos after users download them. No provider scraping, hotlinking, third-party installer or embedded browser. Catalog links and advertised resolutions were checked against public source results on 31 December 2026.
- Dark neutral Studio panels, flatter controls, fewer decorations, larger app logo, full-width discovery view. Brand PNG/ICO remain wired into Studio header, About, window icon, and executable resources.
- Default static library thumbnails, optional animated previews in Settings, lower preview cadence, delayed hover activation, focus-aware preview shutdown, a bounded 48-item thumbnail cache, periodic rather than per-frame thumbnail metadata checks, and an opaque UI by default.
- Versioned configuration, atomic settings saves, last-known-good backup, immutable pre-HLSL migration snapshot, and per-update installer backup. Unsupported future schema versions are rejected. Existing media paths remain external; original video files are not copied and should be kept outside the installation directory.
- The original AppId and 0.1.4 version are unchanged. Existing 0.1.4 users must run the rebuilt installer manually because the updater only sees newer versions. Increment the workspace and installer versions for a future auto-update release.

## Build

On Windows x64, install the Rust stable toolchain with rustfmt, Visual Studio C++ Build Tools/Windows SDK, and Inno Setup. From the project root:

    cargo fmt --all
    cargo check --workspace --locked --target x86_64-pc-windows-msvc
    cargo test -p lunareth-shared --locked --target x86_64-pc-windows-msvc
    cargo test -p lunareth-studio --locked --target x86_64-pc-windows-msvc
    powershell -ExecutionPolicy Bypass -File installer/build.ps1

The existing GitHub Actions workflow can also build the installer: choose Windows build > Run workflow, with build_setup enabled. Download the Lunareth-win-x64 artifact after successful completion.

The stale installer from the input archive was intentionally removed; this archive contains source, not an updated executable.

## Verification status

Static validation: archive structure, Cargo manifests and lockfile parsing, workflow YAML parsing, Rust delimiter balance, unique HTTPS catalog links, removal of HLSL runtime references and sample assets, and existing logo assets decoding. Native compile, tests, Windows setup, IPC, layout review and resource measurements were not runnable in the Linux workspace (Rust/Windows SDK unavailable). Automated migration, corrupted-config recovery, future-schema rejection, catalog and installer upgrade checks are included in source/CI but not yet executed.

## Pre-release Windows checklist

1. Build and run the included tests and CI installer verification; do not publish on failure.
2. On a clean Windows installation, verify logo on title bar, settings About, taskbar, tray and installer, and verify video import and playback.
3. Upgrade an older install containing MP4/WebM/MKV/WGSL entries, favorites and monitor assignments. Verify settings survive, removed HLSL entries no longer appear, and backups exist.
4. Test Discover search/source filters, opening each source page, and importing a local downloaded video.
5. Minimize Studio, close it, and verify the wallpaper daemon continues to run. Test preview toggle on/off and monitor CPU/GPU/RAM with the same video, resolution and playback settings before and after upgrading.
6. Verify settings paths are not removed by installer, and updater hands off to Setup when a genuinely newer version is published.
