//! The clipboard part that stays running: the encrypted history, the copy listener
//! and the shortcut. Nothing here logs what was copied.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager};
use tether_clip::{Capture, Device, Limits, OpenError, PlaceKind, Store};
use tether_control::{Machine, SystemMachine};
use tether_core::{ClipboardSettings, Shortcut};
use tether_win::{ClipHost, Dpapi, HostEvent};

use crate::{commands, popup, reading, sync, App};

/// How often old items are cleaned while nothing else happens.
const CLEAN_EVERY: Duration = Duration::from_secs(3600);
const V: u32 = 0x56;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Problem {
    /// Windows cannot unlock the key: nothing is touched until the person decides.
    Locked,
    /// Some records could not be read; the files were copied aside.
    Damaged,
    /// The disk refused.
    Failed,
}

impl Problem {
    pub fn name(self) -> &'static str {
        match self {
            Problem::Locked => "locked",
            Problem::Damaged => "damaged",
            Problem::Failed => "failed",
        }
    }
}

pub struct History {
    pub store: Option<Store>,
    pub problem: Option<Problem>,
}

#[derive(Default, Clone)]
struct Keys {
    error: Option<String>,
    winv_waiting: bool,
    /// The combination that opens the popup right now.
    active: Option<Shortcut>,
}

pub struct Clip {
    dir: PathBuf,
    history: Mutex<History>,
    host: OnceLock<ClipHost>,
    keys: Mutex<Keys>,
    /// The "Sync with phone" switch, for a history opened later.
    sharing: AtomicBool,
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn limits(s: &ClipboardSettings) -> Limits {
    Limits {
        text_days: s.text_days,
        photo_days: s.photo_days,
        video_days: s.video_days,
        file_days: s.file_days,
        max_bytes: s.max_mb.saturating_mul(1024 * 1024),
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn open(dir: &std::path::Path) -> History {
    match Store::open(dir, &Dpapi) {
        Ok((mut store, report)) => {
            store.set_device(Device::Pc);
            // What another device shows for a copy made here.
            store.set_here(&SystemMachine::default().pc_name(), PlaceKind::Pc);
            log::info!("history: {} items, {} unreadable records", store.len(), report.damaged);
            History { problem: (report.damaged > 0).then_some(Problem::Damaged), store: Some(store) }
        }
        Err(e) => {
            log::error!("history not opened: {e:?}");
            let problem = if e == OpenError::Locked { Problem::Locked } else { Problem::Failed };
            History { store: None, problem: Some(problem) }
        }
    }
}

impl Clip {
    pub fn new(dir: PathBuf) -> Self {
        let history = Mutex::new(open(&dir));
        Self { dir, history, host: OnceLock::new(), keys: Mutex::default(), sharing: AtomicBool::new(true) }
    }

    pub fn history(&self) -> MutexGuard<'_, History> {
        lock(&self.history)
    }

    /// Keep the old files aside and begin an empty history. Only on the person's click.
    pub fn start_fresh(&self) -> Result<(), String> {
        let mut history = self.history();
        if history.problem != Some(Problem::Locked) {
            return Ok(());
        }
        Store::set_aside(&self.dir, now_ms()).map_err(|_| "Could not move the old history aside".to_string())?;
        *history = open(&self.dir);
        if let Some(store) = history.store.as_mut() {
            store.set_sharing(self.sharing.load(Ordering::SeqCst));
        }
        Ok(())
    }

    /// The copy from before the new rules of sync goes before its time; with `after`, what was
    /// there when that copy was put back.
    pub fn delete_kept(&self, after: bool) -> Result<(), String> {
        let mut history = self.history();
        let Some(store) = history.store.as_mut() else { return Err("The clipboard history is not open".into()) };
        let done = if after { store.delete_after() } else { store.delete_copy() };
        done.map_err(|e| {
            log::warn!("history: an old copy was not deleted: {}", e.kind());
            "Could not delete it. Try again.".to_string()
        })
    }

    /// Put the copy from before the new rules in the place of the history, and open that. If
    /// a file is held, it is done at the next start, or as soon as it can be.
    pub fn go_back(&self) -> Result<(), String> {
        let mut history = self.history();
        Store::go_back(&self.dir).map_err(|e| {
            log::warn!("history: the old copy was not put back: {}", e.kind());
            "Could not put it back. Try again.".to_string()
        })?;
        // Its files are let go of before `open` moves them.
        history.store = None;
        *history = open(&self.dir);
        match history.store.as_mut() {
            Some(store) => {
                store.set_sharing(self.sharing.load(Ordering::SeqCst));
                Ok(())
            }
            None if self.goes_back() => Err("Close and start Tether to finish.".into()),
            None => Err("The old clipboard could not be opened.".into()),
        }
    }

    /// The copy is still to be put back.
    pub fn goes_back(&self) -> bool {
        Store::goes_back(&self.dir)
    }

    /// While sync is off, new copies are marked to stay on this PC.
    pub fn set_sharing(&self, on: bool) {
        self.sharing.store(on, Ordering::SeqCst);
        if let Some(store) = self.history().store.as_mut() {
            store.set_sharing(on);
        }
    }

    /// A history that could not be opened (a full disk, a virus scanner holding a file
    /// just after sign-in) is tried again when it is wanted.
    fn retry(&self, history: &mut History) {
        if history.store.is_none() && history.problem == Some(Problem::Failed) {
            *history = open(&self.dir);
            if let Some(store) = history.store.as_mut() {
                store.set_sharing(self.sharing.load(Ordering::SeqCst));
            }
        }
    }

    pub fn reopen(&self) {
        self.retry(&mut self.history());
    }

    /// The new or repeated item's id, or `None` when it was not saved.
    fn add(&self, capture: Capture, limits: &Limits) -> Option<String> {
        let mut history = self.history();
        self.retry(&mut history);
        let History { store, problem } = &mut *history;
        let store = store.as_mut()?;
        match store.add(capture, now_ms()) {
            Ok(added) => {
                if *problem == Some(Problem::Failed) {
                    *problem = None;
                }
                if let Err(e) = store.clean(limits, now_ms()) {
                    log::warn!("history not cleaned: {}", e.kind());
                }
                Some(added.id)
            }
            Err(e) => {
                log::error!("copy not saved: {}", e.kind());
                *problem = Some(Problem::Failed);
                None
            }
        }
    }

    /// A file the person picked to send: a history item like a copied file.
    pub fn add_file(&self, path: &std::path::Path, limits: &Limits) -> Option<String> {
        let bytes = std::fs::metadata(path).ok().filter(|m| m.is_file())?.len();
        let content = tether_clip::Content::Files { paths: vec![path.to_str()?.to_owned()], bytes };
        self.add(Capture { content, private: false }, limits)
    }

    pub fn clean(&self, limits: &Limits) {
        if let Some(store) = self.history().store.as_mut() {
            match store.clean(limits, now_ms()) {
                Ok(0) => {}
                Ok(n) => log::info!("history: cleaned {n} items"),
                Err(e) => log::warn!("history not cleaned: {}", e.kind()),
            }
        }
    }

    /// Register what the settings ask for. With Win+V chosen but still held by
    /// Windows (Explorer not restarted), the normal shortcut stays in charge.
    pub fn apply_shortcut(&self, s: &ClipboardSettings) {
        let Some(host) = self.host.get() else { return };
        let mut keys = Keys::default();
        if s.use_win_v {
            let win_v = Shortcut { win: true, ctrl: false, alt: false, shift: false, key: V };
            match host.set_shortcut(Some(win_v)) {
                Ok(()) => keys.active = Some(win_v),
                Err(_) => keys.winv_waiting = true,
            }
        }
        if keys.active.is_none() {
            match host.set_shortcut(Some(s.shortcut)) {
                Ok(()) => keys.active = Some(s.shortcut),
                Err(_) => {
                    let _ = host.set_shortcut(None);
                    keys.error = Some(format!("{} is taken by another program. Choose another.", label(s.shortcut)));
                }
            }
        }
        log::info!("shortcut: set {}, win+v waiting {}", keys.active.is_some(), keys.winv_waiting);
        *lock(&self.keys) = keys;
    }

    /// Try a new shortcut; the old one stays if it is refused.
    pub fn try_shortcut(&self, new: Shortcut) -> Result<(), String> {
        let host = self.host.get().ok_or("The shortcut is not available")?;
        host.set_shortcut(Some(new)).map_err(|_| format!("{} cannot be used. Another program may have it.", label(new)))
    }

    pub fn keys_view(&self, s: &ClipboardSettings) -> (String, Option<String>, bool) {
        let keys = lock(&self.keys).clone();
        (label(keys.active.unwrap_or(s.shortcut)), keys.error, keys.winv_waiting)
    }
}

/// "Win+Alt+V"
pub fn label(s: Shortcut) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (on, name) in [(s.win, "Win"), (s.ctrl, "Ctrl"), (s.alt, "Alt"), (s.shift, "Shift")] {
        if on {
            parts.push(name.into());
        }
    }
    parts.push(match s.key {
        0x30..=0x39 | 0x41..=0x5A => char::from(s.key as u8).to_string(),
        0x70..=0x87 => format!("F{}", s.key - 0x6F),
        _ => "?".into(),
    });
    parts.join("+")
}

fn on_event(app: &AppHandle, event: HostEvent) {
    let (Some(state), Some(clip)) = (app.try_state::<App>(), app.try_state::<Clip>()) else { return };
    match event {
        HostEvent::Copy(capture) => {
            let _ = clip.add(capture, &limits(&state.settings().clipboard));
            reading::wake(app);
            sync::changed(app);
            popup::history_changed(app);
            commands::push_state(app);
        }
        HostEvent::Hotkey(target) => popup::toggle(app, target),
    }
}

/// Start listening for copies and the shortcut, and the slow cleaning round.
pub fn start(app: &AppHandle, settings: &ClipboardSettings) {
    let Some(clip) = app.try_state::<Clip>() else { return };
    clip.set_sharing(settings.sync);
    // Updating by hand runs the old uninstaller, which gives Win+V back to Windows:
    // take it again. Nothing changes if it is still ours.
    if settings.use_win_v {
        if let Err(e) = tether_win::winv::enable() {
            log::warn!("win+v not taken again: {e}");
        }
    }
    let for_events = app.clone();
    match ClipHost::start(move |e| on_event(&for_events, e)) {
        Ok(host) => {
            let _ = clip.host.set(host);
            clip.apply_shortcut(settings);
        }
        Err(e) => {
            log::error!("clipboard listener not started: {e}");
            clip.history().problem = Some(Problem::Failed);
        }
    }
    clip.clean(&limits(settings));
    let app = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(CLEAN_EVERY);
        if let (Some(state), Some(clip)) = (app.try_state::<App>(), app.try_state::<Clip>()) {
            clip.clean(&limits(&state.settings().clipboard));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_old_copy_is_deleted_on_request_and_the_history_stays() {
        let home = std::env::temp_dir().join(format!("tether-copy-{}", std::process::id()));
        let (dir, copy) = (home.join("clipboard"), home.join("clipboard.before-stamps"));
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::write(copy.join("copied"), "1800000000000 word whole").unwrap();
        let clip = Clip::new(dir.clone());
        assert_eq!(clip.history().store.as_ref().unwrap().copied(), Some(1_800_000_000_000));
        clip.delete_kept(false).unwrap();
        assert!(!copy.exists() && dir.exists());
        assert_eq!(clip.history().store.as_ref().unwrap().copied(), None);
        drop(clip);
        std::fs::remove_dir_all(home).unwrap();
    }

    fn words(text: &str) -> Capture {
        Capture { content: tether_clip::Content::Text { text: text.into(), html: None, rtf: None }, private: false }
    }

    fn shown(clip: &Clip) -> Vec<String> {
        let history = clip.history();
        let list = history.store.as_ref().unwrap().list(tether_clip::Tab::History, "", 0, 9);
        list.items.into_iter().map(|i| i.preview).collect()
    }

    /// A history with a copy of it beside it, as the update leaves them.
    fn updated(name: &str) -> (PathBuf, Clip) {
        let home = std::env::temp_dir().join(format!("tether-back-{name}-{}", std::process::id()));
        let dir = home.join("clipboard");
        let clip = Clip::new(dir.clone());
        clip.history().store.as_mut().unwrap().add(words("before"), 1).unwrap();
        drop(clip);
        // Without this mark it is an old history, which is copied at the first start.
        std::fs::remove_file(dir.join("stamps")).unwrap();
        let clip = Clip::new(dir);
        clip.history().store.as_mut().unwrap().add(words("since then"), 2).unwrap();
        (home, clip)
    }

    #[test]
    fn the_old_clipboard_is_put_back_at_once_and_todays_is_kept_aside() {
        let (home, clip) = updated("now");
        clip.set_sharing(false);
        clip.go_back().unwrap();
        assert!(!clip.goes_back());
        assert_eq!(shown(&clip), ["before"]);
        assert!(clip.history().store.as_ref().unwrap().after().is_some());
        let limits = limits(&ClipboardSettings::default());
        assert!(clip.add(words("goes on"), &limits).is_some(), "copies are saved in it");
        clip.delete_kept(true).unwrap();
        assert_eq!(clip.history().store.as_ref().unwrap().after(), None);
        drop(clip);
        std::fs::remove_dir_all(home).unwrap();
    }

    /// Another program holds a file of the history, which then cannot be moved.
    #[cfg(windows)]
    #[test]
    fn a_way_back_that_waits_is_finished_at_the_next_start() {
        use std::os::windows::fs::OpenOptionsExt;
        let (home, clip) = updated("later");
        let log = home.join("clipboard").join("log.bin");
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(log).unwrap();
        assert_eq!(clip.go_back().unwrap_err(), "Close and start Tether to finish.");
        assert!(clip.goes_back() && clip.history().store.is_none());
        drop(held);
        drop(clip);
        let clip = Clip::new(home.join("clipboard"));
        assert!(!clip.goes_back());
        assert_eq!(shown(&clip), ["before"]);
        drop(clip);
        std::fs::remove_dir_all(home).unwrap();
    }
}
