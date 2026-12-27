//! Gives the app its icon and the details that Windows shows about it.

use std::{env, error::Error, fs, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/tars.ico");
    if env::var("CARGO_CFG_TARGET_OS")? != "windows" {
        return Ok(());
    }
    let part = |name: &str| env::var(format!("CARGO_PKG_VERSION_{name}"));
    let numbers = format!("{},{},{},0", part("MAJOR")?, part("MINOR")?, part("PATCH")?);
    let version = env::var("CARGO_PKG_VERSION")?;
    let icon = Path::new(&env::var("CARGO_MANIFEST_DIR")?).join("assets/tars.ico");
    // Both the window and the tray look for the icon with number 1. The slashes
    // are doubled in the text by `{:?}`.
    let resource = format!(
        r#"1 ICON {icon:?}
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Tars"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "tars"
      VALUE "OriginalFilename", "tars.exe"
      VALUE "ProductName", "Tars"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let file = Path::new(&env::var("OUT_DIR")?).join("tars.rc");
    fs::write(&file, resource)?;
    embed_resource::compile(&file, embed_resource::NONE).manifest_required()?;
    Ok(())
}
