use std::time::Duration;
use tether_clip::Content;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn main() {
    let rounds: u32 = std::env::args().nth(1).unwrap().parse().unwrap();
    let (top, edit) = unsafe {
        let top = FindWindowW(w!("PasteTarget"), None).unwrap();
        (top, FindWindowExW(Some(top), None, w!("EDIT"), None).unwrap())
    };
    let (mut lost, mut errors, mut wrong) = (0, 0, 0);
    let mut slowest = Duration::ZERO;
    let mut took = Vec::new();
    for i in 0..rounds {
        unsafe { SendMessageW(edit, WM_SETTEXT, Some(WPARAM(0)), Some(LPARAM(w!("").as_ptr() as isize))) };
        let text = format!("paste number {i}");
        let started = std::time::Instant::now();
        let content = Content::Text { text: text.clone(), html: None, rtf: None };
        if let Err(e) = tether_win::set_clipboard(&content, false)
            .and_then(|()| tether_win::paste_into(top.0 as isize, || tether_win::set_clipboard(&content, false)))
        {
            errors += 1;
            println!("  error: {e}");
        }
        slowest = slowest.max(started.elapsed());
        took.push(started.elapsed());
        std::thread::sleep(Duration::from_millis(250));
        let mut buffer = [0u16; 128];
        let n =
            unsafe { SendMessageW(edit, WM_GETTEXT, Some(WPARAM(128)), Some(LPARAM(buffer.as_mut_ptr() as isize))) }.0;
        let got = String::from_utf16_lossy(&buffer[..n as usize]);
        if got.is_empty() {
            lost += 1;
        } else if got != text {
            wrong += 1;
        }
    }
    took.sort();
    println!(
        "{rounds} pastes: {lost} lost, {wrong} wrong, {errors} errors said, slowest {} ms, usual {} ms",
        slowest.as_millis(),
        took[took.len() / 2].as_millis()
    );
}
