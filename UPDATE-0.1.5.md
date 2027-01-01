# 0.1.5 — release candidate

- Updated mint/charcoal product artwork, UI accent theme, Discord link and README.
- Eco / Balanced / Quality / Custom playback settings.
- Added private-commit telemetry separately from resident working set.
- Releases D3D11 render-target and swapchain references before Media Foundation
  shutdown; clears and flushes the context at teardown, not per frame.
- Reapplying the same active selection avoids unnecessary engine creation.
- Rotation supports an ordered selection of wallpaper IDs; legacy configurations
  continue to use the whole library.
- Discover category filtering and publisher preview/download links.
- Corrected GitHub updater repository; maintained checksum verification, settings
  backups and existing installer identity.
- Automatic installer artifacts for regular Windows builds, dependency caching
  and CI timeouts.
- Product metadata for future Lunareth Studios store integration.

## Validation before release

- Run the Windows CI build, including install/reinstall/uninstall and unit tests.
- Install over v0.1.4 and verify library, active wallpaper, preferences and startup.
- On the same display, alternate two local videos 20 times and record daemon
  working set, private commit, CPU and GPU after each batch. Repeat after five
  minutes idle without a memory cleaner. Compare with 0.1.4.
- Test invalid wallpaper rejection, repeated application of the same wallpaper,
  two-monitor switching, fullscreen, battery saver, sleep/resume and Explorer restart.
- Verify icon in Studio, taskbar, tray, installer and README; check small sizes.
- Test all performance modes, selected playlist order/shuffle and offline files.
- Check Discover filters and publisher links. No publisher media is mirrored.

These changes target potential resource retention but do not establish that a
memory leak existed or that memory targets have been met. Shared graphics device
reuse requires separate measured validation. The native UI retains its dark
theme and system fonts. Direct third-party downloading and publisher thumbnails
require authorized provider integration and are not part of this candidate.

### Security review changes

- Automatic update checks notify the user; installation is manual via the official release page.
- Startup is opt-in for new installations. Existing configuration is retained.
- Windows CI produces a component artifact with SHA-256 hashes and source commit for independent review. These checks do not establish that a file is malware-free.
