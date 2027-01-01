# Lunareth Discover catalog

Edit `wallpapers.json` through a reviewed pull request. Once merged into the public `main` branch, v0.2.0 and later clients refresh from this exact manifest (every 15 minutes while browsing, or via Refresh). No application rebuild is required. Do not add user-submitted URLs to the manifest automatically.

- Keep 1–48 unique entries and schema_version 1, total under 128 KiB.
- Use a verified, silent WebM on Wikimedia Commons, suitable for all ages, with available 240p VP9 transcode and thumbnail. Do not include music or any material you cannot license.
- Use the Commons file page for source, matching original direct upload URL, verified size in bytes/SHA-1, original width and height. The client allows only exact Commons paths and approved license links. Record real creator and license; never guess.
- Use a unique, stable local filename; if the original bytes change, give the new item a different filename to avoid overwriting an existing download.
- Review source rights, content and absence of audio before merging. Metadata declaring silent is a maintainer assertion, not automated audio analysis.
- CI validates the bundled manifest and the app uses HTTPS and bounded transfers. Only full-resolution downloads are pinned to source checksum; previews are temporary Wikimedia derivatives and are never imported automatically.
- Offline uses the last validated manifest, falling back to the bundled catalog; an invalid manifest cannot replace it.

Community suggestions: open a [wallpaper submission](https://github.com/deadnexus106/lunarethwallpaper/issues/new?template=wallpaper-submission.yml).
