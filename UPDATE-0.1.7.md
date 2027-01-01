# Lunareth Wallpaper 0.1.7 — Discover previews

- 10 native, silent, openly licensed video listings (six new). Existing publisher links remain.
- Visible cards automatically request a small Wikimedia JPEG thumbnail and a separate 240p VP9 motion preview. Hover the image to play, without a Preview button; only one decoder runs at once. Eco mode requests stills only.
- Thumbnail transfers are capped at 512 KiB, with image dimensions and decoding allocation bounded; motion files are capped at 4 MiB each. One worker of each type runs at a time, and further requests are made only while Discover is visible. Preview clips are temporary files, not library entries. No full-quality video is fetched until Add to library is clicked.
- The thumbnails and low-resolution transcodes are resized/re-encoded derivatives published by Wikimedia, under the original source license; each card credits the author and links the original source and license. Originals are downloaded unchanged, with existing checksum and size verification.
- No changes to the wallpaper daemon, config schema, updater, AppId or data directory. Existing wallpapers and prior settings remain in place.

## Windows validation checklist

- [ ] Open Discover on a clean start; still images arrive without clicking. Hover each card to see motion (requires Windows VP9 support); no audio.
- [ ] Scroll quickly, filter, leave Discover and minimize; previews stop and unrelated wallpaper playback stays active.
- [ ] Try Eco mode (only stills), offline mode and retry after reconnecting.
- [ ] Add one wallpaper; verify the full-resolution video is imported, progress/cancel works, and no duplicate is added.
- [ ] Measure Studio working set and private commit during browsing and repeated hover switches.
- [ ] Run Windows CI, install 0.1.7 over 0.1.6 and confirm settings/library survive.
