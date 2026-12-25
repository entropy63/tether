//! The history popup. Its window is made once at start and only hidden, so that it
//! can appear at once. While hidden, the web view is put to sleep to give memory back.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};
use tether_win::Target;

use crate::history::Clip;

pub const LABEL: &str = "popup";
const WIDTH: f64 = 400.0;
const HEIGHT: f64 = 600.0;

#[derive(Default)]
struct State {
    shown: Option<Instant>,
    /// Set until the page has drawn the list, to log how long that took.
    asked: Option<Instant>,
    target: Option<Target>,
}

#[derive(Default)]
pub struct Popup(Mutex<State>);

impl Popup {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The window that was in front when the popup was opened.
    pub fn target(&self) -> isize {
        self.state().target.map(|t| t.window).unwrap_or(0)
    }
}

pub fn create(app: &AppHandle) {
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("popup.html".into()))
        .title("Tether clipboard")
        .inner_size(WIDTH, HEIGHT)
        .decorations(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .focused(false)
        .shadow(true)
        .build();
    let window = match built {
        Ok(w) => w,
        Err(e) => {
            log::error!("popup window failed: {e}");
            return;
        }
    };
    let handle = app.clone();
    window.on_window_event(move |event| match event {
        // Alt+F4 must only hide it.
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            hide(&handle);
        }
        WindowEvent::Focused(false) => hide_if_left(&handle),
        _ => {}
    });
}

fn hwnd(window: &WebviewWindow) -> isize {
    #[cfg(windows)]
    {
        window.hwnd().map(|h| h.0 as isize).unwrap_or(0)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        0
    }
}

/// Focus events also fire while focus moves inside the window, so look again shortly after.
fn hide_if_left(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(120));
        let (Some(popup), Some(window)) = (app.try_state::<Popup>(), app.get_webview_window(LABEL)) else { return };
        let fresh = popup.state().shown.is_none_or(|t| t.elapsed() < Duration::from_millis(100));
        if !fresh && tether_win::foreground_window() != hwnd(&window) {
            hide(&app);
        }
    });
}

pub fn toggle(app: &AppHandle, target: Target) {
    let Some(popup) = app.try_state::<Popup>() else { return };
    if popup.state().shown.is_some() {
        hide(app);
        return;
    }
    popup.state().target = Some(target);
    show(app);
}

/// Show at the typing position kept from the last shortcut press.
pub fn show(app: &AppHandle) {
    let (Some(popup), Some(window)) = (app.try_state::<Popup>(), app.get_webview_window(LABEL)) else { return };
    let target = {
        let mut state = popup.state();
        state.shown = Some(Instant::now());
        state.asked = state.shown;
        state.target
    };
    // A history that failed to open (a full disk, a file held by a scanner) is tried again.
    if let Some(clip) = app.try_state::<Clip>() {
        clip.reopen();
    }
    wake(&window);
    if let Some(t) = target {
        let (x, y, w, h) = tether_win::place(WIDTH, HEIGHT, t.x, t.y, t.height, t.work, t.scale);
        // Position first: moving to a screen with another scale resizes the window.
        let _ = window.set_position(PhysicalPosition::new(x, y));
        let _ = window.set_size(LogicalSize::new(w, h));
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
    let _ = window.show();
    let _ = window.set_focus();
    let _ = app.emit_to(LABEL, "popup-show", ());
}

pub fn hide(app: &AppHandle) {
    let (Some(popup), Some(window)) = (app.try_state::<Popup>(), app.get_webview_window(LABEL)) else { return };
    if popup.state().shown.take().is_none() {
        return;
    }
    let _ = window.hide();
    // Reset and redraw now, so the next opening starts clean. It sleeps after that.
    let _ = app.emit_to(LABEL, "popup-open", ());
}

/// The page has drawn. `keyboard`: whether it has the keyboard now.
pub fn ready(app: &AppHandle, keyboard: bool) {
    let (Some(popup), Some(window)) = (app.try_state::<Popup>(), app.get_webview_window(LABEL)) else { return };
    let (visible, asked) = {
        let mut state = popup.state();
        (state.shown.is_some(), state.asked.take())
    };
    if !visible {
        sleep(&window);
    } else if let Some(t) = asked {
        log::info!("popup drawn in {} ms", t.elapsed().as_millis());
        let yes = |b| if b { "yes" } else { "no" };
        let front = tether_win::foreground_window() == hwnd(&window);
        log::info!("popup: shown, in front: {}, page has keyboard: {}", yes(front), yes(keyboard));
    }
}

/// Enter arrived in the page. Only counts and which keys were held: never what is listed.
pub fn enter_seen(items: usize, busy: bool, repeat: bool, alt: bool, win: bool) {
    let yes = |b| if b { "yes" } else { "no" };
    log::info!(
        "popup: Enter reached the page, {items} items, busy: {}, repeat: {}, Alt: {}, Win: {}",
        yes(busy),
        yes(repeat),
        yes(alt),
        yes(win)
    );
}

pub fn history_changed(app: &AppHandle) {
    if app.try_state::<Popup>().is_some_and(|p| p.state().shown.is_some()) {
        let _ = app.emit_to(LABEL, "history-changed", ());
    }
}

/// Suspending stops the page's processor use. Its memory is left in place: asking for
/// the low memory level too made the first opening after a while several times slower.
///
/// The price: the first opening after a long wait took 110 to 290 ms on the build
/// machine with 5,000 items (later ones 50 to 70). Kept awake it took 50 to 60, but
/// the app then held 65 to 78 MB for some minutes after use, over its 60 MB limit.
#[cfg(windows)]
fn sleep(window: &WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    use webview2_com::TrySuspendCompletedHandler;
    use windows_core::Interface;

    let app = window.app_handle().clone();
    let _ = window.with_webview(move |view| {
        // Opened again in the meantime: leave it awake.
        if app.try_state::<Popup>().is_some_and(|p| p.state().shown.is_some()) {
            return;
        }
        // SAFETY: called on the web view's own thread with its live controller.
        unsafe {
            let controller = view.controller();
            let _ = controller.SetIsVisible(false);
            let Ok(core) = controller.CoreWebView2() else { return };
            if let Ok(v) = core.cast::<ICoreWebView2_3>() {
                let done = TrySuspendCompletedHandler::create(Box::new(|result, asleep| {
                    log::info!("popup asleep: {}", result.is_ok() && asleep);
                    Ok(())
                }));
                let _ = v.TrySuspend(&done);
            }
        }
    });
}

#[cfg(windows)]
fn wake(window: &WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    use windows_core::Interface;

    let _ = window.with_webview(|view| {
        // SAFETY: as in `sleep`.
        unsafe {
            let controller = view.controller();
            if let Ok(core) = controller.CoreWebView2() {
                if let Ok(v) = core.cast::<ICoreWebView2_3>() {
                    let _ = v.Resume();
                }
            }
            let _ = controller.SetIsVisible(true);
        }
    });
}

#[cfg(not(windows))]
fn sleep(_window: &WebviewWindow) {}

#[cfg(not(windows))]
fn wake(_window: &WebviewWindow) {}
