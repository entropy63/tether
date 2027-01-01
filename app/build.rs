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
            let data = std::fs::read(&dll).unwrap_or_else(|e| panic!("{DLL} cannot be read: {e}"));
            // Not on every Windows, and without it the camera service could not load the part.
            let runtime = data.windows(9).any(|name| name.eq_ignore_ascii_case(b"vcruntime"));
            assert!(!runtime, "the camera part asks for the Visual C++ runtime, see its build.rs");
            std::fs::write(&part, data).expect("the folder is ours");
        }
        None => {
            println!("cargo:warning={DLL} is not set: this Tether has no camera for the PC's apps");
            std::fs::write(&part, b"").expect("the folder is ours");
        }
    }
    tauri_build::build()
}
