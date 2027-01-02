//! Merging by stamps: whichever of two devices hears of the other first, and however often,
//! both end alike.

use tether_clip::{Arrived, Capture, Change, Content, Device, KeyProtector, Merged, PlaceKind, Policy, Store, Tab};

const T: u64 = 1_800_000_000_000;

struct Two {
    _tmp: tempfile::TempDir,
    pc: Store,
    phone: Store,
}

fn open(dir: &std::path::Path, device: Device) -> Store {
    let (mut store, _) = Store::open(dir, &KeyProtector::new(&[7; 32])).unwrap();
    store.set_device(device);
    let kind = if device == Device::Pc { PlaceKind::Pc } else { PlaceKind::Phone };
    store.set_here(if device == Device::Pc { "Desk" } else { "" }, kind);
    store
}

fn two() -> Two {
    let tmp = tempfile::tempdir().unwrap();
    let pc = open(&tmp.path().join("pc"), Device::Pc);
    let phone = open(&tmp.path().join("phone"), Device::Phone);
    Two { _tmp: tmp, pc, phone }
}

fn words(text: &str) -> Capture {
    Capture { content: Content::Text { text: text.into(), html: None, rtf: None }, private: false }
}

fn texts(store: &Store, tab: Tab) -> Vec<String> {
    store.list(tab, "", 0, 100).items.into_iter().map(|i| i.preview).collect()
}

fn id_of(store: &Store, text: &str) -> String {
    let all = [Tab::History, Tab::Saved].into_iter().flat_map(|t| store.list(t, "", 0, 100).items);
    all.into_iter().find(|i| i.preview == text).unwrap().id
}

fn all_news(store: &Store) -> Vec<Change> {
    store.news_after(0).into_iter().filter_map(|(_, id)| store.news(&id).unwrap()).map(|(_, c)| c).collect()
}

/// Everything `from` knows, to `to`. Returns how many items changed there.
fn pass(from: &Store, to: &mut Store) -> usize {
    let mut changed = 0;
    for change in all_news(from) {
        let content = from.by_name(&change.id).map(|id| from.content(&id).unwrap());
        let mut merged = to.merge(change.clone(), Arrived::Nothing, T + 1_000_000).unwrap();
        if merged == Merged::NeedContent {
            merged = to.merge(change, Arrived::Full(content.unwrap()), T + 1_000_000).unwrap();
        }
        changed += usize::from(matches!(merged, Merged::Changed { .. }));
    }
    changed
}

fn round(t: &mut Two) {
    t.phone.settle(&|at| at, false).unwrap();
    pass(&t.phone, &mut t.pc);
    pass(&t.pc, &mut t.phone);
    assert_eq!((pass(&t.phone, &mut t.pc), pass(&t.pc, &mut t.phone)), (0, 0), "then it is quiet");
}

#[test]
fn the_later_act_wins_even_if_its_clock_is_behind() {
    let mut t = two();
    t.pc.add(words("a"), T + 500_000).unwrap();
    round(&mut t);
    // The phone's clock went back a year, but it knew of the PC's copy.
    let id = id_of(&t.phone, "a");
    t.phone.remove(&id, Tab::History, T - 365 * 86_400_000).unwrap();
    round(&mut t);
    assert!(texts(&t.pc, Tab::History).is_empty() && texts(&t.phone, Tab::History).is_empty());
}

#[test]
fn a_wrong_year_does_not_win_for_ever() {
    let mut t = two();
    // Copied while the PC stood in 2090.
    t.pc.add(words("a"), 3_786_912_000_000).unwrap();
    t.pc.add(words("b"), T + 1).unwrap();
    round(&mut t);
    let id = id_of(&t.phone, "a");
    t.phone.remove(&id, Tab::History, T + 2).unwrap();
    round(&mut t);
    assert_eq!(texts(&t.pc, Tab::History), ["b"]);
    // And only what was touched then has such a stamp.
    let b = t.pc.news(&id_of(&t.pc, "b")).unwrap().unwrap().1;
    assert_eq!(b.history.unwrap().stamp.unwrap().count, T + 1);
}

#[test]
fn a_deletion_does_not_undo_what_was_saved_elsewhere() {
    let mut t = two();
    t.pc.add(words("a"), T).unwrap();
    round(&mut t);
    let id = id_of(&t.phone, "a");
    t.phone.pin(&id, T + 1).unwrap();
    let id = id_of(&t.pc, "a");
    t.pc.remove(&id, Tab::History, T + 2).unwrap();
    round(&mut t);
    for store in [&t.pc, &t.phone] {
        assert!(texts(store, Tab::History).is_empty());
        assert_eq!(texts(store, Tab::Saved), ["a"]);
    }
}

#[test]
fn copied_again_after_a_deletion_nobody_heard_of() {
    let mut t = two();
    t.pc.add_saved("title", "a", T).unwrap();
    round(&mut t);
    // Out of Saved on the phone, and copied: it is only in History now.
    let id = id_of(&t.phone, "a");
    t.phone.remove(&id, Tab::Saved, T + 8).unwrap();
    t.phone.add(words("a"), T + 9).unwrap();
    // The PC changed the title before that.
    t.pc.add_saved("other", "a", T + 5).unwrap();
    round(&mut t);
    for store in [&t.pc, &t.phone] {
        assert_eq!(texts(store, Tab::History), ["a"]);
        assert!(texts(store, Tab::Saved).is_empty());
    }
}

#[test]
fn nothing_kept_back_is_told() {
    let mut t = two();
    t.phone.set_sharing(false);
    t.phone.add(words("only here"), T).unwrap();
    t.phone.set_sharing(true);
    t.pc.add(words("both"), T + 1).unwrap();
    round(&mut t);
    assert_eq!(texts(&t.pc, Tab::History), ["both"]);
    // The PC deletes the same words: not this copy.
    t.pc.add(words("only here"), T + 2).unwrap();
    let id = id_of(&t.pc, "only here");
    t.pc.remove(&id, Tab::History, T + 3).unwrap();
    round(&mut t);
    assert_eq!(texts(&t.phone, Tab::History), ["both", "only here"]);
}

#[test]
fn cleaned_on_one_side_stays_on_the_other_and_does_not_return() {
    let mut t = two();
    t.pc.add(words("old"), T).unwrap();
    round(&mut t);
    let days = tether_clip::Limits { text_days: 7, photo_days: 7, video_days: 7, file_days: 7, max_bytes: 0 };
    t.phone.clean(&days, T + 8 * 86_400_000).unwrap();
    round(&mut t);
    assert_eq!(texts(&t.pc, Tab::History), ["old"]);
    assert!(texts(&t.phone, Tab::History).is_empty());
}

#[test]
fn where_it_was_copied_goes_with_the_copy() {
    let mut t = two();
    t.phone.add(words("a"), T).unwrap();
    t.pc.add(words("b"), T + 1).unwrap();
    t.phone.settle(&|at| at, false).unwrap();
    let mut change = all_news(&t.phone).pop().unwrap();
    // The phone does not know its name; the PC puts in what the person calls it.
    let from = change.from.as_mut().unwrap();
    assert_eq!((from.name.as_str(), from.kind), ("", PlaceKind::Phone));
    from.name = "Pocket".into();
    t.pc.merge(change, Arrived::Full(words("a").content), T + 2).unwrap();
    pass(&t.pc, &mut t.phone);
    let from = |store: &Store, text: &str| store.item(&id_of(store, text)).unwrap().from.map(|p| p.name);
    assert_eq!((from(&t.pc, "a").as_deref(), from(&t.pc, "b")), (Some("Pocket"), None));
    assert_eq!((from(&t.phone, "a"), from(&t.phone, "b").as_deref()), (None, Some("Desk")));
}

#[test]
fn a_private_item_stays_private_everywhere() {
    let mut t = two();
    t.pc.add(words("secret"), T).unwrap();
    round(&mut t);
    t.phone.add(Capture { private: true, ..words("secret") }, T + 1).unwrap();
    // Copied again on the PC later, as something ordinary.
    t.pc.add(words("secret"), T + 2).unwrap();
    round(&mut t);
    assert!(t.pc.item(&id_of(&t.pc, "secret")).unwrap().private);
    assert!(t.phone.item(&id_of(&t.phone, "secret")).unwrap().private);
}

/// Four things in History, one of them not sent, nor the deletion of a fifth.
fn from_before_the_update() -> (tempfile::TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let old = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/history-0.14");
    let dir = tmp.path().join("phone");
    std::fs::create_dir_all(dir.join("blobs")).unwrap();
    for name in ["key.bin", "log.bin"] {
        std::fs::copy(old.join(name), dir.join(name)).unwrap();
    }
    for blob in std::fs::read_dir(old.join("blobs")).unwrap().map(Result::unwrap) {
        std::fs::copy(blob.path(), dir.join("blobs").join(blob.file_name())).unwrap();
    }
    let store = open(&dir, Device::Phone);
    (tmp, store)
}

#[test]
fn what_is_from_before_the_update_gets_a_stamp_only_where_it_is_needed() {
    // A PC it was in step with has all but the two acts that were not sent.
    let (_tmp, mut store) = from_before_the_update();
    store.settle(&|at| at, false).unwrap();
    let told = all_news(&store);
    assert_eq!(told.iter().filter(|c| c.is_deletion()).count(), 1);
    assert_eq!(told.len(), 2);
    let me = store.device_id();
    assert!(told.iter().all(|c| c.history.unwrap().stamp.unwrap().device == me));

    // Another PC has none of it. What was sent before is told as what it is: old.
    let (_tmp, mut store) = from_before_the_update();
    store.settle(&|at| at, true).unwrap();
    let told = all_news(&store);
    let old = told.iter().filter(|c| c.history.unwrap().stamp.unwrap().device == 0).count();
    assert_eq!((told.iter().filter(|c| !c.is_deletion()).count(), old), (4, 4));
}

#[test]
fn a_deletion_of_something_unknown_is_kept_and_passed_on() {
    let mut t = two();
    t.pc.add(words("a"), T).unwrap();
    let copy = all_news(&t.pc);
    let id = id_of(&t.pc, "a");
    t.pc.remove(&id, Tab::History, T + 1).unwrap();
    pass(&t.pc, &mut t.phone);
    assert!(all_news(&t.phone).iter().any(Change::is_deletion), "the next PC hears of it");
    // The copy itself comes later, from a device that was away.
    for change in copy {
        assert_eq!(t.phone.merge(change, Arrived::Nothing, T + 2).unwrap(), Merged::Same);
    }
}

#[test]
fn saved_again_on_an_old_phone_it_is_still_copied_where_it_was() {
    let mut t = two();
    // Copied and deleted on the PC, then saved on the phone, which has the text by itself.
    t.pc.add(words("a"), T).unwrap();
    let id = id_of(&t.pc, "a");
    t.pc.remove(&id, Tab::History, T + 1).unwrap();
    t.phone.add_saved("title", "a", T + 2).unwrap();
    let id = id_of(&t.phone, "a");
    let (_, change) = t.phone.change(&id).unwrap().unwrap();
    let content = t.phone.content(&id).unwrap();
    t.pc.apply(change, Arrived::Full(content), Policy::Newer, T + 3).unwrap();
    let saved = t.pc.list(Tab::Saved, "", 0, 1).items.remove(0);
    assert!(!saved.from_phone, "as every device that goes by stamps says");
}
