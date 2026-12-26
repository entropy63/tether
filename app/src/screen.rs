//! "Let the phone see this screen": the switch, the second process that captures,
//! and the bar with Stop that is up for as long as anything is being sent.

use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};
use tether_link::screen::{ChildSource, End, Notice, Packet, ScreenAsk, ScreenInfo, ScreenNo, ScreenSource};

use crate::theme;

/// Starts the program as the screen process.
pub const FLAG: &str = "--show-screen";
pub const BAR: &str = "screenbar";
const BAR_WIDTH: f64 = 340.0;
const BAR_HEIGHT: f64 = 48.0;

/// The switch, as saved. Off until the person turns it on.
static ALLOWED: AtomicBool = AtomicBool::new(false);
static VIEWERS: AtomicUsize = AtomicUsize::new(0);
/// The last viewing had to look at the screen another way than the first.
static FELL_BACK: AtomicBool = AtomicBool::new(false);

pub fn allowed() -> bool {
    ALLOWED.load(Ordering::SeqCst)
}

pub fn set_allowed(on: bool) {
    ALLOWED.store(on, Ordering::SeqCst);
}

pub fn open(app: &AppHandle, ask: &ScreenAsk) -> Result<Box<dyn ScreenSource>, ScreenNo> {
    if !allowed() {
        return Err(ScreenNo::Off);
    }
    let exe = std::env::current_exe().map_err(|_| ScreenNo::Failed)?;
    let mut command = Command::new(exe);
    command.arg(FLAG);
    #[cfg(windows)]
    command.args(tether_win::screen::command_line(ask, FELL_BACK.swap(false, Ordering::SeqCst)));
    #[cfg(not(windows))]
    let _ = ask;
    let source = ChildSource::start(command)?;
    if VIEWERS.fetch_add(1, Ordering::SeqCst) == 0 {
        show_bar(app);
    }
    log::info!("screen: the phone is watching");
    Ok(Box::new(Watched { source, app: app.clone() }))
}

struct Watched {
    source: ChildSource,
    app: AppHandle,
}

impl ScreenSource for Watched {
    fn info(&self) -> ScreenInfo {
        self.source.info()
    }

    fn next(&mut self, wait: Duration) -> Option<Packet> {
        if !allowed() {
            return Some(Packet::End(End::Stopped));
        }
        match self.source.next(wait) {
            Some(Packet::Notice(Notice::Fallback)) => {
                FELL_BACK.store(true, Ordering::SeqCst);
                None
            }
            packet => packet,
        }
    }

    fn told(&mut self, byte: u8) {
        self.source.told(byte);
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        log::info!("screen: the phone stopped watching");
        if VIEWERS.fetch_sub(1, Ordering::SeqCst) == 1 {
            if let Some(bar) = self.app.get_webview_window(BAR) {
                let _ = bar.destroy();
            }
        }
    }
}

/// At the top of the main screen, above everything, and not part of the picture
/// the phone gets.
fn show_bar(app: &AppHandle) {
    let app = app.clone();
    // Not from the link's thread: building a window waits for the main one.
    std::thread::spawn(move || {
        if app.get_webview_window(BAR).is_some() {
            return;
        }
        let built = WebviewWindowBuilder::new(&app, BAR, WebviewUrl::App("screenbar.html".into()))
            .initialization_script(theme::page_start(&app))
            .on_page_load(theme::page_loaded)
            .title("Tether screen sharing")
            .inner_size(BAR_WIDTH, BAR_HEIGHT)
            .decorations(false)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .closable(false)
            .skip_taskbar(true)
            .always_on_top(true)
            .focused(false)
            .content_protected(true)
            .visible(false)
            .build();
        match built {
            Ok(bar) => {
                if let Ok(Some(monitor)) = bar.primary_monitor() {
                    let width = (BAR_WIDTH * monitor.scale_factor()) as i32;
                    let x = monitor.position().x + (monitor.size().width as i32 - width) / 2;
                    let _ = bar.set_position(PhysicalPosition::new(x, monitor.position().y + 8));
                }
                theme::paint(&bar);
                let _ = bar.show();
                // The viewing may have ended while the window was being made.
                if VIEWERS.load(Ordering::SeqCst) == 0 {
                    let _ = bar.destroy();
                }
            }
            Err(e) => {
                // No sign, no sharing.
                log::error!("screen: no bar, so not sharing: {e}");
                set_allowed(false);
            }
        }
    });
}
