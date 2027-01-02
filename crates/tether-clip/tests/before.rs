//! The update: a history as 0.14 or 0.21 left it, its copy, and the way back.

use std::fs;
use std::path::{Path, PathBuf};

use tether_clip::{Capture, Content, Device, KeyProtector, Limits, Store, Tab};

const DAY: u64 = 86_400_000;
const LIMITS: Limits = Limits { text_days: 0, photo_days: 0, video_days: 0, file_days: 0, max_bytes: 0 };

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for file in fs::read_dir(from).unwrap().map(Result::unwrap) {
        let target = to.join(file.file_name());
        if file.path().is_dir() {
            copy_folder(&file.path(), &target);
        } else {
            fs::copy(file.path(), target).unwrap();
        }
    }
}

/// Every file with its content, by its path in the folder.
fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for file in fs::read_dir(dir).unwrap().map(Result::unwrap) {
        let path = file.path();
        if path.is_dir() {
            out.extend(files(&path).into_iter().map(|(p, b)| (Path::new(&file.file_name()).join(p), b)));
        } else {
            out.push((file.file_name().into(), fs::read(&path).unwrap()));
        }
    }
    out.sort();
    out
}

/// A history from 0.14 in a folder of its own.
fn old() -> (tempfile::TempDir, PathBuf) {
    left_by("0.14")
}

fn left_by(version: &str) -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("history");
    copy_folder(&Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/history-{version}")), &dir);
    (tmp, dir)
}

fn open(dir: &Path) -> Store {
    let (mut store, report) = Store::open(dir, &KeyProtector::new(&[7; 32])).unwrap();
    assert_eq!(report.damaged, 0);
    store.set_device(Device::Phone);
    store
}

fn words(text: &str) -> Capture {
    Capture { content: Content::Text { text: text.into(), html: None, rtf: None }, private: false }
}

fn previews(store: &Store) -> Vec<String> {
    store.list(Tab::History, "", 0, 100).items.into_iter().map(|i| i.preview.chars().take(20).collect()).collect()
}

fn copy_of(dir: &Path) -> PathBuf {
    dir.with_file_name("history.before-stamps")
}

#[test]
fn an_old_history_is_copied_before_anything_changes() {
    for version in ["0.14", "0.21"] {
        is_copied_before_anything_changes(version);
    }
}

fn is_copied_before_anything_changes(version: &str) {
    let (_tmp, dir) = left_by(version);
    let before = files(&dir);
    let mut store = open(&dir);
    assert!(store.new_rules() && store.copied().is_some());
    let mut copy = files(&copy_of(&dir));
    copy.retain(|(name, _)| name != Path::new("copied"));
    assert_eq!(copy, before, "byte for byte");
    // Nothing of the history itself was touched by the update.
    let mut now = files(&dir);
    now.retain(|(name, _)| name != Path::new("stamps"));
    assert_eq!(now, before);
    // Changed and opened again: the copy stays as it was.
    store.add(words("after the update"), 1_800_000_000_000).unwrap();
    drop(store);
    open(&dir);
    let mut copy = files(&copy_of(&dir));
    copy.retain(|(name, _)| name != Path::new("copied"));
    assert_eq!(copy, before);
}

#[test]
fn a_new_history_has_nothing_to_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("history");
    let store = open(&dir);
    assert!(store.new_rules() && store.copied().is_none());
    drop(store);
    assert!(open(&dir).copied().is_none(), "nor at the next start");
}

#[test]
fn a_copy_cut_short_is_made_again() {
    let (_tmp, dir) = old();
    let part = dir.with_file_name("history.before-stamps.part");
    fs::create_dir_all(part.join("blobs")).unwrap();
    fs::write(part.join("log.bin"), b"half").unwrap();
    let store = open(&dir);
    assert!(store.new_rules() && !part.exists());
    drop(store);
    copy_folder(&copy_of(&dir), &dir.with_file_name("other"));
    assert_eq!(previews(&open(&dir.with_file_name("other"))).len(), 4);
}

#[test]
fn without_a_copy_the_old_rules_stay() {
    let (_tmp, dir) = old();
    // Something that cannot be cleared away stands where the copy is built.
    fs::write(dir.with_file_name("history.before-stamps.part"), b"").unwrap();
    let store = open(&dir);
    assert!(!store.new_rules());
    assert_eq!(previews(&store).len(), 4, "but the history works");
    drop(store);
    fs::remove_file(dir.with_file_name("history.before-stamps.part")).unwrap();
    assert!(open(&dir).new_rules());
}

#[test]
fn the_copy_goes_after_two_weeks() {
    let (_tmp, dir) = old();
    let mut store = open(&dir);
    let made = store.copied().unwrap();
    store.clean(&LIMITS, made + 14 * DAY).unwrap();
    assert!(copy_of(&dir).exists());
    // A clock set to a wrong year deletes nothing.
    store.clean(&LIMITS, 4_000_000_000_000).unwrap();
    assert!(copy_of(&dir).exists());
    store.clean(&LIMITS, made + 14 * DAY + 1).unwrap();
    assert!(!copy_of(&dir).exists() && store.copied().is_none());
    drop(store);
    assert!(open(&dir).copied().is_none(), "and none is made again");
}

/// It holds what was deleted since, a password too.
#[test]
fn the_copy_can_be_deleted_before_its_time() {
    let (tmp, dir) = old();
    let mut store = open(&dir);
    let before = previews(&store);
    store.add(words("after the update"), 1_800_000_000_000).unwrap();
    store.delete_copy().unwrap();
    assert_eq!(store.copied(), None);
    let left: Vec<_> = fs::read_dir(tmp.path()).unwrap().map(|f| f.unwrap().path()).collect();
    assert_eq!(left, std::slice::from_ref(&dir), "nothing of it is left");
    assert_eq!(previews(&store)[1..], before, "the history stays as it is");
    store.delete_copy().unwrap();
    assert!(Store::go_back(&dir).is_err(), "there is no way back any more");
    drop(store);
    let store = open(&dir);
    assert!(store.copied().is_none() && store.new_rules(), "and none is made again");
    assert_eq!(previews(&store).len(), before.len() + 1);
}

#[test]
fn half_of_a_copy_is_never_put_back_and_goes_later() {
    let (_tmp, dir) = old();
    let part = dir.with_file_name("history.before-stamps.part");
    let mut store = open(&dir);
    // It cannot be deleted now: it stays whole, and can still be put back.
    fs::write(&part, b"").unwrap();
    assert!(store.delete_copy().is_err());
    assert!(store.copied().is_some() && copy_of(&dir).join("log.bin").exists());
    fs::remove_file(&part).unwrap();
    // The power went in the middle of it.
    fs::rename(copy_of(&dir), &part).unwrap();
    drop(store);
    let mut store = open(&dir);
    assert!(store.copied().is_none() && Store::go_back(&dir).is_err());
    store.clean(&LIMITS, 1_800_000_000_000).unwrap();
    assert!(!part.exists());
}

#[test]
fn going_back_puts_the_copy_in_place_and_keeps_what_was_there() {
    let (tmp, dir) = old();
    let mut store = open(&dir);
    let (before, epoch) = (previews(&store), store.epoch().to_owned());
    for item in store.list(Tab::History, "", 0, 100).items {
        store.remove(&item.id, Tab::History, 1_800_000_000_000).unwrap();
    }
    store.add(words("only after"), 1_800_000_000_001).unwrap();
    drop(store);
    Store::go_back(&dir).unwrap();
    let store = open(&dir);
    assert_eq!(previews(&store), before);
    let photo = store.list(Tab::History, "", 0, 100).items.into_iter().find(|i| i.width > 0).unwrap();
    assert!(store.content(&photo.id).is_ok(), "with its pictures");
    assert_ne!(store.epoch(), epoch, "the other devices compare everything again");
    let epoch = store.epoch().to_owned();
    drop(store);
    assert_eq!(open(&dir).epoch(), epoch, "once");
    // What was there is moved aside.
    let aside = fs::read_dir(tmp.path()).unwrap().map(|f| f.unwrap().path());
    let aside: Vec<_> = aside.filter(|p| p != &dir && p != &copy_of(&dir)).collect();
    assert_eq!(aside.len(), 1);
    assert_eq!(previews(&open(&aside[0])), ["only after"]);
}

/// It can hold a password too, so it goes like the copy does.
#[test]
fn what_was_there_when_going_back_goes_after_two_weeks() {
    let (tmp, dir) = old();
    drop(open(&dir));
    Store::go_back(&dir).unwrap();
    assert!(Store::goes_back(&dir));
    let mut store = open(&dir);
    assert!(!Store::goes_back(&dir));
    let back = store.after().unwrap();
    let aside = dir.with_file_name(format!("history.after-stamps-{back}"));
    assert!(aside.join("log.bin").exists());

    // None of these has exactly the name that Tether gives: renamed, set aside because it was
    // locked, of another history, or no folder at all.
    let others = [
        "history.after-stamps-1 mine".to_owned(),
        "history.after-stamps-1-copy".into(),
        "history.after-stamps-".into(),
        "my history.after-stamps-1".into(),
        "history.aside-1".into(),
        "History.after-stamps-3".into(),
    ];
    for name in &others {
        copy_folder(&aside, &tmp.path().join(name));
    }
    fs::write(tmp.path().join("history.after-stamps-2"), b"a file").unwrap();
    drop(store);
    store = open(&dir);
    assert_eq!(store.after(), Some(back));

    store.clean(&LIMITS, back + 14 * DAY).unwrap();
    assert!(aside.exists());
    // A clock set to a wrong year deletes nothing.
    store.clean(&LIMITS, 4_000_000_000_000).unwrap();
    assert!(aside.exists() && store.after().is_some());
    let kept = previews(&store);
    store.clean(&LIMITS, back + 14 * DAY + 1).unwrap();
    assert!(!aside.exists() && store.after().is_none());
    assert_eq!(previews(&store), kept);
    for name in &others {
        assert!(tmp.path().join(name).join("log.bin").exists(), "{name}");
    }
    assert!(tmp.path().join("history.after-stamps-2").exists());
}

#[test]
fn what_was_there_when_going_back_can_be_deleted_before_its_time() {
    let (tmp, dir) = old();
    for _ in 0..2 {
        drop(open(&dir));
        Store::go_back(&dir).unwrap();
    }
    let mut store = open(&dir);
    let before = previews(&store);
    // A second one, of an earlier time.
    copy_folder(&dir, &dir.with_file_name("history.after-stamps-7-1"));
    drop(store);
    store = open(&dir);
    assert!(store.after().unwrap() > 7, "the newest counts");
    store.delete_after().unwrap();
    assert_eq!(store.after(), None);
    let mut left: Vec<_> = fs::read_dir(tmp.path()).unwrap().map(|f| f.unwrap().path()).collect();
    left.sort();
    assert_eq!(left, [dir.clone(), copy_of(&dir)], "both are gone, the history and its copy stay");
    assert_eq!(previews(&store), before);
    store.delete_after().unwrap();
    drop(store);
    assert_eq!(open(&dir).after(), None);
}

/// Another program holds a picture of the copy: it is told of until all of it is gone.
#[cfg(windows)]
#[test]
fn a_copy_that_was_deleted_in_part_can_be_deleted_again() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_tmp, dir) = old();
    let mut store = open(&dir);
    fs::rename(copy_of(&dir), dir.with_file_name("history.before-stamps.part")).unwrap();
    let log = dir.with_file_name("history.before-stamps.part").join("log.bin");
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(&log).unwrap();
    assert!(store.delete_copy().is_err() && store.copied().is_some());
    drop(held);
    store.delete_copy().unwrap();
    assert!(store.copied().is_none() && !log.exists());
}

/// A file in it is held by another program: it is still told of, and goes later.
#[cfg(windows)]
#[test]
fn one_that_cannot_be_deleted_now_goes_later() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_tmp, dir) = old();
    drop(open(&dir));
    Store::go_back(&dir).unwrap();
    let mut store = open(&dir);
    let back = store.after().unwrap();
    let log = dir.with_file_name(format!("history.after-stamps-{back}")).join("log.bin");
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(&log).unwrap();
    assert!(store.delete_after().is_err());
    assert_eq!(store.after(), Some(back));
    store.clean(&LIMITS, back + 14 * DAY + 1).unwrap();
    drop(held);
    store.clean(&LIMITS, back + 14 * DAY + 1).unwrap();
    assert!(store.after().is_none() && !log.exists());
}

/// What 0.21 knew and 0.14 did not is all there after the update, and after the way back.
#[test]
fn a_history_of_0_21_keeps_all_it_knew() {
    let (_tmp, dir) = left_by("0.21");
    let check = |store: &Store| {
        let items = store.list(Tab::History, "", 0, 100).items;
        let shown: Vec<_> = items.iter().map(|i| i.preview.as_str()).collect();
        assert_eq!(shown, ["only here", "copied again", "", "a made-up secret", "holiday.pdf", "from the phone"]);
        assert!(items[3].private && items[4].away && items[4].from_phone);
        assert_eq!(items[4].home, Some("01".repeat(32)), "which device to ask for it");
        assert!(items.iter().all(|i| i.from.is_none()), "nobody wrote down where it was copied");
        let found = store.list(Tab::History, "words in the picture", 0, 9).items;
        assert!(found.len() == 1 && found[0].id == items[2].id, "the words read in the picture");
        assert!(matches!(store.content(&found[0].id), Ok(Content::Image { width: 800, .. })));
        let saved = store.list(Tab::Saved, "", 0, 9).items;
        assert_eq!((saved.len(), saved[0].title.as_deref()), (1, Some("Greeting")));
    };
    let mut store = open(&dir);
    check(&store);
    for item in store.list(Tab::History, "", 0, 100).items {
        store.remove(&item.id, Tab::History, 1_800_000_000_000).unwrap();
    }
    drop(store);
    Store::go_back(&dir).unwrap();
    check(&open(&dir));
}

#[test]
fn going_back_cut_short_is_finished_at_the_next_start() {
    let (_tmp, dir) = old();
    let before = previews(&open(&dir));
    Store::go_back(&dir).unwrap();
    // The power went after the first of the two renames.
    fs::rename(&dir, dir.with_file_name("history.aside")).unwrap();
    assert_eq!(previews(&open(&dir)), before);
}

/// The person renames the two folders by hand, with the program closed.
#[test]
fn going_back_by_hand_works_too() {
    let (_tmp, dir) = old();
    let store = open(&dir);
    let (before, epoch) = (previews(&store), store.epoch().to_owned());
    drop(store);
    fs::rename(&dir, dir.with_file_name("history.new")).unwrap();
    fs::rename(copy_of(&dir), &dir).unwrap();
    let store = open(&dir);
    assert_eq!(previews(&store), before);
    assert_ne!(store.epoch(), epoch);
}

/// An old history whose copy is as on Android, where the biggest pictures may not fit into
/// it, and that copy is to be put back. Returns the picture that was left out.
fn with_a_picture_left_out() -> (tempfile::TempDir, PathBuf, String) {
    let (tmp, dir) = old();
    let store = open(&dir);
    let items = store.list(Tab::History, "", 0, 100).items;
    drop(store);
    let note = copy_of(&dir).join("copied");
    fs::write(&note, fs::read_to_string(&note).unwrap().replace("whole", "part")).unwrap();
    for blob in fs::read_dir(copy_of(&dir).join("blobs")).unwrap() {
        fs::remove_file(blob.unwrap().path()).unwrap();
    }
    Store::go_back(&dir).unwrap();
    (tmp, dir, items.into_iter().find(|i| i.width > 0).unwrap().id)
}

#[test]
fn pictures_that_did_not_fit_come_back_wherever_it_was_cut_short() {
    let back = 1_800_000_000_000u64;
    for renames in 0..3 {
        let (_tmp, dir, picture) = with_a_picture_left_out();
        if renames > 0 {
            fs::rename(&dir, dir.with_file_name(format!("history.after-stamps-{back}"))).unwrap();
        }
        if renames > 1 {
            fs::rename(copy_of(&dir), &dir).unwrap();
        }
        let mut store = open(&dir);
        assert!(store.content(&picture).is_ok(), "after {renames} renames");
        let epoch = store.epoch().to_owned();
        store.delete_after().unwrap();
        drop(store);
        let store = open(&dir);
        assert!(store.content(&picture).is_ok() && store.epoch() == epoch);
    }
}

/// The history opens all the same, and the next start brings them.
#[test]
fn pictures_that_cannot_come_back_now_come_later() {
    let (_tmp, dir, picture) = with_a_picture_left_out();
    // Something stands where they belong.
    fs::remove_dir(copy_of(&dir).join("blobs")).unwrap();
    fs::write(copy_of(&dir).join("blobs"), b"").unwrap();
    let store = open(&dir);
    assert!(store.content(&picture).is_err() && !store.new_rules(), "not yet");
    assert_eq!(previews(&store).len(), 4);
    let epoch = store.epoch().to_owned();
    drop(store);
    fs::remove_file(dir.join("blobs")).unwrap();
    fs::create_dir(dir.join("blobs")).unwrap();
    for _ in 0..2 {
        let store = open(&dir);
        assert!(store.content(&picture).is_ok() && store.new_rules());
        assert_eq!(store.epoch(), epoch, "once");
    }
}

/// As long as they are missing, what was set aside is the only place that has them: neither
/// the two weeks nor the person deletes it.
#[test]
fn what_still_has_the_missing_pictures_is_not_deleted() {
    let (_tmp, dir, picture) = with_a_picture_left_out();
    fs::remove_dir(copy_of(&dir).join("blobs")).unwrap();
    fs::write(copy_of(&dir).join("blobs"), b"").unwrap();
    let mut store = open(&dir);
    let back = store.after().unwrap();
    assert!(store.delete_after().is_err());
    store.clean(&LIMITS, back + 15 * DAY).unwrap();
    assert_eq!(store.after(), Some(back), "still told of");
    drop(store);
    fs::remove_file(dir.join("blobs")).unwrap();
    fs::create_dir(dir.join("blobs")).unwrap();
    let mut store = open(&dir);
    assert!(store.content(&picture).is_ok());
    store.delete_after().unwrap();
    assert_eq!(store.after(), None);
}

/// A history whose copy, and what was there when an earlier copy was put back, have these
/// times. Each is told of by its time as long as it is kept.
fn with_times(copied: u64, after: u64) -> (tempfile::TempDir, PathBuf) {
    let (tmp, dir) = old();
    drop(open(&dir));
    let note = copy_of(&dir).join("copied");
    let text = fs::read_to_string(&note).unwrap();
    fs::write(&note, format!("{copied} {}", text.split_once(' ').unwrap().1)).unwrap();
    copy_folder(&dir, &dir.with_file_name(format!("history.after-stamps-{after}")));
    (tmp, dir)
}

const NOW: u64 = 1_800_000_000_000;

/// The clock was behind when they were made, by years or some weeks, or ahead: both are kept
/// for two weeks from when that is seen, and not longer.
#[test]
fn with_a_wrong_clock_the_two_weeks_start_again() {
    for made in [0, 1_500_000_000_000, NOW - 40 * DAY, NOW + 40 * DAY, 2_100_000_000_000] {
        let (_tmp, dir) = with_times(made, made);
        let mut store = open(&dir);
        store.clean(&LIMITS, NOW).unwrap();
        assert_eq!((store.copied(), store.after()), (Some(NOW), Some(NOW)), "made at {made}");
        store.clean(&LIMITS, NOW + 14 * DAY).unwrap();
        // Written down: the next start knows it too.
        drop(store);
        let mut store = open(&dir);
        assert_eq!((store.copied(), store.after()), (Some(NOW), Some(NOW)));
        assert!(copy_of(&dir).join("log.bin").exists());
        store.clean(&LIMITS, NOW + 14 * DAY + 1).unwrap();
        assert_eq!((store.copied(), store.after()), (None, None), "made at {made}");
    }
}

/// The clock is wrong only now: that deletes nothing, and the time does not count from it.
#[test]
fn a_clock_that_goes_wrong_later_deletes_nothing() {
    let (_tmp, dir) = with_times(NOW, NOW);
    let mut store = open(&dir);
    for wrong in [0, 1_500_000_000_000, 4_000_000_000_000] {
        store.clean(&LIMITS, wrong).unwrap();
        assert_eq!((store.copied(), store.after()), (Some(NOW), Some(NOW)));
    }
    store.clean(&LIMITS, NOW + 300 * DAY).unwrap();
    store.clean(&LIMITS, NOW + DAY).unwrap();
    assert_eq!((store.copied(), store.after()), (Some(NOW + DAY), Some(NOW + DAY)));
    store.clean(&LIMITS, NOW + 15 * DAY + 1).unwrap();
    assert_eq!((store.copied(), store.after()), (None, None));
}

/// A device that is used once in two months does not keep them for years.
#[test]
fn what_seldom_gets_cleaned_goes_all_the_same() {
    let (_tmp, dir) = with_times(NOW, NOW);
    for month in [2, 4, 6] {
        let mut store = open(&dir);
        assert!(store.copied().is_some() && store.after().is_some(), "{month}");
        store.clean(&LIMITS, NOW + month * 30 * DAY).unwrap();
    }
    let store = open(&dir);
    assert_eq!((store.copied(), store.after()), (None, None));
}
