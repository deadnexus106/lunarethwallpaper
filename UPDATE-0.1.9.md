# 0.1.9 — Discover gallery and wallpaper editing

- Responsive image-first Discover grid with automatic thumbnails and hover animations, with full quality downloads still explicit.
- Edit individual video wallpaper fit mode, playback speed (0.5–2×), zoom and crop position. Settings are applied to playback without altering the original video. Variable rates depend on codec support; fallback uses normal speed. Span retains the global span fit.
- Save up to 32 named rotation playlists and load them later. Removing a wallpaper also removes its saved references and playback overrides.
- Old configurations deserialize with default values; startup, updater, original wallpaper files and app identity unchanged.

## Validation pending
- [ ] Windows CI, in-place upgrade and data preservation.
- [ ] Try each fit mode, slow/fast speed, crop and reset on an active and inactive MP4/WebM; verify multi-display and proxy swaps.
- [ ] Check saved playlist ordering, loading, deleting, and removing wallpaper entries.
- [ ] Resize Discover and test hover, scrolling, filters, offline retry and imports.
- [ ] Measure Studio and daemon private commit while switching and editing.

Brightness, contrast and saturation are not implemented: they need a separately tested GPU color-processing path. No fake controls are exposed.
