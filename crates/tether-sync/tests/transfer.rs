//! Pictures, files, broken connections and hostile messages.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::*;
use serde_json::{json, Value};
use tether_clip::{Content, Store, Tab};
use tether_link::LinkError;
use tether_sync::{wire, Channel, Progress, Sending, SyncError, TransferState};

const MB: usize = 1024 * 1024;

fn bytes(len: usize, seed: u8) -> Vec<u8> {
    (0..len).map(|i| (i as u8).wrapping_mul(31).wrapping_add((i >> 11) as u8).wrapping_add(seed)).collect()
}

fn write(dir: &Path, name: &str, data: &[u8]) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    fs::write(&path, data).unwrap();
    path
}

fn paths_of(store: &Store, id: &str) -> Vec<PathBuf> {
    match store.content(id).unwrap() {
        Content::Files { paths, .. } => paths.into_iter().map(PathBuf::from).collect(),
        other => panic!("not files: {other:?}"),
    }
}

fn leftovers(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    entries.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".part")).collect()
}

fn upload(rig: &mut Rig, link: &mut dyn Channel, id: &str) -> Result<Progress, SyncError> {
    let time = rig.time.clone();
    let clock = move || time.now();
    rig.phone.replica.upload_step(&rig.phone.store, link, id, &clock)
}

fn download(rig: &mut Rig, link: &mut dyn Channel, id: &str, folder: &Path) -> Result<Progress, SyncError> {
    let time = rig.time.clone();
    let clock = move || time.now();
    rig.phone.replica.download_step(&mut rig.phone.store, link, id, folder, &clock)
}

#[test]
fn pictures_cross_by_themselves_up_to_the_limit() {
    let mut rig = rig();
    let small = rig.copy_pc(image(300_000, 1));
    let from_phone = rig.copy_phone(image(200_000, 2));
    let big = rig.copy_pc(image(11 * MB, 3));
    rig.sync();
    rig.assert_same();
    assert_eq!(rig.phone.store.content(&small).unwrap(), image(300_000, 1).content);
    assert_eq!(rig.pc().content(&from_phone).unwrap(), image(200_000, 2).content);
    let item = rig.phone.store.item(&big).unwrap();
    assert!(item.away && item.thumb.is_some(), "a big one shows its preview and waits");
    assert!(rig.phone.store.content(&big).is_err());
    // Transfer on the phone brings it.
    let folder = rig.dir.path().join("phone-downloads");
    let mut link = rig.channel();
    let mut steps = 0;
    while download(&mut rig, &mut link, &big, &folder).unwrap() != Progress::Done {
        steps += 1;
        assert!(steps < 1000);
    }
    assert_eq!(rig.phone.store.content(&big).unwrap(), image(11 * MB, 3).content);
}

#[test]
fn on_mobile_data_pictures_wait_unless_asked_for() {
    let mut rig = rig();
    rig.phone.replica.hold_pictures(true);
    let from_pc = rig.copy_pc(image(300_000, 1));
    let copied = rig.copy_phone(image(200_000, 2));
    let shared = rig.copy_phone(image(100_000, 3));
    let words = rig.copy_phone(text("still goes"));
    rig.phone.replica.send_now(&shared);
    rig.sync();
    let item = rig.phone.store.item(&from_pc).unwrap();
    assert!(item.away && item.thumb.is_some(), "only its preview came");
    assert!(rig.pc().item(&copied).is_none(), "a copied picture stays on the phone");
    assert!(rig.pc().item(&shared).is_some() && rig.pc().item(&words).is_some());
    // Transfer still brings the one from the PC.
    let folder = rig.dir.path().join("phone-downloads");
    let mut link = rig.channel();
    while download(&mut rig, &mut link, &from_pc, &folder).unwrap() != Progress::Done {}
    assert_eq!(rig.phone.store.content(&from_pc).unwrap(), image(300_000, 1).content);
    // Back on Wi-Fi the waiting one goes by itself.
    rig.phone.replica.hold_pictures(false);
    rig.sync();
    assert_eq!(rig.pc().content(&copied).unwrap(), image(200_000, 2).content);
}

#[test]
fn a_big_picture_from_the_phone_comes_when_the_pc_asks() {
    let mut rig = rig();
    let id = rig.copy_phone(image(11 * MB, 4));
    rig.sync();
    assert!(rig.pc().item(&id).unwrap().away);
    assert!(rig.pc.hub.want(&id));
    let mut link = rig.channel();
    let time = rig.time.clone();
    let news = rig.phone.replica.waiter().wait(&mut link, 1, &move || time.now()).unwrap();
    assert_eq!(news.wanted, std::slice::from_ref(&id));
    while upload(&mut rig, &mut link, &id).unwrap() != Progress::Done {}
    assert_eq!(rig.pc().content(&id).unwrap(), image(11 * MB, 4).content);
    assert!(rig.pc.hub.transfers().is_empty());
}

#[test]
fn phone_files_arrive_on_the_pc_after_transfer_under_safe_names() {
    let mut rig = rig();
    let source = rig.dir.path().join("phone-files");
    let big = bytes(3 * MB + 17, 5);
    let a = write(&source, "report.pdf", &big);
    let b = write(&source, "empty.txt", b"");
    let id = rig.copy_phone(files(&[a, b]));
    rig.sync();
    let item = rig.pc().item(&id).unwrap();
    assert!(item.away && item.from_phone);
    assert_eq!(
        (item.preview.as_str(), item.file_count, item.file_bytes),
        ("report.pdf, empty.txt", 2, big.len() as u64)
    );
    assert!(rig.pc().content(&id).is_err(), "nothing was sent yet");

    // Something with the same name is already there.
    let downloads = rig.dir.path().join("pc-downloads");
    write(&downloads, "report.pdf", b"mine");

    // The connection breaks every few pieces; each time it carries on.
    assert!(rig.pc.hub.want(&id));
    let mut breaks = 0;
    let mut link = rig.channel();
    link.left = Some(7);
    loop {
        match upload(&mut rig, &mut link, &id) {
            Ok(Progress::Done) => break,
            Ok(Progress::Going { done, total }) => assert!(done <= total),
            Ok(other) => panic!("{other:?}"),
            Err(SyncError::Link(LinkError::Unreachable)) => {
                breaks += 1;
                link = rig.channel();
                link.left = Some(7);
                link.after = breaks % 2 == 0;
                // Text is not held up by the big transfer.
                rig.copy_pc(text(&format!("meanwhile {breaks}")));
                rig.sync();
                assert!(rig.phone.store.len() > breaks);
                assert!(!downloads.join("report (2).pdf").exists(), "nothing half done shows up");
            }
            Err(e) => panic!("{e:?}"),
        }
        assert!(breaks < 100);
    }
    assert!(breaks > 3);
    let got = paths_of(&rig.pc(), &id);
    assert_eq!(got, [downloads.join("report (2).pdf"), downloads.join("empty.txt")]);
    assert_eq!(fs::read(&got[0]).unwrap(), big);
    assert_eq!(fs::read(downloads.join("report.pdf")).unwrap(), b"mine");
    assert!(leftovers(&downloads).is_empty());
    assert!(!rig.pc().item(&id).unwrap().away);
}

#[test]
fn pc_files_arrive_on_the_phone_after_transfer() {
    let mut rig = rig();
    let source = rig.dir.path().join("pc-files");
    let data = bytes(2 * MB + 5, 9);
    let a = write(&source, "clip.mp4", &data);
    let id = rig.copy_pc(files(&[a]));
    rig.sync();
    assert!(rig.phone.store.item(&id).unwrap().away);
    let folder = rig.dir.path().join("phone-downloads");
    let mut link = rig.channel();
    link.left = Some(11);
    let mut breaks = 0;
    loop {
        match download(&mut rig, &mut link, &id, &folder) {
            Ok(Progress::Done) => break,
            Ok(Progress::Going { .. }) => {}
            Ok(other) => panic!("{other:?}"),
            Err(_) => {
                breaks += 1;
                link = rig.channel();
                link.left = Some(11);
                // As after the app was closed and opened again.
                rig.phone.replica = tether_sync::Replica::open(&rig.dir.path().join("phone-sync.json"));
            }
        }
        assert!(breaks < 100);
    }
    assert!(breaks >= 2);
    assert_eq!(fs::read(&paths_of(&rig.phone.store, &id)[0]).unwrap(), data);
    assert!(leftovers(&folder).is_empty());
}

#[test]
fn a_file_moved_or_deleted_on_the_phone_can_be_fetched_again() {
    let mut rig = rig();
    let data = bytes(3 * MB, 9);
    let a = write(&rig.dir.path().join("pc-files"), "again.bin", &data);
    let id = rig.copy_pc(files(&[a]));
    rig.sync();
    let folder = rig.dir.path().join("incoming");
    let mut link = rig.channel();
    let mut run = |rig: &mut Rig, again: bool| loop {
        let time = rig.time.clone();
        let clock = move || time.now();
        let step = if again {
            rig.phone.replica.download_again_step(&mut rig.phone.store, &mut link, &id, &folder, &clock)
        } else {
            rig.phone.replica.download_step(&mut rig.phone.store, &mut link, &id, &folder, &clock)
        };
        if step.unwrap() == Progress::Done {
            break;
        }
    };
    run(&mut rig, false);
    let arrived = paths_of(&rig.phone.store, &id);
    assert_eq!(fs::read(&arrived[0]).unwrap(), data);
    fs::remove_file(&arrived[0]).unwrap();

    // An ordinary transfer has nothing left to do, so a late one fetches nothing.
    run(&mut rig, false);
    assert!(!arrived[0].exists());

    let before = rig.phone.store.item(&id).unwrap().file_bytes;
    run(&mut rig, true);
    assert_eq!(fs::read(&arrived[0]).unwrap(), data, "under the same name");
    assert_eq!(paths_of(&rig.phone.store, &id), arrived);
    let after = rig.phone.store.item(&id).unwrap();
    assert!(!after.away && after.file_bytes == before);
    assert!(leftovers(&folder).is_empty());
}

#[test]
fn cancelling_leaves_nothing_behind_and_can_be_asked_again() {
    let mut rig = rig();
    let a = write(&rig.dir.path().join("phone-files"), "movie.mkv", &bytes(MB, 1));
    let id = rig.copy_phone(files(&[a]));
    rig.sync();
    let downloads = rig.dir.path().join("pc-downloads");
    let mut link = rig.channel();
    rig.pc.hub.want(&id);
    upload(&mut rig, &mut link, &id).unwrap();
    upload(&mut rig, &mut link, &id).unwrap();
    assert_eq!(rig.pc.hub.transfers()[0].1.state, TransferState::Moving);
    rig.pc.hub.cancel(&id);
    assert!(leftovers(&downloads).is_empty());
    assert_eq!(upload(&mut rig, &mut link, &id).unwrap(), Progress::Cancelled);
    // Asked again, it works.
    rig.pc.hub.want(&id);
    loop {
        if upload(&mut rig, &mut link, &id).unwrap() == Progress::Done {
            break;
        }
    }
    assert!(downloads.join("movie.mkv").is_file());
}

#[test]
fn a_file_that_is_gone_or_a_folder_that_cannot_be_written_fails_cleanly() {
    let mut rig = rig();
    let a = write(&rig.dir.path().join("phone-files"), "gone.bin", &bytes(1000, 1));
    let id = rig.copy_phone(files(std::slice::from_ref(&a)));
    rig.sync();
    let mut link = rig.channel();
    rig.pc.hub.want(&id);
    fs::remove_file(&a).unwrap();
    assert_eq!(upload(&mut rig, &mut link, &id).unwrap(), Progress::Gone);
    assert_eq!(rig.pc.hub.transfers()[0].1.state, TransferState::Failed);

    // Where the folder should be there is a file: as a disk that refuses.
    write(&rig.dir.path().join("phone-files"), "gone.bin", &bytes(1000, 1));
    fs::write(rig.dir.path().join("pc-downloads"), "in the way").unwrap();
    rig.pc.hub.want(&id);
    assert_eq!(upload(&mut rig, &mut link, &id), Err(SyncError::Refused(wire::Why::Full)));
    assert_eq!(rig.pc.hub.transfers()[0].1.state, TransferState::Failed);
    assert!(rig.pc().item(&id).unwrap().away);
}

#[test]
fn switched_off_nothing_moves() {
    let mut rig = rig();
    rig.copy_pc(text("waiting"));
    rig.pc.hub.set_on(false);
    let mut link = rig.channel();
    assert_eq!(rig.sync_over(&mut link), Err(SyncError::Refused(wire::Why::Off)));
    assert_eq!(rig.phone.store.len(), 0);
    rig.pc.hub.set_on(true);
    rig.sync();
    assert_eq!(rig.phone.store.len(), 1);
}

fn send(rig: &Rig, body: Value) -> Value {
    let time = rig.time.clone();
    rig.pc.hub.handle(body, move || time.now()).0
}

fn ask(rig: &Rig, mut body: Value) -> Value {
    body["v"] = json!(1);
    body["now"] = json!(rig.time.now());
    send(rig, body)
}

fn change(id: &str, body: Value) -> Value {
    json!({ "id": id, "kind": "text", "history": { "on": true, "at": START }, "body": body })
}

#[test]
fn hostile_messages_change_nothing() {
    let mut rig = rig();
    let keep = rig.copy_pc(text("keep"));
    let before = picture_of(&rig.pc());
    let id = "0123456789abcdef0123456789abcdef";

    assert_eq!(send(&rig, json!("nonsense"))["why"], "bad");
    assert_eq!(send(&rig, json!({"v": 99, "now": 0, "op": "hello"}))["why"], "version");
    assert_eq!(ask(&rig, json!({"op": "format_disk"}))["why"], "bad");
    let many: Vec<Value> = (0..200).map(|_| change(id, json!(null))).collect();
    assert_eq!(ask(&rig, json!({"op": "push", "changes": many}))["why"], "bad");

    // Bad ids, a wrong hash, a huge claimed size, and content that is not text.
    for bad in [
        change("..\\..\\evil", json!({"type": "text", "hash": "0".repeat(64), "len": 1, "text": "x"})),
        change(id, json!({"type": "text", "hash": "0".repeat(64), "len": 1, "text": "x"})),
        change(id, json!({"type": "text", "hash": "0".repeat(64), "len": u64::MAX})),
        change(
            id,
            json!({"type": "image", "hash": "0".repeat(64), "len": u64::MAX, "width": 1, "height": 1, "thumb": 0}),
        ),
    ] {
        let reply = ask(&rig, json!({"op": "push", "changes": [bad]}));
        assert!(reply["re"] == "pushed", "{reply}");
    }
    assert_eq!(picture_of(&rig.pc()), before);

    // Content pieces: too long, past the end, for nothing asked for.
    let put = |part: Value, offset: u64, total: u64, data: &str| {
        ask(&rig, json!({"op": "put", "id": id, "part": part, "offset": offset, "total": total, "data": data}))
    };
    assert_eq!(put(json!("text"), 0, u64::MAX, "AAAA")["why"], "bad");
    assert_eq!(put(json!("text"), 10, 5, "AAAA")["why"], "bad");
    assert_eq!(put(json!("thumb"), 0, 10 * MB as u64, "AAAA")["why"], "bad");
    assert_eq!(put(json!("text"), 0, 100, "not base64!")["why"], "bad");
    assert_eq!(put(json!({"file": 0}), 0, 3, "AAAA")["why"], "gone");
    assert!(!rig.dir.path().join("pc-downloads").exists());
    assert_eq!(ask(&rig, json!({"op": "get", "id": "../../etc/passwd", "part": "text", "offset": 0}))["why"], "bad");
    assert_eq!(ask(&rig, json!({"op": "get", "id": keep, "part": {"file": 0}, "offset": 0}))["why"], "gone");
    assert_eq!(ask(&rig, json!({"op": "get", "id": keep, "part": "text", "offset": 999}))["why"], "bad");
    assert_eq!(picture_of(&rig.pc()), before);
}

#[test]
fn hostile_file_names_stay_in_the_folder() {
    let rig = rig();
    let id = "0123456789abcdef0123456789abcdef";
    let names = ["..\\..\\startup.bat", "/etc/cron.d/x", "CON", "a\u{0}b:stream", ""];
    let listed: Vec<Value> = names.iter().map(|n| json!({"name": n, "size": 1})).collect();
    let item = json!({"id": id, "kind": "file", "history": {"on": true, "at": rig.time.now()},
        "body": {"type": "files", "files": listed}});
    assert_eq!(ask(&rig, json!({"op": "push", "changes": [item]}))["done"][0], id);
    assert!(rig.pc.hub.want(id));
    for n in 0..names.len() {
        let reply =
            ask(&rig, json!({"op": "put", "id": id, "part": {"file": n}, "offset": 0, "total": 1, "data": "QQ=="}));
        assert_eq!(reply["offset"], 1, "{reply}");
    }
    let downloads = rig.dir.path().join("pc-downloads");
    let paths = paths_of(&rig.pc(), id);
    assert_eq!(paths.len(), names.len());
    for path in paths {
        assert_eq!(path.parent(), Some(downloads.as_path()), "{path:?}");
        assert!(path.is_file());
    }
}

#[test]
fn an_item_that_is_only_local_is_never_served() {
    let mut rig = rig();
    rig.pc().set_sharing(false);
    let id = rig.copy_pc(text("stays"));
    assert_eq!(ask(&rig, json!({"op": "get", "id": id, "part": "text", "offset": 0}))["why"], "gone");
    let page = ask(&rig, json!({"op": "pull", "epoch": "", "cursor": 0}));
    assert_eq!(page["changes"].as_array().unwrap().len(), 0);
    assert!(rig.pc().list(Tab::History, "", 0, 10).total == 1);
}

#[test]
fn a_file_far_bigger_than_announced_is_refused() {
    let mut rig = rig();
    let source = rig.dir.path().join("phone-files");
    let a = write(&source, "note.txt", b"small");
    let id = rig.copy_phone(files(std::slice::from_ref(&a)));
    rig.sync();
    assert!(rig.pc.hub.want(&id));

    // It grows by more than the slack before it is sent.
    fs::write(&a, vec![1u8; 17 * MB]).unwrap();
    let mut link = rig.channel();
    let got = upload(&mut rig, &mut link, &id);
    assert!(matches!(got, Ok(Progress::Gone)), "{got:?}");
    assert!(rig.pc().item(&id).unwrap().away);
    assert!(leftovers(&rig.dir.path().join("pc-downloads")).is_empty());

    // A little growth is still fine.
    fs::write(&a, b"small, and a line more").unwrap();
    assert!(rig.pc.hub.want(&id));
    loop {
        match upload(&mut rig, &mut link, &id).unwrap() {
            Progress::Done => break,
            Progress::Going { .. } => {}
            other => panic!("{other:?}"),
        }
    }
    assert!(!rig.pc().item(&id).unwrap().away);
}

fn wait(rig: &mut Rig, link: &mut dyn Channel, takes_files: bool) -> tether_sync::News {
    let time = rig.time.clone();
    let clock = move || time.now();
    let waiter = rig.phone.replica.waiter();
    let waiter = if takes_files { waiter.taking_files() } else { waiter };
    waiter.wait(link, 0, &clock).unwrap()
}

fn copy_to_send(rig: &mut Rig, path: &Path) -> String {
    rig.copy_pc(files(std::slice::from_ref(&path.to_path_buf())))
}

#[test]
fn a_sent_file_is_offered_and_counted_until_the_phone_has_it() {
    let mut rig = rig();
    let mut link = rig.channel();
    let data = bytes(200_000, 7);
    let path = write(&rig.dir.path().join("pc"), "holiday.bin", &data);
    let id = copy_to_send(&mut rig, &path);
    // An app that has not said it takes files is offered nothing.
    wait(&mut rig, &mut link, false);
    assert!(!rig.pc.hub.offer(&id));
    wait(&mut rig, &mut link, true);
    assert!(rig.pc.hub.offer(&id));
    assert_eq!(wait(&mut rig, &mut link, true).offered, vec![id.clone()]);
    // Told once, so a phone that is slow to start is not spun.
    assert!(wait(&mut rig, &mut link, true).offered.is_empty());
    rig.sync();
    let folder = rig.dir.path().join("phone-downloads");
    let time = rig.time.clone();
    let clock = move || time.now();
    let mut part_way = false;
    loop {
        let step = rig.phone.replica.download_again_step(&mut rig.phone.store, &mut link, &id, &folder, &clock);
        if step.unwrap() == Progress::Done {
            break;
        }
        let sent = rig.pc.hub.sending(&id).unwrap();
        part_way |= sent.state == Sending::Moving && sent.done > 0 && sent.done < sent.total;
    }
    assert!(part_way);
    let sent = rig.pc.hub.sending(&id).unwrap();
    assert_eq!((sent.done, sent.total, sent.state), (200_000, 200_000, Sending::Done));
    assert_eq!(fs::read(&paths_of(&rig.phone.store, &id)[0]).unwrap(), data);
    // Sent again although the phone has it: it comes again, beside the first.
    assert!(rig.pc.hub.offer(&id));
    let time = rig.time.clone();
    let clock = move || time.now();
    while rig.phone.replica.download_again_step(&mut rig.phone.store, &mut link, &id, &folder, &clock).unwrap()
        != Progress::Done
    {}
    assert_eq!(rig.pc.hub.sending(&id).unwrap().state, Sending::Done);
}

#[test]
fn a_send_can_be_stopped_on_either_side() {
    let mut rig = rig();
    let mut link = rig.channel();
    let path = write(&rig.dir.path().join("pc"), "long.bin", &bytes(200_000, 9));
    let id = copy_to_send(&mut rig, &path);
    wait(&mut rig, &mut link, true);
    rig.sync();
    let folder = rig.dir.path().join("phone-downloads");
    // On the PC.
    assert!(rig.pc.hub.offer(&id));
    assert_eq!(download(&mut rig, &mut link, &id, &folder).unwrap(), Progress::Going { done: 45_000, total: 200_000 });
    rig.pc.hub.withdraw(&id);
    assert_eq!(download(&mut rig, &mut link, &id, &folder).unwrap(), Progress::Cancelled);
    assert!(leftovers(&folder).is_empty());
    assert!(rig.pc.hub.sending(&id).is_none());
    // On the phone.
    assert!(rig.pc.hub.offer(&id));
    download(&mut rig, &mut link, &id, &folder).unwrap();
    let time = rig.time.clone();
    let clock = move || time.now();
    rig.phone.replica.refuse_offer(&mut link, &id, &folder, &clock).unwrap();
    assert_eq!(rig.pc.hub.sending(&id).unwrap().state, Sending::Cancelled);
    assert!(leftovers(&folder).is_empty());
    // A file that has gone from the PC.
    assert!(rig.pc.hub.offer(&id));
    fs::remove_file(&path).unwrap();
    assert_eq!(download(&mut rig, &mut link, &id, &folder).unwrap(), Progress::Gone);
    assert_eq!(rig.pc.hub.sending(&id).unwrap().state, Sending::Failed);
}
