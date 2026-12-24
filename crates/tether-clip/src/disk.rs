//! Writing files so that a crash or power cut leaves the old or the new, never half.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

/// Write a file that does not exist yet, and flush it. Nothing is left behind on failure.
pub(crate) fn write_new(path: &Path, bytes: &[u8], durable: bool) -> io::Result<()> {
    let mut f = OpenOptions::new().write(true).create_new(true).open(path)?;
    let done = f.write_all(bytes).and_then(|()| if durable { f.sync_all() } else { Ok(()) });
    drop(f);
    if done.is_err() {
        let _ = fs::remove_file(path);
    }
    done
}

/// Put `bytes` at `path` in one step, by way of the temp file `tmp` beside it.
pub(crate) fn replace(path: &Path, tmp: &Path, bytes: &[u8], durable: bool) -> io::Result<()> {
    remove_if_there(tmp)?;
    write_new(tmp, bytes, durable)?;
    if let Err(e) = rename(tmp, path) {
        let _ = fs::remove_file(tmp);
        return Err(e);
    }
    if durable {
        if let Some(dir) = path.parent() {
            sync_dir(dir);
        }
    }
    Ok(())
}

/// Rename, trying again briefly: on Windows a virus scanner may hold the file for a moment.
pub(crate) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match fs::rename(from, to) {
            Err(e) if tries < 5 && is_held(&e) => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(20 * tries));
            }
            done => return done,
        }
    }
}

fn is_held(e: &io::Error) -> bool {
    // 32 and 33 are Windows' sharing and lock violations.
    e.kind() == io::ErrorKind::PermissionDenied || (cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)))
}

pub(crate) fn remove_if_there(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Make new names in a folder survive a power cut. Windows has no call for it.
pub(crate) fn sync_dir(dir: &Path) {
    if cfg!(unix) {
        let _ = File::open(dir).and_then(|f| f.sync_all());
    }
}
