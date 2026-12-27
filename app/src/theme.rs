//! The theme: System, Dark, Black or Light, in every window at once. Dark and Light are
//! the windows' own theme, which the pages follow as they follow Windows. Black is Dark
//! plus a mark in each page (ui/theme.js).

use std::sync::Mutex;

use tauri::webview::{PageLoadEvent, PageLoadPayload};
use tauri::window::Color;
use tauri::{AppHandle, Manager, WebviewWindow, Window, WindowEvent};
use tether_core::Theme;

use crate::{popup, screen, App};

/// What is behind a page in light, dark and black, as in ui/style.css and ui/black.css.
const PAGE: [u32; 3] = [0xF3F5FC, 0x0E1428, 0x000000];
/// The same for the bar of the screen sharing, from ui/screenbar.css.
const BAR: [u32; 3] = [0xFFFFFF, 0x151C38, 0x0B0D18];

fn chosen(app: &AppHandle) -> Theme {
    app.try_state::<App>().map(|app| app.settings().theme).unwrap_or_default()
}

fn native(theme: Theme) -> Option<tauri::Theme> {
    theme.dark().map(|dark| if dark { tauri::Theme::Dark } else { tauri::Theme::Light })
}

/// Before the first window is made. System is left to Windows, untouched.
pub fn start(app: &AppHandle, theme: Theme) {
    if theme != Theme::System {
        app.set_theme(native(theme));
    }
}

/// For a new window: runs before anything in its page.
pub fn page_start(app: &AppHandle) -> &'static str {
    if chosen(app) == Theme::Black {
        "window.startBlack = true;"
    } else {
        ""
    }
}

fn mark(window: &WebviewWindow, black: bool) {
    let _ = window.eval(format!("window.setBlack({black})"));
}

/// The choice may have changed between `page_start` and now, when the page could not be
/// told yet. On the main thread: a change saved after this look reaches the page after it.
pub fn page_loaded(window: WebviewWindow, load: PageLoadPayload<'_>) {
    if load.event() == PageLoadEvent::Finished {
        mark(&window, chosen(window.app_handle()) == Theme::Black);
    }
}

/// Show the saved choice in every window. Not for the main thread, which does the work.
pub fn apply(app: &AppHandle) {
    // Two quick choices: the later one must also be the last one shown.
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|p| p.into_inner());
    let theme = chosen(app);
    let windows = app.webview_windows();
    let mark_all = |black: bool| windows.values().for_each(|window| mark(window, black));
    popup::change_colors(app, || {
        // In between a page would show Dark: so the mark goes on first and comes off last.
        if theme == Theme::Black {
            mark_all(true);
            app.set_theme(native(theme));
        } else {
            app.set_theme(native(theme));
            mark_all(false);
        }
        windows.values().for_each(paint);
    });
}

/// Give the window its page's background, so that a part the page has not drawn yet, as
/// just after it opens or grows, does not show white.
pub fn paint(window: &WebviewWindow) {
    let colors = if window.label() == screen::BAR { BAR } else { PAGE };
    let color = match (chosen(window.app_handle()), window.theme()) {
        (Theme::Black, _) => colors[2],
        (_, Ok(tauri::Theme::Dark)) => colors[1],
        _ => colors[0],
    };
    let [_, r, g, b] = color.to_be_bytes();
    let _ = window.set_background_color(Some(Color(r, g, b, 0xFF)));
}

/// Windows changed between light and dark while a window is open. The popup is painted
/// at each opening instead, as its page may be asleep.
pub fn window_event(window: &Window, event: &WindowEvent) {
    if matches!(event, WindowEvent::ThemeChanged(_)) && window.label() != popup::LABEL {
        if let Some(window) = window.app_handle().get_webview_window(window.label()) {
            paint(&window);
        }
    }
}
