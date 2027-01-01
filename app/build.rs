//! The camera part (crates/tether-camera) goes into the program, so that Tether stays one file.
//! It has a profile of its own and is built before: `TETHER_CAMERA_DLL` says where it is. Without
//! it Tether works, and shows nothing of the camera.

use std::path::Path;

fn main() {
    const DLL: &str = "TETHER_CAMERA_DLL";
    println!("cargo:rerun-if-env-changed={DLL}");
    let out = std::env::var_os("OUT_DIR").expect("cargo gives it");
    let part = Path::new(&out).join("camera-part.dll");
    match std::env::var_os(DLL).filter(|dll| !dll.is_empty()) {
        Some(dll) => {
            println!("cargo:rerun-if-changed={}", Path::new(&dll).display());
            std::fs::copy(&dll, &part).unwrap_or_else(|e| panic!("{DLL} cannot be read: {e}"));
        }
        None => {
            println!("cargo:warning={DLL} is not set: this Tether has no camera for the PC's apps");
            std::fs::write(&part, b"").expect("the folder is ours");
        }
    }
    tauri_build::build()
}
