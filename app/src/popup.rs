//! The popup: the clipboard history at the text cursor, or the phone controls beside
//! the tray icon. One window, made once at start and only hidden, so that it can
//! appear at once. While hidden, the web view is put to sleep to give memory back.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};
use tether_win::{Rect, Target};

use crate::history::Clip;
use crate::theme::{self, paint};

pub const LABEL: &str = "popup";
const WIDTH: f64 = 400.0;
const HEIGHT: f64 = 600.0;
const PHONE_WIDTH: f64 = 340.0;
/// Until the page says how tall the phone controls are.
const PHONE_HEIGHT: f64 = 465.0;
/// A click on the tray icon this soon after the controls lost the keyboard is the
/// click that took it away: they stay closed.
const JUST_LEFT: Duration = Duration::from_millis(400);
/// The page normally says how tall it is within a moment; show the window anyway.
const SHOW_BY: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum View {
    #[default]
    History,
    Phone,
}

#[derive(Default)]
struct State {
    view: View,
    /// The tray icon, as last clicked.
    icon: Rect,
    /// The target is the program remembered from before the tray was reached.
    from_tray: bool,
    /// The phone controls were open when the button went down on the icon.
    pressed_open: bool,
    /// When losing the keyboard last closed the phone controls.
    left: Option<Instant>,
    /// A box of ours is open: losing the keyboard to it does not close.
    holding: bool,
    /// How tall the page last said the phone controls are.
    height: f64,
    /// The window waits for that before it appears.
    hidden_yet: bool,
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
    /// 0 when there is no window that is certainly the right one.
    pub fn target(&self) -> isize {
        let (window, from_tray) = {
            let state = self.state();
            (state.target.map(|t| t.window).unwrap_or(0), state.from_tray)
        };
        // Looked at again: it may have closed while the history was open.
        if from_tray && tether_win::last_program() != window {
            0
        } else {
            window
        }
    }
}

pub fn create(app: &AppHandle) {
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("popup.html".into()))
        .initialization_script(theme::page_start(app))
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
    tether_win::watch_foreground(hwnd(&window));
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
        let stay = {
            let state = popup.state();
            state.holding || state.shown.is_none_or(|t| t.elapsed() < Duration::from_millis(100))
        };
        if !stay && tether_win::foreground_window() != hwnd(&window) {
            let mut state = popup.state();
            if state.view == View::Phone {
                state.left = Some(Instant::now());
            }
            drop(state);
            hide(&app);
        }
    });
}

/// The shortcut: open the history, or close it if it is what shows.
pub fn toggle(app: &AppHandle, target: Target) {
    let Some(popup) = app.try_state::<Popup>() else { return };
    let open = {
        let state = popup.state();
        state.shown.is_some() && state.view == View::History
    };
    if open {
        hide(app);
        return;
    }
    let mut target = target;
    // Pressed with the phone controls in front: paste where the person was before.
    let from_tray = app.get_webview_window(LABEL).is_some_and(|w| hwnd(&w) == target.window);
    if from_tray {
        target.window = tether_win::last_program();
    }
    {
        let mut state = popup.state();
        state.target = Some(target);
        state.from_tray = from_tray;
    }
    show(app);
}

/// The history, at the typing position kept from the last shortcut press.
pub fn show(app: &AppHandle) {
    let (Some(popup), Some(window)) = (app.try_state::<Popup>(), app.get_webview_window(LABEL)) else { return };
    let spot = popup.state().target.map(|t| tether_win::place(WIDTH, HEIGHT, t.x, t.y, t.height, t.work, t.scale));
    history(app, &window, &popup, spot);
}

fn history(app: &AppHandle, window: &WebviewWindow, popup: &Popup, spot: Option<(i32, i32, f64, f64)>) {
    let was_phone = {
        let mut state = popup.state();
        let was_phone = state.shown.is_some() && state.view == View::Phone;
        state.view = View::History;
        state.hidden_yet = false;
        state.shown = Some(Instant::now());
        state.asked = state.shown;
        was_phone
    };
    // A history that failed to open (a full disk, a file held by a scanner) is tried again.
    if let Some(clip) = app.try_state::<Clip>() {
        clip.reopen();
    }
    wake(window);
    paint(window);
    match spot {
        Some(spot) => put(window, spot),
        None => {
            let _ = window.set_size(LogicalSize::new(WIDTH, HEIGHT));
        }
    }
    let _ = window.show();
    let _ = window.set_focus();
    // It was not told of changes while the phone controls showed.
    if was_phone {
        let _ = app.emit_to(LABEL, "popup-open", ());
    }
    let _ = app.emit_to(LABEL, "popup-show", ());
}

fn put(window: &WebviewWindow, (x, y, w, h): (i32, i32, f64, f64)) {
    // Position first: moving to a screen with another scale resizes the window.
    let _ = window.set_position(PhysicalPosition::new(x, y));
    let _ = window.set_size(LogicalSize::new(w, h));
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

fn beside_icon(icon: Rect, width: f64, height: f64) -> (i32, i32, f64, f64) {
    let (work, scale) = tether_win::screen_at((icon.left + icon.right) / 2, (icon.top + icon.bottom) / 2);
    tether_win::place_tray(width, height, icon, work, scale)
}

pub fn tray_press(app: &AppHandle) {
    let Some(popup) = app.try_state::<Popup>() else { return };
    let mut state = popup.state();
    state.pressed_open =
        (state.shown.is_some() && state.view == View::Phone) || state.left.is_some_and(|at| at.elapsed() < JUST_LEFT);
}

/// A left click on the tray icon opens the phone controls, and a second closes them.
pub fn tray_click(app: &AppHandle, icon: Rect) {
    let (Some(popup), Some(window)) = (app.try_state::<Popup>(), app.get_webview_window(LABEL)) else { return };
    let close = {
        let mut state = popup.state();
        state.icon = icon;
        state.left = None;
        std::mem::take(&mut state.pressed_open)
    };
    if close {
        hide(app);
        return;
    }
    let height = {
        let mut state = popup.state();
        state.view = View::Phone;
        state.shown = Some(Instant::now());
        state.asked = state.shown;
        state.hidden_yet = !window.is_visible().unwrap_or(false);
        if state.height > 0.0 {
            state.height
        } else {
            PHONE_HEIGHT
        }
    };
    wake(&window);
    paint(&window);
    put(&window, beside_icon(icon, PHONE_WIDTH, height));
    let _ = app.emit_to(LABEL, "tray-show", ());
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(SHOW_BY);
        reveal(&app);
    });
}

/// The page says how tall the phone controls are.
pub fn fit(app: &AppHandle, height: f64) {
    let (Some(popup), Some(window)) = (app.try_state::<Popup>(), app.get_webview_window(LABEL)) else { return };
    let icon = {
        let mut state = popup.state();
        if state.shown.is_none() || state.view != View::Phone || !height.is_finite() {
            return;
        }
        state.height = height.clamp(200.0, 800.0);
        state.icon
    };
    let height = popup.state().height;
    put(&window, beside_icon(icon, PHONE_WIDTH, height));
    reveal(app);
}

/// Put the phone controls on screen, if they are still waiting for that.
fn reveal(app: &AppHandle) {
    let (Some(popup), Some(window)) = (app.try_state::<Popup>(), app.get_webview_window(LABEL)) else { return };
    {
        let mut state = popup.state();
        if state.shown.is_none() || !std::mem::take(&mut state.hidden_yet) {
            return;
        }
        state.shown = Some(Instant::now());
    }
    let _ = window.show();
    let _ = window.set_focus();
}

/// From the phone controls to the history, beside the tray. It pastes into the
/// program the person was in before they reached for the tray.
pub fn history_from_tray(app: &AppHandle) {
    let (Some(popup), Some(window)) = (app.try_state::<Popup>(), app.get_webview_window(LABEL)) else { return };
    let icon = popup.state().icon;
    let before = tether_win::last_program();
    let (work, scale) = tether_win::screen_at((icon.left + icon.right) / 2, (icon.top + icon.bottom) / 2);
    {
        let mut state = popup.state();
        state.target = Some(Target { window: before, x: icon.left, y: icon.top, height: 0, work, scale });
        state.from_tray = true;
    }
    history(app, &window, &popup, Some(tether_win::place_tray(WIDTH, HEIGHT, icon, work, scale)));
}

/// While the "Open" box is up, the popup stays; afterwards it takes the keyboard back.
pub fn hold(app: &AppHandle, on: bool) -> isize {
    let (Some(popup), Some(window)) = (app.try_state::<Popup>(), app.get_webview_window(LABEL)) else { return 0 };
    popup.state().holding = on;
    if !on && popup.state().shown.is_some() {
        let _ = window.set_focus();
    }
    hwnd(&window)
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

/// While hidden the page sleeps, and would open with a last look at its old colors. So it
/// is woken for the change, and draws as after `hide`: then it sleeps again.
pub fn change_colors(app: &AppHandle, change: impl FnOnce()) {
    let (Some(popup), Some(window)) = (app.try_state::<Popup>(), app.get_webview_window(LABEL)) else {
        return change();
    };
    wake(&window);
    change();
    if popup.state().shown.is_none() {
        let _ = app.emit_to(LABEL, "popup-open", ());
    }
}

/// The page has drawn.
pub fn ready(app: &AppHandle) {
    let (Some(popup), Some(window)) = (app.try_state::<Popup>(), app.get_webview_window(LABEL)) else { return };
    let (visible, asked) = {
        let mut state = popup.state();
        (state.shown.is_some(), state.asked.take())
    };
    if !visible {
        sleep(&window);
    } else if let Some(t) = asked {
        log::info!("popup drawn in {} ms", t.elapsed().as_millis());
        let front = tether_win::foreground_window() == hwnd(&window);
        log::info!("popup: shown, in front: {}", if front { "yes" } else { "no" });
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

/// Tell whichever view is showing that something changed; neither is told while
/// the popup is closed.
pub fn history_changed(app: &AppHandle) {
    let Some(popup) = app.try_state::<Popup>() else { return };
    let view = {
        let state = popup.state();
        state.shown.map(|_| state.view)
    };
    match view {
        Some(View::History) => {
            let _ = app.emit_to(LABEL, "history-changed", ());
        }
        Some(View::Phone) => {
            let _ = app.emit_to(LABEL, "tray-changed", ());
        }
        None => {}
    }
}

/// Something the phone controls show changed.
pub fn phone_changed(app: &AppHandle) {
    tell_phone(app, "tray-changed");
}

/// Nothing is told while they do not show: the page asks for everything when it opens.
pub fn tell_phone(app: &AppHandle, event: &str) {
    if app.try_state::<Popup>().is_some_and(|p| {
        let state = p.state();
        state.shown.is_some() && state.view == View::Phone
    }) {
        let _ = app.emit_to(LABEL, event, ());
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
