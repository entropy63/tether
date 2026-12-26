//! The settings window: made when asked for, destroyed when closed, so that the
//! web view (and its memory) only exists while someone is looking at it.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::theme;

pub const LABEL: &str = "settings";

pub fn open(app: &AppHandle) {
    let app = app.clone();
    // Building a window inside a Windows event handler can deadlock, so hop off it.
    std::thread::spawn(move || {
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
            return;
        }
        let built = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("index.html".into()))
            .initialization_script(theme::page_start(&app))
            .title("Tether settings")
            .inner_size(780.0, 600.0)
            .min_inner_size(680.0, 440.0)
            .decorations(false)
            .center()
            // Shown by the page once it has drawn, to avoid a white flash.
            .visible(false)
            .build();
        match built {
            Ok(window) => theme::paint(&window),
            Err(e) => log::error!("settings window failed: {e}"),
        }
    });
}
