fn main() {
    println!("cargo:rerun-if-changed=packaging/windows/hardware-specs-os.rc");
    println!("cargo:rerun-if-changed=assets/icons/windows/hardware-specs-os.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = env!("CARGO_PKG_VERSION");
    let mut parts = version.split('.').map(|p| p.parse::<u16>().unwrap_or(0));
    let macros = [
        format!("VERSION_MAJOR={}", parts.next().unwrap_or(0)),
        format!("VERSION_MINOR={}", parts.next().unwrap_or(0)),
        format!("VERSION_PATCH={}", parts.next().unwrap_or(0)),
        format!("VERSION_TEXT=\"{version}\""),
    ];
    if let Err(error) = embed_resource::compile("packaging/windows/hardware-specs-os.rc", &macros).manifest_optional() {
        println!("cargo:warning=could not embed the Windows icon: {error}");
    }
}
