//! Windows' camera service loads this DLL, on PCs where nobody installed Microsoft's Visual C++ runtime:
//! without that the DLL would not load and the camera would not be there. So its code goes into the DLL.
//! What is linked instead is on every Windows.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    for not in ["vcruntime", "vcruntimed", "libvcruntimed", "msvcrt", "msvcrtd", "libcmtd", "libucrt", "libucrtd"] {
        println!("cargo:rustc-link-arg-cdylib=/NODEFAULTLIB:{not}.lib");
    }
    for instead in ["libcmt", "libvcruntime", "ucrt"] {
        println!("cargo:rustc-link-arg-cdylib=/DEFAULTLIB:{instead}.lib");
    }
}
