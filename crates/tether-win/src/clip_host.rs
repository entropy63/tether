//! The listener: one thread with a message-only window hears about copies and the
//! shortcut. Two helpers keep it free: one reads the clipboard (which can stall
//! when the copying program is slow), one calls the app.

use crate::host::HostEvent;
use crate::{capture, clip_io, keys};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;
use tether_core::Shortcut;
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_HOTKEY_ALREADY_REGISTERED, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetWindowLongPtrW, IsWindow,
    PostMessageW, PostQuitMessage, RegisterClassW, SendMessageW, SetWindowLongPtrW, GWLP_USERDATA, HWND_MESSAGE, MSG,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLIPBOARDUPDATE, WM_CLOSE, WM_DESTROY, WM_HOTKEY, WNDCLASSW,
};

/// Our own message: change the shortcut. The modifiers and key travel in the two
/// message numbers, so no pointer is ever taken from a message.
const SET_SHORTCUT: u32 = WM_APP + 1;
const DONE: isize = 1;
const TAKEN: isize = 2;
const FAILED: isize = 3;

/// Lives on the window thread only.
struct State {
    changed: Sender<()>,
    events: Sender<HostEvent>,
    /// The registered shortcut: id, modifiers, key.
    hotkey: Cell<Option<(i32, u32, u32)>>,
}

pub struct ClipHost {
    window: isize,
    thread: Option<JoinHandle<()>>,
    stopped: Arc<AtomicBool>,
}

impl ClipHost {
    /// `on_event` is called on one thread of its own, one event at a time.
    pub fn start(mut on_event: impl FnMut(HostEvent) + Send + 'static) -> Result<ClipHost, String> {
        let stopped = Arc::new(AtomicBool::new(false));
        let (events, incoming) = channel::<HostEvent>();
        let (changed, changes) = channel::<()>();
        let (ready, started) = channel::<Result<isize, String>>();
        let cannot = |_| "The clipboard helper could not start".to_string();

        let stop = stopped.clone();
        std::thread::Builder::new()
            .name("clip-events".into())
            .spawn(move || {
                for event in incoming {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    on_event(event);
                }
            })
            .map_err(cannot)?;

        let copies = events.clone();
        std::thread::Builder::new()
            .name("clip-reader".into())
            .spawn(move || {
                let mut last = 0;
                while changes.recv().is_ok() {
                    // Let the copying program finish: many add formats in a second step.
                    std::thread::sleep(Duration::from_millis(40));
                    while changes.try_recv().is_ok() {}
                    if let Some(copy) = clip_io::grab(&mut last).and_then(capture::convert) {
                        if copies.send(HostEvent::Copy(copy)).is_err() {
                            break;
                        }
                    }
                }
            })
            .map_err(cannot)?;

        let thread = std::thread::Builder::new()
            .name("clip-window".into())
            .spawn(move || run(State { changed, events, hotkey: Cell::new(None) }, ready))
            .map_err(cannot)?;

        let window = started.recv().map_err(|_| "The clipboard helper could not start".to_string())??;
        Ok(ClipHost { window, thread: Some(thread), stopped })
    }

    /// Register (replacing the previous one) or remove the global shortcut. Errors if
    /// taken, and then the previous one stays.
    pub fn set_shortcut(&self, shortcut: Option<Shortcut>) -> Result<(), String> {
        let (modifiers, key) = match shortcut {
            Some(s) => (keys::hotkey_modifiers(&s)?, s.key),
            None => (0, 0),
        };
        let window = hwnd(self.window);
        // SAFETY: a message with two plain numbers to our own window.
        let answer = unsafe {
            if !IsWindow(Some(window)).as_bool() {
                return Err("The clipboard helper has stopped".into());
            }
            SendMessageW(window, SET_SHORTCUT, Some(WPARAM(modifiers as usize)), Some(LPARAM(key as isize)))
        };
        match answer.0 {
            DONE => Ok(()),
            TAKEN => Err("Another program already uses this shortcut".into()),
            _ => Err("Windows did not accept this shortcut".into()),
        }
    }
}

impl Drop for ClipHost {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        // SAFETY: asks our own window to close.
        let posted = unsafe { PostMessageW(Some(hwnd(self.window)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if let (Ok(()), Some(thread)) = (posted, self.thread.take()) {
            let _ = thread.join();
        }
    }
}

fn hwnd(window: isize) -> HWND {
    HWND(window as *mut core::ffi::c_void)
}

fn run(state: State, ready: Sender<Result<isize, String>>) {
    let window = match create_window() {
        Ok(window) => window,
        Err(e) => {
            let _ = ready.send(Err(format!("The clipboard helper could not start (code {:#x})", e.code().0)));
            return;
        }
    };
    // SAFETY: `state` outlives the window: the loop below ends only after the window
    // is destroyed, and the pointer is cleared then.
    unsafe {
        SetWindowLongPtrW(window, GWLP_USERDATA, &state as *const State as isize);
        if let Err(e) = AddClipboardFormatListener(window) {
            let _ = DestroyWindow(window);
            let _ = ready.send(Err(format!("Windows would not report copies (code {:#x})", e.code().0)));
            return;
        }
        let _ = ready.send(Ok(window.0 as isize));
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
}

fn create_window() -> windows::core::Result<HWND> {
    // SAFETY: registers a class with a valid window procedure and makes one
    // message-only window of it.
    unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: w!("TetherClipHost"),
            ..Default::default()
        };
        // Fails harmlessly if a host ran before in this process.
        RegisterClassW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            w!(""),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance),
            None,
        )
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the pointer is null or the `State` of this thread's `run`. Only shared
    // references are made, so a message arriving inside another is fine.
    let state = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref() };
    let Some(state) = state else {
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    };
    match message {
        WM_CLIPBOARDUPDATE => {
            let _ = state.changed.send(());
            LRESULT(0)
        }
        WM_HOTKEY => {
            // Taken now, before any of our windows shows.
            let _ = state.events.send(HostEvent::Hotkey(crate::target::current_target()));
            LRESULT(0)
        }
        SET_SHORTCUT => LRESULT(register(window, state, wparam.0 as u32, lparam.0 as u32)),
        WM_DESTROY => {
            // SAFETY: undoes what this window registered.
            unsafe {
                let _ = RemoveClipboardFormatListener(window);
                if let Some((id, ..)) = state.hotkey.take() {
                    let _ = UnregisterHotKey(Some(window), id);
                }
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        // SAFETY: the default for everything else, including closing.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// `key` 0 removes the shortcut. The new one is taken before the old one is let go,
/// so a failure leaves the old one working.
fn register(window: HWND, state: &State, modifiers: u32, key: u32) -> isize {
    let current = state.hotkey.get();
    if key != 0 && current.is_some_and(|(_, m, k)| m == modifiers && k == key) {
        return DONE;
    }
    let id = if current.is_some_and(|(id, ..)| id == 1) { 2 } else { 1 };
    // SAFETY: hot keys of our own window, on its own thread.
    unsafe {
        if key != 0 {
            let flags = HOT_KEY_MODIFIERS(modifiers) | MOD_NOREPEAT;
            if RegisterHotKey(Some(window), id, flags, key).is_err() {
                let code = GetLastError();
                log::warn!("shortcut not registered, code {}", code.0);
                return if code == ERROR_HOTKEY_ALREADY_REGISTERED { TAKEN } else { FAILED };
            }
        }
        if let Some((old, ..)) = current {
            let _ = UnregisterHotKey(Some(window), old);
        }
    }
    state.hotkey.set((key != 0).then_some((id, modifiers, key)));
    DONE
}
