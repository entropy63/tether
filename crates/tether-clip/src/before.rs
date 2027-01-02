//! A copy of the history as it was before the first change by the new rules of sync, and
//! the way back to it. It is a whole history folder beside the real one, made once, and
//! deleted after [`COPY_KEPT_MS`]. As encrypted as the history itself.

use crate::{crypto, disk};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// Two weeks: long enough to notice that something is missing. What is deleted by hand in
/// that time stays in the copy until it goes, unless the person deletes it earlier.
pub const COPY_KEPT_MS: u64 = 14 * 86_400_000;
/// Where a file cannot have two names (Android), blobs are copied up to this many bytes in
/// all, small ones first.
const COPY_MAX: u64 = 256 * 1024 * 1024;

/// In the history: the copy was made, or there was nothing to copy.
const READY: &str = "stamps";
/// In the copy: when it was made and a random word, which tells a history that was put back
/// from the one it was copied from.
const COPIED: &str = "copied";
/// What `COPIED` is called once the copy is the history again.
const GENERATION: &str = "generation";
/// Put into the copy: at the next start it takes the place of the history.
const GO_BACK: &str = "go-back";
const FILES: [&str; 3] = ["key.bin", "log.bin", GENERATION];
const BLOBS: &str = "blobs";
/// What was there when the copy was put back stands beside it under this name, then when that
/// was. Only folders with exactly such a name are ever deleted.
pub(crate) const AFTER: &str = ".after-stamps-";
/// At the end of the copy's name, while it is not whole.
const PART: &str = ".part";

fn beside(dir: &Path, ending: &str) -> PathBuf {
    let mut name = dir.file_name().map(OsString::from).unwrap_or_default();
    name.push(ending);
    dir.with_file_name(name)
}

pub(crate) fn copy_of(dir: &Path) -> PathBuf {
    beside(dir, ".before-stamps")
}

/// There is nothing in this history to copy.
pub(crate) fn not_needed(dir: &Path) {
    let _ = File::create(dir.join(READY));
}

/// Make the copy if there is none yet. `false`: it could not be made (a full disk), and
/// sync stays with the old rules until it can.
pub(crate) fn keep(dir: &Path, now_ms: u64) -> bool {
    if dir.join(READY).exists() {
        return true;
    }
    let target = copy_of(dir);
    let made = if target.exists() { Ok(()) } else { make(dir, &target, now_ms) };
    match made.and_then(|()| File::create(dir.join(READY))) {
        Ok(_) => true,
        Err(e) => {
            log::warn!("clipboard history: no copy could be made before the new rules: {}", e.kind());
            false
        }
    }
}

fn make(dir: &Path, target: &Path, now_ms: u64) -> io::Result<()> {
    let part = beside(target, PART);
    // Half made, by a start that was cut short.
    sweep(dir)?;
    let done = fill(dir, &part, now_ms).and_then(|()| disk::rename(&part, target));
    if done.is_err() {
        let _ = fs::remove_dir_all(&part);
    }
    done
}

fn fill(dir: &Path, part: &Path, now_ms: u64) -> io::Result<()> {
    fs::create_dir_all(part.join(BLOBS))?;
    for name in FILES {
        match fs::read(dir.join(name)) {
            Ok(bytes) => disk::write_new(&part.join(name), &bytes, true)?,
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    let whole = bring_blobs(&dir.join(BLOBS), &part.join(BLOBS), COPY_MAX, second_name)?;
    let word = crypto::random_id()?;
    let note = format!("{now_ms} {word} {}", if whole { "whole" } else { "part" });
    disk::write_new(&part.join(COPIED), note.as_bytes(), true)
}

/// Blobs are never written to again, so a second name for one takes no room until the first
/// name goes.
fn second_name(from: &Path, to: &Path) -> bool {
    fs::hard_link(from, to).is_ok()
}

/// Bring every blob over that is not there. What cannot have a second name is copied, up to
/// `max` bytes in all. `false`: some big ones were left out.
fn bring_blobs(from: &Path, to: &Path, max: u64, link: fn(&Path, &Path) -> bool) -> io::Result<bool> {
    let mut blobs: Vec<(u64, PathBuf, OsString)> = match fs::read_dir(from) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(true),
        Err(e) => return Err(e),
        Ok(files) => files
            .filter_map(Result::ok)
            .filter_map(|f| Some((f.metadata().ok().filter(|m| m.is_file())?.len(), f.path(), f.file_name())))
            .collect(),
    };
    blobs.sort_unstable();
    let mut left = max;
    let mut whole = true;
    for (len, path, name) in blobs {
        let new = to.join(name);
        if new.exists() || link(&path, &new) {
            continue;
        }
        if len > left {
            whole = false;
            continue;
        }
        left -= len;
        fs::copy(&path, &new)?;
    }
    Ok(whole)
}

/// When the copy of this history was made, if there is one.
pub(crate) fn made(dir: &Path) -> Option<u64> {
    fs::read_to_string(copy_of(dir).join(COPIED)).ok()?.split(' ').next()?.parse().ok()
}

/// Delete the copy. Only ever a folder that [`keep`] finished. It loses its name first, so
/// that half of one is never put back; [`sweep`] goes on with what a refusal left.
pub(crate) fn delete(dir: &Path) -> io::Result<()> {
    sweep(dir)?;
    if made(dir).is_none() {
        return Ok(());
    }
    let copy = copy_of(dir);
    disk::rename(&copy, &beside(&copy, PART))?;
    sweep(dir)
}

/// What is left of a copy that was not finished, or not deleted to its end.
pub(crate) fn sweep(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(beside(&copy_of(dir), PART)) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Ask for the copy to take the place of the history. It does at the next [`finish`], which
/// every start calls first, so that one that is cut short goes on.
pub(crate) fn go_back(dir: &Path) -> io::Result<()> {
    if made(dir).is_none() {
        return Err(ErrorKind::NotFound.into());
    }
    File::create(copy_of(dir).join(GO_BACK)).map(|_| ())
}

/// Whether that was asked for and is not done yet.
pub(crate) fn goes_back(dir: &Path) -> bool {
    copy_of(dir).join(GO_BACK).exists()
}

/// `aside` moves the history out of the way without deleting anything of it.
pub(crate) fn finish(dir: &Path, aside: impl FnOnce() -> io::Result<Option<PathBuf>>) -> io::Result<()> {
    let copy = copy_of(dir);
    if goes_back(dir) {
        let aside = aside()?;
        disk::rename(&copy, dir)?;
        let part = fs::read_to_string(dir.join(COPIED)).is_ok_and(|note| note.ends_with("part"));
        if let Some(aside) = aside.filter(|_| part) {
            // Big pictures that did not fit into the copy.
            let _ = bring_blobs(&aside.join(BLOBS), &dir.join(BLOBS), COPY_MAX, second_name);
        }
        let _ = disk::remove_if_there(&dir.join(GO_BACK));
    }
    if dir.join(COPIED).exists() {
        // Put back, by this or by hand. From here on the other devices take it for another
        // history, and compare everything again.
        disk::rename(&dir.join(COPIED), &dir.join(GENERATION))?;
    }
    Ok(())
}

/// The histories that the copy took the place of, with when it did, the newest last.
pub(crate) fn after(dir: &Path) -> Vec<(u64, PathBuf)> {
    let Some(start) = dir.file_name().and_then(|n| n.to_str()).map(|n| format!("{n}{AFTER}")) else {
        return Vec::new();
    };
    let Some(Ok(all)) = dir.parent().map(fs::read_dir) else { return Vec::new() };
    let mut found: Vec<_> = all
        .filter_map(Result::ok)
        .filter(|f| f.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|f| Some((moved_at(f.file_name().to_str()?.strip_prefix(&start)?)?, f.path())))
        .collect();
    found.sort_unstable();
    found
}

/// The time in a name as `Store` writes it: milliseconds, and `-1` to `-999` if there was one
/// already. `None` for anything else, such as a folder that a person gave a name.
fn moved_at(ending: &str) -> Option<u64> {
    let (at, n) = ending.split_once('-').map_or((ending, None), |(at, n)| (at, Some(n)));
    let time = at.parse::<u64>().ok().filter(|t| *t < 1 << 53 && t.to_string() == at)?;
    let right = n.is_none_or(|n| n.parse::<u16>().is_ok_and(|v| (1..1000).contains(&v) && v.to_string() == n));
    right.then_some(time)
}

/// Tells a history that was put back from the one before. Empty for all others.
pub(crate) fn generation(dir: &Path) -> Vec<u8> {
    fs::read(dir.join(GENERATION)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_names_that_tether_gives_count() {
        assert_eq!(moved_at("1800000000000"), Some(1_800_000_000_000));
        assert_eq!(moved_at("1800000000000-2"), Some(1_800_000_000_000));
        for other in ["", "mine", "1800000000000 mine", "1800000000000-", "1800000000000-0", "1800000000000-01"]
            .into_iter()
            .chain([
                "1800000000000-1000",
                "1800000000000-2-3",
                "01800000000000",
                "+1800000000000",
                "18446744073709551615",
            ])
        {
            assert_eq!(moved_at(other), None, "{other}");
        }
    }

    /// As on Android, where an app may not give a file a second name.
    #[test]
    fn without_second_names_the_small_blobs_are_copied_first() {
        let tmp = tempfile::tempdir().unwrap();
        let (from, to) = (tmp.path().join("from"), tmp.path().join("to"));
        fs::create_dir_all(&from).unwrap();
        fs::create_dir_all(&to).unwrap();
        for (name, len) in [("big", 1000), ("small", 10), ("middle", 100)] {
            fs::write(from.join(name), vec![1; len]).unwrap();
        }
        assert!(!bring_blobs(&from, &to, 500, |_, _| false).unwrap(), "one was left out");
        assert!(to.join("small").exists() && to.join("middle").exists() && !to.join("big").exists());
        assert!(bring_blobs(&from, &to, 2000, |_, _| false).unwrap(), "only what is missing");
        assert!(bring_blobs(&tmp.path().join("none"), &to, 0, second_name).unwrap(), "a history without pictures");
    }
}
