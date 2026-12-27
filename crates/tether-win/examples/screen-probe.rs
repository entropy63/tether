//! Tries screen capture and encoding on a PC without Tether, one stage at a time,
//! and prints what worked. It keeps nothing of the screen. `screen-probe [height] [fps] [bare]`;
//! with `bare` it draws nothing on the screen either.

#[cfg(windows)]
fn main() {
    let mut args = std::env::args().skip(1);
    let height = args.next().and_then(|a| a.parse().ok()).unwrap_or(720);
    let fps = args.next().and_then(|a| a.parse().ok()).unwrap_or(30);
    let bare = args.next().is_some_and(|a| a == "bare");
    let code = tether_win::screen::probe(height, fps, bare, &mut |line| println!("{line}"));
    println!("{}", if code == 0 { "PASS" } else { "FAIL" });
    std::process::exit(code);
}

#[cfg(not(windows))]
fn main() {}
