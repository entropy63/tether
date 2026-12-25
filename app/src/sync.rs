//! Clipboard sync on the PC: the shared rules of `tether-sync` run on the app's
//! history, answering the phone over the link. Nothing here logs what is synced.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;
use tauri::{AppHandle, Manager};
use tether_clip::{Limits, Store};
use tether_sync::{Effects, Hub, Library, Transfer};

use crate::history::{limits, now_ms, Clip};
use crate::{commands, popup, reading, App};

/// While a transfer moves, the popup is told at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(400);

struct AppLibrary(AppHandle);

impl Library for AppLibrary {
    fn with_store(&self, work: &mut dyn FnMut(&mut Store)) -> bool {
        let Some(clip) = self.0.try_state::<Clip>() else { return false };
        let mut history = clip.history();
        match history.store.as_mut() {
            Some(store) => {
                work(store);
                true
            }
            None => false,
        }
    }

    fn limits(&self) -> Limits {
        let settings = self.0.try_state::<App>().map(|a| a.settings().clipboard).unwrap_or_default();
        limits(&settings)
    }
}

pub struct Sync {
    hub: Hub<AppLibrary>,
    /// A progress update is already on its way to the popup.
    drawing: AtomicBool,
}

/// `folder` is where files fetched from the phone go.
pub fn start(app: &AppHandle, folder: PathBuf, on: bool) {
    let hub = Hub::new(AppLibrary(app.clone()), folder);
    hub.set_on(on);
    app.manage(Sync { hub, drawing: AtomicBool::new(false) });
}

/// One message from a paired phone. May block for most of a minute.
pub fn handle(app: &AppHandle, body: Value) -> Option<Value> {
    let sync = app.try_state::<Sync>()?;
    let (reply, effects) = sync.hub.handle(body, now_ms);
    act(app, &sync, effects);
    Some(reply)
}

fn act(app: &AppHandle, sync: &Sync, effects: Effects) {
    if let Some(id) = effects.newest {
        make_current(app, &id);
    }
    if effects.changed {
        reading::wake(app);
        popup::history_changed(app);
        commands::push_state(app);
    } else if effects.transfers && !sync.drawing.swap(true, Ordering::SeqCst) {
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(PROGRESS_EVERY);
            if let Some(sync) = app.try_state::<Sync>() {
                sync.drawing.store(false, Ordering::SeqCst);
            }
            popup::history_changed(&app);
        });
    }
}

/// A new copy on the phone becomes what Ctrl+V pastes, if the person wants that. It
/// is written with Tether's own mark, so it is not captured and sent back.
fn make_current(app: &AppHandle, id: &str) {
    let wanted = app.try_state::<App>().is_some_and(|a| a.settings().clipboard.phone_clipboard);
    let Some(clip) = app.try_state::<Clip>().filter(|_| wanted) else { return };
    let content = clip.history().store.as_ref().and_then(|s| s.content(id).ok());
    let Some(content) = content else { return };
    if let Err(e) = tether_win::set_clipboard(&content, false) {
        log::warn!("sync: the phone's copy did not reach the clipboard: {e}");
    }
}

/// The history changed on the PC: a waiting phone is told.
pub fn changed(app: &AppHandle) {
    if let Some(sync) = app.try_state::<Sync>() {
        sync.hub.changed();
    }
}

/// The "Sync with phone" switch.
pub fn set_on(app: &AppHandle, on: bool) {
    if let Some(clip) = app.try_state::<Clip>() {
        clip.set_sharing(on);
    }
    if let Some(sync) = app.try_state::<Sync>() {
        sync.hub.set_on(on);
    }
    popup::history_changed(app);
}

/// Transfer was pressed on an item whose content is on the phone.
pub fn fetch(app: &AppHandle, id: &str) -> Result<(), String> {
    let asked = app.try_state::<Sync>().is_some_and(|s| s.hub.want(id));
    if !asked {
        return Err("This cannot be fetched. Check that sync is on.".into());
    }
    popup::history_changed(app);
    Ok(())
}

pub fn stop(app: &AppHandle, id: &str) {
    if let Some(sync) = app.try_state::<Sync>() {
        sync.hub.cancel(id);
    }
    popup::history_changed(app);
}

pub fn transfers(app: &AppHandle) -> Vec<(String, Transfer)> {
    app.try_state::<Sync>().map(|s| s.hub.transfers()).unwrap_or_default()
}
