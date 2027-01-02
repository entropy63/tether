//! Clipboard sync on the PC: the shared rules of `tether-sync` run on the app's
//! history, answering the phone over the link. Nothing here logs what is synced.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::Value;
use tauri::{AppHandle, Manager};
use tether_clip::{Limits, Store};
use tether_link::server::FileWork;
use tether_link::Fingerprint;
use tether_sync::{Effects, Hub, Library, Sending, Sent, Transfer};

use crate::history::{limits, now_ms, Clip};
use crate::phones::Phones;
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

    fn name_of(&self, who: Fingerprint) -> String {
        self.0.try_state::<Phones>().map(|p| p.name_of(who)).unwrap_or_default()
    }
}

/// The last file sent from the phone controls, and the device it is for.
#[derive(Clone)]
struct Last {
    id: String,
    name: String,
    to: Fingerprint,
}

pub struct Sync {
    hub: Hub<AppLibrary>,
    sent: Mutex<Option<Last>>,
    /// A file that was picked, while the person chooses who gets it. Never told to the page.
    chosen: Mutex<Option<PathBuf>>,
    /// A progress update is already on its way to the popup.
    drawing: AtomicBool,
}

/// `folder` is where files fetched from the phone go.
pub fn start(app: &AppHandle, folder: PathBuf, on: bool) {
    let hub = Hub::new(AppLibrary(app.clone()), folder);
    hub.set_on(on);
    app.manage(Sync { hub, sent: Mutex::default(), chosen: Mutex::default(), drawing: AtomicBool::new(false) });
}

/// One message from this paired phone. May block for most of a minute.
pub fn handle(app: &AppHandle, phone: Fingerprint, body: Value) -> Option<Value> {
    let sync = app.try_state::<Sync>()?;
    let (reply, effects) = sync.hub.handle(phone, body, now_ms);
    act(app, &sync, effects);
    Some(reply)
}

/// A connection for files from this paired phone (`up`) or to it, until either side ends it.
pub fn files(app: &AppHandle, phone: Fingerprint, up: bool) -> Option<FileWork> {
    app.try_state::<Sync>()?;
    let app = app.clone();
    Some(Box::new(move |line| {
        let Some(sync) = app.try_state::<Sync>() else { return Ok(()) };
        sync.hub.lane(phone, up, line, &|effects| act(&app, &sync, effects))
    }))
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

/// Transfer was pressed on an item whose content is on a phone.
pub fn fetch(app: &AppHandle, id: &str) -> Result<(), String> {
    let paired = app.try_state::<Phones>().map(|p| p.paired()).unwrap_or_default();
    let asked = app.try_state::<Sync>().is_some_and(|s| s.hub.want(id, &paired));
    if !asked {
        return Err("This cannot be fetched. Check that sync is on and a device is paired.".into());
    }
    popup::history_changed(app);
    Ok(())
}

/// Have the device `to` fetch a one-file item, at once or when it is back. `false` when its
/// app cannot: it has the item with a Transfer button all the same.
pub fn send(app: &AppHandle, to: Fingerprint, id: &str, name: String) -> bool {
    let Some(sync) = app.try_state::<Sync>() else { return false };
    let offered = sync.hub.offer(to, id);
    let mut sent = sync.sent.lock().unwrap_or_else(|p| p.into_inner());
    *sent = offered.then(|| Last { id: id.to_owned(), name, to });
    offered
}

/// Keep a picked file until the person has said who gets it, in place of one from before.
/// `None` drops it. Gives the one from before.
pub fn choose(app: &AppHandle, path: Option<PathBuf>) -> Option<PathBuf> {
    let sync = app.try_state::<Sync>()?;
    let mut chosen = sync.chosen.lock().unwrap_or_else(|p| p.into_inner());
    std::mem::replace(&mut *chosen, path)
}

/// The name of the last file sent, the device it is for, and how far it has got.
pub fn sending(app: &AppHandle) -> Option<(String, Fingerprint, Sent)> {
    let sync = app.try_state::<Sync>()?;
    let sent = sync.sent.lock().unwrap_or_else(|p| p.into_inner());
    let Last { id, name, to } = sent.as_ref()?;
    Some((name.clone(), *to, sync.hub.sending(*to, id)?))
}

/// Stop the send, or forget one that has ended.
pub fn stop_send(app: &AppHandle) {
    let Some(sync) = app.try_state::<Sync>() else { return };
    let last = sync.sent.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let Some(Last { id, to, .. }) = last else { return };
    if sync.hub.sending(to, &id).is_some_and(|s| matches!(s.state, Sending::Waiting | Sending::Moving)) {
        sync.hub.withdraw(to, &id);
    } else {
        *sync.sent.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }
    popup::phone_changed(app);
}

/// This phone was removed: nothing waits for it any more. Waits for nothing itself.
pub fn forget(app: &AppHandle, phone: Fingerprint) {
    if let Some(sync) = app.try_state::<Sync>() {
        sync.hub.forget(phone);
    }
    popup::history_changed(app);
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
