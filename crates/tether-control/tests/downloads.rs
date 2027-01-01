//! The PC's downloads as phones see and steer them, against a pretend Gopeed Custom. The pipe
//! and the program of this PC are not touched.

mod common;
#[path = "common/gopeed.rs"]
mod gopeed;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{rig_built, wait_until, FakeMachine, Rig};
use gopeed::{row, Mood, Pretend, EXE};
use serde_json::json;
use tether_control::downloads::{DownloadTimes, Downloads, GopeedView};
use tether_link::downloads::{
    AfterAction, AfterPhase, DownloadState, DownloadsAnswer, DownloadsAre, DownloadsAsk, DownloadsNow, Why,
};
use tether_link::{Command, Fingerprint};

const ME: Fingerprint = Fingerprint([1; 32]);
const YOU: Fingerprint = Fingerprint([2; 32]);
const LONG: Duration = Duration::from_secs(5);
const STAY: &dyn Fn() -> bool = &|| false;

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// A hundred times faster than for real.
fn times() -> DownloadTimes {
    DownloadTimes {
        page: ms(10),
        card: ms(20),
        card_idle: ms(50),
        signal: ms(150),
        linger: ms(50),
        keep: ms(300),
        list: ms(200),
        act: ms(300),
        act_long: ms(600),
        turn: ms(100),
        start: ms(400),
        parts: ms(400),
        look: ms(10),
    }
}

fn exe() -> Option<PathBuf> {
    Some(EXE.into())
}

/// Switched on, with this in the list.
fn on(rows: &[(&str, &str)]) -> (Pretend, Arc<Downloads>) {
    let pc = Pretend::default();
    for (id, state) in rows {
        pc.put(row(id, &format!("{id}.zip"), state));
    }
    let downloads = Arc::new(Downloads::new(Arc::new(pc.clone()), times(), || {}));
    downloads.set(true, exe());
    (pc, downloads)
}

fn no(why: Why) -> DownloadsAnswer {
    DownloadsAnswer::No { why }
}

fn ask(downloads: &Downloads, what: serde_json::Value) -> DownloadsAnswer {
    ask_as(downloads, ME, 1, what)
}

fn ask_as(downloads: &Downloads, phone: Fingerprint, connection: u64, what: serde_json::Value) -> DownloadsAnswer {
    let ask: DownloadsAsk = serde_json::from_value(what).unwrap();
    assert_eq!(ask.check(), Ok(()), "the link lets nothing else through");
    downloads.act(phone, connection, ask, STAY)
}

fn names(now: &DownloadsNow) -> Vec<&str> {
    let mut names: Vec<&str> = now.rows.iter().map(|r| r.name.as_str()).collect();
    names.sort();
    names
}

fn list(downloads: &Downloads) -> DownloadsNow {
    downloads.wait(0, LONG, STAY).expect("there is a list")
}

// The list.

#[test]
fn a_phone_sees_what_goes_on_and_then_only_what_changed() {
    let (pc, downloads) = on(&[("a", "downloading"), ("b", "paused"), ("c", "finished")]);
    let now = list(&downloads);
    assert!(now.full && now.is == DownloadsAre::List && now.finished == 1);
    assert_eq!(names(&now), ["a.zip", "b.zip"]);
    pc.set("a", "done", 500.into());
    let later = downloads.wait(now.rev, LONG, STAY).unwrap();
    assert!(!later.full && names(&later) == ["a.zip"] && later.rows[0].done == 500);
    pc.take("b");
    let later = downloads.wait(later.rev, LONG, STAY).unwrap();
    assert_eq!((later.gone, later.rows.len()), (vec!["b".to_string()], 0));
    // Nothing more: the wait ends with nothing.
    assert!(downloads.wait(later.rev, ms(60), STAY).is_none());
}

#[test]
fn one_that_finishes_comes_once_more_and_says_so() {
    let (pc, downloads) = on(&[("a", "downloading")]);
    let mark = downloads.done(0).unwrap().mark;
    let now = list(&downloads);
    pc.set("a", "state", "finished".into());
    let later = downloads.wait(now.rev, LONG, STAY).unwrap();
    assert_eq!((later.rows[0].state, later.finished), (DownloadState::Finished, 1));
    assert_eq!(downloads.done(mark).unwrap().count, 1);
}

#[test]
fn five_hundred_downloads_come_in_parts_and_none_is_missing() {
    let (pc, downloads) = on(&[]);
    pc.door().part = 60;
    for n in 0..500 {
        pc.put(row(&format!("id-{n}"), &format!("ملف طويل جدًا رقم {n} {}", "x".repeat(300)), "paused"));
    }
    let (mut seen, mut rows, mut parts) = (0, std::collections::HashSet::new(), 0);
    loop {
        let now = downloads.wait(seen, LONG, STAY).unwrap();
        assert!(serde_json::to_vec(&now).unwrap().len() < 64 * 1024);
        (seen, parts) = (now.rev, parts + 1);
        rows.extend(now.rows.into_iter().map(|r| r.id));
        if !now.more {
            break;
        }
    }
    assert!(rows.len() == 500 && parts > 1, "{} in {parts}", rows.len());
}

#[test]
fn names_are_whole_in_every_alphabet_and_can_turn_nothing_around() {
    let (pc, downloads) = on(&[]);
    pc.put(row("a", "رحلة العائلة إلى الجبل.mp4", "paused"));
    pc.put(row("b", "film\u{202e}4pm.exe", "paused"));
    pc.put(row("c", r"..\..\Windows\evil.exe", "paused"));
    let now = list(&downloads);
    assert_eq!(names(&now), [".._.._Windows_evil.exe", "film4pm.exe", "رحلة العائلة إلى الجبل.mp4"]);
}

#[test]
fn after_its_restart_everything_comes_anew() {
    let (pc, downloads) = on(&[("a", "paused"), ("b", "paused")]);
    let now = list(&downloads);
    pc.restart();
    pc.take("b");
    pc.set("a", "done", 7.into());
    // Whatever way it is told: what the phone knows at the end is right.
    let mut known: std::collections::HashMap<String, u64> = now.rows.into_iter().map(|r| (r.id, r.done)).collect();
    let (mut seen, until) = (now.rev, Instant::now() + LONG);
    while known != [("a".to_string(), 7)].into() {
        assert!(Instant::now() < until);
        let Some(now) = downloads.wait(seen, ms(100), STAY) else { continue };
        seen = now.rev;
        if now.full {
            known.clear();
        }
        known.extend(now.rows.into_iter().map(|r| (r.id, r.done)));
        now.gone.iter().for_each(|id| _ = known.remove(id));
    }
}

#[test]
fn two_phones_each_have_their_own_place_and_it_is_asked_once() {
    let (pc, downloads) = on(&[("a", "downloading")]);
    let first = list(&downloads);
    pc.set("a", "done", 200.into());
    let later = downloads.wait(first.rev, LONG, STAY).unwrap();
    // The second one comes only now, and gets all of it.
    let second = list(&downloads);
    assert!(second.full && !later.full && second.rows == later.rows);

    let count = |phones: usize| {
        let stop = Arc::new(AtomicBool::new(false));
        let threads: Vec<_> = (0..phones)
            .map(|_| {
                let (downloads, stop) = (downloads.clone(), stop.clone());
                std::thread::spawn(move || {
                    let mut seen = 0;
                    while !stop.load(Ordering::SeqCst) {
                        seen = downloads.wait(seen, ms(50), STAY).map_or(seen, |n| n.rev);
                    }
                })
            })
            .collect();
        let before = pc.count("list");
        std::thread::sleep(ms(300));
        let asked = pc.count("list") - before;
        stop.store(true, Ordering::SeqCst);
        threads.into_iter().for_each(|t| t.join().unwrap());
        asked
    };
    let (one, four) = (count(1), count(4));
    assert!((3..=31).contains(&one) && four <= 31, "{one} and {four} in 300 ms at one in 10 ms");
}

#[test]
fn home_hears_of_the_finished_ones_but_is_not_woken_for_each() {
    let pc = Pretend::default();
    let slow = DownloadTimes { card: ms(300), card_idle: ms(300), ..times() };
    let downloads = Downloads::new(Arc::new(pc.clone()), slow, || {});
    downloads.set(true, exe());
    pc.put(row("a", "a.zip", "paused"));
    for n in 0..20 {
        pc.put(row(&format!("f{n}"), "f.zip", "finished"));
    }
    let mut card = downloads.card(0, LONG, STAY).unwrap();
    assert_eq!((card.paused, card.finished), (1, Some(20)));
    // An open page looks often, and its phone clears the finished ones.
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            while !stop.load(Ordering::SeqCst) {
                downloads.wait(u64::MAX, ms(20), STAY);
            }
        });
        s.spawn(|| {
            for n in 0..20 {
                pc.take(&format!("f{n}"));
                std::thread::sleep(ms(15));
            }
        });
        let (start, mut woken) = (Instant::now(), 0);
        while card.finished != Some(0) {
            card = downloads.card(card.rev, LONG, STAY).unwrap();
            woken += 1;
        }
        assert!(start.elapsed() >= ms(300) * woken, "{woken} in {:?}", start.elapsed());
        // What else changes is there at once.
        let begin = Instant::now();
        pc.set("a", "state", "downloading".into());
        assert_eq!(downloads.card(card.rev, LONG, STAY).unwrap().downloading, 1);
        assert!(begin.elapsed() < ms(250), "{:?}", begin.elapsed());
        stop.store(true, Ordering::SeqCst);
    });
}

// How often it is asked.

#[test]
fn nothing_is_asked_and_nothing_runs_while_nobody_waits() {
    let (pc, downloads) = on(&[("a", "downloading")]);
    std::thread::sleep(ms(100));
    assert_eq!((pc.door().opened, downloads.holds()), (0, (false, 0, 0)));
    list(&downloads);
    wait_until(|| !downloads.holds().0);
    assert_eq!(pc.door().lines.0, 0, "the pipe is closed again");
    let counts = || {
        let door = pc.door();
        (door.asked.len(), door.opened)
    };
    let before = counts();
    std::thread::sleep(ms(200));
    assert_eq!(counts(), before);
}

#[test]
fn a_question_does_not_open_the_pipe_anew() {
    let (pc, downloads) = on(&[("a", "downloading")]);
    let mut seen = 0;
    for _ in 0..10 {
        seen = downloads.wait(seen, ms(30), STAY).map_or(seen, |n| n.rev);
    }
    assert!(pc.count("list") > 5);
    assert_eq!(pc.door().opened, 1);
}

#[test]
fn for_the_signal_alone_it_is_asked_seldom_and_only_while_something_downloads() {
    let (pc, downloads) = on(&[("a", "paused")]);
    let _listens = downloads.listen();
    wait_until(|| pc.count("list") == 1);
    let mark = downloads.done(0).unwrap().mark;
    // Nothing goes on, and it writes nothing: no question at all.
    std::thread::sleep(ms(700));
    assert_eq!(pc.count("list"), 1);
    // Something begins at the PC itself, without any phone.
    pc.put(row("b", "b.zip", "downloading"));
    wait_until(|| pc.count("list") == 2);
    pc.set("b", "state", "finished".into());
    wait_until(|| downloads.done(mark).unwrap().count == 1);
    let asked = pc.count("list");
    assert!(asked <= 4, "{asked}");
    std::thread::sleep(ms(700));
    assert!(pc.count("list") <= asked + 1, "and quiet again");
}

#[test]
fn for_the_signal_a_program_that_starts_later_is_noticed() {
    let (pc, downloads) = on(&[("a", "downloading")]);
    pc.door().open = false;
    let _listens = downloads.listen();
    wait_until(|| pc.door().opened == 1);
    let mark = downloads.done(0).unwrap().mark;
    std::thread::sleep(ms(200));
    assert_eq!(pc.door().asked.len(), 0);
    pc.door().open = true;
    wait_until(|| pc.count("list") == 1);
    pc.set("a", "state", "finished".into());
    wait_until(|| downloads.done(mark).unwrap().count == 1);
}

// When something is wrong with it.

#[test]
fn it_does_not_run_or_is_not_there_or_is_another_one() {
    let (pc, downloads) = on(&[("a", "downloading")]);
    (pc.door().open, pc.door().runs) = (false, false);
    assert_eq!(list(&downloads).is, DownloadsAre::NotRunning);
    pc.door().on_disk.clear();
    let seen = list(&downloads);
    let gone = if seen.is == DownloadsAre::NoGopeed { seen } else { downloads.wait(seen.rev, LONG, STAY).unwrap() };
    assert_eq!(gone.is, DownloadsAre::NoGopeed);
    // It is back.
    pc.door().open = true;
    let back = downloads.wait(gone.rev, LONG, STAY).unwrap();
    assert!(back.is == DownloadsAre::List && back.full && names(&back) == ["a.zip"]);
    // Another program has the pipe: it is told nothing.
    let asked = pc.door().asked.len();
    pc.restart();
    pc.door().program = r"C:\Temp\gopeed.exe".into();
    let other = downloads.wait(back.rev, LONG, STAY).unwrap();
    assert_eq!(other.is, DownloadsAre::NoGopeed);
    assert_eq!(ask(&downloads, json!({ "do": "pause", "id": "a" })), no(Why::NoGopeed));
    assert_eq!(pc.door().asked.len(), asked);
}

#[test]
fn one_that_runs_with_its_pipe_closed_is_not_called_stopped() {
    let (pc, downloads) = on(&[("a", "downloading")]);
    pc.door().open = false;
    assert_eq!(list(&downloads).is, DownloadsAre::DoorClosed);
    assert_eq!(ask(&downloads, json!({ "do": "pause", "id": "a" })), no(Why::DoorClosed));
    pc.door().runs = false;
    assert_eq!(ask(&downloads, json!({ "do": "pause", "id": "a" })), no(Why::NotRunning));
}

#[test]
fn the_program_may_be_written_in_another_case() {
    let (pc, downloads) = on(&[("a", "downloading")]);
    pc.door().program = EXE.to_uppercase().into();
    assert_eq!(list(&downloads).is, DownloadsAre::List);
}

#[test]
fn whatever_it_does_there_is_an_answer_in_time_and_never_a_wrong_one() {
    for mood in [Mood::Dead, Mood::Babbles, Mood::Broken, Mood::Newer, Mood::HangsUp] {
        let (pc, downloads) = on(&[("a", "downloading")]);
        pc.door().mood = mood;
        let start = Instant::now();
        let now = list(&downloads);
        assert!(now.is == DownloadsAre::NoAnswer && now.rows.is_empty());
        assert!(start.elapsed() < ms(1500), "{:?}", start.elapsed());
        let answer = ask(&downloads, json!({ "do": "pause", "id": "a" }));
        assert!(answer == no(Why::NoAnswer) || answer == no(Why::Closing), "{answer:?}");
        // And it can become right again.
        pc.door().mood = Mood::Fine;
        let back = downloads.wait(now.rev, LONG, STAY).unwrap();
        assert_eq!(names(&back), ["a.zip"]);
    }
}

#[test]
fn an_answer_that_nobody_asked_for_ends_the_connection() {
    let (pc, downloads) = on(&[("a", "downloading")]);
    pc.door().mood = Mood::Twice;
    let now = list(&downloads);
    assert_eq!(now.is, DownloadsAre::NoAnswer);
    pc.door().mood = Mood::Fine;
    assert_eq!(downloads.wait(now.rev, LONG, STAY).unwrap().is, DownloadsAre::List);
}

#[test]
fn a_list_that_never_ends_is_left_in_time() {
    let (pc, downloads) = on(&[("a", "downloading")]);
    (pc.door().endless, pc.door().slow) = (true, ms(50));
    let start = Instant::now();
    assert_eq!(list(&downloads).is, DownloadsAre::NoAnswer);
    assert!(start.elapsed() < ms(1000), "{:?}", start.elapsed());
    let start = Instant::now();
    // Each answer comes in time, and all together would hold a place for very long.
    assert_eq!(ask(&downloads, json!({ "do": "pause", "id": "a" })), no(Why::NoAnswer));
    assert!(start.elapsed() < ms(1000), "{:?}", start.elapsed());
}

#[test]
fn all_places_taken_is_waited_for() {
    let (pc, downloads) = on(&[("a", "downloading")]);
    pc.door().busy = 2;
    assert_eq!(list(&downloads).is, DownloadsAre::List);
}

// What a phone has done.

#[test]
fn each_action_is_done_where_it_is_allowed_and_nowhere_else() {
    let states = ["downloading", "waiting", "paused", "failed", "finished"];
    for (action, asks, allowed) in [
        ("pause", "pause", &["downloading", "waiting", "paused"][..]),
        ("go_on", "go-on", &["downloading", "waiting", "paused"]),
        ("try_again", "try-again", &["downloading", "failed"]),
        ("cancel", "cancel", &["downloading", "waiting", "paused", "failed"]),
        ("remove", "remove", &["finished"]),
        ("remove_file", "remove-file", &["finished"]),
    ] {
        for state in states {
            let (pc, downloads) = on(&[("a", state)]);
            let answer = ask(&downloads, json!({ "do": action, "id": "a" }));
            if allowed.contains(&state) {
                assert!(!matches!(answer, DownloadsAnswer::No { .. }), "{action} {state}: {answer:?}");
                assert_eq!(pc.count(asks), 1);
            } else {
                assert_eq!(answer, no(Why::WrongState), "{action} {state}");
                assert_eq!(pc.count(asks), 0, "{action} {state} was asked");
            }
        }
    }
}

/// How it was told to cancel.
fn cancels(pc: &Pretend) -> Vec<serde_json::Value> {
    pc.door().asked.iter().filter(|q| q["do"] == "cancel").map(|q| q["keep"].clone()).collect()
}

#[test]
fn an_unfinished_one_can_go_and_keep_what_has_arrived() {
    let states = ["downloading", "waiting", "paused", "failed"];
    for state in states {
        let (pc, downloads) = on(&[("a", state), ("b", state)]);
        assert!(list(&downloads).can_keep);
        let kept = ask(&downloads, json!({ "do": "cancel", "id": "a", "keep": true }));
        let nothing = DownloadsAnswer::Removed { moved: 0, stayed: 0, why: None, folder_stays: false };
        assert_eq!(kept, nothing, "{state}");
        // As before, without a word that an older one does not know.
        let deleted = ask(&downloads, json!({ "do": "cancel", "id": "b" }));
        assert!(matches!(deleted, DownloadsAnswer::Removed { moved: 1, .. }), "{state}");
        assert_eq!(cancels(&pc), [json!(true), json!(null)]);
    }
    let (pc, downloads) = on(&[("a", "finished")]);
    assert!(list(&downloads).can_keep);
    assert_eq!(ask(&downloads, json!({ "do": "cancel", "id": "a", "keep": true })), no(Why::WrongState));
    assert_eq!(ask(&downloads, json!({ "do": "cancel", "id": "nope", "keep": true })), no(Why::NoSuch));
    assert!(cancels(&pc).is_empty());
}

#[test]
fn what_cannot_be_kept_is_never_deleted_in_its_place() {
    let keep = json!({ "do": "cancel", "id": "a", "keep": true });
    // Nobody has asked for the list, so nobody knows.
    let (pc, downloads) = on(&[("a", "downloading")]);
    assert_eq!(ask(&downloads, keep.clone()), no(Why::Unsupported));
    assert_eq!(pc.door().opened, 0, "it is told nothing");
    // An older one.
    pc.door().can_keep = false;
    assert!(!list(&downloads).can_keep);
    assert_eq!(ask(&downloads, keep.clone()), no(Why::Unsupported));
    assert!(cancels(&pc).is_empty());
    // It is newer after its restart, and that is news for a page that is open.
    let seen = list(&downloads).rev;
    pc.door().can_keep = true;
    pc.restart();
    let mut now = downloads.wait(seen, LONG, STAY).unwrap();
    while !now.can_keep {
        now = downloads.wait(now.rev, LONG, STAY).unwrap();
    }
    // An older one took its place, and no phone has looked since: that one refuses, and that is all.
    wait_until(|| !downloads.holds().0);
    pc.door().can_keep = false;
    pc.restart();
    assert_eq!(ask(&downloads, keep), no(Why::Unsupported));
    assert_eq!(cancels(&pc), [json!(true)], "never without the word");
    assert_eq!(names(&list(&downloads)), ["a.zip"]);
}

#[test]
fn a_finished_torrent_that_uploads_can_be_paused_and_one_that_unpacks_is_busy() {
    let (pc, downloads) = on(&[("a", "finished"), ("b", "finished")]);
    pc.set("a", "uploading", true.into());
    pc.set("b", "unpack", json!({ "state": "running", "percent": 3 }));
    assert!(matches!(ask(&downloads, json!({ "do": "pause", "id": "a" })), DownloadsAnswer::Row { .. }));
    assert_eq!(ask(&downloads, json!({ "do": "remove", "id": "b" })), no(Why::Busy));
    assert_eq!(ask(&downloads, json!({ "do": "remove_file", "id": "b" })), no(Why::Busy));
    assert_eq!(pc.count("remove") + pc.count("remove-file"), 0);
}

#[test]
fn one_that_does_not_exist_is_never_passed_on() {
    let (pc, downloads) = on(&[("a", "downloading"), ("z", "finished")]);
    for action in ["pause", "go_on", "try_again", "cancel", "remove", "remove_file", "unpack"] {
        assert_eq!(ask(&downloads, json!({ "do": action, "id": "nope" })), no(Why::NoSuch), "{action}");
    }
    let asked = pc.door().asked.clone();
    assert!(asked.iter().all(|q| q["do"] == "list" || q["do"] == "finished"), "{asked:?}");
}

#[test]
fn its_own_refusals_come_as_codes() {
    let (pc, downloads) = on(&[("a", "downloading")]);
    for (theirs, ours) in [
        ("still-working", Why::StillWorking),
        ("closing", Why::Closing),
        ("no-such", Why::NoSuch),
        ("something-new", Why::Unknown),
    ] {
        pc.door().refuse = Some(("pause", theirs));
        assert_eq!(ask(&downloads, json!({ "do": "pause", "id": "a" })), no(ours));
    }
}

#[test]
fn an_action_is_on_the_page_at_once() {
    let (_pc, downloads) = on(&[("a", "downloading")]);
    let now = list(&downloads);
    let answer = ask(&downloads, json!({ "do": "pause", "id": "a" }));
    assert!(matches!(answer, DownloadsAnswer::Row { row } if row.state == DownloadState::Paused));
    let later = downloads.wait(now.rev, LONG, STAY).unwrap();
    assert_eq!(later.rows[0].state, DownloadState::Paused);
}

#[test]
fn finished_ones_come_in_pages_and_the_last_one_can_be_removed() {
    let (pc, downloads) = on(&[]);
    for n in 0..120 {
        let mut row = row(&format!("f{n}"), &format!("{n}.zip"), "finished");
        row["finished"] = (1000 + n).into();
        pc.put(row);
    }
    let DownloadsAnswer::Finished(page) = ask(&downloads, json!({ "do": "finished", "page": 3 })) else { panic!() };
    assert_eq!((page.page, page.pages, page.count, page.rows.len()), (3, 3, 120, 20));
    assert_eq!(page.rows[0].name, "19.zip");
    assert!(matches!(ask(&downloads, json!({ "do": "remove", "id": "f0" })), DownloadsAnswer::Removed { .. }));
    // One that no phone has looked at is found too.
    assert!(matches!(ask(&downloads, json!({ "do": "remove_file", "id": "f30" })), DownloadsAnswer::Removed { .. }));
    assert_eq!(pc.count("remove-file"), 1);
}

#[test]
fn unpacking_asks_for_a_password_and_forgets_it() {
    let (pc, downloads) = on(&[("a", "finished"), ("b", "finished")]);
    pc.set("a", "canUnpack", true.into());
    let unpack = |password: Option<&str>| ask(&downloads, json!({ "do": "unpack", "id": "a", "password": password }));
    assert_eq!(unpack(None), no(Why::NeedsPassword));
    assert_eq!(unpack(Some("abc")), no(Why::WrongPassword));
    assert!(matches!(unpack(Some("Open sesame")), DownloadsAnswer::Row { row } if row.unpack.is_some()));
    assert_eq!(unpack(Some("Open sesame")), no(Why::Busy), "it unpacks already");
    assert_eq!(ask(&downloads, json!({ "do": "unpack", "id": "b" })), no(Why::NoArchive));
    assert_eq!((pc.count("unpack"), pc.count("unpack-delete")), (3, 0));
    let known: DownloadsAsk = serde_json::from_value(json!({ "do": "unpack", "id": "a", "password": "abc" })).unwrap();
    assert!(!format!("{known:?}").contains("abc"));
}

#[test]
fn what_happens_when_all_finish_can_be_chosen_and_taken_back() {
    let (pc, downloads) = on(&[("a", "downloading")]);
    let choose = |action: &str| match ask(&downloads, json!({ "do": "after", "action": action })) {
        DownloadsAnswer::After { after } => (after.action, after.phase),
        other => panic!("{other:?}"),
    };
    // Its word for it is another one.
    assert_eq!(choose("shut_down"), (AfterAction::ShutDown, AfterPhase::Waiting));
    assert_eq!(pc.door().asked.last().unwrap()["action"], "shutdown");
    assert_eq!(choose("nothing"), (AfterAction::Nothing, AfterPhase::Off));
}

// Links and torrents.

fn look(downloads: &Downloads, phone: Fingerprint, connection: u64) -> String {
    let what = json!({ "do": "look", "link": "https://example.org/a.zip" });
    match ask_as(downloads, phone, connection, what) {
        DownloadsAnswer::Look { look } => look,
        other => panic!("{other:?}"),
    }
}

fn found() -> serde_json::Value {
    json!({ "state": "ready", "name": "maps", "size": 9, "torrent": true, "count": 3, "page": 1, "pages": 1,
        "files": [{ "n": 0, "name": "a" }, { "n": 1, "name": "b" }, { "n": 2, "name": "c", "folder": "x" }],
        "folders": [{ "n": 0, "name": "Downloads" }, { "n": 1, "name": "Films" }] })
}

#[test]
fn a_link_is_looked_at_and_then_downloaded_by_numbers_only() {
    let (pc, downloads) = on(&[]);
    let look = look(&downloads, ME, 1);
    let result = |secs: u32| ask(&downloads, json!({ "do": "look_result", "look": look, "secs": secs }));
    let get = |folder: u32, files: serde_json::Value| {
        ask(&downloads, json!({ "do": "download", "look": look, "folder": folder, "files": files }))
    };
    assert_eq!(result(0), DownloadsAnswer::Looking);
    assert_eq!(get(0, json!(null)), no(Why::NotReady));
    // It comes as soon as it is known.
    let door = pc.clone();
    let later = std::thread::spawn(move || {
        std::thread::sleep(ms(60));
        door.door().look = found();
    });
    let DownloadsAnswer::Ready(ready) = result(20) else { panic!() };
    later.join().unwrap();
    assert_eq!((ready.count, ready.folders.len(), ready.files[2].folder.as_str()), (3, 2, "x"));
    assert_eq!(get(5, json!(null)), no(Why::BadFolder));
    assert_eq!(get(1, json!([3])), no(Why::BadFiles));
    assert_eq!(pc.count("download"), 0, "none of these was passed on");
    assert!(matches!(get(1, json!([0, 2])), DownloadsAnswer::Added { ids, missing: 0 } if ids == ["new-1"]));
    let asked = pc.door().asked.iter().find(|q| q["do"] == "download").unwrap().clone();
    assert_eq!((&asked["folder"], &asked["files"]), (&json!(1), &json!([0, 2])));
    assert_eq!(get(1, json!(null)), no(Why::NoSuchLook), "it is used up");
}

/// What it was asked to download.
fn files_asked_for(pc: &Pretend) -> serde_json::Value {
    pc.door().asked.iter().rfind(|q| q["do"] == "download").unwrap()["files"].clone()
}

#[test]
fn files_have_the_number_of_their_place_whatever_number_it_has_for_them() {
    let (pc, downloads) = on(&[]);
    let look = look(&downloads, ME, 1);
    let mut gaps = found();
    for (at, n) in [3, 7, 8].into_iter().enumerate() {
        gaps["files"][at]["n"] = n.into();
    }
    pc.door().look = gaps;
    let DownloadsAnswer::Ready(ready) = ask(&downloads, json!({ "do": "look_result", "look": look })) else { panic!() };
    let seen: Vec<(u32, &str)> = ready.files.iter().map(|f| (f.n, f.name.as_str())).collect();
    assert_eq!(seen, [(0, "a"), (1, "b"), (2, "c")]);
    let get = |files: serde_json::Value| {
        ask(&downloads, json!({ "do": "download", "look": look, "folder": 0, "files": files }))
    };
    // Its own numbers mean nothing here.
    assert_eq!(get(json!([3])), no(Why::BadFiles));
    assert_eq!(pc.count("download"), 0);
    assert!(matches!(get(json!([0, 2])), DownloadsAnswer::Added { .. }));
    assert_eq!(files_asked_for(&pc), json!([3, 8]));
}

#[test]
fn files_of_pages_that_no_phone_has_seen_can_be_picked_too() {
    let (pc, downloads) = on(&[]);
    let look = look(&downloads, ME, 1);
    let mut large = found();
    large["count"] = 250.into();
    large["files"] = (0..250).map(|n| json!({ "n": n * 2 + 3, "name": format!("{n}.mkv") })).collect();
    pc.door().look = large;
    let result = |page: u32| match ask(&downloads, json!({ "do": "look_result", "look": look, "page": page })) {
        DownloadsAnswer::Ready(found) => found,
        other => panic!("{other:?}"),
    };
    assert_eq!((result(1).files[99].n, result(3).files[0].n, result(3).files.len()), (99, 200, 50));
    assert!(result(4).files.is_empty());
    let before = pc.count("look-result");
    let files = json!([0, 99, 100, 149, 249]);
    let what = json!({ "do": "download", "look": look, "folder": 0, "files": files });
    assert!(matches!(ask(&downloads, what), DownloadsAnswer::Added { .. }));
    assert_eq!(files_asked_for(&pc), json!([3, 201, 203, 301, 501]));
    assert_eq!(pc.count("look-result") - before, 1, "only the page that was missing");
}

#[test]
fn a_look_that_failed_meanwhile_says_why_when_it_is_to_be_downloaded() {
    let (pc, downloads) = on(&[]);
    let look = look(&downloads, ME, 1);
    let mut large = found();
    large["count"] = 150.into();
    large["files"] = (0..150).map(|n| json!({ "n": n, "name": "a" })).collect();
    pc.door().look = large;
    assert!(matches!(ask(&downloads, json!({ "do": "look_result", "look": look })), DownloadsAnswer::Ready(_)));
    pc.door().look = json!({ "state": "failed", "why": { "code": "timeout", "text": "x" } });
    let what = json!({ "do": "download", "look": look, "folder": 0, "files": [120] });
    assert_eq!(ask(&downloads, what), no(Why::Timeout));
}

#[test]
fn a_page_with_files_missing_is_no_answer() {
    let (pc, downloads) = on(&[]);
    let look = look(&downloads, ME, 1);
    let mut short = found();
    short["count"] = 4.into();
    pc.door().look = short;
    assert_eq!(ask(&downloads, json!({ "do": "look_result", "look": look })), no(Why::NoAnswer));
}

#[test]
fn a_look_is_only_for_the_connection_that_began_it() {
    let (_pc, downloads) = on(&[]);
    let look = look(&downloads, ME, 1);
    for (phone, connection) in [(YOU, 1), (ME, 2)] {
        for what in ["look_result", "look_stop"] {
            let what = json!({ "do": what, "look": look });
            assert_eq!(ask_as(&downloads, phone, connection, what), no(Why::NoSuchLook));
        }
        let what = json!({ "do": "download", "look": look, "folder": 0 });
        assert_eq!(ask_as(&downloads, phone, connection, what), no(Why::NoSuchLook));
    }
}

#[test]
fn a_magnet_that_never_finds_anybody_is_given_up_by_the_phone_or_by_itself() {
    let (pc, downloads) = on(&[]);
    let first = look(&downloads, ME, 1);
    let start = Instant::now();
    let waits = ask(&downloads, json!({ "do": "look_result", "look": first, "secs": 1 }));
    assert_eq!(waits, DownloadsAnswer::Looking);
    assert!(start.elapsed() >= ms(900));
    assert_eq!(ask(&downloads, json!({ "do": "look_stop", "look": first })), DownloadsAnswer::Ok);
    assert!(pc.door().looks.is_empty());
    let second = look(&downloads, ME, 1);
    pc.door().look = json!({ "state": "failed", "why": { "code": "nobody-found", "text": "x" } });
    let ends = ask(&downloads, json!({ "do": "look_result", "look": second, "secs": 20 }));
    assert_eq!(ends, DownloadsAnswer::LookFailed { why: Why::NobodyFound });
}

#[test]
fn a_phone_that_vanishes_leaves_no_look_and_no_half_torrent_behind() {
    let (pc, downloads) = on(&[]);
    let mine = look(&downloads, ME, 1);
    let yours = look(&downloads, YOU, 7);
    let gone = AtomicBool::new(false);
    std::thread::scope(|s| {
        let waits = s.spawn(|| {
            let what = json!({ "do": "look_result", "look": mine, "secs": 20 });
            downloads.act(ME, 1, serde_json::from_value(what).unwrap(), &|| gone.load(Ordering::SeqCst))
        });
        std::thread::sleep(ms(50));
        gone.store(true, Ordering::SeqCst);
        waits.join().unwrap();
    });
    downloads.ended(ME, 1);
    wait_until(|| pc.door().looks.keys().eq([&yours]));
}

fn piece(size: u32, from: u32, bytes: &[u8]) -> serde_json::Value {
    let DownloadsAsk::LookTorrent { data, .. } = tether_link::downloads::torrent_part(bytes, 0).unwrap() else {
        panic!()
    };
    json!({ "do": "look_torrent", "size": size, "from": from, "data": data })
}

#[test]
fn a_torrent_in_pieces_arrives_whole() {
    let (pc, downloads) = on(&[]);
    let torrent: Vec<u8> = std::iter::once(b'd').chain((0..100_000u32).map(|n| (n % 251) as u8)).collect();
    let mut from = 0;
    let look = loop {
        let part = tether_link::downloads::torrent_part(&torrent, from).unwrap();
        match downloads.act(ME, 1, part, STAY) {
            DownloadsAnswer::More { from: next } => from = next as usize,
            DownloadsAnswer::Look { look } => break look,
            other => panic!("{other:?}"),
        }
    };
    use base64::Engine;
    let whole = base64::engine::general_purpose::STANDARD.encode(&torrent);
    assert!(pc.door().looks[&look]["torrent"] == whole.as_str(), "it is not the same");
}

#[test]
fn pieces_that_do_not_fit_and_too_large_torrents_are_refused() {
    let (pc, downloads) = on(&[]);
    let give = |phone, what| ask_as(&downloads, phone, 1, what);
    let more = |from| DownloadsAnswer::More { from };
    let large: DownloadsAsk = serde_json::from_value(piece(5_000_000, 0, b"d1")).unwrap();
    assert_eq!(large.check(), Err(Why::TooLarge));
    // Not begun, out of order, longer than was said.
    assert_eq!(give(ME, piece(9, 3, b"abc")), no(Why::BadRequest));
    assert_eq!(give(ME, piece(9, 0, b"d12")), more(3));
    assert_eq!(give(ME, piece(9, 6, b"abc")), no(Why::BadRequest));
    assert_eq!(give(ME, piece(9, 3, b"abc")), no(Why::BadRequest), "nothing is left of it");
    assert_eq!(give(ME, piece(4, 0, b"d12345")), no(Why::BadRequest));
    // Two phones at once do not mix, and a second one of the same phone takes the first's place.
    assert_eq!(give(ME, piece(9, 0, b"d12")), more(3));
    assert_eq!(give(YOU, piece(4, 0, b"dx")), more(2));
    assert_eq!(give(ME, piece(6, 0, b"d98")), more(3));
    assert!(matches!(give(ME, piece(6, 3, b"765")), DownloadsAnswer::Look { .. }));
    assert!(matches!(give(YOU, piece(4, 2, b"yz")), DownloadsAnswer::Look { .. }));
    let sent: Vec<_> = pc.door().looks.values().map(|q| q["torrent"].as_str().unwrap().to_string()).collect();
    assert_eq!(sent, ["ZDk4NzY1", "ZHh5eg=="]);
}

#[test]
fn half_a_torrent_is_dropped_after_silence_and_then_nothing_runs() {
    let (_pc, downloads) = on(&[]);
    assert_eq!(ask(&downloads, piece(9, 0, b"d12")), DownloadsAnswer::More { from: 3 });
    assert!(downloads.holds().0, "somebody has to drop it");
    wait_until(|| !downloads.holds().0);
    assert_eq!(ask(&downloads, piece(9, 3, b"abc")), no(Why::BadRequest));
}

// The switch, and starting it.

#[test]
fn off_there_is_nothing_and_nothing_is_asked() {
    let pc = Pretend::default();
    let downloads = Downloads::new(Arc::new(pc.clone()), times(), || {});
    assert!(!downloads.on() && downloads.done(0).is_none());
    assert_eq!(downloads.wait(0, LONG, STAY).unwrap().is, DownloadsAre::Off);
    assert_eq!(downloads.card(0, LONG, STAY).unwrap().is, DownloadsAre::Off);
    for what in [json!({ "do": "start" }), json!({ "do": "pause", "id": "a" }), json!({ "do": "finished", "page": 1 })]
    {
        assert_eq!(ask(&downloads, what), no(Why::Off));
    }
    // On without a program that was confirmed is no more than off.
    downloads.set(true, None);
    assert!(!downloads.on());
    assert!(pc.door().opened == 0);
    assert!(pc.door().started.is_empty());
}

#[test]
fn turned_off_in_the_middle_everybody_hears_at_once_and_looks_are_stopped() {
    let (pc, downloads) = on(&[("a", "paused")]);
    let now = list(&downloads);
    look(&downloads, ME, 1);
    std::thread::scope(|s| {
        let page = s.spawn(|| downloads.wait(now.rev, Duration::from_secs(20), STAY));
        let looks = s.spawn(|| ask(&downloads, json!({ "do": "look_result", "look": "look1", "secs": 20 })));
        std::thread::sleep(ms(50));
        let start = Instant::now();
        downloads.set(false, exe());
        assert_eq!(page.join().unwrap().unwrap().is, DownloadsAre::Off);
        assert_eq!(looks.join().unwrap(), no(Why::Off));
        assert!(start.elapsed() < ms(500), "{:?}", start.elapsed());
    });
    wait_until(|| pc.door().looks.is_empty());
    wait_until(|| pc.door().lines.0 == 0);
}

#[test]
fn turned_off_while_it_does_not_answer_that_holds_nobody() {
    let (pc, downloads) = on(&[("a", "paused")]);
    list(&downloads);
    pc.door().mood = Mood::Dead;
    std::thread::scope(|s| {
        s.spawn(|| ask(&downloads, json!({ "do": "after", "action": "sleep" })));
        std::thread::sleep(ms(50));
        let start = Instant::now();
        downloads.set(false, exe());
        assert!(!downloads.on() && downloads.done(0).is_none());
        assert!(start.elapsed() < ms(100), "{:?}", start.elapsed());
    });
}

#[test]
fn turned_off_while_a_place_is_waited_for_nothing_is_done_any_more() {
    let (pc, downloads) = on(&[]);
    pc.door().busy = 3;
    std::thread::scope(|s| {
        let after = s.spawn(|| ask(&downloads, json!({ "do": "after", "action": "shut_down" })));
        wait_until(|| pc.door().busy < 3);
        downloads.set(false, None);
        assert_eq!(after.join().unwrap(), no(Why::Off));
    });
    assert_eq!(pc.count("after"), 0);
}

#[test]
fn starting_starts_exactly_the_confirmed_program_once() {
    let (pc, downloads) = on(&[("a", "paused")]);
    (pc.door().open, pc.door().runs) = (false, false);
    assert_eq!(list(&downloads).is, DownloadsAre::NotRunning);
    for _ in 0..3 {
        assert_eq!(ask(&downloads, json!({ "do": "start" })), DownloadsAnswer::Ok);
    }
    assert_eq!(pc.door().started, [PathBuf::from(EXE)]);
    assert!(pc.door().opened >= 2, "its pipe was tried first");
    let now = list(&downloads);
    assert!(now.is == DownloadsAre::NotRunning && now.starting);
    // It is up a moment before its pipe.
    pc.door().runs = true;
    assert!(downloads.wait(now.rev, ms(100), STAY).is_none_or(|n| n.is == DownloadsAre::NotRunning && n.starting));
    (pc.door().open, pc.door().runs) = (true, true);
    assert_eq!(downloads.wait(now.rev, LONG, STAY).unwrap().is, DownloadsAre::List);
}

#[test]
fn a_start_that_leads_nowhere_ends_and_can_be_tried_again() {
    let (pc, downloads) = on(&[]);
    (pc.door().open, pc.door().runs) = (false, false);
    assert_eq!(ask(&downloads, json!({ "do": "start" })), DownloadsAnswer::Ok);
    let mut now = list(&downloads);
    while now.starting {
        now = downloads.wait(now.rev, LONG, STAY).unwrap();
    }
    assert_eq!(now.is, DownloadsAre::NotRunning);
    assert_eq!(ask(&downloads, json!({ "do": "start" })), DownloadsAnswer::Ok);
    assert_eq!(pc.door().started.len(), 2);
}

#[test]
fn it_is_not_started_when_it_runs_or_is_gone_or_may_not_be() {
    let (pc, downloads) = on(&[]);
    let start = || ask(&downloads, json!({ "do": "start" }));
    assert_eq!(start(), DownloadsAnswer::Ok, "it is there");
    // It runs, with its pipe closed: once more would only show its window.
    pc.door().open = false;
    assert_eq!(start(), no(Why::DoorClosed));
    pc.door().runs = false;
    pc.door().on_disk.clear();
    assert_eq!(start(), no(Why::NoGopeed));
    pc.door().open = true;
    pc.door().program = r"C:\Temp\gopeed.exe".into();
    assert_eq!(start(), no(Why::NoGopeed));
    assert_eq!(pc.door().started.len(), 0);
    (pc.door().open, pc.door().start) = (false, Err(Why::NotAllowed));
    pc.door().on_disk.push(EXE.into());
    assert_eq!(start(), no(Why::NotAllowed));
}

#[test]
fn what_the_window_shows_of_the_program() {
    let pc = Pretend::default();
    let downloads = Downloads::new(Arc::new(pc.clone()), times(), || {});
    let view =
        |program: &str, running, open, another| GopeedView { program: Some(program.into()), running, open, another };
    let other = r"C:\Temp\gopeed.exe";
    // Nothing is confirmed yet.
    assert_eq!(downloads.look(), view(EXE, true, true, false));
    (pc.door().open, pc.door().runs) = (false, false);
    assert_eq!(downloads.look(), view(EXE, false, false, false));
    pc.door().installed = None;
    assert_eq!(downloads.look(), GopeedView::default());
    // Confirmed: Windows need not know where it is.
    downloads.set(true, exe());
    assert_eq!(downloads.look(), view(EXE, false, false, false));
    pc.door().runs = true;
    assert_eq!(downloads.look(), view(EXE, true, false, false));
    pc.door().open = true;
    pc.door().program = other.into();
    assert_eq!(downloads.look(), view(other, true, true, true));
    // It has moved.
    pc.door().open = false;
    pc.door().on_disk = vec![other.into()];
    pc.door().installed = Some(other.into());
    assert_eq!(downloads.look(), view(other, true, false, true));
    assert_eq!(pc.door().asked.len(), 0, "it is told nothing");
}

#[test]
fn only_what_was_shown_can_be_confirmed() {
    let pc = Pretend::default();
    let downloads = Downloads::new(Arc::new(pc.clone()), times(), || {});
    let other = r"C:\Temp\gopeed.exe";
    assert!(!downloads.turn_on(other) && !downloads.on());
    assert!(downloads.turn_on(EXE) && downloads.on());
    // Another one came in its place while the page was open.
    pc.door().program = other.into();
    assert!(!downloads.turn_on(EXE));
    assert_eq!(downloads.wait(0, LONG, STAY).unwrap().is, DownloadsAre::NoGopeed);
    assert!(downloads.turn_on(other));
    assert_eq!(list(&downloads).is, DownloadsAre::List);
}

// Together with the rest of Tether.

fn rig(pc: &Pretend) -> Rig {
    let machine = FakeMachine::default();
    machine.pc().gopeed = Some(Arc::new(pc.clone()));
    rig_built(machine, |o| o.downloads = times())
}

#[test]
fn a_pc_without_downloads_says_so() {
    let mut rig = common::rig();
    assert_eq!(rig.session.state().unwrap().downloads, None);
    assert!(rig.session.downloads_wait(0, 0).is_err() && rig.session.downloads_card(0, 0).is_err());
    let news = rig.session.wait_all(0, 0, None, Some(0), None).unwrap();
    assert_eq!(news.downloads, None);
}

#[test]
fn a_phone_sees_steers_and_hears_over_the_link() {
    let pc = Pretend::default();
    pc.put(row("a", "a.zip", "downloading"));
    let mut rig = rig(&pc);
    assert_eq!(rig.session.state().unwrap().downloads, Some(false));
    assert_eq!(rig.session.wait_all(0, 0, None, Some(0), None).unwrap().downloads, None);
    rig.controller.downloads().unwrap().set(true, exe());
    assert_eq!(rig.session.state().unwrap().downloads, Some(true));
    assert_eq!(pc.door().opened, 0, "the state never asks it");

    let now = rig.session.downloads_wait(5, 0).unwrap().unwrap();
    assert_eq!(names(&now), ["a.zip"]);
    assert_eq!(rig.session.downloads_card(5, 0).unwrap().unwrap().downloading, 1);
    let mark = rig.session.wait_all(5, 0, None, Some(0), None).unwrap().downloads.unwrap();
    assert_eq!(mark.count, 0);
    // The wait that is open anyway ends by itself as soon as it is known.
    let mut waits = rig.connect();
    let news = std::thread::spawn(move || (waits.wait_all(20, 0, None, Some(mark.mark), None), Instant::now()));
    std::thread::sleep(ms(50));
    let finished = Instant::now();
    pc.set("a", "state", "finished".into());
    let (news, at) = news.join().unwrap();
    assert_eq!(news.unwrap().downloads.unwrap().count, 1);
    assert!(at - finished < ms(1000), "{:?}", at - finished);

    let mut other = rig.connect();
    let look = json!({ "do": "look", "link": "https://example.org/a.zip" });
    let answer = other.downloads(serde_json::from_value(look).unwrap()).unwrap();
    assert!(matches!(answer, DownloadsAnswer::Look { .. }));
    drop(other);
    wait_until(|| pc.door().looks.is_empty());
}

#[test]
fn switched_off_the_wait_for_news_is_held_and_switching_on_ends_it() {
    let pc = Pretend::default();
    let mut rig = rig(&pc);
    *rig.app.paused.lock().unwrap() = Some(true);
    for paused in [None, Some(true)] {
        let start = Instant::now();
        let news = rig.session.wait_all(1, 0, paused, Some(7), None).unwrap();
        assert!(news.downloads.is_none() && start.elapsed() >= ms(950), "{:?}", start.elapsed());
    }
    assert_eq!(pc.door().opened, 0);
    let mut waits = rig.connect();
    let news = std::thread::spawn(move || waits.wait_all(20, 0, None, Some(7), None).unwrap());
    std::thread::sleep(ms(50));
    let start = Instant::now();
    rig.controller.downloads().unwrap().set(true, exe());
    assert_eq!(news.join().unwrap().downloads.unwrap().count, 0);
    assert!(start.elapsed() < ms(1000));
}

#[test]
fn nothing_goes_on_for_a_phone_whose_connection_is_cut() {
    let pc = Pretend::default();
    pc.put(row("a", "a.zip", "paused"));
    let rig = rig(&pc);
    let downloads = rig.controller.downloads().unwrap();
    downloads.set(true, exe());
    *rig.app.paused.lock().unwrap() = Some(false);
    for wait in ["list", "card", "news", "news and pause"] {
        let mut phone = rig.connect();
        let closer = phone.closer().unwrap();
        let waits = std::thread::spawn(move || {
            // What there is, and then a long wait for more.
            match wait {
                "list" => {
                    let seen = phone.downloads_wait(5, 0).unwrap().unwrap().rev;
                    phone.downloads_wait(30, seen).map(|now| now.is_none())
                }
                "card" => {
                    let seen = phone.downloads_card(5, 0).unwrap().unwrap().rev;
                    phone.downloads_card(30, seen).map(|now| now.is_none())
                }
                _ => {
                    let paused = (wait == "news and pause").then_some(false);
                    let mark = phone.wait_all(5, 0, paused, Some(0), None).unwrap().downloads.unwrap().mark;
                    phone.wait_all(30, 0, paused, Some(mark), None).map(|news| news.downloads.unwrap().count == 0)
                }
            }
        });
        std::thread::sleep(ms(200));
        assert!(downloads.holds().0 && !waits.is_finished(), "{wait}: it waits");
        let cut = Instant::now();
        closer.close();
        // An error, or on Windows the PC's last word, and that is no news.
        assert!(waits.join().unwrap().unwrap_or(true) && cut.elapsed() < ms(1000), "{wait}: {:?}", cut.elapsed());
        let start = Instant::now();
        while downloads.holds().0 {
            assert!(start.elapsed() < ms(3000), "{wait}: still asked for, and nobody waits");
            std::thread::sleep(ms(5));
        }
    }
}

#[test]
fn while_it_does_not_answer_everything_else_does_at_once() {
    let pc = Pretend::default();
    pc.put(row("a", "a.zip", "downloading"));
    let mut rig = rig(&pc);
    // As slow as for real.
    rig.controller.downloads().unwrap().set(true, exe());
    rig.session.downloads_wait(5, 0).unwrap().unwrap();
    pc.door().mood = Mood::Dead;
    let stop = AtomicBool::new(false);
    let slowest = AtomicU32::new(0);
    std::thread::scope(|s| {
        for n in 0..4 {
            let mut phone = rig.connect();
            let stop = &stop;
            s.spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    let ask = json!({ "do": "after", "action": "sleep" });
                    let _ = match n {
                        0 => phone.downloads_wait(1, 0).map(|_| ()),
                        _ => phone.downloads(serde_json::from_value(ask).unwrap()).map(|_| ()),
                    };
                }
            });
        }
        let until = Instant::now() + ms(600);
        while Instant::now() < until {
            let start = Instant::now();
            rig.session.state().unwrap();
            rig.session.run(Command::SetVolume { percent: 30 }).unwrap();
            slowest.fetch_max(start.elapsed().as_millis() as u32, Ordering::SeqCst);
        }
        stop.store(true, Ordering::SeqCst);
    });
    let slowest = slowest.load(Ordering::SeqCst);
    assert!(slowest < 100, "{slowest} ms");
    let lines = pc.door().lines.1;
    assert!(lines <= 3, "{lines} connections at once");
}

#[test]
fn a_call_still_comes_through_the_wait_with_news() {
    let pc = Pretend::default();
    let rig = rig(&pc);
    rig.controller.downloads().unwrap().set(true, exe());
    let mut waits = rig.connect();
    let mark = waits.wait_all(5, 0, None, Some(0), None).unwrap().downloads.unwrap().mark;
    let news = std::thread::spawn(move || waits.wait_all(20, 0, None, Some(mark), None).unwrap());
    std::thread::sleep(ms(50));
    let (controller, me) = (rig.controller.clone(), rig.phone.fingerprint());
    std::thread::spawn(move || controller.ring(me));
    assert!(news.join().unwrap().ring.is_some());
}
