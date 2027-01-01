use std::{env, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Keep the approved artwork checked in, so parallel builds of the Studio,
    // daemon and installer consume the exact same assets without write races.
    let brand = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?).join("../../assets/brand");
    for name in ["lunareth_logo_512.png", "lunareth_tray.png", "lunareth_app.ico"] {
        let path = brand.join(name);
        println!("cargo:rerun-if-changed={}", path.display());
        if path.metadata()?.len() == 0 {
            return Err(format!("Missing brand artwork: {}", path.display()).into());
        }
    }
    Ok(())
}
