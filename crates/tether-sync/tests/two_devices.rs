//! A phone and a tablet on one PC. `old_rules.rs` runs this once more as apps before 0.19 speak.

mod common;

use std::path::PathBuf;

use common::*;
use tether_link::Fingerprint;
use tether_sync::{Progress, Sending, TransferState};

struct Two {
    rig: Rig,
    /// Whichever of the two is not in `rig.phone` now.
    tablet: Phone,
}

fn two() -> Two {
    let rig = rig();
    let tablet = Phone {
        store: open(rig.dir.path().join("tablet"), tether_clip::Device::Phone),
        replica: tether_sync::Replica::open(&rig.dir.path().join("tablet-sync.json")),
        skew: Default::default(),
    };
    Two { rig, tablet }
}

impl Two {
    fn phone<R>(&mut self, work: impl FnOnce(&mut Rig, &mut Direct) -> R) -> R {
        let mut link = self.rig.channel_of(PHONE);
        work(&mut self.rig, &mut link)
    }

    fn tablet<R>(&mut self, work: impl FnOnce(&mut Rig, &mut Direct) -> R) -> R {
        std::mem::swap(&mut self.rig.phone, &mut self.tablet);
        let mut link = self.rig.channel_of(TABLET);
        let out = work(&mut self.rig, &mut link);
        std::mem::swap(&mut self.rig.phone, &mut self.tablet);
        out
    }

    fn file_on_pc(&mut self) -> String {
        let path = write(&self.rig.dir.path().join("pc"), "name.pdf", &bytes(200_000, 7));
        self.rig.copy_pc(files(&[path]))
    }
}

#[test]
fn a_file_goes_only_to_the_device_it_was_sent_to() {
    let mut both = two();
    let id = both.file_on_pc();
    both.phone(|rig, link| wait(rig, link, true));
    both.tablet(|rig, link| wait(rig, link, true));
    let hub = both.rig.pc.hub.clone();
    assert!(hub.offer(TABLET, &id));
    // The phone wakes first and is told nothing.
    assert!(both.phone(|rig, link| wait(rig, link, true)).offered.is_empty());
    assert_eq!(both.tablet(|rig, link| wait(rig, link, true)).offered, vec![id.clone()]);
    // Nor can the phone stop it.
    let folder = both.rig.dir.path().join("phone-downloads");
    let clock = || START;
    both.phone(|rig, link| rig.phone.replica.refuse_offer(link, &id, &folder, &clock)).unwrap();
    assert_eq!(hub.sending(TABLET, &id).unwrap().state, Sending::Waiting);
    assert!(hub.sending(PHONE, &id).is_none());
}

#[test]
fn each_device_says_for_itself_whether_it_takes_files() {
    let mut both = two();
    let id = both.file_on_pc();
    let hub = both.rig.pc.hub.clone();
    // Not heard since the PC started: it gets the file when it is back.
    assert!(hub.offer(TABLET, &id));
    both.phone(|rig, link| wait(rig, link, true));
    // An app that does not know the field. The tray does not wait for it for ever.
    both.tablet(|rig, link| wait(rig, link, false));
    assert!(hub.sending(TABLET, &id).is_none());
    assert!(!hub.offer(TABLET, &id), "the last word was the tablet's, not the phone's");
    assert!(hub.offer(PHONE, &id));
}

#[test]
fn a_file_waits_for_a_device_that_is_away() {
    let mut both = two();
    let id = both.file_on_pc();
    let hub = both.rig.pc.hub.clone();
    assert!(hub.offer(TABLET, &id));
    assert!(both.phone(|rig, link| wait(rig, link, true)).offered.is_empty());
    assert_eq!(both.tablet(|rig, link| wait(rig, link, true)).offered, vec![id]);
}

#[test]
fn the_same_file_can_be_on_its_way_to_both() {
    let mut both = two();
    let id = both.file_on_pc();
    let hub = both.rig.pc.hub.clone();
    assert!(hub.offer(PHONE, &id) && hub.offer(TABLET, &id));
    hub.withdraw(PHONE, &id);
    assert_eq!(hub.sending(PHONE, &id).unwrap().state, Sending::Cancelled);
    assert_eq!(hub.sending(TABLET, &id).unwrap().state, Sending::Waiting);
}

fn state_of(rig: &Rig, id: &str) -> Option<TransferState> {
    rig.pc.hub.transfers().into_iter().find(|t| t.0 == id).map(|t| t.1.state)
}

impl Two {
    /// A file copied on the phone; the PC and the tablet know its name only.
    fn file_on_phone(&mut self) -> (String, PathBuf) {
        let path = write(&self.rig.dir.path().join("on-phone"), "name.pdf", &bytes(200_000, 5));
        let id = self.rig.copy_phone(files(std::slice::from_ref(&path)));
        self.phone(|rig, link| rig.sync_over(link)).unwrap();
        self.tablet(|rig, link| rig.sync_over(link)).unwrap();
        (id, path)
    }
    fn phone_sends_all(&mut self, id: &str) {
        // By the name that both devices know, whatever each calls it itself.
        let name = if OLD { id.to_owned() } else { self.rig.pc().name_of(id) };
        self.phone(|rig, link| while upload(rig, link, &name).unwrap() != Progress::Done {});
        assert!(!self.rig.pc().item(id).unwrap().away);
        assert!(self.rig.pc.hub.transfers().is_empty());
    }
}

#[test]
fn a_transfer_from_the_phone_is_not_stopped_by_the_tablet() {
    let mut both = two();
    let (id, _) = both.file_on_phone();
    assert_eq!(both.rig.pc().item(&id).unwrap().home, Some(PHONE.to_hex()));
    assert!(both.rig.pc.hub.want(&id, &[PHONE, TABLET]));
    assert_eq!(both.phone(|rig, link| wait(rig, link, true)).wanted, vec![id.clone()]);
    both.phone(|rig, link| (upload(rig, link, &id).unwrap(), upload(rig, link, &id).unwrap()));
    // What a released app does when it is asked for something it does not have: it says Cancel.
    assert_eq!(both.tablet(|rig, link| upload(rig, link, &id)).unwrap(), Progress::Gone);
    assert_eq!(state_of(&both.rig, &id), Some(TransferState::Moving));
    assert!(both.tablet(|rig, link| wait(rig, link, true)).wanted.is_empty());
    both.phone_sends_all(&id);
}

#[test]
fn an_item_from_before_the_update_is_asked_of_both() {
    let mut both = two();
    let (id, _) = both.file_on_phone();
    // Pushed under a key that is not paired any more: its home is not known.
    let new = Fingerprint([3; 32]);
    assert!(both.rig.pc.hub.want(&id, &[new, TABLET]));
    assert_eq!(both.tablet(|rig, link| wait(rig, link, true)).wanted, vec![id.clone()]);
    assert_eq!(both.tablet(|rig, link| upload(rig, link, &id)).unwrap(), Progress::Gone);
    // The phone is away now, and has not been asked: this goes on.
    assert_eq!(state_of(&both.rig, &id), Some(TransferState::Waiting));
    let mut link = both.rig.channel_of(new);
    assert_eq!(wait(&mut both.rig, &mut link, true).wanted, vec![id.clone()]);
    while upload(&mut both.rig, &mut link, &id).unwrap() != Progress::Done {}
    assert!(!both.rig.pc().item(&id).unwrap().away);
}

#[test]
fn a_wrong_home_is_put_right_by_asking_the_other() {
    let mut both = two();
    let path = write(&both.rig.dir.path().join("on-phone"), "name.pdf", &bytes(200_000, 5));
    let id = both.rig.copy_phone(files(std::slice::from_ref(&path)));
    // As after "start a new history": the tablet's empty copy came first.
    let mut as_tablet = both.rig.channel_of(TABLET);
    both.rig.sync_over(&mut as_tablet).unwrap();
    both.phone(|rig, link| rig.sync_over(link)).unwrap();
    assert!(both.rig.pc.hub.want(&id, &[PHONE, TABLET]));
    assert!(both.phone(|rig, link| wait(rig, link, true)).wanted.is_empty());
    assert_eq!(both.tablet(|rig, link| upload(rig, link, &id)).unwrap(), Progress::Gone);
    assert_eq!(both.phone(|rig, link| wait(rig, link, true)).wanted, vec![id.clone()]);
    both.phone_sends_all(&id);
}

#[test]
fn a_file_deleted_on_the_phone_fails_and_leaves_nothing() {
    for tablet_there in [true, false] {
        let mut both = two();
        let path = write(&both.rig.dir.path().join("on-phone"), "name.pdf", &bytes(200_000, 5));
        let id = both.rig.copy_phone(files(std::slice::from_ref(&path)));
        both.phone(|rig, link| rig.sync_over(link)).unwrap();
        if tablet_there {
            both.tablet(|rig, link| rig.sync_over(link)).unwrap();
        }
        both.rig.pc.hub.want(&id, &[PHONE, TABLET]);
        both.phone(|rig, link| (upload(rig, link, &id).unwrap(), upload(rig, link, &id).unwrap()));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(both.phone(|rig, link| upload(rig, link, &id)).unwrap(), Progress::Gone);
        if tablet_there {
            assert_eq!(state_of(&both.rig, &id), Some(TransferState::Waiting));
            assert_eq!(both.tablet(|rig, link| wait(rig, link, true)).wanted, vec![id.clone()]);
            both.tablet(|rig, link| upload(rig, link, &id)).unwrap();
        }
        assert_eq!(state_of(&both.rig, &id), Some(TransferState::Failed));
        assert!(leftovers(&both.rig.dir.path().join("pc-downloads")).is_empty());
    }
}

#[test]
fn a_removed_device_leaves_no_transfer_and_no_offer() {
    let mut both = two();
    let (id, _) = both.file_on_phone();
    let mine = both.file_on_pc();
    let hub = both.rig.pc.hub.clone();
    hub.want(&id, &[PHONE, TABLET]);
    assert!(hub.offer(PHONE, &mine) && hub.offer(TABLET, &mine));
    both.phone(|rig, link| (upload(rig, link, &id).unwrap(), upload(rig, link, &id).unwrap()));
    hub.forget(PHONE);
    assert_eq!(state_of(&both.rig, &id), Some(TransferState::Failed));
    assert!(leftovers(&both.rig.dir.path().join("pc-downloads")).is_empty());
    assert!(hub.sending(PHONE, &mine).is_none() && hub.sending(TABLET, &mine).is_some());
}

#[test]
fn nothing_is_asked_when_no_device_is_paired() {
    let mut both = two();
    let (id, _) = both.file_on_phone();
    assert!(!both.rig.pc.hub.want(&id, &[]));
    assert!(both.rig.pc.hub.transfers().is_empty());
}

#[test]
fn only_the_device_that_is_asked_can_send_the_content() {
    let mut both = two();
    let (file, _) = both.file_on_phone();
    let here = both.rig.copy_phone(image(11 * 1024 * 1024, 3));
    both.phone(|rig, link| rig.sync_over(link)).unwrap();
    let picture = both.rig.on_pc(&here);
    for (id, here) in [(file.clone(), file), (picture, here)] {
        assert!(both.rig.pc.hub.want(&id, &[PHONE, TABLET]));
        both.phone(|rig, link| upload(rig, link, &here)).unwrap();
        // The tablet has it as well, from an older time, and would send its own over it.
        let mut as_tablet = both.rig.channel_of(TABLET);
        assert_eq!(upload(&mut both.rig, &mut as_tablet, &here).unwrap(), Progress::Cancelled);
        both.phone_sends_all(&id);
    }
}
