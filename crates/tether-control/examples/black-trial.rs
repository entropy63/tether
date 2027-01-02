//! Black screens on the real monitors, for some seconds. Only for the owner of the PC, or with
//! their yes.
//!
//! * `black-trial`: says what it would do. Changes nothing.
//! * `black-trial --black`: every monitor is black for 8 seconds, or until Esc. It tells how
//!   bright the screen was to each way of looking at it that the phone's preview has, before and
//!   while it is black: the same both times is right, 16 is wrong. Nothing of a picture is kept.
//!
//! Ending the program in any way ends the black.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    use std::time::{Duration, Instant};
    use tether_control::{Machine, SystemMachine};

    if !std::env::args().any(|a| a == "--black") {
        println!("With --black every monitor is black for 8 seconds. Esc ends it sooner.");
        return;
    }
    tether_control::screens::real_pixels();
    let pc = SystemMachine::default();
    let before = tether_win::screen::seen_brightness();
    if pc.set_black(true).is_err() {
        println!("FAIL: the screens could not be made black");
        return;
    }
    let begun = Instant::now();
    std::thread::sleep(Duration::from_secs(1));
    let black = tether_win::screen::seen_brightness();
    while pc.black() == Some(true) && begun.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let esc = pc.black() == Some(false);
    let _ = pc.set_black(false);
    for ((way, was), (_, is)) in before.into_iter().zip(black) {
        println!("{way}: {was:?} before, {is:?} while black");
    }
    println!("ended by {}", if esc { "Esc, or Windows" } else { "the time" });
}
