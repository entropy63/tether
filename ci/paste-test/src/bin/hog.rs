#![windows_subsystem = "windows"]
use paste_test::*;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The pattern measured on the laptop: 9 to 23 openings between 1 and 103 ms after a
/// change, 1 to 2 ms each, now and then 8.
fn fdm(window: HWND) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEED: AtomicU64 = AtomicU64::new(0x2545F4914F6CDD1D);
    let random = |n: u64| {
        let mut x = SEED.load(Ordering::Relaxed);
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        SEED.store(x, Ordering::Relaxed);
        x % n
    };
    let changed = std::time::Instant::now();
    let until = |micros: u64| {
        while changed.elapsed() < Duration::from_micros(micros) {
            std::hint::spin_loop();
        }
    };
    let mut at: Vec<u64> = (0..9 + random(15)).map(|_| 1_000 + random(102_000)).collect();
    at.sort_unstable();
    for start in at {
        until(start);
        let hold = if random(20) == 0 { 8_000 } else { 1_000 + random(1_000) };
        if unsafe { OpenClipboard(Some(window)) }.is_ok() {
            until(start.max(changed.elapsed().as_micros() as u64) + hold);
            let _ = unsafe { CloseClipboard() };
        }
    }
}

/// The second measurement: 22 to 27 openings in one burst of about 21 ms, which in
/// 34 of 137 copies starts 50 to 67 ms after the change and otherwise within 10 ms.
fn late(window: HWND) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEED: AtomicU64 = AtomicU64::new(0x9E3779B97F4A7C15);
    let random = |n: u64| {
        let mut x = SEED.load(Ordering::Relaxed);
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        SEED.store(x, Ordering::Relaxed);
        x % n
    };
    let changed = std::time::Instant::now();
    let until = |micros: u64| {
        while changed.elapsed() < Duration::from_micros(micros) {
            std::hint::spin_loop();
        }
    };
    let start = if random(137) < 34 { 50_000 + random(17_000) } else { 1_000 + random(9_000) };
    let mut at: Vec<u64> = (0..22 + random(6)).map(|_| start + random(21_000)).collect();
    at.sort_unstable();
    for begin in at {
        until(begin);
        if unsafe { OpenClipboard(Some(window)) }.is_ok() {
            until(begin.max(changed.elapsed().as_micros() as u64) + 400 + random(400));
            let _ = unsafe { CloseClipboard() };
        }
    }
}

unsafe extern "system" fn proc_(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        if std::env::args().nth(1).as_deref() == Some("fdm") {
            fdm(window);
            return LRESULT(0);
        }
        if std::env::args().nth(1).as_deref() == Some("late") {
            late(window);
            return LRESULT(0);
        }
        let arg = |i| std::env::args().nth(i).unwrap().parse::<u64>().unwrap();
        std::thread::sleep(Duration::from_millis(arg(1)));
        if unsafe { OpenClipboard(Some(window)) }.is_ok() {
            std::thread::sleep(Duration::from_millis(arg(2)));
            let _ = unsafe { CloseClipboard() };
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(window, msg, w, l) }
}

fn main() {
    let window = window("Hog", Some(proc_), WS_OVERLAPPED, None);
    unsafe { AddClipboardFormatListener(window).unwrap() };
    pump_forever();
}
