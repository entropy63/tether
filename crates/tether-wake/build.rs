//! Adds the manifest, and says where Windows may look for DLLs.

use std::env;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=tether-wake.manifest");
    if env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc") {
        let folder = env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        // The boxes with buttons of our own need version 6 of Windows' controls.
        println!("cargo::rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo::rustc-link-arg=/MANIFESTUAC:NO");
        println!("cargo::rustc-link-arg=/MANIFESTINPUT:{folder}\\tether-wake.manifest");
        // The DLLs that Windows loads before `main` come from System32 only, never
        // from the folder of the download, because the same file also runs as
        // administrator. `main` sets the same for all that are loaded later.
        println!("cargo::rustc-link-arg=/DEPENDENTLOADFLAG:0x800");
    }
}
