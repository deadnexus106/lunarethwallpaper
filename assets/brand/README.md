# Wallpaper branding

The approved mint crescent/landscape logo is stored as `lunareth_logo_512.png` (512×512 RGBA).
Studio embeds it as an image and viewport icon. The tray and installer use resized
exports of the same image, rather than generating the old blue badge during a build.

To regenerate the small exports with ImageMagick 7:

```sh
magick lunareth_logo_512.png -resize 32x32 PNG32:lunareth_tray.png
magick lunareth_logo_512.png -define icon:auto-resize=256,64,48,32,24,16 lunareth_app.ico
```

The SVG is a simplified fallback mark. The 1200×630 social preview uses the approved
logo, charcoal #2B2D31, ice #DDEBF5 and mint #BAFFE5. All checked-in images are used
locally, with no runtime asset fetches.
