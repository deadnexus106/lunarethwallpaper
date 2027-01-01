# 0.2.0 — Online Discover and daily scheduling

Includes 0.1.8 resource diagnostics and app rules and 0.1.9 editor, gallery layout and named playlists.

- Discover refreshes an independently maintained, data-only JSON catalog from the official public GitHub repository, subject to strict schema, source, license, size and duplicate checks. Last-good/bundled offline fallback, manual refresh and community submission form.
- Daily time-of-day wallpaper assignments, up to 24 times in local Windows time; schedule takes priority over interval rotation and changes are deferred during auto-pausing. Manual selection lasts until the next scheduled interval.
- User-initiated configuration export/restore, including playlists and schedule; original videos remain unmodified. The backup contains private file paths but not media bytes. Reject invalid format/unsupported/missing referenced media; retain the prior configuration on restore.
- Existing AppId, app-data directory, update verification and original media paths stay compatible.
- Install the approved mint icon under an explicit new icon path and refresh existing Lunareth desktop and Start shortcuts on upgrade. Older taskbar pins or third-party desktop organizers may require repinning or refreshing.

## Validate before release

- [ ] Windows CI across all patches, including installer smoke test.
- [ ] Install over 0.1.6/0.1.7, preserve originals, settings, active wallpaper and updater.
- [ ] Open Discover before/after publishing the manifest; refresh, invalid/missing catalog, offline fallback and concurrent thumbnail/download requests.
- [ ] Check one/multi-slot schedules, midnight, sleep and wake, manual pause, foreground app hold and time zone changes.
- [ ] Export to a new filename, restore valid backup, reject malformed/missing-file backup, test backup recovery.
- [ ] Real Windows GPU and RAM benchmarks, codec speed support, crop, gallery responsive widths, and existing playback regressions.

Not included: real-time brightness/contrast/saturation grading, crossfade transitions, or an automated community publishing backend. These need separately validated GPU and moderation workflows. Config backups do not copy video files.
