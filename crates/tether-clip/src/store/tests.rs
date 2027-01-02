//! Tests that need to look inside, or to seed thousands of items without flushing each.

use super::*;
use crate::Stamp;
use std::time::Instant;

struct Fake;

impl Protector for Fake {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok(plain.iter().map(|b| b ^ 0x5A).collect())
    }

    fn unprotect(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        self.protect(sealed)
    }
}

fn open(dir: &Path) -> Store {
    let (store, report) = Store::open(dir, &Fake).unwrap();
    assert_eq!(report.damaged, 0);
    store
}

fn text(t: &str) -> Capture {
    Capture { content: Content::Text { text: t.into(), html: None, rtf: None }, private: false }
}

fn image(byte: u8) -> Capture {
    let content = Content::Image { png: vec![byte; 4000], width: 4, height: 3, thumb: vec![byte; 100] };
    Capture { content, private: false }
}

fn log_len(dir: &Path) -> u64 {
    fs::metadata(dir.join(LOG_FILE)).unwrap().len()
}

fn blob_count(dir: &Path) -> usize {
    fs::read_dir(dir.join(BLOB_DIR)).map_or(0, Iterator::count)
}

/// How many records in the log are about `id`, and whether one of them holds content.
fn records_of(store: &Store, id: &str) -> (usize, bool) {
    let data = fs::read(store.dir.join(LOG_FILE)).unwrap();
    let (mut count, mut content) = (0, false);
    record::scan(&store.cipher, &data, |_, _, r| match r {
        Record::Put(e) if e.id == id => (count, content) = (count + 1, true),
        Record::Dead { id: dead, .. } if dead == id => count += 1,
        _ => {}
    });
    (count, content)
}

#[test]
fn store_can_be_shared_between_threads() {
    fn check<T: Send + Sync>() {}
    check::<Store>();
}

#[test]
fn deleting_leaves_only_a_tombstone_that_survives_rewrites_and_expires() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = open(dir.path());
    let gone = s.add(text("to be deleted"), 1000).unwrap().id;
    let picture = s.add(image(1), 1100).unwrap().id;
    let stays = s.add(text("stays"), 1200).unwrap().id;
    assert_eq!(blob_count(dir.path()), 2);

    s.remove(&gone, Tab::History, 5000).unwrap();
    s.remove(&picture, Tab::History, 5000).unwrap();
    // The content is off the disk at once, not only forgotten.
    assert_eq!(records_of(&s, &gone), (1, false));
    assert_eq!(records_of(&s, &picture), (1, false));
    assert_eq!(blob_count(dir.path()), 0);
    assert_eq!(s.index.tombs.get(&gone).map(|t| t.ms), Some(5000));

    let mut s = open(dir.path());
    assert_eq!(s.index.tombs.len(), 2);
    assert_eq!(s.len(), 1);
    // Within 90 days they survive a rewrite.
    let keep = Limits { text_days: 0, photo_days: 0, video_days: 0, file_days: 0, max_bytes: 0 };
    s.add(text("stays"), 6000).unwrap();
    assert_eq!(s.clean(&keep, 5000 + TOMBSTONE_MS).unwrap(), 0);
    assert_eq!(s.index.stale, 0);
    assert_eq!(s.index.tombs.len(), 2);
    assert_eq!(records_of(&s, &gone), (1, false));
    // After that they are dropped, and the item stays dropped.
    assert_eq!(s.clean(&keep, 5001 + TOMBSTONE_MS).unwrap(), 0);
    assert!(s.index.tombs.is_empty());
    assert_eq!(records_of(&s, &gone), (0, false));
    let s = open(dir.path());
    assert!(s.index.tombs.is_empty());
    assert_eq!(s.list(Tab::History, "", 0, 10).total, 1);
    assert!(s.item(&stays).is_some());
}

#[test]
fn a_rewrite_that_fails_is_tried_again_and_nothing_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = open(dir.path());
    let gone = s.add(text("to be deleted"), 1).unwrap().id;
    s.add(text("stays"), 2).unwrap();
    // A folder where the temp file goes makes every rewrite fail.
    fs::create_dir(dir.path().join(LOG_TMP)).unwrap();
    s.remove(&gone, Tab::History, 3).unwrap();
    assert!(s.index.purge);
    assert_eq!(records_of(&s, &gone), (2, true), "still in the log");
    assert!(s.item(&gone).is_none());
    let keep = Limits { text_days: 0, photo_days: 0, video_days: 0, file_days: 0, max_bytes: 0 };
    assert_eq!(s.clean(&keep, 4).unwrap(), 0);
    assert!(s.index.purge, "still to be done");
    // Appends go on working.
    let third = s.add(text("third"), 5).unwrap().id;
    assert_eq!(s.content(&third).unwrap(), text("third").content);

    fs::remove_dir(dir.path().join(LOG_TMP)).unwrap();
    // The next start finishes the job.
    let s = open(dir.path());
    assert!(!s.index.purge);
    assert_eq!(records_of(&s, &gone), (1, false));
    assert_eq!(s.len(), 2);
}

#[test]
fn the_log_does_not_grow_for_ever() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = open(dir.path());
    s.durable = false;
    let big = "x".repeat(HEAD_MAX);
    for now in 0..400 {
        s.add(text(&big), now).unwrap();
    }
    assert_eq!(s.len(), 1);
    assert!(log_len(dir.path()) < 2 * STALE_MIN as u64, "{}", log_len(dir.path()));
    assert_eq!(s.end as u64, log_len(dir.path()));
    let id = s.list(Tab::History, "", 0, 1).items[0].id.clone();
    assert_eq!(s.content(&id).unwrap(), text(&big).content);
}

#[test]
fn leftovers_of_interrupted_saves_are_swept() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = open(dir.path());
    let id = s.add(image(1), 1).unwrap().id;
    let orphan = dir.path().join(BLOB_DIR).join("0123456789abcdef0123456789abcdef");
    fs::write(&orphan, b"half").unwrap();
    let stranger = dir.path().join(BLOB_DIR).join("notes.txt");
    fs::write(&stranger, b"not ours").unwrap();
    fs::write(dir.path().join(LOG_TMP), b"half a rewrite").unwrap();

    let s = open(dir.path());
    assert!(!orphan.exists() && !dir.path().join(LOG_TMP).exists());
    assert!(stranger.exists());
    assert_eq!(s.content(&id).unwrap(), image(1).content);
}

#[test]
fn many_unknown_blobs_are_kept_not_swept() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = open(dir.path());
    s.add(text("one"), 1).unwrap();
    let before = fs::read(dir.path().join(LOG_FILE)).unwrap();
    for n in 0..6 {
        s.add(image(n), 2).unwrap();
    }
    // The log is cut back exactly between records, which reading cannot notice.
    fs::write(dir.path().join(LOG_FILE), before).unwrap();
    let s = open(dir.path());
    assert_eq!(s.len(), 1);
    assert_eq!(blob_count(dir.path()), 12);
}

/// 5,000 items of the sorts a real history holds.
fn seed(dir: &Path, count: u64) {
    let mut s = open(dir);
    s.durable = false;
    for n in 0..count {
        let capture = match n % 50 {
            0 => image((n / 50) as u8),
            1 => Capture {
                content: Content::Files { paths: vec![format!("C:\\Users\\me\\report {n}.pdf")], bytes: n },
                private: false,
            },
            2 => text(&format!("long note {n} {}", "lorem ipsum ".repeat(400))),
            _ => text(&format!("Copied line number {n}, with a bit more text after it to search through")),
        };
        // Different pictures for every n.
        let capture = match capture.content {
            Content::Image { mut png, width, height, thumb } => {
                png.extend(n.to_le_bytes());
                Capture { content: Content::Image { png, width, height, thumb }, private: false }
            }
            _ => capture,
        };
        s.add(capture, n).unwrap();
    }
}

fn timed<T>(what: &str, run: impl FnOnce() -> T) -> (T, std::time::Duration) {
    let start = Instant::now();
    let out = run();
    let took = start.elapsed();
    println!("{what}: {took:?}");
    (out, took)
}

fn time_5000() -> [std::time::Duration; 4] {
    let dir = tempfile::tempdir().unwrap();
    seed(dir.path(), 5000);
    println!("log: {} bytes", log_len(dir.path()));
    let (s, opened) = timed("open 5000", || open(dir.path()));
    assert_eq!(s.len(), 5000);
    let (page, listed) = timed("first page", || s.list(Tab::History, "", 0, 40));
    assert_eq!((page.total, page.items.len()), (5000, 40));
    let (page, searched) = timed("search", || s.list(Tab::History, "NUMBER 4999,", 0, 40));
    assert_eq!(page.total, 1);
    let mut s = s;
    let id = page.items[0].id.clone();
    let (_, removed) = timed("remove (rewrites the log)", || s.remove(&id, Tab::History, 9999).unwrap());
    assert_eq!(s.len(), 4999);
    [opened, listed, searched, removed]
}

#[test]
fn five_thousand_items_open_and_search_quickly() {
    // Bounds are wide: this is a debug build on a shared machine.
    let [opened, listed, searched, _] = time_5000();
    assert!(opened.as_secs() < 10);
    assert!(listed.as_millis() < 1000 && searched.as_millis() < 1000);
}

/// `cargo test -p tether-clip --release -- --ignored --nocapture`
#[test]
#[ignore = "prints timings"]
fn bench_5000() {
    time_5000();
}

/// Compacting writes deletions in any order, so the order in the log says nothing.
#[test]
fn of_two_deletions_of_the_same_text_the_later_counts() {
    let dead = |id: &str, rev: u64| Record::Dead {
        id: id.into(),
        ms: rev,
        history_ms: rev,
        saved_ms: 0,
        sync: SyncMeta { rev, dirty: 0, local: false },
        hash: "same".into(),
        stamps: Stamps::default(),
        from: None,
        from_phone: false,
    };
    for order in [[1, 2], [2, 1]] {
        let mut index = Index::default();
        order.iter().for_each(|n| index.apply(0, 0, dead(&n.to_string(), *n)));
        assert_eq!(index.tomb_hashes["same"], "2");
    }
}

fn on(device: Device) -> (tempfile::TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let mut s = open(&tmp.path().join("clips"));
    s.set_device(device);
    (tmp, s)
}

#[test]
fn the_pc_stamps_an_act_at_once_and_always_higher() {
    let (_tmp, mut s) = on(Device::Pc);
    let me = s.device_id();
    let id = s.add(text("a"), 5_000).unwrap().id;
    assert_eq!(s.index.items[&id].stamps.history_stamp, Some(Stamp { count: 5_000, device: me }));
    // The clock went back.
    s.add(text("a"), 3_000).unwrap();
    assert_eq!(s.index.items[&id].stamps.history_stamp, Some(Stamp { count: 5_001, device: me }));
    s.pin(&id, 6_000).unwrap();
    s.remove(&id, Tab::History, 7_000).unwrap();
    s.remove(&id, Tab::Saved, 8_000).unwrap();
    let gone = s.index.tombs[&id].stamps;
    assert_eq!((gone.history_stamp.unwrap().count, gone.saved_stamp.unwrap().count), (7_000, 8_000));
    // Copied again: another item, higher than the deletion, whatever the clock says.
    let again = s.add(text("a"), 1_000).unwrap().id;
    let stamps = s.index.items[&again].stamps;
    assert_eq!((stamps.history_stamp.unwrap().count, stamps.saved_stamp.unwrap().count), (7_001, 8_000));
}

#[test]
fn the_phone_leaves_the_stamp_to_the_next_round() {
    let (_tmp, mut s) = on(Device::Phone);
    let id = s.add(text("a"), 5_000).unwrap().id;
    let stamps = s.index.items[&id].stamps;
    assert_eq!((stamps.history_stamp, stamps.pending), (None, DIRTY_HISTORY));
}

#[test]
fn what_only_differs_here_is_marked_so() {
    let (_tmp, mut s) = on(Device::Pc);
    let days = Limits { text_days: 7, photo_days: 7, video_days: 7, file_days: 7, max_bytes: 0 };
    let kept = s.add(text("kept"), 1_000).unwrap().id;
    s.pin(&kept, 1_001).unwrap();
    let old = s.add(text("old"), 1_002).unwrap().id;
    let before = s.index.items[&old].stamps.history_stamp;
    s.clean(&days, 8 * DAY_MS + 2_000).unwrap();
    assert_eq!(s.index.items[&kept].stamps.own, DIRTY_HISTORY);
    // Copied again with sync off it stands as the others know it: no deletion is told.
    s.set_sharing(false);
    s.add(text("kept"), 8 * DAY_MS + 2_001).unwrap();
    s.set_sharing(true);
    assert_eq!(s.index.items[&kept].stamps.own, 0);
    assert!(s.news(&kept).unwrap().unwrap().1.history.unwrap().on);
    let gone = s.index.tombs[&old].stamps;
    assert_eq!((gone.own, gone.history_stamp), (DIRTY_HISTORY, before));
}

#[test]
fn a_wrong_year_cleans_nothing() {
    let (_tmp, mut s) = on(Device::Pc);
    let days = Limits { text_days: 7, photo_days: 7, video_days: 7, file_days: 7, max_bytes: 0 };
    s.add(text("a"), 1_800_000_000_000).unwrap();
    assert_eq!(s.clean(&days, LATEST_MS).unwrap(), 0);
    assert_eq!(s.len(), 1);
}
