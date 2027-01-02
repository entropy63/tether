//! Files on a connection of their own, over the real encrypted link on this machine.

mod common;

use std::fs;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use serde_json::{json, Value};
use tether_clip::{content_hash, Content, Device, Limits, Store};
use tether_link::files::{Came, FileLine};
use tether_link::server::{FileWork, Handler, Server, ServerOptions};
use tether_link::{client, Command, CommandError, Fingerprint, Identity, PhoneStore, Session, State, WakeTarget};
use tether_sync::{wire, FetchLane, GiveLane, Hub, Library, Moved, Progress, Sending, SyncError, Wanted};

const MB: usize = 1024 * 1024;
const STEP: Duration = Duration::from_millis(250);

struct Pc {
    hub: Arc<Hub<PcLibrary>>,
    time: Time,
    told: Arc<AtomicUsize>,
}

impl Handler for Pc {
    fn state(&self) -> State {
        State { files: true, ..State::default() }
    }
    fn run(&self, _: &Command) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn pc_name(&self) -> String {
        "Test-PC".into()
    }
    fn wake_targets(&self, _: Ipv4Addr) -> Vec<WakeTarget> {
        Vec::new()
    }
    fn approve_pairing(&self, _: &str) -> bool {
        true
    }
    fn sync(&self, phone: Fingerprint, body: Value) -> Option<Value> {
        let time = self.time.clone();
        Some(self.hub.handle(phone, body, move || time.now()).0)
    }
    fn files(&self, phone: Fingerprint, up: bool) -> Option<FileWork> {
        let (hub, told) = (self.hub.clone(), self.told.clone());
        Some(Box::new(move |line| {
            hub.lane(phone, up, line, &|effects| {
                if effects.transfers {
                    told.fetch_add(1, Ordering::SeqCst);
                }
            })
        }))
    }
}

/// The phone's history, as the app shares it between its threads.
struct PhoneLibrary(Arc<Mutex<Store>>);

impl Library for PhoneLibrary {
    fn with_store(&self, work: &mut dyn FnMut(&mut Store)) -> bool {
        work(&mut self.0.lock().unwrap());
        true
    }
    fn limits(&self) -> Limits {
        LIMITS
    }
    fn called(&self, id: &str) -> String {
        if OLD {
            id.to_owned()
        } else {
            self.0.lock().unwrap().name_of(id)
        }
    }
}

struct Both {
    rig: Rig,
    server: Server,
    identity: Identity,
    pc: Fingerprint,
    told: Arc<AtomicUsize>,
    /// The phone's history once it is shared; the one in the rig is then an empty one.
    phone: Arc<Mutex<Store>>,
}

impl Both {
    /// `copy` puts something into the two histories, which are then synced.
    fn new<T>(copy: impl FnOnce(&mut Rig) -> T) -> (Self, T) {
        let mut rig = rig();
        let identities = (Identity::generate().unwrap(), Identity::generate().unwrap());
        let phones = Arc::new(Mutex::new(PhoneStore::load(rig.dir.path().join("phones.json"))));
        let told = Arc::new(AtomicUsize::new(0));
        let handler = Pc { hub: rig.pc.hub.clone(), time: rig.time.clone(), told: told.clone() };
        let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
        let server = Server::start(options, &identities.0, phones, Arc::new(handler)).unwrap();
        let code = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
        client::pair(&identities.1, &code.to_text(), "Test phone").unwrap();
        let made = copy(&mut rig);
        rig.sync();
        let empty = open(rig.dir.path().join("empty"), Device::Phone);
        let phone = Arc::new(Mutex::new(std::mem::replace(&mut rig.phone.store, empty)));
        (Self { rig, server, identity: identities.1, pc: identities.0.fingerprint(), told, phone }, made)
    }

    fn me(&self) -> Fingerprint {
        self.identity.fingerprint()
    }

    fn line(&self, up: bool) -> FileLine {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.server.port()));
        let mut session = Session::connect(&self.identity, self.pc, address).unwrap();
        assert!(session.state().unwrap().files);
        session.files(up).unwrap()
    }

    fn library(&self) -> Arc<dyn Library> {
        Arc::new(PhoneLibrary(self.phone.clone()))
    }

    fn fetching(&self) -> FetchLane {
        FetchLane::new(self.line(false), self.library())
    }

    fn giving(&self) -> GiveLane {
        GiveLane::new(self.line(true), self.library())
    }

    fn incoming(&self) -> PathBuf {
        self.rig.dir.path().join("incoming")
    }

    fn wanted(&self, id: &str) -> Wanted {
        Wanted { id: id.to_owned(), folder: self.incoming().join(id), again: false }
    }

    fn arrived(&self, id: &str) -> Vec<PathBuf> {
        paths_of(&self.phone.lock().unwrap(), id)
    }

    fn downloads(&self) -> PathBuf {
        self.rig.dir.path().join("pc-downloads")
    }
}

fn paths_of(store: &Store, id: &str) -> Vec<PathBuf> {
    match store.content(id).unwrap() {
        Content::Files { paths, .. } => paths.into_iter().map(PathBuf::from).collect(),
        other => panic!("not files: {other:?}"),
    }
}

/// Until every item is over; how each ended, and its lines for the log.
fn fetch_all(lane: &mut FetchLane, mut wanted: Vec<Wanted>) -> Vec<Moved> {
    let mut ends = Vec::new();
    while !wanted.is_empty() {
        for moved in lane.step(&wanted, STEP).unwrap() {
            if !matches!(moved.now, Ok(Progress::Going { .. })) {
                wanted.retain(|w| w.id != moved.id);
                ends.push(moved);
            }
        }
    }
    ends
}

fn give_all(lane: &mut GiveLane, mut ids: Vec<String>) -> Vec<Moved> {
    let mut ends = Vec::new();
    while !ids.is_empty() {
        for moved in lane.step(&ids, STEP).unwrap() {
            if !matches!(moved.now, Ok(Progress::Going { .. })) {
                ids.retain(|id| *id != moved.id);
                ends.push(moved);
            }
        }
    }
    ends
}

fn until(what: &str, met: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !met() {
        assert!(Instant::now() < end, "not reached: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn source(rig: &Rig, name: &str, data: &[u8]) -> PathBuf {
    write(&rig.dir.path().join("sources"), name, data)
}

#[test]
fn files_reach_the_phone_and_the_pc_knows_it() {
    let big = bytes(9 * MB + 17, 3);
    let (both, (id, offered)) = Both::new(|rig| {
        let paths = [
            source(rig, "film.mp4", &big),
            source(rig, "empty.txt", b""),
            source(rig, "con.txt", b"a name Windows keeps for itself"),
        ];
        let sent = source(rig, "sent.bin", &big[..5 * MB]);
        (rig.copy_pc(files(&paths)), rig.copy_pc(files(&[sent])))
    });
    assert!(both.rig.pc.hub.offer(both.me(), &offered));
    let mut lane = both.fetching();
    let ends = fetch_all(&mut lane, vec![both.wanted(&id), both.wanted(&offered)]);
    assert_eq!(
        ends.iter().map(|m| (&m.id, m.now.as_ref().unwrap())).collect::<Vec<_>>(),
        [(&id, &Progress::Done), (&offered, &Progress::Done)]
    );
    let note = ends[0].note.as_ref().unwrap();
    assert!(note.starts_with("files: 3 from the PC, 9.4 MB in ") && note.contains("own connection"), "{note}");
    assert!(!note.contains("film") && !note.contains(&id), "{note}");

    let got = both.arrived(&id);
    let folder = both.incoming().join(&id);
    assert_eq!(got, [folder.join("film.mp4"), folder.join("empty.txt"), folder.join("_con.txt")]);
    assert_eq!(fs::read(&got[0]).unwrap(), big);
    assert_eq!(fs::read(&got[1]).unwrap(), b"");
    assert!(leftovers(&folder).is_empty());
    assert_eq!(fs::read(&both.arrived(&offered)[0]).unwrap(), big[..5 * MB]);
    let sent = both.rig.pc.hub.sending(both.me(), &offered).unwrap();
    assert_eq!((sent.state, sent.done, sent.total), (Sending::Done, 5 * MB as u64, 5 * MB as u64));
    assert!(both.told.load(Ordering::SeqCst) > 0);
}

#[test]
fn files_reach_the_pc_only_when_it_asked_for_them() {
    let big = bytes(9 * MB + 5, 4);
    let (both, (id, other)) = Both::new(|rig| {
        let paths = [source(rig, "a.bin", &big), source(rig, "a.bin.txt", b"small"), source(rig, "none", b"")];
        (rig.copy_phone(files(&paths)), rig.copy_phone(files(&paths[1..2])))
    });
    write(&both.downloads(), "a.bin", b"mine");
    let mut lane = both.giving();
    // Nobody pressed Transfer for this one.
    let ends = give_all(&mut lane, vec![other.clone()]);
    assert_eq!(ends[0].now, Ok(Progress::Cancelled));
    assert!(both.rig.pc().item(&other).unwrap().away);

    assert!(both.rig.pc.hub.want(&id, &[both.me()]));
    let ends = give_all(&mut lane, vec![id.clone()]);
    assert_eq!(ends[0].now, Ok(Progress::Done));
    assert!(ends[0].note.as_ref().unwrap().starts_with("files: 3 to the PC, 9.4 MB in "));
    until("named", || !both.rig.pc().item(&id).unwrap().away);
    let got = paths_of(&both.rig.pc(), &id);
    let folder = both.downloads();
    assert_eq!(got, [folder.join("a (2).bin"), folder.join("a.bin.txt"), folder.join("none")]);
    assert_eq!(fs::read(&got[0]).unwrap(), big);
    assert_eq!(fs::read(folder.join("a.bin")).unwrap(), b"mine");
    until("off the list", || both.rig.pc.hub.transfers().is_empty());
    assert!(leftovers(&folder).is_empty());
}

#[test]
fn big_pictures_go_this_way_too() {
    let (both, (_, up)) = Both::new(|rig| {
        let made = (rig.copy_pc(image(11 * MB, 3)), rig.copy_phone(image(12 * MB, 4)));
        rig.sync();
        made
    });
    // What each side calls the picture of the other.
    let here = |store: &Store, hash: &str| store.find_hash(hash).unwrap().to_owned();
    let down = here(&both.phone.lock().unwrap(), &content_hash(&image(11 * MB, 3).content));
    let (mine, up) = (up, here(&both.rig.pc(), &content_hash(&image(12 * MB, 4).content)));
    assert_eq!(fetch_all(&mut both.fetching(), vec![both.wanted(&down)])[0].now, Ok(Progress::Done));
    assert_eq!(both.phone.lock().unwrap().content(&down).unwrap(), image(11 * MB, 3).content);
    assert!(both.rig.pc.hub.want(&up, &[both.me()]));
    let mine = if OLD { up.clone() } else { mine };
    assert_eq!(give_all(&mut both.giving(), vec![mine])[0].now, Ok(Progress::Done));
    until("kept", || both.rig.pc.hub.transfers().is_empty());
    assert_eq!(both.rig.pc().content(&up).unwrap(), image(12 * MB, 4).content);
}

/// Steps until `met`, which looks at how much is done.
fn fetch_until(lane: &mut FetchLane, wanted: &[Wanted], met: impl Fn(u64) -> bool) -> u64 {
    loop {
        for moved in lane.step(wanted, Duration::from_millis(1)).unwrap() {
            let Ok(Progress::Going { done, .. }) = moved.now else { panic!("{moved:?}") };
            if met(done) {
                return done;
            }
        }
    }
}

#[test]
fn a_broken_connection_goes_on_from_where_it_stopped() {
    let big = bytes(60 * MB, 5);
    let (both, (down, up)) = Both::new(|rig| {
        let paths = [source(rig, "down.bin", &big)];
        (rig.copy_pc(files(&paths)), rig.copy_phone(files(&paths)))
    });
    let wanted = [both.wanted(&down)];
    let mut lane = both.fetching();
    fetch_until(&mut lane, &wanted, |done| done > 2 * MB as u64);
    drop(lane);
    let here = tether_sync::files::find_staged(&wanted[0].folder, &down, 0).unwrap().1;
    assert!(here > 2 * MB as u64 && here < 60 * MB as u64, "{here}");
    let mut lane = both.fetching();
    let first = fetch_until(&mut lane, &wanted, |_| true);
    assert!(first >= here, "{first} after {here}");
    assert_eq!(fetch_all(&mut lane, wanted.to_vec())[0].now, Ok(Progress::Done));
    assert!(fs::read(&both.arrived(&down)[0]).unwrap() == big);

    // To the PC, with the old connection still open when the new one comes.
    assert!(both.rig.pc.hub.want(&up, &[both.me()]));
    let ids = [up.clone()];
    let mut old = both.giving();
    let mut done = 0;
    while done < 2 * MB as u64 {
        for moved in old.step(&ids, Duration::from_millis(1)).unwrap() {
            if let Ok(Progress::Going { done: now, .. }) = moved.now {
                done = now;
            }
        }
    }
    let mut new = both.giving();
    let ends = give_all(&mut new, ids.to_vec());
    assert_eq!(ends[0].now, Ok(Progress::Done));
    // Less than all of it went the second time.
    assert!(!ends[0].note.as_ref().unwrap().contains("62.9 MB"), "{:?}", ends[0].note);
    until("named", || !both.rig.pc().item(&up).unwrap().away);
    assert!(fs::read(&paths_of(&both.rig.pc(), &up)[0]).unwrap() == big);
    assert!(old.step(&ids, STEP).is_err(), "the one before is over");
}

#[test]
fn a_file_that_changes_meanwhile_is_fetched_as_it_is_now() {
    let (before, after) = (bytes(40 * MB, 6), bytes(38 * MB, 7));
    let (both, id) = Both::new(|rig| {
        let path = source(rig, "log.txt", &before);
        rig.copy_pc(files(&[path]))
    });
    let wanted = [both.wanted(&id)];
    let mut lane = both.fetching();
    fetch_until(&mut lane, &wanted, |done| done > MB as u64);
    source(&both.rig, "log.txt", &after);
    assert_eq!(fetch_all(&mut lane, wanted.to_vec())[0].now, Ok(Progress::Done));
    assert!(fs::read(&both.arrived(&id)[0]).unwrap() == after);
    assert!(leftovers(&wanted[0].folder).is_empty());
}

#[test]
fn either_side_stops_it_at_once_and_the_rest_goes_on() {
    let big = bytes(200 * MB, 8);
    let (both, (a, b, small)) = Both::new(|rig| {
        let path = source(rig, "a.bin", &big);
        let small = source(rig, "small.txt", b"small");
        (
            rig.copy_pc(files(std::slice::from_ref(&path))),
            rig.copy_pc(files(&[path, small.clone()])),
            rig.copy_pc(files(&[small])),
        )
    });
    for id in [&a, &small] {
        assert!(both.rig.pc.hub.offer(both.me(), id));
    }
    // The PC stops a send.
    let mut lane = both.fetching();
    let mut wanted = vec![both.wanted(&a), both.wanted(&small)];
    fetch_until(&mut lane, &wanted, |done| done > MB as u64);
    both.rig.pc.hub.withdraw(both.me(), &a);
    let stopped = Instant::now();
    let ends = fetch_all(&mut lane, wanted.clone());
    assert!(stopped.elapsed() < Duration::from_secs(5), "{:?}", stopped.elapsed());
    assert_eq!((&ends[0].id, &ends[0].now), (&a, &Ok(Progress::Cancelled)));
    assert_eq!((&ends[1].id, &ends[1].now), (&small, &Ok(Progress::Done)));
    assert!(both.rig.pc.hub.sending(both.me(), &a).is_none(), "said once, then forgotten");
    assert!(leftovers(&wanted[0].folder).is_empty());
    // The phone does not want it any more: a later one comes at once.
    let (both2, later) = (&both, both.wanted(&b));
    fetch_until(&mut lane, std::slice::from_ref(&later), |done| done > MB as u64);
    wanted = vec![Wanted { again: true, ..both2.wanted(&small) }];
    let stopped = Instant::now();
    assert_eq!(fetch_all(&mut lane, wanted)[0].now, Ok(Progress::Done));
    assert!(stopped.elapsed() < Duration::from_secs(5), "{:?}", stopped.elapsed());

    // Sync switched off.
    fetch_until(&mut lane, std::slice::from_ref(&later), |done| done > MB as u64);
    both.rig.pc.hub.set_on(false);
    let ends = fetch_all(&mut lane, vec![later.clone()]);
    assert_eq!(ends[0].now, Err(SyncError::Refused(wire::Why::Off)));
}

#[test]
fn the_pc_stops_what_it_asked_for() {
    let big = bytes(200 * MB, 9);
    let (both, (id, next)) = Both::new(|rig| {
        let path = source(rig, "a.bin", &big);
        let small = source(rig, "b.txt", b"small");
        (rig.copy_phone(files(&[path])), rig.copy_phone(files(&[small])))
    });
    let hub = both.rig.pc.hub.clone();
    assert!(hub.want(&id, &[both.me()]) && hub.want(&next, &[both.me()]));
    let mut lane = both.giving();
    let ids = [id.clone()];
    while hub.transfers().iter().find(|t| t.0 == id).unwrap().1.done < MB as u64 {
        lane.step(&ids, Duration::from_millis(1)).unwrap();
    }
    hub.cancel(&id);
    let ends = give_all(&mut lane, vec![id.clone(), next.clone()]);
    assert_eq!((&ends[0].id, &ends[0].now), (&id, &Ok(Progress::Cancelled)));
    assert_eq!(ends[1].now, Ok(Progress::Done));
    until("named", || !both.rig.pc().item(&next).unwrap().away);
    assert!(leftovers(&both.downloads()).is_empty());
}

#[test]
fn what_is_not_shared_or_grew_too_much_does_not_go() {
    let (both, (gone, grown, up)) = Both::new(|rig| {
        let gone = source(rig, "gone.txt", b"soon away");
        let grown = source(rig, "grown.txt", b"a few bytes");
        let up = source(rig, "up.txt", b"a few bytes");
        (rig.copy_pc(files(&[gone])), rig.copy_pc(files(&[grown])), rig.copy_phone(files(&[up])))
    });
    fs::remove_file(both.rig.dir.path().join("sources/gone.txt")).unwrap();
    source(&both.rig, "grown.txt", &bytes(17 * MB, 1));
    source(&both.rig, "up.txt", &bytes(17 * MB, 1));
    let hub = both.rig.pc.hub.clone();
    assert!(hub.offer(both.me(), &gone));
    let ends = fetch_all(&mut both.fetching(), vec![both.wanted(&gone), both.wanted(&grown)]);
    assert!(ends.iter().all(|m| m.now == Ok(Progress::Gone)), "{ends:?}");
    assert_eq!(hub.sending(both.me(), &gone).unwrap().state, Sending::Failed);
    assert!(hub.want(&up, &[both.me()]));
    assert_eq!(give_all(&mut both.giving(), vec![up.clone()])[0].now, Ok(Progress::Gone));
    assert_eq!(hub.transfers()[0].1.state, tether_sync::TransferState::Failed);

    // Removed from the history on the phone: the PC stops waiting for it.
    both.phone.lock().unwrap().remove(&up, tether_clip::Tab::History, both.rig.time.now()).unwrap();
    assert!(hub.want(&up, &[both.me()]));
    assert_eq!(give_all(&mut both.giving(), vec![up])[0].now, Ok(Progress::Gone));
    until("given up", || hub.transfers()[0].1.state == tether_sync::TransferState::Failed);
}

#[test]
fn many_small_files_go_without_a_wait_between_them() {
    let (both, (down, up)) = Both::new(|rig| {
        let paths: Vec<PathBuf> =
            (0..100).map(|i| source(rig, &format!("{i}.txt"), format!("file {i}").as_bytes())).collect();
        let down: Vec<String> = paths.iter().map(|p| rig.copy_pc(files(std::slice::from_ref(p)))).collect();
        (down, rig.copy_phone(files(&paths)))
    });
    for id in &down {
        assert!(both.rig.pc.hub.offer(both.me(), id));
    }
    let ends = fetch_all(&mut both.fetching(), down.iter().map(|id| both.wanted(id)).collect());
    assert_eq!(ends.len(), 100);
    for (i, id) in down.iter().enumerate() {
        assert_eq!(fs::read_to_string(&both.arrived(id)[0]).unwrap(), format!("file {i}"));
        assert_eq!(both.rig.pc.hub.sending(both.me(), id).unwrap().state, Sending::Done);
    }
    assert!(both.rig.pc.hub.want(&up, &[both.me()]));
    assert_eq!(give_all(&mut both.giving(), vec![up.clone()])[0].now, Ok(Progress::Done));
    until("named", || !both.rig.pc().item(&up).unwrap().away);
    assert_eq!(paths_of(&both.rig.pc(), &up).len(), 100);
}

#[test]
fn a_phone_that_reads_nothing_makes_the_pc_hold_no_more_than_the_window() {
    let (both, id) = Both::new(|rig| {
        let path = source(rig, "a.bin", &bytes(200 * MB, 2));
        rig.copy_pc(files(&[path]))
    });
    assert!(both.rig.pc.hub.offer(both.me(), &id));
    let mut line = both.line(false);
    line.word(&json!({ "w": "get", "n": 1, "id": id, "part": { "file": 0 }, "offset": 0, "tag": 0 })).unwrap();
    line.flush().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    let mut came = 0;
    let mut piece = vec![0; tether_link::files::PIECE];
    // Nothing is ever said back: so the PC stops by itself.
    while let Some(next) = line.next::<Value>(Duration::from_millis(700)).unwrap() {
        if let Came::Data { len, .. } = next {
            line.take(&mut piece[..len]).unwrap();
            came += len as u64;
        }
    }
    assert_eq!(came, tether_link::files::WINDOW);
}

#[test]
fn a_hostile_phone_gets_nothing_and_writes_nowhere() {
    let (both, (mine, offered)) = Both::new(|rig| {
        let path = source(rig, "a.txt", b"private");
        (rig.copy_phone(files(&[path])), rig.copy_pc(text("only text")))
    });
    let hub = both.rig.pc.hub.clone();
    let word = |line: &mut FileLine, word: Value| -> Option<Value> {
        line.word(&word).unwrap();
        match line.next::<Value>(Duration::from_secs(5)) {
            Ok(Some(Came::Word(word))) => Some(word),
            Ok(Some(Came::Data { .. })) => panic!("data"),
            _ => None,
        }
    };
    let get = |id: &str, part: Value| json!({ "w": "get", "n": 1, "id": id, "part": part, "offset": 0, "tag": 0 });
    let why = |answer: Option<Value>| answer.unwrap()["why"].as_str().unwrap().to_owned();
    let file = json!({ "file": 0 });
    for (id, part, no) in [
        ("../../etc", file.clone(), "bad"),
        (&"0".repeat(32) as &str, file.clone(), "gone"),
        (&offered, json!("text"), "bad"),
        (&offered, file.clone(), "gone"),
        (&mine, file.clone(), "gone"),
    ] {
        assert_eq!(why(word(&mut both.line(false), get(id, part.clone()))), no, "{id} {part}");
    }
    let put = |n: u32, id: &str, part: Value, total: u64| json!({ "w": "put", "n": n, "id": id, "part": part, "total": total, "tag": 1 });
    let mut line = both.line(true);
    assert_eq!(why(word(&mut line, put(1, &mine, file.clone(), 7))), "cancelled", "not asked for");
    assert!(hub.want(&mine, &[both.me()]));
    assert_eq!(why(word(&mut line, put(2, &mine, json!({ "file": 7 }), 7))), "bad");
    assert_eq!(why(word(&mut line, put(3, &mine, json!("image"), 7))), "bad");
    assert_eq!(why(word(&mut line, put(4, &mine, file.clone(), u64::MAX))), "bad");
    // More than it announced: the connection ends.
    assert_eq!(word(&mut line, put(5, &mine, file, 7)).unwrap()["from"], 0);
    line.data(5, &[1; 8]).unwrap();
    assert_eq!(word(&mut line, json!({ "w": "no", "n": 9, "why": "bad" })), None);
    until("nothing named", || leftovers(&both.downloads()).len() == 1);
    assert_eq!(fs::read_dir(both.downloads()).unwrap().count(), 1);
}

#[test]
fn a_removed_phone_loses_its_connection_for_files() {
    let (both, id) = Both::new(|rig| {
        let path = source(rig, "a.bin", &bytes(200 * MB, 2));
        rig.copy_pc(files(&[path]))
    });
    let wanted = [both.wanted(&id)];
    let mut lane = both.fetching();
    fetch_until(&mut lane, &wanted, |done| done > 0);
    both.server.remove_phone(both.me()).unwrap();
    let ended = (0..200).find_map(|_| lane.step(&wanted, STEP).err());
    assert!(matches!(ended, Some(SyncError::Link(_))), "{ended:?}");
    assert!(Path::new(&both.incoming()).exists());
}
