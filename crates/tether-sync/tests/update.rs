//! One side is updated before the other: what the first round by the new rules does.

mod common;

use common::*;
use tether_clip::Tab;

#[test]
fn the_first_round_by_stamps_compares_all_and_sends_no_content_again() {
    let mut rig = rig();
    for n in 0..20 {
        rig.copy_pc(text(&format!("from the pc {n}")));
        rig.copy_phone(text(&format!("from the phone {n}")));
    }
    let long = "long ".repeat(4_000);
    rig.copy_phone(text(&long));
    rig.copy_phone(image(300_000, 1));
    let mut old = Direct { old: true, ..rig.channel() };
    rig.sync_over(&mut old).unwrap();
    let before = picture_of(&rig.pc());

    let mut link = rig.channel();
    rig.pc.effects.lock().unwrap().clear();
    assert_eq!(rig.sync_over(&mut link).unwrap().newest, None, "nothing takes the clipboard");
    assert!(rig.pc.effects.lock().unwrap().iter().all(|e| e.newest.is_none()));
    assert_eq!(link.calls, 3, "hello, what the phone made, what the PC has: no content");
    assert_eq!(picture_of(&rig.pc()), before);
    rig.assert_same();
}

#[test]
fn what_was_done_before_the_update_and_not_sent_is_not_lost() {
    let mut rig = rig();
    let going = rig.copy_phone(text("going"));
    let mut old = Direct { old: true, ..rig.channel() };
    rig.sync_over(&mut old).unwrap();
    let there = rig.on_phone(&rig.on_pc(&going));
    let now = rig.phone_now() + 1;
    rig.phone.store.remove(&there, Tab::History, now).unwrap();
    rig.copy_phone(text("made offline"));
    rig.sync();
    assert_eq!(previews(&rig.pc(), Tab::History), ["made offline"]);
    rig.assert_same();
}

#[test]
fn an_older_partner_in_between_loses_and_doubles_nothing() {
    let mut rig = rig();
    rig.copy_pc(text("one"));
    rig.sync();
    rig.copy_phone(text("two"));
    let mut old = Direct { old: true, ..rig.channel() };
    rig.sync_over(&mut old).unwrap();
    rig.sync_over(&mut old).unwrap();
    rig.copy_pc(text("three"));
    rig.sync();
    rig.sync();
    assert_eq!(previews(&rig.phone.store, Tab::History), ["three", "two", "one"]);
    rig.assert_same();
}

/// The history that 0.14 left on a phone (see `old_history.rs` in tether-clip): four things
/// in History, one of them not sent yet, nor the deletion of a fifth.
fn with_the_history_of_0_14() -> Rig {
    let mut rig = rig();
    let old = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tether-clip/tests/history-0.14");
    let dir = rig.dir.path().join("phone-0.14");
    copy_folder(&old, &dir);
    rig.phone.store = open(dir, tether_clip::Device::Phone);
    // The clock of the phone when that was made; the PC's own is of no matter.
    rig.phone.skew.store(1_790_000_010_000 - START as i64, std::sync::atomic::Ordering::SeqCst);
    rig
}

#[test]
fn a_history_of_0_14_meets_the_pc_it_was_in_step_with() {
    let mut rig = with_the_history_of_0_14();
    let now = rig.time.now();
    rig.pc().add(text("copied and sent"), now - 10_000).unwrap();
    // Removed on the PC since, which the phone has not heard.
    let id = rig.pc().add(text("copied and saved"), now - 9_000).unwrap().id;
    rig.pc().remove(&id, Tab::History, now - 1_000).unwrap();
    let state = format!(r#"{{"epoch":"{}","cursor":0}}"#, rig.pc().epoch());
    std::fs::write(rig.dir.path().join("phone-sync.json"), state).unwrap();
    rig.phone.replica = tether_sync::Replica::open(&rig.dir.path().join("phone-sync.json"));
    rig.sync();
    let there = previews(&rig.pc(), Tab::History);
    assert!(there.contains(&"copied, not sent".to_owned()), "what was not sent goes now");
    assert!(!there.contains(&"copied and sent".to_owned()), "so does the deletion");
    assert!(!previews(&rig.phone.store, Tab::History).contains(&"copied and saved".to_owned()));
}

#[test]
fn a_history_of_0_14_meets_a_pc_that_has_nothing() {
    let mut rig = with_the_history_of_0_14();
    rig.sync();
    assert_eq!((rig.pc().len(), rig.phone.store.len()), (4, 4));
    rig.assert_same();
}

/// The history that 0.21 left on a PC (see `old_history_021.rs` in tether-clip), on the day it
/// was made.
fn with_a_pc_of_0_21() -> Rig {
    let rig = rig();
    let old = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tether-clip/tests/history-0.21");
    copy_folder(&old, &rig.dir.path().join("pc-0.21"));
    *rig.pc() = open(rig.dir.path().join("pc-0.21"), tether_clip::Device::Pc);
    rig.phone.skew.store(THAT_DAY, std::sync::atomic::Ordering::SeqCst);
    rig
}

const THAT_DAY: i64 = 1_790_000_020_000 - START as i64;

/// What the phone is to have: all but what was copied with sync off.
fn shared(rig: &Rig) -> Vec<String> {
    picture_of(&rig.pc()).into_iter().filter(|line| !line.ends_with("only here")).collect()
}

#[test]
fn a_pc_of_0_21_goes_on_with_phones_of_both_kinds() {
    for first_old in [true, false] {
        let mut rig = with_a_pc_of_0_21();
        let before = picture_of(&rig.pc());
        // The phone is older, or as new as the PC now is.
        let mut link = Direct { old: first_old, skew: THAT_DAY, ..rig.channel() };
        rig.sync_over(&mut link).unwrap();
        assert_eq!(picture_of(&rig.phone.store), shared(&rig), "old phone: {first_old}");
        assert_eq!(picture_of(&rig.pc()), before);
        // The older one is updated too: all is compared, nothing goes again or comes double.
        let mut link = Direct { old: false, skew: THAT_DAY, ..rig.channel() };
        rig.sync_over(&mut link).unwrap();
        rig.sync_over(&mut link).unwrap();
        assert_eq!(picture_of(&rig.phone.store), shared(&rig));
        assert_eq!(picture_of(&rig.pc()), before);
        assert!(link.calls <= 6, "no content: {}", link.calls);
        // Something from before the update is deleted after it.
        let id = rig.phone.store.list(Tab::History, "copied again", 0, 1).items[0].id.clone();
        let now = rig.phone_now();
        rig.phone.store.remove(&id, Tab::History, now).unwrap();
        rig.sync_over(&mut link).unwrap();
        assert!(!previews(&rig.pc(), Tab::History).contains(&"copied again".to_owned()));
        assert_eq!(picture_of(&rig.phone.store), shared(&rig));
    }
}

/// The PC alone: what the phone did meanwhile comes back at once. Nothing is lost or doubled.
#[test]
fn a_pc_that_goes_back_alone_hears_of_the_later_acts_again() {
    let mut rig = with_a_pc_of_0_21();
    let mut link = Direct { old: false, skew: THAT_DAY, ..rig.channel() };
    rig.sync_over(&mut link).unwrap();
    let id = rig.phone.store.list(Tab::History, "from the phone", 0, 1).items[0].id.clone();
    let now = rig.phone_now();
    rig.phone.store.remove(&id, Tab::History, now).unwrap();
    rig.phone.store.add(text("after the update"), now + 1).unwrap();
    rig.sync_over(&mut link).unwrap();
    let after = picture_of(&rig.pc());

    let dir = rig.dir.path().join("pc-0.21");
    *rig.pc() = open(rig.dir.path().join("in between"), tether_clip::Device::Pc);
    tether_clip::Store::go_back(&dir).unwrap();
    *rig.pc() = open(dir, tether_clip::Device::Pc);
    assert!(previews(&rig.pc(), Tab::History).contains(&"from the phone".to_owned()));
    rig.sync_over(&mut link).unwrap();
    assert_eq!(picture_of(&rig.pc()), after);
    assert_eq!(picture_of(&rig.phone.store), shared(&rig));
}

/// The phone is updated first, and its history put back while the PC still goes by time.
#[test]
fn a_phone_that_goes_back_beside_an_older_pc_is_in_step_again() {
    let mut rig = rig();
    let mut link = Direct { old: true, ..rig.channel() };
    let id = rig.copy_pc(text("before"));
    rig.sync_over(&mut link).unwrap();
    let dir = rig.dir.path().join("phone");
    let reopen = |rig: &mut Rig| {
        rig.phone.store = open(rig.dir.path().join("in between"), tether_clip::Device::Phone);
        rig.phone.store = open(rig.dir.path().join("phone"), tether_clip::Device::Phone);
    };
    // As the update finds it.
    std::fs::remove_file(dir.join("stamps")).unwrap();
    reopen(&mut rig);
    assert!(rig.phone.store.copied().is_some());
    rig.time.pass(1000);
    let now = rig.time.now();
    rig.pc().remove(&id, Tab::History, now).unwrap();
    rig.copy_pc(text("since"));
    rig.sync_over(&mut link).unwrap();
    assert_eq!(previews(&rig.phone.store, Tab::History), ["since"]);

    tether_clip::Store::go_back(&dir).unwrap();
    reopen(&mut rig);
    assert_eq!(previews(&rig.phone.store, Tab::History), ["before"]);
    rig.sync_over(&mut link).unwrap();
    assert_eq!(previews(&rig.phone.store, Tab::History), ["since"]);
    rig.assert_same();
}
