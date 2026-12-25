//! Reads the text in the history's pictures, one at a time and out of the way, so that
//! search finds them. The reading itself happens in a second process (`tether_win::Reader`),
//! which runs only while there are pictures to read.

use std::process::Command;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tether_clip::{Content, Store};
use tether_win::{Reader, Reading};

use crate::history::{now_ms, Clip};

/// Starts the program as the reader.
pub const FLAG: &str = "--read-pictures";

/// Leave the start of the app alone.
const AFTER_START: Duration = Duration::from_secs(5);
/// Between two pictures, when there are many to catch up on.
const BETWEEN: Duration = Duration::from_millis(100);

struct Wake(Sender<()>);

/// Something may have added a picture.
pub fn wake(app: &AppHandle) {
    if let Some(wake) = app.try_state::<Wake>() {
        let _ = wake.0.send(());
    }
}

pub fn start(app: &AppHandle) {
    let (sender, wakes) = mpsc::channel();
    app.manage(Wake(sender));
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(AFTER_START);
        loop {
            while wakes.try_recv().is_ok() {}
            if !catch_up(&app) || wakes.recv().is_err() {
                break;
            }
        }
    });
}

fn with_store<T>(app: &AppHandle, work: impl FnOnce(&mut Store) -> T) -> Option<T> {
    let clip = app.try_state::<Clip>()?;
    let mut history = clip.history();
    history.store.as_mut().map(work)
}

/// The newest picture still to be read. One whose file is lost counts as read.
fn next(app: &AppHandle) -> Option<(String, Vec<u8>)> {
    with_store(app, |store| loop {
        let id = store.next_unread()?;
        match store.content(&id) {
            Ok(Content::Image { png, .. }) => return Some((id, png)),
            _ => store.set_seen(&id, "", now_ms()).ok()?,
        }
    })?
}

/// Read every picture that waits. False when this PC cannot read pictures at all.
fn catch_up(app: &AppHandle) -> bool {
    let mut reader: Option<Reader> = None;
    let (mut read, mut failed) = (0, 0);
    while let Some((id, png)) = next(app) {
        if reader.is_none() {
            let started = std::env::current_exe().and_then(|exe| {
                let mut command = Command::new(exe);
                command.arg(FLAG);
                Reader::start(command)
            });
            match started {
                Ok(new) => reader = Some(new),
                Err(e) => {
                    log::warn!("pictures not read: {}", e.kind());
                    break;
                }
            }
        }
        let Some(running) = reader.as_mut() else { break };
        let text = match running.read(png) {
            Ok(Reading::Text(text)) => text,
            Ok(Reading::Unreadable) => String::new(),
            Ok(Reading::NoReader) => {
                log::info!("pictures not read: Windows has no text reader for your languages");
                return false;
            }
            Err(e) => {
                // Once more with a new reader; then this picture is given up, so that it
                // cannot stop the others.
                log::warn!("reading a picture failed: {}", e.kind());
                reader = None;
                failed += 1;
                if failed < 2 {
                    continue;
                }
                String::new()
            }
        };
        failed = 0;
        // Not saved (a full disk): stop rather than read it over and over.
        match with_store(app, |store| store.set_seen(&id, &text, now_ms())) {
            Some(Ok(())) => read += 1,
            _ => break,
        }
        std::thread::sleep(BETWEEN);
    }
    if read > 0 {
        log::info!("pictures read: {read}");
    }
    true
}
