use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn window(class: &str, proc_: WNDPROC, style: WINDOW_STYLE, parent: Option<HWND>) -> HWND {
    unsafe {
        let module = GetModuleHandleW(None).unwrap();
        let name = HSTRING::from(class);
        let wc = WNDCLASSW {
            lpfnWndProc: proc_,
            hInstance: module.into(),
            lpszClassName: PCWSTR(name.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc);
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            &name,
            &name,
            style,
            50,
            50,
            600,
            400,
            parent,
            None,
            Some(module.into()),
            None,
        )
        .unwrap()
    }
}

pub fn pump_forever() {
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
