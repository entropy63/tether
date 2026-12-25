//! The program pasted into. It reads the clipboard 4 to 50 ms after Ctrl+V, as the
//! real ones did. With `nowindow` it reads it itself, without giving a window, so
//! that nothing outside can see that it did.
#![windows_subsystem = "windows"]
use paste_test::*;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;

unsafe extern "system" fn proc_(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_SETFOCUS || msg == WM_ACTIVATE {
        if let Ok(edit) = unsafe { FindWindowExW(Some(window), None, w!("EDIT"), None) } {
            let _ = unsafe { SetFocus(Some(edit)) };
        }
    }
    unsafe { DefWindowProcW(window, msg, w, l) }
}

/// As a program that opens the clipboard with no window does its paste.
unsafe fn paste_without_window(edit: HWND) {
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        if let Ok(data) = GetClipboardData(13) {
            let memory = HGLOBAL(data.0);
            let text = GlobalLock(memory) as *const u16;
            if !text.is_null() {
                SendMessageW(edit, 0x00C2, Some(WPARAM(1)), Some(LPARAM(text as isize))); // EM_REPLACESEL
                let _ = GlobalUnlock(memory);
            }
        }
        let _ = CloseClipboard();
    }
}

fn main() {
    let nowindow = std::env::args().nth(1).as_deref() == Some("nowindow");
    let top = window("PasteTarget", Some(proc_), WS_OVERLAPPEDWINDOW | WS_VISIBLE, None);
    let module = unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap() };
    let mut seed = 0x2545F4914F6CDD1Du64;
    unsafe {
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_MULTILINE as u32),
            0,
            0,
            500,
            300,
            Some(top),
            None,
            Some(module.into()),
            None,
        )
        .unwrap();
        let _ = SetForegroundWindow(top);
        let _ = SetFocus(Some(edit));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == WM_KEYDOWN && msg.wParam.0 == 0x56 && GetKeyState(0x11) < 0 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                std::thread::sleep(std::time::Duration::from_millis(4 + seed % 47));
                if nowindow {
                    paste_without_window(edit);
                    continue;
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
