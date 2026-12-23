//! Windows: embeds the icon and version info into NexoraIA.exe (gpui already embeds the app
//! manifest with DPI awareness and the segment heap).

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/nexora.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = env!("CARGO_PKG_VERSION");
    let numbers: Vec<String> = version
        .split('.')
        .map(|n| n.parse::<u16>().unwrap_or(0).to_string())
        .chain(std::iter::repeat("0".into()))
        .take(4)
        .collect();
    let numbers = numbers.join(",");
    let icon = format!("{}/assets/nexora.ico", env!("CARGO_MANIFEST_DIR")).replace('\\', "/");
    // gpui looks for the icon of its windows in number 1.
    let rc = format!(
        "1 ICON \"{icon}\"\n1 VERSIONINFO\nFILEVERSION {numbers}\nPRODUCTVERSION {numbers}\nBEGIN\n BLOCK \"StringFileInfo\"\n BEGIN\n  BLOCK \"040904b0\"\n  BEGIN\n\
         \x20  VALUE \"FileDescription\", \"Nexora IA\"\n   VALUE \"ProductName\", \"Nexora IA\"\n   VALUE \"OriginalFilename\", \"NexoraIA.exe\"\n\
         \x20  VALUE \"FileVersion\", \"{version}\"\n   VALUE \"ProductVersion\", \"{version}\"\n  END\n END\n\
         \x20BLOCK \"VarFileInfo\"\n BEGIN\n  VALUE \"Translation\", 0x409, 1200\n END\nEND\n"
    );
    let out = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("nexora.rc");
    std::fs::write(&out, rc).unwrap();
    // A missing resource compiler must not break the build: the exe just lacks metadata.
    let _ = embed_resource::compile(&out, embed_resource::NONE).manifest_optional();
}
