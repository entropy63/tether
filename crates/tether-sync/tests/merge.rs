//! What ends up on both sides after changes on either.

mod common;

use std::sync::atomic::Ordering;

use common::*;
use tether_clip::{Capture, Content, Tab};

#[test]
fn copies_cross_in_both_directions_and_keep_their_source() {
    let mut rig = rig();
    let a = rig.copy_pc(text("from the pc"));
    let b = rig.copy_phone(text("from the phone"));
    let out = rig.sync();
    let echo = usize::from(OLD);
    assert_eq!(out.changed, 1 + echo, "the pc's item; old rules also have the echo of the phone's own");
    rig.assert_same();
    let (a, b) = (rig.on_phone(&a), rig.on_pc(&b));
    assert!(rig.pc().item(&b).unwrap().from_phone);
    assert!(!rig.phone.store.item(&a).unwrap().from_phone);
    assert_eq!(previews(&rig.pc(), Tab::History), ["from the phone", "from the pc"]);
    assert_eq!(previews(&rig.phone.store, Tab::History), ["from the phone", "from the pc"]);
    // Nothing more to send or receive.
    assert_eq!(rig.sync().changed, 0);
    assert!(rig.phone.store.unsent().is_empty());
}

#[test]
fn the_newest_copy_is_reported_so_it_can_become_the_clipboard() {
    let mut rig = rig();
    rig.copy_pc(text("one"));
    assert!(rig.sync().newest.is_some(), "the pc copy is new on the phone");
    let id = rig.copy_phone(text("two"));
    rig.pc.effects.lock().unwrap().clear();
    assert_eq!(rig.sync().newest, None, "the phone's own copy is not handed back to it");
    let newest: Vec<String> = rig.pc.effects.lock().unwrap().iter().filter_map(|e| e.newest.clone()).collect();
    assert_eq!(newest, [rig.on_pc(&id)]);
    // An older copy that arrives late does not take the clipboard.
    rig.copy_phone(text("made before"));
    rig.copy_pc(text("made after"));
    rig.pc.effects.lock().unwrap().clear();
    rig.sync();
    assert!(rig.pc.effects.lock().unwrap().iter().all(|e| e.newest.is_none()));
}

#[test]
fn the_same_text_copied_on_both_sides_is_one_item() {
    let mut rig = rig();
    let on_pc = rig.copy_pc(text("same words"));
    let on_phone = rig.copy_phone(text("same words"));
    assert_ne!(on_pc, on_phone);
    rig.sync();
    rig.assert_same();
    assert_eq!(rig.pc().len(), 1);
    assert_eq!(rig.phone.store.len(), 1);
    // The old rules had to agree on an id, and the PC's won. By stamps each keeps its own.
    assert!(rig.phone.store.item(if OLD { &on_pc } else { &on_phone }).is_some());
    assert!(rig.pc().item(&on_pc).unwrap().from_phone, "the later copy was the phone's");
}

#[test]
fn deletions_travel_and_a_later_copy_brings_the_item_back() {
    let mut rig = rig();
    let id = rig.copy_pc(text("going"));
    rig.sync();
    rig.time.pass(1000);
    let now = rig.phone_now();
    let there = rig.on_phone(&id);
    rig.phone.store.remove(&there, Tab::History, now).unwrap();
    rig.sync();
    assert_eq!(rig.pc().len(), 0);
    rig.assert_same();
    // Copied again on the PC: back on both.
    rig.copy_pc(text("going"));
    rig.sync();
    assert_eq!(rig.phone.store.len(), 1);
    rig.assert_same();
}

#[test]
fn the_later_of_delete_and_copy_wins_while_apart() {
    let clocks = [0, 3_600_000, -3_600_000];
    for (copy_last, skew) in clocks.into_iter().flat_map(|skew| [(true, skew), (false, skew)]) {
        let mut rig = rig();
        rig.phone.skew.store(skew, Ordering::SeqCst);
        let id = rig.copy_pc(text("contested"));
        rig.sync();
        rig.time.pass(1000);
        let delete = |rig: &mut Rig| {
            rig.time.pass(1000);
            let now = rig.time.now();
            rig.pc().remove(&id, Tab::History, now).unwrap();
        };
        if copy_last {
            delete(&mut rig);
            rig.copy_phone(text("contested"));
        } else {
            rig.copy_phone(text("contested"));
            delete(&mut rig);
        }
        rig.sync();
        rig.sync();
        assert_eq!(rig.pc().len(), usize::from(copy_last), "copy_last={copy_last}, skew {skew}");
        rig.assert_same();
    }
}

#[test]
fn a_saved_text_survives_being_removed_from_history_elsewhere() {
    let mut rig = rig();
    let id = rig.copy_pc(text("keep me"));
    rig.sync();
    // Saved on the phone, then removed from History on the PC, which had not heard.
    rig.time.pass(1000);
    let now = rig.phone_now();
    let there = rig.on_phone(&id);
    rig.phone.store.pin(&there, now).unwrap();
    rig.time.pass(1000);
    let now = rig.time.now();
    rig.pc().remove(&id, Tab::History, now).unwrap();
    rig.sync();
    rig.sync();
    rig.assert_same();
    assert_eq!(previews(&rig.pc(), Tab::Saved), ["keep me"]);
    assert!(previews(&rig.pc(), Tab::History).is_empty());
}

#[test]
fn saved_texts_and_titles_travel_and_the_later_change_wins() {
    let mut rig = rig();
    rig.time.pass(1000);
    let now = rig.phone_now();
    let id = rig.phone.store.add_saved("Wi-Fi", "hunter2", now).unwrap();
    rig.sync();
    rig.assert_same();
    let there = rig.on_pc(&id);
    assert_eq!(rig.pc().item(&there).unwrap().title.as_deref(), Some("Wi-Fi"));
    rig.time.pass(1000);
    let now = rig.time.now();
    rig.pc().add_saved("Home Wi-Fi", "hunter2", now).unwrap();
    rig.sync();
    assert_eq!(rig.phone.store.item(&id).unwrap().title.as_deref(), Some("Home Wi-Fi"));
    rig.time.pass(1000);
    let now = rig.phone_now();
    rig.phone.store.remove(&id, Tab::Saved, now).unwrap();
    rig.sync();
    assert_eq!(rig.pc().len(), 0);
    rig.assert_same();
}

#[test]
fn wrong_clocks_do_not_change_who_was_later() {
    for skew in [3_600_000_i64, -3_600_000, 400 * DAY as i64, -20 * DAY as i64] {
        let mut rig = rig();
        rig.phone.skew.store(skew, Ordering::SeqCst);
        let first = rig.copy_phone(text("first, on the phone"));
        let second = rig.copy_pc(text("second, on the pc"));
        rig.sync();
        rig.assert_same();
        for store in [&*rig.pc(), &rig.phone.store] {
            assert_eq!(previews(store, Tab::History), ["second, on the pc", "first, on the phone"], "skew {skew}");
        }
        // Deleted on the phone after the PC's last change: the deletion wins.
        rig.time.pass(1000);
        let now = rig.phone_now();
        let there = rig.on_phone(&second);
        rig.phone.store.remove(&there, Tab::History, now).unwrap();
        rig.sync();
        assert!(rig.pc().item(&second).is_none(), "skew {skew}");
        // Nothing is dated after the receiver's own now.
        let there = rig.on_pc(&first);
        let pc_copied = rig.pc().item(&there).unwrap().copied_ms;
        assert!(pc_copied <= rig.time.now());
        assert!(rig.phone.store.item(&first).unwrap().copied_ms <= rig.phone_now());
    }
}

#[test]
fn private_copies_stay_private_on_the_other_side() {
    let mut rig = rig();
    let mut secret = text("p4ssw0rd");
    secret.private = true;
    let a = rig.copy_phone(secret);
    let mut other = text("another secret");
    other.private = true;
    let b = rig.copy_pc(other);
    rig.sync();
    let (a, b) = (rig.on_pc(&a), rig.on_phone(&b));
    assert!(rig.pc().item(&a).unwrap().private);
    assert!(rig.phone.store.item(&b).unwrap().private);
}

#[test]
fn what_is_copied_while_sync_is_off_stays_on_its_device() {
    let mut rig = rig();
    rig.pc().set_sharing(false);
    let kept = rig.copy_pc(text("only here"));
    rig.pc().set_sharing(true);
    rig.copy_pc(text("shared"));
    rig.sync();
    assert_eq!(previews(&rig.phone.store, Tab::History), ["shared"]);
    // Copied again with sync on: now it goes.
    rig.copy_pc(text("only here"));
    rig.sync();
    assert!(rig.phone.store.item(&rig.on_phone(&kept)).is_some());
}

#[test]
fn cleaning_on_one_side_does_not_delete_on_the_other() {
    let mut rig = rig();
    let id = rig.copy_pc(text("old but kept on the phone"));
    rig.sync();
    let there = rig.on_phone(&id);
    let now = rig.time.now() + 40 * DAY;
    assert_eq!(rig.pc().clean(&LIMITS, now).unwrap(), 1);
    rig.sync();
    assert!(rig.phone.store.item(&there).is_some());
}

#[test]
fn items_too_old_for_the_receiver_are_not_sent_back_and_forth() {
    let mut rig = rig();
    rig.copy_phone(text("ancient"));
    rig.time.pass(31 * DAY);
    rig.sync();
    assert_eq!(rig.pc().len(), 0);
    assert!(rig.phone.store.unsent().is_empty());
}

#[test]
fn a_new_pc_history_gets_the_phones_items_again() {
    let mut rig = rig();
    rig.copy_phone(text("from before"));
    rig.sync();
    // The PC starts over: another history under another key.
    let fresh = open(rig.dir.path().join("pc-fresh"), tether_clip::Device::Pc);
    // A different folder has its own key, hence its own epoch.
    assert_ne!(fresh.epoch(), rig.pc().epoch());
    *rig.pc() = fresh;
    rig.sync();
    assert_eq!(previews(&rig.pc(), Tab::History), ["from before"]);
}

#[test]
fn deletions_are_remembered_for_a_year() {
    let mut rig = rig();
    let id = rig.copy_pc(text("deleted long ago"));
    let now = rig.time.now();
    rig.pc().pin(&id, now).unwrap();
    rig.sync();
    rig.time.pass(1000);
    let now = rig.time.now();
    rig.pc().remove(&id, Tab::History, now).unwrap();
    rig.pc().remove(&id, Tab::Saved, now + 1).unwrap();
    rig.time.pass(300 * DAY);
    let now = rig.time.now();
    rig.pc().clean(&LIMITS, now).unwrap();
    rig.sync();
    assert_eq!(rig.phone.store.len(), 0, "the saved text went with the old deletion");
}

#[test]
fn long_and_rich_texts_arrive_whole() {
    let mut rig = rig();
    let long: String = (0..60_000).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
    // Characters that grow a lot when written as JSON.
    let awkward = "\u{1}\"\\é€".repeat(1_500);
    let a = rig.copy_pc(text(&long));
    let b = rig.copy_phone(text(&awkward));
    let rich = Content::Text { text: "bold".into(), html: Some(b"<b>bold</b>".to_vec()), rtf: None };
    let c = rig.copy_pc(Capture { content: rich, private: false });
    rig.sync();
    rig.assert_same();
    let (a, b, c) = (rig.on_phone(&a), rig.on_pc(&b), rig.on_phone(&c));
    assert_eq!(rig.phone.store.content(&a).unwrap(), text(&long).content);
    assert_eq!(rig.pc().content(&b).unwrap(), text(&awkward).content);
    assert_eq!(rig.phone.store.content(&c).unwrap(), text("bold").content, "only the words cross");
}

/// Random changes on both sides, with the connection breaking at random places,
/// end in the same history.
#[test]
fn random_changes_and_broken_connections_still_converge() {
    let words = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta"];
    // More can be asked for: TETHER_SEEDS=2000 cargo test --release random
    let seeds = std::env::var("TETHER_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(60u64);
    for seed in 1..=seeds {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut random = move |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let mut rig = rig();
        rig.phone.skew.store([0, 5_000_000, -5_000_000][(seed % 3) as usize], Ordering::SeqCst);
        for step in 0..60 {
            let on_pc = random(2) == 0;
            let word = words[random(words.len() as u64) as usize];
            let tab = if random(2) == 0 { Tab::History } else { Tab::Saved };
            rig.time.pass(1 + random(5_000));
            let now = if on_pc { rig.time.now() } else { rig.phone_now() };
            let pick = random(1000);
            let change = |store: &mut tether_clip::Store| match pick % 6 {
                0 | 1 => {
                    store.add(text(word), now).unwrap();
                }
                2 => {
                    store.add_saved(&format!("title {step}"), word, now).unwrap();
                }
                3..=5 => {
                    let page = store.list(tab, "", 0, 100);
                    if page.total > 0 {
                        let id = page.items[(pick / 6) as usize % page.items.len()].id.clone();
                        if pick % 6 == 5 {
                            store.pin(&id, now).unwrap();
                        } else {
                            store.remove(&id, tab, now).unwrap();
                        }
                    }
                }
                _ => {}
            };
            if on_pc {
                change(&mut rig.pc());
                rig.pc.hub.changed();
            } else {
                change(&mut rig.phone.store);
            }
            if random(5) == 0 {
                let mut link = rig.channel();
                link.left = (random(2) == 0).then(|| random(5) as usize);
                link.after = random(2) == 0;
                let _ = rig.sync_over(&mut link);
            }
        }
        rig.sync();
        rig.sync();
        assert_eq!(picture_of(&rig.pc()), picture_of(&rig.phone.store), "seed {seed}");
        let mut link = rig.channel();
        assert_eq!(rig.sync_over(&mut link).unwrap().changed, 0, "seed {seed}");
        assert_eq!(link.calls, 2, "nothing is left to say but hello and what is new, seed {seed}");
    }
}

#[test]
fn five_thousand_items_each_way_on_the_first_sync() {
    let mut rig = rig();
    {
        let now = rig.time.now();
        let pc_store = rig.pc.store.clone();
        pc_store
            .lock()
            .unwrap()
            .batch(|s| {
                for i in 0..5_000u64 {
                    s.add(text(&format!("pc item number {i}")), now - 6_000_000 + i).unwrap();
                }
            })
            .unwrap();
        rig.phone
            .store
            .batch(|s| {
                for i in 0..5_000u64 {
                    // A thousand of them are the same as on the PC.
                    let t = if i < 1_000 { format!("pc item number {i}") } else { format!("phone item {i}") };
                    s.add(text(&t), now - 3_000_000 + i).unwrap();
                }
            })
            .unwrap();
    }
    let started = std::time::Instant::now();
    let mut link = rig.channel();
    rig.sync_over(&mut link).unwrap();
    println!("first sync of 5,000 + 5,000 items: {:?}, {} messages", started.elapsed(), link.calls);
    assert_eq!(rig.pc().len(), 9_000);
    assert_eq!(rig.phone.store.len(), 9_000);
    rig.assert_same();
    let started = std::time::Instant::now();
    assert_eq!(rig.sync().changed, 0);
    println!("an idle round after it: {:?}", started.elapsed());
}

#[test]
fn copying_a_shared_item_again_with_sync_off_is_not_told_later() {
    let mut rig = rig();
    let id = rig.copy_phone(text("seen by both"));
    rig.sync();
    rig.time.pass(1000);
    rig.phone.store.set_sharing(false);
    rig.copy_phone(text("seen by both"));
    rig.phone.store.set_sharing(true);
    assert!(rig.phone.store.unsent().is_empty());

    let id = rig.on_pc(&id);
    let before = rig.pc().item(&id).unwrap().copied_ms;
    rig.sync();
    assert_eq!(rig.pc().item(&id).unwrap().copied_ms, before);
}

/// Each side has deleted and copied the same words more than once, so that they go by
/// several ids.
#[test]
fn a_deletion_reaches_what_was_copied_again_elsewhere() {
    let mut rig = rig();
    rig.copy_phone(text("again"));
    rig.sync();
    let id = rig.on_pc(&rig.phone.store.list(Tab::History, "", 0, 1).items[0].id.clone());
    let now = rig.time.now() + 1;
    rig.pc().remove(&id, Tab::History, now).unwrap();
    rig.copy_pc(text("again"));
    // Deleted on the phone last, which still knows the first one.
    rig.time.pass(1000);
    let now = rig.phone_now();
    let there = rig.phone.store.list(Tab::History, "", 0, 1).items[0].id.clone();
    rig.phone.store.remove(&there, Tab::History, now).unwrap();
    rig.sync();
    assert!(previews(&rig.pc(), Tab::History).is_empty());
    rig.sync();
    rig.assert_same();
}
