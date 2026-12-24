//! The phone side against the PC side over real sockets on this machine, with a
//! fake PC: nothing sleeps, shuts down or changes.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tether_link::client::{self, LinkError};
use tether_link::server::{Handler, Server, ServerOptions};
use tether_link::types::{Request, Response};
use tether_link::{Command, CommandError, Fingerprint, Identity, PairCode, PhoneStore, Session, State, WakeTarget};

#[derive(Default)]
struct FakePc {
    ran: Mutex<Vec<Command>>,
    synced: Mutex<Vec<Fingerprint>>,
}

impl Handler for FakePc {
    fn state(&self) -> State {
        let volume = self.ran.lock().unwrap().iter().rev().find_map(|c| match c {
            Command::SetVolume { percent } => Some(*percent),
            _ => None,
        });
        State { volume: Some(volume.unwrap_or(50)), ..State::default() }
    }
    fn run(&self, command: &Command) -> Result<(), CommandError> {
        if matches!(command, Command::SetLights { .. }) {
            return Err(CommandError::Unavailable);
        }
        self.ran.lock().unwrap().push(command.clone());
        Ok(())
    }
    fn approve_pairing(&self, name: &str) -> bool {
        name != "not this one"
    }
    fn sync(&self, phone: Fingerprint, body: Value) -> Option<Value> {
        if body == json!("no sync") {
            return None;
        }
        // Longer than a normal reply may take.
        if body == json!("wait") {
            std::thread::sleep(Duration::from_secs(9));
        }
        self.synced.lock().unwrap().push(phone);
        Some(json!({ "echo": body }))
    }
    fn pc_name(&self) -> String {
        "Test-PC".into()
    }
    fn wake_targets(&self, _reached: Ipv4Addr) -> Vec<WakeTarget> {
        vec![WakeTarget { mac: "aa:bb:cc:dd:ee:ff".into(), broadcast: "192.168.1.255".into() }]
    }
}

struct Rig {
    _dir: tempfile::TempDir,
    pc: Arc<FakePc>,
    store: Arc<Mutex<PhoneStore>>,
    server: Server,
    identity: Identity,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let pc = Arc::new(FakePc::default());
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("phones.json"))));
    let identity = Identity::generate().unwrap();
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &identity, store.clone(), pc.clone()).unwrap();
    Rig { _dir: dir, pc, store, server, identity }
}

impl Rig {
    fn code(&self) -> PairCode {
        self.server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap()
    }
    fn address(&self) -> SocketAddr {
        SocketAddr::from((Ipv4Addr::LOCALHOST, self.server.port()))
    }
}

#[test]
fn pair_then_control() {
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "Galaxy S23 Ultra").unwrap();
    assert_eq!(record.name, "Test-PC");
    assert_eq!(record.wake[0].mac, "aa:bb:cc:dd:ee:ff");
    assert_eq!(rig.store.lock().unwrap().phones()[0].name, "Galaxy S23 Ultra");

    let mut session = Session::open(&phone, &record).unwrap();
    assert_eq!(session.info().unwrap().pc_name, "Test-PC");
    assert_eq!(session.run(Command::SetVolume { percent: 30 }).unwrap().volume, Some(30));
    assert_eq!(session.state().unwrap().volume, Some(30));
    session.run(Command::Lock).unwrap();
    assert_eq!(*rig.pc.ran.lock().unwrap(), vec![Command::SetVolume { percent: 30 }, Command::Lock]);
}

#[test]
fn an_unpaired_phone_can_do_nothing() {
    let rig = rig();
    let stranger = Identity::generate().unwrap();
    for request in [Request::Hello, Request::GetState, Request::Run { command: Command::ShutDown }] {
        let mut session = Session::connect(&stranger, rig.identity.fingerprint(), rig.address()).unwrap();
        assert_eq!(session.request(request).unwrap_err(), LinkError::NotPaired);
        // and the connection is closed, not left open for guessing
        assert_eq!(session.state().unwrap_err(), LinkError::Unreachable);
    }
    assert!(rig.pc.ran.lock().unwrap().is_empty());
}

#[test]
fn pairing_needs_a_shown_code_and_the_right_secret() {
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let pair = |secret: &str| {
        let mut s = Session::connect(&phone, rig.identity.fingerprint(), rig.address()).unwrap();
        s.request(Request::Pair { secret: secret.into(), name: "x".into() }).map(|_| ())
    };
    // no code shown
    assert_eq!(pair("anything").unwrap_err(), LinkError::CodeExpired);
    let code = rig.code();
    assert_eq!(pair("wrong").unwrap_err(), LinkError::BadCode);
    rig.server.close_pairing();
    assert_eq!(pair(&code.secret).unwrap_err(), LinkError::CodeExpired);
    assert!(rig.store.lock().unwrap().phones().is_empty());
}

#[test]
fn a_code_works_once() {
    let rig = rig();
    let text = rig.code().to_text();
    client::pair(&Identity::generate().unwrap(), &text, "first").unwrap();
    let second = client::pair(&Identity::generate().unwrap(), &text, "second");
    assert_eq!(second.unwrap_err(), LinkError::CodeExpired);
    assert_eq!(rig.store.lock().unwrap().phones().len(), 1);
}

#[test]
fn the_person_at_the_pc_can_say_no() {
    let rig = rig();
    let text = rig.code().to_text();
    let phone = Identity::generate().unwrap();
    assert_eq!(client::pair(&phone, &text, "not this one").unwrap_err(), LinkError::Declined);
    assert!(rig.store.lock().unwrap().phones().is_empty());
    // the code is used up all the same
    assert_eq!(client::pair(&phone, &text, "x").unwrap_err(), LinkError::CodeExpired);
}

#[test]
fn a_trickling_caller_is_cut_off() {
    let rig = rig();
    let mut slow = TcpStream::connect(rig.address()).unwrap();
    // The start of a TLS record, one byte at a time, for longer than the limit.
    let started = std::time::Instant::now();
    let mut bytes = [0x16u8, 0x03, 0x01, 0x40, 0x00].into_iter().chain(std::iter::repeat(0));
    let cut = loop {
        std::thread::sleep(Duration::from_secs(1));
        if slow.write_all(&[bytes.next().unwrap()]).is_err() {
            break true;
        }
        if started.elapsed() > Duration::from_secs(16) {
            break false;
        }
    };
    assert!(cut, "still connected after {:?}", started.elapsed());
}

#[test]
fn the_phone_refuses_a_different_pc() {
    let rig = rig();
    let other = Identity::generate().unwrap();
    let phone = Identity::generate().unwrap();
    let result = Session::connect(&phone, other.fingerprint(), rig.address());
    assert_eq!(result.err(), Some(LinkError::WrongPc));
}

#[test]
fn removing_a_phone_cuts_it_off_at_once() {
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "p").unwrap();
    let mut session = Session::open(&phone, &record).unwrap();
    session.state().unwrap();
    assert!(rig.server.is_connected(phone.fingerprint()));
    assert!(rig.server.remove_phone(phone.fingerprint()).unwrap());
    assert!(session.run(Command::Sleep).is_err());
    let mut again = Session::open(&phone, &record).unwrap();
    assert_eq!(again.state().unwrap_err(), LinkError::NotPaired);
    assert!(rig.pc.ran.lock().unwrap().is_empty());
}

#[test]
fn out_of_range_and_unavailable_commands_are_refused() {
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "p").unwrap();
    let mut session = Session::open(&phone, &record).unwrap();
    let invalid = LinkError::Command(CommandError::Invalid);
    assert_eq!(session.run(Command::SetVolume { percent: 101 }).unwrap_err(), invalid);
    let zero = Command::StartTimer { minutes: 0, then: tether_link::TimerAction::Sleep };
    assert_eq!(session.run(zero).unwrap_err(), invalid);
    assert_eq!(
        session.run(Command::SetLights { on: true }).unwrap_err(),
        LinkError::Command(CommandError::Unavailable)
    );
    // a refused command does not end the connection
    session.state().unwrap();
    assert!(rig.pc.ran.lock().unwrap().is_empty());
}

#[test]
fn text_that_is_not_tls_gets_nothing_and_the_server_carries_on() {
    let rig = rig();
    let mut raw = TcpStream::connect(rig.address()).unwrap();
    raw.write_all(b"GET /shutdown HTTP/1.1\r\n\r\n").unwrap();
    raw.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut got = Vec::new();
    let _ = raw.read_to_end(&mut got);
    assert!(got.len() < 16, "at most a TLS alert");
    let phone = Identity::generate().unwrap();
    client::pair(&phone, &rig.code().to_text(), "p").unwrap();
    assert!(rig.pc.ran.lock().unwrap().is_empty());
}

#[test]
fn idle_strangers_cannot_lock_the_paired_phone_out() {
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "p").unwrap();
    let _strangers: Vec<_> = (0..20).map(|_| TcpStream::connect(rig.address()).unwrap()).collect();
    let mut session = Session::open(&phone, &record).unwrap();
    session.state().unwrap();
}

#[test]
fn discovery_finds_a_pc_that_moved() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("phones.json"))));
    let identity = Identity::generate().unwrap();
    let discovery_port = 40000 + (std::process::id() % 20000) as u16;
    let options = ServerOptions { port: 0, discovery_port, loopback_only: true };
    let server = Server::start(options, &identity, store, Arc::new(FakePc::default())).unwrap();
    let phone = Identity::generate().unwrap();
    let code = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
    let mut record = client::pair(&phone, &code.to_text(), "p").unwrap();
    // The stored address and port are now wrong.
    record.port = 1;
    record.last = Some(SocketAddr::from((Ipv4Addr::LOCALHOST, 1)));
    let mut session = Session::open_via(&phone, &record, &[Ipv4Addr::LOCALHOST], discovery_port).unwrap();
    assert_eq!(session.address.port(), server.port());
    session.state().unwrap();
}

#[test]
fn a_repeated_message_number_is_refused() {
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "p").unwrap();
    let mut session = Session::open(&phone, &record).unwrap();
    session.run(Command::Lock).unwrap();
    session.repeat_last_number();
    assert_eq!(session.run(Command::Lock).unwrap_err(), LinkError::Protocol);
    assert_eq!(rig.pc.ran.lock().unwrap().len(), 1);
}

#[test]
fn a_paired_phone_can_sync_and_wait_for_the_answer() {
    let rig = rig();
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &rig.code().to_text(), "p").unwrap();
    let mut session = Session::open(&phone, &record).unwrap();
    let answer = session.sync(json!({ "since": 4 }), Duration::ZERO).unwrap();
    assert_eq!(answer, json!({ "echo": { "since": 4 } }));
    let held = session.sync(json!("wait"), Duration::from_secs(5)).unwrap();
    assert_eq!(held, json!({ "echo": "wait" }));
    let none = session.sync(json!("no sync"), Duration::ZERO);
    assert_eq!(none.unwrap_err(), LinkError::Command(CommandError::Unavailable));
    // and the connection still works
    session.state().unwrap();
    assert_eq!(*rig.pc.synced.lock().unwrap(), vec![phone.fingerprint(); 2]);
}

#[test]
fn an_unpaired_phone_cannot_sync() {
    let rig = rig();
    let stranger = Identity::generate().unwrap();
    let mut session = Session::connect(&stranger, rig.identity.fingerprint(), rig.address()).unwrap();
    assert_eq!(session.sync(json!({}), Duration::ZERO).unwrap_err(), LinkError::NotPaired);
    assert!(rig.pc.synced.lock().unwrap().is_empty());
}

#[test]
fn what_is_synced_never_shows_in_debug_text() {
    let request = Request::Sync { body: json!("hunter2") };
    let response = Response::Sync { body: json!("hunter2") };
    assert_eq!(format!("{request:?} {response:?}"), "Sync Sync");
}

#[test]
fn dropping_the_server_stops_listening() {
    let rig = rig();
    let address = rig.address();
    drop(rig.server);
    let after = TcpStream::connect_timeout(&address, Duration::from_millis(500));
    assert!(after.is_err());
}
