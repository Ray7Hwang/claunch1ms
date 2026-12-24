//! Puts the icon, the manifest and the version into `claunch1ms.exe`.

use std::path::Path;
use std::{env, fs};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = env::var("OUT_DIR").unwrap();
    let out = Path::new(&out);
    // The resource compiler takes names relative to its script; copied next
    // to it, the files are found whatever the checkout's folder is called.
    for name in ["claunch1ms.ico", "claunch1ms.manifest"] {
        let source = Path::new("../../assets").join(name);
        println!("cargo:rerun-if-changed={}", source.display());
        fs::copy(source, out.join(name)).unwrap();
    }
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let numbers = format!("{},0", version.split('-').next().unwrap().replace('.', ","));
    let script = format!(
        r#"1 ICON "claunch1ms.ico"
1 24 "claunch1ms.manifest"

1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "claunch1ms"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "claunch1ms"
      VALUE "LegalCopyright", "MIT License"
      VALUE "OriginalFilename", "claunch1ms.exe"
      VALUE "ProductName", "claunch1ms"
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
    let path = out.join("claunch1ms.rc");
    fs::write(&path, script).unwrap();
    embed_resource::compile(&path, embed_resource::NONE).manifest_required().unwrap();
}
