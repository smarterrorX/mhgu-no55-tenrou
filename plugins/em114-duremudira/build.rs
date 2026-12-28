fn main() {
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("arm")
        || std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("switch")
    {
        return;
    }
    println!("cargo:rerun-if-env-changed=DUREMUDIRA_GEAR");
    println!("cargo:rustc-check-cfg=cfg(tenrou_gear)");
    if std::env::var("DUREMUDIRA_GEAR").as_deref() == Ok("1") {
        println!("cargo:rustc-cfg=tenrou_gear");
    }
    println!("cargo:rerun-if-env-changed=TENROU_BUNDLE");
    println!("cargo:rustc-check-cfg=cfg(tenrou_bundle)");
    if std::env::var("TENROU_BUNDLE").as_deref() == Ok("1") {
        println!("cargo:rustc-cfg=tenrou_bundle");
    }
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg=-T{dir}/link/switch32.ld");
    println!("cargo:rustc-link-arg=--build-id=sha1");
    println!("cargo:rerun-if-changed=link/switch32.ld");
}
