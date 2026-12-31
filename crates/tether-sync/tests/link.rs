//! The same, over the real encrypted link on this machine.

mod common;

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use serde_json::Value;
use tether_clip::Tab;
use tether_link::server::{Handler, Server, ServerOptions};
use tether_link::{client, Command, CommandError, Fingerprint, Identity, PhoneStore, Session, State, WakeTarget};
use tether_sync::{Hub, LinkError, SyncError};

struct Pc {
    hub: Arc<Hub<PcLibrary>>,
    time: Time,
    drop_replies: Arc<AtomicBool>,
}

impl Handler for Pc {
    fn state(&self) -> State {
        State::default()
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
        let reply = self.hub.handle(phone, body, move || time.now()).0;
        (!self.drop_replies.load(Ordering::SeqCst)).then_some(reply)
    }
}

struct Linked {
    server: Server,
    identity: Identity,
    pc: Fingerprint,
    drop_replies: Arc<AtomicBool>,
}

impl Linked {
    fn session(&self) -> Session {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.server.port()));
        let mut session = Session::connect(&self.identity, self.pc, address).unwrap();
        session.info().unwrap();
        session
    }
}

fn link_up(rig: &Rig) -> Linked {
    let identity_pc = Identity::generate().unwrap();
    let identity = Identity::generate().unwrap();
    let phones = Arc::new(Mutex::new(PhoneStore::load(rig.dir.path().join("phones.json"))));
    let drop_replies = Arc::new(AtomicBool::new(false));
    let handler = Arc::new(Pc { hub: rig.pc.hub.clone(), time: rig.time.clone(), drop_replies: drop_replies.clone() });
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &identity_pc, phones, handler).unwrap();
    let code = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
    client::pair(&identity, &code.to_text(), "Test phone").unwrap();
    Linked { server, identity, pc: identity_pc.fingerprint(), drop_replies }
}

#[test]
fn two_histories_sync_over_the_link() {
    let mut rig = rig();
    let linked = link_up(&rig);
    let long = "x".repeat(200_000);
    rig.copy_pc(text(&long));
    rig.copy_pc(image(1_500_000, 3));
    rig.copy_phone(text("from the phone"));
    rig.copy_phone(image(900_000, 4));
    let mut session = linked.session();
    let started = Instant::now();
    rig.sync_over(&mut session).unwrap();
    println!("2.6 MB of content over the link: {:?}", started.elapsed());
    rig.assert_same();
    assert_eq!(rig.phone.store.len(), 4);
}

#[test]
fn a_waiting_phone_hears_of_a_new_copy_at_once() {
    let mut rig = rig();
    let linked = link_up(&rig);
    let mut session = linked.session();
    rig.sync_over(&mut session).unwrap();

    let hub = rig.pc.hub.clone();
    let store = rig.pc.store.clone();
    let time = rig.time.clone();
    let copier = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        time.pass(1000);
        store.lock().unwrap().add(text("just now"), time.now()).unwrap();
        hub.changed();
    });
    let time = rig.time.clone();
    let started = Instant::now();
    let news = rig.phone.replica.waiter().wait(&mut session, 30, &move || time.now()).unwrap();
    let waited = started.elapsed();
    copier.join().unwrap();
    assert!(news.changes);
    assert!(waited >= Duration::from_millis(250) && waited < Duration::from_secs(3), "{waited:?}");
    rig.sync_over(&mut session).unwrap();
    assert_eq!(previews(&rig.phone.store, Tab::History), ["just now"]);

    // With nothing new it answers when the time is up.
    let time = rig.time.clone();
    let started = Instant::now();
    let news = rig.phone.replica.waiter().wait(&mut session, 1, &move || time.now()).unwrap();
    assert!(!news.changes && news.wanted.is_empty());
    assert!(started.elapsed() >= Duration::from_millis(900));
}

#[test]
fn a_dropped_connection_is_an_error_and_the_next_one_finishes() {
    let mut rig = rig();
    let linked = link_up(&rig);
    rig.copy_pc(text("one"));
    rig.copy_phone(text("two"));
    linked.drop_replies.store(true, Ordering::SeqCst);
    let mut session = linked.session();
    let lost = rig.sync_over(&mut session);
    assert!(matches!(lost, Err(SyncError::Link(_))), "{lost:?}");
    linked.drop_replies.store(false, Ordering::SeqCst);
    let mut session = linked.session();
    rig.sync_over(&mut session).unwrap();
    rig.assert_same();
}

#[test]
fn a_removed_phone_gets_nothing() {
    let mut rig = rig();
    let linked = link_up(&rig);
    let mut session = linked.session();
    rig.sync_over(&mut session).unwrap();
    linked.server.remove_phone(linked.identity.fingerprint()).unwrap();
    rig.copy_pc(text("after removal"));
    let refused = rig.sync_over(&mut session);
    assert!(matches!(refused, Err(SyncError::Link(LinkError::Unreachable | LinkError::NotPaired))), "{refused:?}");
    assert_eq!(rig.phone.store.len(), 0);
}
