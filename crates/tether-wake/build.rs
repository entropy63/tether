//! Checks the values of the PC to wake, which come from environment variables at
//! build time and are never in the repository, and adds the manifest.

#[allow(dead_code)]
#[path = "src/values.rs"]
mod values;

use std::env;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=src/values.rs");
    println!("cargo::rerun-if-changed=tether-wake.manifest");
    let given: Vec<Option<String>> = values::VARIABLES
        .iter()
        .map(|name| {
            println!("cargo::rerun-if-env-changed={name}");
            env::var(name).ok()
        })
        .collect();
    // With none at all only tests and checks compile: `pc.rs` stops a real build.
    if given.iter().any(Option::is_some) {
        let read = |i: usize| given[i].as_deref().unwrap_or_default();
        // The sentence names the variable, never its value.
        if let Err(variable) = values::check([read(0), read(1), read(2), read(3), read(4)]) {
            println!("cargo::error={variable} is missing or not in its right form");
        }
    }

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
