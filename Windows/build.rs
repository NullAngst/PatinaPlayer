//! Puts the icon, the manifest, the version and the product's name in the EXE. Does
//! nothing for any other system.

fn main() {
    println!("cargo:rerun-if-changed=patinaplayer.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-env-changed=PATINA_VERSION");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("PATINA_VERSION")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("CARGO_PKG_VERSION").ok())
        .unwrap_or_default();
    let version = version.trim().trim_start_matches(['v', 'V']);
    let mut r = winresource::WindowsResource::new();
    r.set_icon("patinaplayer.ico")
        .set_manifest_file("app.manifest")
        .set("ProductName", "PatinaPlayer")
        // What Task Manager and the volume mixer call it.
        .set("FileDescription", "PatinaPlayer")
        .set("OriginalFilename", "PatinaPlayer.exe")
        .set("LegalCopyright", "GPL-3.0-or-later")
        .set("FileVersion", version)
        .set("ProductVersion", version);
    let n = numbers(version);
    r.set_version_info(winresource::VersionInfo::FILEVERSION, n);
    r.set_version_info(winresource::VersionInfo::PRODUCTVERSION, n);
    r.compile().expect("the EXE's icon, manifest and version");
}

/// "5.5.0-rc1" as Windows counts versions: four numbers of 16 bits.
fn numbers(version: &str) -> u64 {
    let plain = version.split(['-', '+']).next().unwrap_or_default();
    let mut parts = plain.split('.').map(|p| p.parse::<u16>().unwrap_or(0));
    (0..4).fold(0, |n, _| (n << 16) | u64::from(parts.next().unwrap_or(0)))
}
