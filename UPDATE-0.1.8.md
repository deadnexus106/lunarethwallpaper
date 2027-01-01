# 0.1.8 — Performance and diagnostics

- Foreground app rules: Settings → Automatic Pausing, add exact executable basenames (up to 32). Fullscreen and Battery Saver behavior remain.
- Adaptive frame-rate governor now considers daemon CPU utilization as well as GPU/present cost; no new RAM target is claimed.
- Limit queued playback proxies to four; expire stale failed-job bookkeeping. Original video remains playable when proxy queue is full.
- Limit local thumbnail cache to 32 entries and 12 MiB encoded data, discard textures after 60 seconds of inactivity, avoid repeated stat calls for entries without thumbnails.
- Report Studio and daemon working set/private commit, observed session peak daemon private commit and adaptive rate. Unsupported GPU counter initialization retries at most once per minute.
- Settings, wallpaper paths, installer identity and updater stay compatible.

## Verification
- [ ] Windows CI checks and tests; test no data loss on in-place upgrade.
- [ ] Test exact foreground app rules, case insensitive matching, fullscreen, Eco, and resume.
- [ ] Switch between videos and shaders repeatedly, recording both private commit and working set before/after Studio closes.
- [ ] Check playback smoothness, proxy backlog, library scrolling and CPU/GPU on a low-end iGPU.
