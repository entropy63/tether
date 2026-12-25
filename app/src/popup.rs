//! The history popup. Its window is made once at start and only hidden, so that it
//! can appear at once. While hidden, the page is out of sight but kept ready.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};
use tether_win::Target;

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
    // Reset and redraw now, so the next opening starts clean. It rests after that.
    let _ = app.emit_to(LABEL, "popup-open", ());
}

/// The page has drawn.
pub fn ready(app: &AppHandle) {
    let (Some(popup), Some(window)) = (app.try_state::<Popup>(), app.get_webview_window(LABEL)) else { return };
    let (visible, asked) = {
        let mut state = popup.state();
        (state.shown.is_some(), state.asked.take())
    };
    if !visible {
        rest(&window);
    } else if let Some(t) = asked {
        log::info!("popup drawn in {} ms", t.elapsed().as_millis());
    }
}

pub fn history_changed(app: &AppHandle) {
    if app.try_state::<Popup>().is_some_and(|p| p.state().shown.is_some()) {
        let _ = app.emit_to(LABEL, "history-changed", ());
    }
}

/// The hidden page is told it is out of sight, which stops its drawing, but it is not
/// suspended (`TrySuspend`). A suspended page is pushed out of memory, and the first
/// opening after a while then took up to a fifth of a second with a long history,
/// against 50 to 60 ms kept awake. That costs about 30 MB and a sliver of processor.
/// Asking for the low memory level made the first opening slower still.
#[cfg(windows)]
fn rest(window: &WebviewWindow) {
    let app = window.app_handle().clone();
    let _ = window.with_webview(move |view| {
        // Opened again in the meantime: leave it awake.
        if app.try_state::<Popup>().is_some_and(|p| p.state().shown.is_some()) {
            return;
        }
        // SAFETY: called on the web view's own thread with its live controller.
        unsafe {
            let _ = view.controller().SetIsVisible(false);
        }
        log::info!("popup out of sight and ready");
    });
}

#[cfg(windows)]
fn wake(window: &WebviewWindow) {
    // SAFETY: as in `rest`.
    let _ = window.with_webview(|view| unsafe {
        let _ = view.controller().SetIsVisible(true);
    });
}

#[cfg(not(windows))]
fn rest(_window: &WebviewWindow) {}

#[cfg(not(windows))]
fn wake(_window: &WebviewWindow) {}
