//! The page "Stats" of the settings window. It gets what a phone gets, from the same place, and
//! for the reader of the processor's temperature its look is a phone's look.

use tauri::{Emitter, Manager, State, WebviewWindow, Window, WindowEvent};
use tether_control::page::{Look, Page};
use tether_link::Handler;

use crate::phones::Phones;
use crate::window;

/// Tells the page that its window can be seen again.
const EVENT: &str = "stats-look";

static PAGE: Page = Page::new();

fn seen(minimized: tauri::Result<bool>, visible: tauri::Result<bool>) -> bool {
    !minimized.unwrap_or(false) && visible.unwrap_or(true)
}

/// Off the main thread: a reading takes up to half a second.
#[tauri::command(async)]
pub fn pc_stats(window: WebviewWindow, phones: State<'_, Phones>) -> Look {
    PAGE.look(|| seen(window.is_minimized(), window.is_visible()), || phones.controller().stats())
}

/// The web view does not always tell its page that the window is minimized or back.
pub fn window_event(w: &Window, event: &WindowEvent) {
    if w.label() == window::LABEL
        && matches!(event, WindowEvent::Resized(_) | WindowEvent::Focused(true))
        && PAGE.changed(|| seen(w.is_minimized(), w.is_visible()))
    {
        // The window may be gone by the time this runs; that is fine.
        let _ = w.app_handle().emit_to(window::LABEL, EVENT, ());
    }
}
