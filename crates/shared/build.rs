use std::{env, fs, io::Cursor, path::PathBuf};

const DEFS: &str = r##"<defs>
  <linearGradient id="night" x1="0" y1="0" x2="1" y2="1">
    <stop stop-color="#172A46"/>
    <stop offset="1" stop-color="#070E1C"/>
  </linearGradient>
  <linearGradient id="rim" x1="0" y1="0" x2="1" y2="1">
    <stop stop-color="#8BC6F4"/>
    <stop offset="1" stop-color="#27415F"/>
  </linearGradient>
  <linearGradient id="ice" x1="0" y1="0" x2="1" y2="1">
    <stop stop-color="#F8FCFF"/>
    <stop offset="1" stop-color="#7FC5FF"/>
  </linearGradient>
  <radialGradient id="halo" cx="0.35" cy="0.3" r="0.75">
    <stop stop-color="#68C8FF" stop-opacity="0.32"/>
    <stop offset="1" stop-color="#68C8FF" stop-opacity="0"/>
  </radialGradient>
</defs>"##;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let brand = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?).join("../../assets/brand");
    let source = brand.join("lunareth_mark.svg");
    println!("cargo:rerun-if-changed={}", source.display());
    let mark = fs::read_to_string(source)?;
    let start = mark.find('>').ok_or("Missing SVG root")? + 1;
    let end = mark.rfind("</svg>").ok_or("Missing SVG end tag")?;
    let source_paths = mark[start..end].trim();
    let ice_paths = source_paths.replace("#F8FAFC", "url(#ice)");
    let badge = r##"<rect x=".55" y=".55" width="22.9" height="22.9" rx="5.5" fill="url(#night)" stroke="url(#rim)" stroke-width=".7"/>
<rect x="1.25" y="1.25" width="21.5" height="21.5" rx="4.85" fill="none" stroke="#BFE6FF" stroke-opacity=".16" stroke-width=".5"/>
<rect x=".55" y=".55" width="22.9" height="22.9" rx="5.5" fill="url(#halo)"/>"##;
    let app_svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
{DEFS}{badge}{ice_paths}</svg>"#
    );
    let app_tree = resvg::usvg::Tree::from_str(&app_svg, &resvg::usvg::Options::default())?;
    let shield = source_paths
        .replace("#F8FAFC", "#07101F")
        .replace("#BFE6FF", "#07101F")
        .replace("#8FD2FF", "#07101F");
    let tray_svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
{DEFS}<g stroke="#07101F" stroke-width="1.5" stroke-linejoin="round">{shield}</g><g>{ice_paths}</g></svg>"##
    );
    let tray_tree = resvg::usvg::Tree::from_str(&tray_svg, &resvg::usvg::Options::default())?;

    let render = |tree: &resvg::usvg::Tree, size| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).ok_or("Invalid icon size")?;
        let scale = size as f32 / 24.0;
        resvg::render(
            tree,
            resvg::tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        Ok(pixmap.encode_png()?)
    };
    write_if_changed(
        brand.join("lunareth_logo_512.png"),
        &render(&app_tree, 512)?,
    )?;
    write_if_changed(brand.join("lunareth_tray.png"), &render(&tray_tree, 32)?)?;
    let mut directory = ico::IconDir::new(ico::ResourceType::Icon);
    for size in [16, 24, 32, 48, 64, 256] {
        let image = ico::IconImage::read_png(Cursor::new(render(&app_tree, size)?))?;
        directory.add_entry(ico::IconDirEntry::encode(&image)?);
    }
    let mut icon = Vec::new();
    directory.write(&mut icon)?;
    write_if_changed(brand.join("lunareth_app.ico"), &icon)?;
    Ok(())
}

fn write_if_changed(path: PathBuf, bytes: &[u8]) -> std::io::Result<()> {
    if fs::read(&path).ok().as_deref() != Some(bytes) {
        fs::write(path, bytes)?;
    }
    Ok(())
}
