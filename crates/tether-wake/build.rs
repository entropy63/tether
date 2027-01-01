//! Adds the manifest and the file's properties, and says where Windows may look for DLLs.

use std::{env, fs};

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

        let file = format!("{}\\properties.res", env::var("OUT_DIR").expect("cargo sets it"));
        fs::write(&file, resource(&properties())).expect("the folder for it is there");
        println!("cargo::rustc-link-arg={file}");
    }
}

/// What Windows shows under Properties, Details (VS_VERSIONINFO).
fn properties() -> Vec<u8> {
    let version = env::var("CARGO_PKG_VERSION").expect("cargo sets it");
    let part =
        |name: &str| env::var(name).ok().and_then(|n| n.parse::<u32>().ok()).expect("a version of three numbers");
    let high = part("CARGO_PKG_VERSION_MAJOR") << 16 | part("CARGO_PKG_VERSION_MINOR");
    let low = part("CARGO_PKG_VERSION_PATCH") << 16;
    // A 64-bit program for Windows; the file and the product have the same version.
    let fixed = [0xFEEF_04BD, 0x0001_0000, high, low, high, low, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0];
    let fixed: Vec<u8> = fixed.iter().flat_map(|n: &u32| n.to_le_bytes()).collect();
    let texts = [
        ("FileDescription", "Tether Wake"),
        ("FileVersion", &version),
        ("InternalName", "tether-wake"),
        ("OriginalFilename", "tether-wake.exe"),
        ("ProductName", "Tether Wake"),
        ("ProductVersion", &version),
    ];
    let texts = texts.map(|(name, text)| {
        let text = wide(text);
        node(name, true, text.len() / 2, &text, &[])
    });
    // American English, in UTF-16.
    let table = node("040904B0", true, 0, &[], &texts);
    let language = [0x0409u16.to_le_bytes(), 0x04B0u16.to_le_bytes()].concat();
    let language = node("Translation", false, language.len(), &language, &[]);
    let parts = [node("StringFileInfo", true, 0, &[], &[table]), node("VarFileInfo", true, 0, &[], &[language])];
    node("VS_VERSION_INFO", false, fixed.len(), &fixed, &parts)
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// Everything in there begins at a multiple of four bytes.
fn even(bytes: &mut Vec<u8>) {
    bytes.resize(bytes.len().next_multiple_of(4), 0);
}

fn node(name: &str, text: bool, length: usize, value: &[u8], inside: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0; 2];
    out.extend((length as u16).to_le_bytes());
    out.extend(u16::from(text).to_le_bytes());
    out.extend(wide(name));
    even(&mut out);
    out.extend(value);
    for part in inside {
        even(&mut out);
        out.extend(part);
    }
    let whole = out.len() as u16;
    out[..2].copy_from_slice(&whole.to_le_bytes());
    out
}

/// A file with this one resource, as Windows' own compiler for them writes it.
fn resource(data: &[u8]) -> Vec<u8> {
    let entry = |length: usize, kind: u16, name: u16, flags: u16, language: u16| {
        let mut head = Vec::new();
        head.extend((length as u32).to_le_bytes());
        head.extend(32u32.to_le_bytes());
        head.extend(
            [0xFFFF, kind, 0xFFFF, name, 0, 0, flags, language, 0, 0, 0, 0].iter().flat_map(|n| n.to_le_bytes()),
        );
        head
    };
    // It begins with an empty one. 16 is the kind for versions.
    let mut out = entry(0, 0, 0, 0, 0);
    out.extend(entry(data.len(), 16, 1, 0x30, 0x0409));
    out.extend(data);
    even(&mut out);
    out
}
