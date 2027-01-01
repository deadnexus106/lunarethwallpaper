# Lunareth Wallpaper v0.1.6 — Discover and updates

## New features

- Native Discover preview and one-click library import for four licensed,
  silent Wikimedia Commons WebM videos. Downloads are background tasks with
  progress, cancellation, bounded size, container checks and pinned published
  checksums. The download cache stays under the existing app-data directory
  (`discover-media`); preview and library import reuse the same file.
- The external MoeWalls, MyLiveWallpapers and WallpaperWaifu catalog remains
  publisher-link only; no direct download permission is assumed.
- Settings → Updates checks official stable GitHub releases, downloads only
  on request, validates the exact size and SHA-256, and opens visible Windows
  Setup only after another click. Windows internet-origin handling is retained.
- Optional daemon-only working-set trimming at 100 MiB after three high
  samples (five seconds apart), with a minimum two-minute attempt interval.
  Default off. Private commit and existing playback settings are unchanged.

## Validation on Windows before publication

1. Install over v0.1.5 without uninstalling; confirm original library,
   selected wallpaper, preferences and startup setting remain intact.
2. Preview Moonlit Clouds, close the preview, add it to the library and
   apply it. Repeat with at least one other clip; ensure no second download.
   Confirm missing WebM/VP9 codecs are reported instead of freezing Studio.
3. Disconnect during a download or cancel. Verify no incomplete file
   is imported, and retry after reconnecting.
4. Test update detection against a later official stable version: confirm
   download does not execute Setup, and tampered/corrupt assets fail.
   Only clicking Open Windows Setup should show normal Setup.
5. Enable RAM relief and compare daemon working set and private commit
   during repeated wallpaper swaps; check playback smoothness with it on/off.
6. Scan the built installer and components before stable release.

The native media sources and checksums are recorded in the catalog code.
The clips are not bundled in the installer and require compatible Windows
video codecs; network and graphical playback must be verified on Windows.
