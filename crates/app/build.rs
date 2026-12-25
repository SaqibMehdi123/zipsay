//! Tells Windows to use its modern controls and sharp text on every screen.

fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    let target = |name: &str| std::env::var(name).unwrap_or_default();
    if target("CARGO_CFG_TARGET_ENV") == "msvc" {
        let folder = target("CARGO_MANIFEST_DIR");
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{folder}\\app.manifest");
    }
}
