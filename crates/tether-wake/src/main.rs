//! Runs on a computer that stays at home and is always on. When the owner's phone
//! asks over Tailscale, it wakes the sleeping PC from inside the home network.
//!
//! The file for everybody knows no PC. Started by hand on the PC to wake, it makes a
//! file for that one. This second file installs itself, or shows the address for the
//! phone. The rest is a small Windows service.
#![windows_subsystem = "windows"]
// Everything but the Windows calls also builds, and is tested, elsewhere.
#![cfg_attr(not(windows), allow(dead_code))]

mod http;
mod make;
mod packet;
mod pc;
mod probe;
mod server;
mod setup;
mod state;
mod texts;
mod trailer;
mod values;
mod version;
#[cfg(windows)]
mod windows;
mod worlds;

fn main() {
    // First of all: from here on Windows looks for DLLs in System32 only.
    #[cfg(windows)]
    if !windows::only_system_dlls() {
        std::process::exit(windows::unsafe_here());
    }
    let given: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let given: Vec<&str> = given.iter().map(String::as_str).collect();
    #[cfg(windows)]
    std::process::exit(windows::start(&given));
    #[cfg(not(windows))]
    panic!("only for Windows {given:?}");
}
