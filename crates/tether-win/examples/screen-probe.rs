//! Tries screen capture and encoding on a PC without Tether. It keeps 8 seconds of
//! the main screen in screen-probe.h264 next to where it is run, and prints what
//! worked. `screen-probe [height] [fps]`.

#[cfg(windows)]
fn main() {
    let mut args = std::env::args().skip(1);
    let height = args.next().and_then(|a| a.parse().ok()).unwrap_or(720);
    let fps = args.next().and_then(|a| a.parse().ok()).unwrap_or(30);
    let Ok(mut file) = std::fs::File::create("screen-probe.h264") else {
        eprintln!("cannot write screen-probe.h264 here");
        std::process::exit(1);
    };
    let code = tether_win::screen::probe(height, fps, 8, &mut file, &mut |line| println!("{line}"));
    println!("{}", if code == 0 { "PASS" } else { "FAIL" });
    std::process::exit(code);
}

#[cfg(not(windows))]
fn main() {}
