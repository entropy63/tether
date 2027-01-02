//! How fast files cross, over a line with a delay. Run by hand, in a release build:
//! `cargo test --release -p tether-sync --test speed -- --ignored --nocapture --test-threads 1`

mod common;
#[path = "../../tether-link/tests/slow/mod.rs"]
mod slow;

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use serde_json::Value;
use slow::{Cost, Counting, Line};
use tether_clip::{Device, Limits, Store};
use tether_link::files::Felt;
use tether_link::server::{FileWork, Handler, Server, ServerOptions};
use tether_link::{client, Command, CommandError, Fingerprint, Identity, PhoneStore, Session, State, WakeTarget};
use tether_sync::{FetchLane, GiveLane, Hub, Library, Moved, Progress, Wanted};

#[global_allocator]
static COUNTING: Counting = Counting;

const MB: usize = 1024 * 1024;
const LINES: [(u64, u64); 10] =
    [(0, 1000), (2, 1000), (5, 1000), (10, 1000), (30, 1000), (0, 300), (2, 300), (5, 300), (10, 300), (30, 300)];

/// The PC, and what its thread for a connection has cost from its first message to its last.
struct Pc {
    hub: Arc<Hub<PcLibrary>>,
    time: Time,
    cost: Arc<Mutex<Option<(std::thread::ThreadId, Cost, Cost)>>>,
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
        let here = std::thread::current().id();
        let mut cost = self.cost.lock().unwrap();
        if cost.as_ref().is_none_or(|c| c.0 != here) {
            *cost = Some((here, Cost::now(), Cost::now()));
        }
        let reply = self.hub.handle(phone, body, move || time.now()).0;
        if let Some(cost) = cost.as_mut() {
            cost.2 = Cost::now();
        }
        Some(reply)
    }
    fn files(&self, phone: Fingerprint, up: bool) -> Option<FileWork> {
        let (hub, cost) = (self.hub.clone(), self.cost.clone());
        Some(Box::new(move |line| {
            let before = Cost::now();
            let done = hub.lane(phone, up, line, &|_| ());
            *cost.lock().unwrap() = Some((std::thread::current().id(), before, Cost::now()));
            done
        }))
    }
}

struct PhoneLibrary(Arc<Mutex<Store>>);

impl Library for PhoneLibrary {
    fn with_store(&self, work: &mut dyn FnMut(&mut Store)) -> bool {
        work(&mut self.0.lock().unwrap());
        true
    }
    fn limits(&self) -> Limits {
        LIMITS
    }
}

struct Linked {
    server: Server,
    identity: Identity,
    pc: Fingerprint,
    cost: Arc<Mutex<Option<(std::thread::ThreadId, Cost, Cost)>>>,
}

impl Linked {
    fn session(&self, line: Line) -> Session {
        self.through(slow::over(self.server.port(), line))
    }

    /// Over a line that others use too.
    fn through(&self, port: u16) -> Session {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let mut session = Session::connect(&self.identity, self.pc, address).unwrap();
        session.info().unwrap();
        session
    }
}

fn link_up(rig: &Rig) -> Linked {
    let (pc, identity) = (Identity::generate().unwrap(), Identity::generate().unwrap());
    let phones = Arc::new(Mutex::new(PhoneStore::load(rig.dir.path().join("phones.json"))));
    let cost = Arc::default();
    let handler = Pc { hub: rig.pc.hub.clone(), time: rig.time.clone(), cost: Arc::clone(&cost) };
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &pc, phones, Arc::new(handler)).unwrap();
    let code = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
    client::pair(&identity, &code.to_text(), "Test phone").unwrap();
    Linked { server, identity, pc: pc.fingerprint(), cost }
}

/// `count` files of `size` bytes each, as items of at most 100.
fn sources(rig: &Rig, folder: &str, count: usize, size: usize) -> Vec<Vec<PathBuf>> {
    let data = bytes(size, 7);
    let all: Vec<PathBuf> =
        (0..count).map(|i| write(&rig.dir.path().join(folder), &format!("{i}.bin"), &data)).collect();
    all.chunks(100).map(<[PathBuf]>::to_vec).collect()
}

struct Run {
    seconds: f64,
    bytes: usize,
    cost: Cost,
}

impl Run {
    fn speed(&self) -> f64 {
        self.bytes as f64 / 1e6 / self.seconds
    }
    fn print(&self, what: &str, line: (u64, u64)) {
        let gb = self.bytes as f64 / 1e9;
        println!(
            "| {what} | {} ms | {} | {:.1} MB | {:.2} s | {:.1} MB/s | {:.2} s/GB | {:.0}/MB | {:.1} |",
            line.0,
            line.1,
            self.bytes as f64 / 1e6,
            self.seconds,
            self.speed(),
            self.cost.processor.as_secs_f64() / gb,
            self.cost.allocations as f64 / (self.bytes as f64 / 1e6),
            self.cost.allocated as f64 / self.bytes as f64,
        );
    }
}

fn old_way(line: (u64, u64), down: bool, count: usize, size: usize) -> Run {
    let mut rig = rig();
    let linked = link_up(&rig);
    let mut ids = Vec::new();
    for paths in sources(&rig, "from", count, size) {
        let what = files(&paths);
        ids.push(if down { rig.copy_pc(what) } else { rig.copy_phone(what) });
    }
    rig.sync_over(&mut linked.session(Line::new(0, 0))).unwrap();
    let mut session = linked.session(Line::new(line.0, line.1));
    let into = rig.dir.path().join("phone-downloads");
    let started = Instant::now();
    for id in &ids {
        if !down {
            assert!(rig.pc.hub.want(id, &[linked.identity.fingerprint()]));
        }
        loop {
            let step = match down {
                true => download(&mut rig, &mut session, id, &into),
                false => upload(&mut rig, &mut session, id),
            };
            match step.unwrap() {
                Progress::Done => break,
                Progress::Going { .. } => {}
                other => panic!("{other:?}"),
            }
        }
    }
    let seconds = started.elapsed().as_secs_f64();
    let cost = linked.cost.lock().unwrap().map(|c| c.2.since(c.1)).unwrap_or_default();
    Run { seconds, bytes: count * size, cost }
}

/// The phone's history behind a lock, as the app has it, and what it asks for.
fn phone_library(rig: &mut Rig) -> Arc<PhoneLibrary> {
    let empty = open(rig.dir.path().join("empty"), Device::Phone);
    Arc::new(PhoneLibrary(Arc::new(Mutex::new(std::mem::replace(&mut rig.phone.store, empty)))))
}

fn all_over(mut left: Vec<String>, mut step: impl FnMut(&[String]) -> Vec<Moved>) {
    while !left.is_empty() {
        for moved in step(&left) {
            match moved.now.unwrap() {
                Progress::Done => left.retain(|id| *id != moved.id),
                Progress::Going { .. } => {}
                other => panic!("{other:?}"),
            }
        }
    }
}

const STEP: Duration = Duration::from_millis(250);

/// From the connection on, which is made anew for each run, until the other side has all files
/// under their names.
fn carry(rig: &Rig, line: tether_link::files::FileLine, lib: Arc<PhoneLibrary>, ids: &[String], down: bool) {
    if down {
        let into = rig.dir.path().join("phone-downloads");
        let wanted = |id: &String| Wanted { id: id.clone(), folder: into.join(id), again: false };
        let mut lane = FetchLane::new(line, lib);
        all_over(ids.to_vec(), |ids| lane.step(&ids.iter().map(wanted).collect::<Vec<_>>(), STEP).unwrap());
    } else {
        let mut lane = GiveLane::new(line, lib);
        all_over(ids.to_vec(), |ids| lane.step(ids, STEP).unwrap());
        while ids.iter().any(|id| rig.pc().item(id).unwrap().away) {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn new_way(line: (u64, u64), down: bool, count: usize, size: usize) -> Run {
    let mut rig = rig();
    let linked = link_up(&rig);
    let mut ids = Vec::new();
    for paths in sources(&rig, "from", count, size) {
        let what = files(&paths);
        ids.push(if down { rig.copy_pc(what) } else { rig.copy_phone(what) });
    }
    rig.sync_over(&mut linked.session(Line::new(0, 0))).unwrap();
    let lib = phone_library(&mut rig);
    let session = linked.session(Line::new(line.0, line.1));
    for id in ids.iter().filter(|_| !down) {
        assert!(rig.pc.hub.want(id, &[linked.identity.fingerprint()]));
    }
    *linked.cost.lock().unwrap() = None;
    let started = Instant::now();
    carry(&rig, session.files(!down).unwrap(), lib, &ids, down);
    let seconds = started.elapsed().as_secs_f64();
    let cost = loop {
        // The PC's thread hears that the phone has gone.
        if let Some(cost) = *linked.cost.lock().unwrap() {
            break cost.2.since(cost.1);
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    Run { seconds, bytes: count * size, cost }
}

const HEAD: &str = "| way | delay | Mbit/s | size | time | speed | PC processor | PC allocations | bytes allocated per byte |\n|---|---|---|---|---|---|---|---|---|";

#[test]
#[ignore = "measures"]
fn the_old_way() {
    println!("{HEAD}");
    for line in LINES {
        // It goes by the delay alone: fewer bytes where each takes longer.
        let size = [200, 200, 100, 50, 20][[0, 2, 5, 10, 30].iter().position(|d| *d == line.0).unwrap()] * MB;
        for (down, name) in [(true, "to the phone"), (false, "to the PC")] {
            old_way(line, down, 1, size).print(&format!("old, one file, {name}"), line);
        }
    }
    for line in [(2, 1000), (5, 1000), (30, 1000)] {
        for (down, name) in [(true, "to the phone"), (false, "to the PC")] {
            old_way(line, down, 200, 20_000).print(&format!("old, 200 small files, {name}"), line);
        }
    }
}

#[test]
#[ignore = "measures"]
fn the_new_way() {
    println!("{HEAD}");
    for line in LINES {
        for (down, name) in [(true, "to the phone"), (false, "to the PC")] {
            new_way(line, down, 1, 200 * MB).print(&format!("new, one file, {name}"), line);
        }
    }
    for line in [(2, 1000), (5, 1000), (30, 1000)] {
        for (down, name) in [(true, "to the phone"), (false, "to the PC")] {
            new_way(line, down, 200, 20_000).print(&format!("new, 200 small files, {name}"), line);
        }
    }
}

/// How long a small question waits for its answer while a file fills the same line, as a
/// movement of the finger would.
#[test]
#[ignore = "measures"]
fn a_finger_beside_a_file() {
    println!("| line | the file | question, middle | slowest of 100 | the file's speed |\n|---|---|---|---|---|");
    for (ms, mbits) in [(5, 1000), (5, 300)] {
        for way in ["none", "old way", "new way, nobody touches", "new way, gives way"] {
            let mut rig = rig();
            let linked = link_up(&rig);
            let ids: Vec<String> = sources(&rig, "from", 1, 200 * MB).iter().map(|p| rig.copy_pc(files(p))).collect();
            rig.sync_over(&mut linked.session(Line::new(0, 0))).unwrap();
            let port = slow::over(linked.server.port(), Line::new(ms, mbits));
            let (mut finger, mut carrier) = (linked.through(port), linked.through(port));
            let felt = (way == "new way, gives way").then(Felt::new);
            let over = std::sync::atomic::AtomicBool::new(way == "none");
            let (mut waits, mut speed) = (Vec::new(), 0.0);
            std::thread::scope(|scope| {
                let over = &over;
                let file = (way != "none").then(|| {
                    scope.spawn(move || {
                        let started = Instant::now();
                        let mut bytes = 200 * MB;
                        if way == "old way" {
                            let into = rig.dir.path().join("phone-downloads");
                            loop {
                                match download(&mut rig, &mut carrier, &ids[0], &into).unwrap() {
                                    Progress::Going { done, .. } if started.elapsed().as_secs() >= 4 => {
                                        bytes = done as usize;
                                        break;
                                    }
                                    Progress::Done => break,
                                    _ => {}
                                }
                            }
                        } else {
                            let lib = phone_library(&mut rig);
                            carry(&rig, carrier.files(false).unwrap(), lib, &ids, true);
                        }
                        over.store(true, std::sync::atomic::Ordering::SeqCst);
                        bytes as f64 / 1e6 / started.elapsed().as_secs_f64()
                    })
                });
                // The file is under way by then.
                std::thread::sleep(Duration::from_millis(300));
                while waits.len() < 100 && (way == "none" || !over.load(std::sync::atomic::Ordering::SeqCst)) {
                    let asked = Instant::now();
                    finger.state().unwrap();
                    waits.push(asked.elapsed());
                    std::thread::sleep(Duration::from_millis(8));
                }
                speed = file.map_or(0.0, |f| f.join().unwrap());
            });
            drop(felt);
            waits.sort();
            let ms_of = |d: Duration| d.as_secs_f64() * 1e3;
            println!(
                "| {ms} ms, {mbits} Mbit/s | {way} | {:.1} ms | {:.1} ms | {speed:.1} MB/s |",
                ms_of(waits[waits.len() / 2]),
                ms_of(*waits.last().unwrap()),
            );
        }
    }
}

/// The same over and over: what takes longer now and then is the disk.
#[test]
#[ignore = "measures"]
fn small_files_again_and_again() {
    println!("{HEAD}");
    for _ in 0..6 {
        for (down, name) in [(true, "to the phone"), (false, "to the PC")] {
            new_way((5, 1000), down, 200, 20_000).print(&format!("new, 200 small files, {name}"), (5, 1000));
            old_way((5, 1000), down, 200, 20_000).print(&format!("old, 200 small files, {name}"), (5, 1000));
        }
    }
}

/// Both sides have the same 5,000 texts, by the old rules. What the update makes of it.
#[test]
#[ignore = "measures"]
fn the_first_round_by_stamps() {
    let mut rig = rig();
    rig.pc().hurry();
    rig.phone.store.hurry();
    for n in 0..5_000 {
        rig.copy_pc(text(&format!("made-up text number {n}")));
    }
    let mut round = |name: &str, old: bool| {
        let mut link = Direct { old, ..rig.channel() };
        let start = Instant::now();
        rig.sync_over(&mut link).unwrap();
        println!("{name}: {:.2} s, {} messages", start.elapsed().as_secs_f32(), link.calls);
    };
    round("all texts to the phone, by time", true);
    round("all compared by stamps", false);
    round("nothing new", false);
}
