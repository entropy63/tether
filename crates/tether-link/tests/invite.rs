//! A paired phone shows the code, and lets another device in: real connections on this
//! machine, two pretend phones and a pretend PC.

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tether_link::client::{self, LinkError, PcRecord};
use tether_link::server::{Handler, Server, ServerOptions};
use tether_link::types::{InviteEnd, InviteNo, InviteNow, PcInfo, Refusal, Request, Response};
use tether_link::{Command, CommandError, Fingerprint, Identity, PairCode, PhoneStore, Session, State, WakeTarget};

#[derive(Default)]
struct FakePc {
    /// The names the person at the PC was asked about.
    asked: Mutex<Vec<String>>,
    /// While set, that person has not answered.
    thinks: AtomicBool,
    /// Answers as a PC that knows nothing of codes on phones.
    old: AtomicBool,
    ran: Mutex<Vec<Command>>,
}

impl Handler for FakePc {
    fn state(&self) -> State {
        State { volume: Some(50), ..State::default() }
    }
    fn run(&self, command: &Command) -> Result<(), CommandError> {
        self.ran.lock().unwrap().push(command.clone());
        Ok(())
    }
    fn pc_name(&self) -> String {
        "My-PC".into()
    }
    fn wake_targets(&self, _: Ipv4Addr) -> Vec<WakeTarget> {
        Vec::new()
    }
    fn approve_pairing(&self, name: &str) -> bool {
        self.asked.lock().unwrap().push(name.into());
        while self.thinks.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }
    fn may_invite(&self) -> bool {
        !self.old.load(Ordering::SeqCst)
    }
    fn invite_addresses(&self) -> Vec<Ipv4Addr> {
        vec![Ipv4Addr::LOCALHOST]
    }
}

struct Rig {
    _dir: tempfile::TempDir,
    pc: Arc<FakePc>,
    store: Arc<Mutex<PhoneStore>>,
    server: Server,
    phone: Identity,
    record: PcRecord,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let pc = Arc::new(FakePc::default());
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("phones.json"))));
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &Identity::generate().unwrap(), store.clone(), pc.clone()).unwrap();
    let phone = Identity::generate().unwrap();
    let code = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
    let record = client::pair(&phone, &code.to_text(), "Phone").unwrap();
    pc.asked.lock().unwrap().clear();
    Rig { _dir: dir, pc, store, server, phone, record }
}

type Joins = JoinHandle<Result<PcRecord, LinkError>>;

/// Another device scans the code.
fn joins(code: &PairCode, name: &'static str) -> (Fingerprint, Joins) {
    let device = Identity::generate().unwrap();
    let (id, code) = (device.fingerprint(), code.to_text());
    (id, std::thread::spawn(move || client::pair(&device, &code, name)))
}

fn asks(session: &mut Session) -> u64 {
    match session.invite_wait(10).unwrap() {
        InviteNow::Asks { id, .. } => id,
        other => panic!("{other:?}"),
    }
}

fn over(why: InviteEnd) -> InviteNow {
    InviteNow::Over { why }
}

fn until(what: impl Fn() -> bool) {
    let start = Instant::now();
    while !what() {
        assert!(start.elapsed() < Duration::from_secs(5), "it did not happen");
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl Rig {
    fn connect(&self) -> Session {
        Session::open(&self.phone, &self.record).unwrap()
    }
    /// The phone's page with a code on it.
    fn shows(&self) -> (Session, PairCode) {
        let mut session = self.connect();
        let (code, secs) = session.invite().unwrap().unwrap();
        assert_eq!(secs, 120);
        (session, code)
    }
    /// Another device, paired at the PC.
    fn second(&self, name: &str) -> (Identity, PcRecord) {
        let device = Identity::generate().unwrap();
        let code = self.server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
        let record = client::pair(&device, &code.to_text(), name).unwrap();
        self.pc.asked.lock().unwrap().clear();
        (device, record)
    }
    fn names(&self) -> Vec<String> {
        self.store.lock().unwrap().phones().iter().map(|p| p.name.clone()).collect()
    }
    fn is_paired(&self, id: Fingerprint) -> bool {
        self.store.lock().unwrap().is_paired(id)
    }
    fn is_over(&self, code: &PairCode) {
        let (id, late) = joins(code, "Tablet");
        assert_eq!(late.join().unwrap().unwrap_err(), LinkError::CodeExpired);
        assert!(!self.is_paired(id));
    }
}

#[test]
fn a_phone_adds_a_tablet_which_then_controls_the_pc() {
    let rig = rig();
    assert_eq!(rig.connect().state().unwrap().invite, Some(true));
    let (mut session, code) = rig.shows();
    let tablet = Identity::generate().unwrap();
    let (scans, text) = (Identity::from_bytes(&tablet.to_bytes()).unwrap(), code.to_text());
    let joining = std::thread::spawn(move || client::pair(&scans, &text, "Tablet"));
    let now = session.invite_wait(10).unwrap();
    let InviteNow::Asks { id, name, becomes, secs } = now else { panic!("{now:?}") };
    assert_eq!((name.as_str(), becomes, secs > 50), ("Tablet", None, true));
    assert!(!rig.is_paired(tablet.fingerprint()), "not before the yes");
    assert_eq!(session.invite_answer(id, true).unwrap(), InviteNow::Added { name: "Tablet".into() });
    let record = joining.join().unwrap().unwrap();
    assert_eq!(record.pc, rig.record.pc);
    // The same PC, with everything a device can do there.
    let mut there = Session::open(&tablet, &record).unwrap();
    assert_eq!(there.state().unwrap().volume, Some(50));
    there.run(Command::Lock).unwrap();
    assert_eq!(*rig.pc.ran.lock().unwrap(), [Command::Lock]);
    assert!(rig.pc.asked.lock().unwrap().is_empty(), "nobody was asked at the PC");
    let list = rig.store.lock().unwrap();
    assert_eq!(list.added_with(&list.phones()[1]).as_deref(), Some("Phone"));
    drop(list);
    // One use.
    assert_eq!(session.invite_wait(0).unwrap(), InviteNow::Added { name: "Tablet".into() });
    rig.is_over(&code);
}

#[test]
fn a_no_and_a_code_used_twice() {
    let rig = rig();
    let (mut session, code) = rig.shows();
    let (id, joining) = joins(&code, "Tablet");
    let question = asks(&mut session);
    // Used up already, while the question is open.
    rig.is_over(&code);
    assert_eq!(session.invite_answer(question, false).unwrap(), over(InviteEnd::Declined));
    assert_eq!(joining.join().unwrap().unwrap_err(), LinkError::Declined);
    assert_eq!(session.invite_answer(question, true).unwrap(), over(InviteEnd::Declined), "too late");
    assert!(!rig.is_paired(id));
    rig.is_over(&code);
    // On the same connection it can have another one.
    let (again, _) = session.invite().unwrap().unwrap();
    assert_ne!(again.secret, code.secret);
}

#[test]
fn a_name_that_is_taken_gets_a_number_and_the_phone_says_so() {
    let rig = rig();
    let (mut session, code) = rig.shows();
    let (_, joining) = joins(&code, "phone");
    let now = session.invite_wait(10).unwrap();
    let InviteNow::Asks { id, becomes, .. } = now else { panic!("{now:?}") };
    assert_eq!(becomes.as_deref(), Some("phone 2"));
    assert_eq!(session.invite_answer(id, true).unwrap(), InviteNow::Added { name: "phone 2".into() });
    joining.join().unwrap().unwrap();
    assert_eq!(rig.names(), ["Phone", "phone 2"]);
}

#[test]
fn only_a_paired_phone_gets_a_code() {
    let rig = rig();
    let stranger = Identity::generate().unwrap();
    for request in
        [Request::Invite, Request::InviteWait { secs: 0 }, Request::InviteAnswer { id: 2, allow: true }, Request::Hello]
    {
        let mut session = Session::open(&stranger, &rig.record).unwrap();
        assert_eq!(session.request(request).unwrap_err(), LinkError::NotPaired);
    }
}

#[test]
fn another_paired_phone_neither_sees_nor_answers_it() {
    let rig = rig();
    let (other, record) = rig.second("Other");
    let mut other = Session::open(&other, &record).unwrap();
    let (mut session, code) = rig.shows();
    assert_eq!(other.invite().unwrap().unwrap_err(), InviteNo::Busy);
    let (id, joining) = joins(&code, "Tablet");
    let question = asks(&mut session);
    // Nor another connection of the same phone.
    for mut other in [other, rig.connect()] {
        assert_eq!(other.invite_wait(0).unwrap(), over(InviteEnd::Replaced));
        assert_eq!(other.invite_answer(question, true).unwrap(), over(InviteEnd::Replaced));
    }
    assert!(!rig.is_paired(id));
    assert_eq!(session.invite_answer(question, false).unwrap(), over(InviteEnd::Declined));
    assert_eq!(joining.join().unwrap().unwrap_err(), LinkError::Declined);
}

#[test]
fn the_code_and_the_question_end_with_the_connection() {
    let rig = rig();
    let (session, code) = rig.shows();
    drop(session);
    until(|| rig.connect().invite().unwrap().is_ok());
    rig.is_over(&code);

    let (mut session, code) = rig.shows();
    let (id, joining) = joins(&code, "Tablet");
    asks(&mut session);
    let lost = Instant::now();
    drop(session);
    assert_eq!(joining.join().unwrap().unwrap_err(), LinkError::Declined);
    assert!(lost.elapsed() < Duration::from_secs(3) && !rig.is_paired(id));
}

/// A phone that left the network is still connected for the PC.
#[test]
fn a_phone_that_falls_silent_loses_its_code() {
    let rig = rig();
    let (_silent, code) = rig.shows();
    let (other, record) = rig.second("Other");
    drop(code);
    let (_silent_too, code) = rig.shows();
    let mut other = Session::open(&other, &record).unwrap();
    assert_eq!(other.invite().unwrap().unwrap_err(), InviteNo::Busy);
    std::thread::sleep(Duration::from_secs(10));
    rig.is_over(&code);
    assert!(other.invite().unwrap().is_ok());
}

#[test]
fn the_new_device_that_leaves_takes_the_question_with_it() {
    let rig = rig();
    let (mut session, code) = rig.shows();
    let device = Identity::generate().unwrap();
    let at = (Ipv4Addr::LOCALHOST, rig.server.port()).into();
    let mut new = Session::connect(&device, rig.record.pc, at).unwrap();
    let closer = new.closer().unwrap();
    let pair = Request::Pair { secret: code.secret.clone(), name: "Tablet".into() };
    let waiting = std::thread::spawn(move || new.request(pair).map(|_| ()));
    let question = asks(&mut session);
    closer.close();
    assert!(waiting.join().unwrap().is_err());
    until(|| rig.store.lock().unwrap().phones().len() == 1);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(session.invite_answer(question, true).unwrap(), over(InviteEnd::Left));
    assert!(!rig.is_paired(device.fingerprint()));
}

#[test]
fn the_pc_comes_before_a_phone() {
    let rig = rig();
    let open = || rig.server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
    let at_pc = open();
    let mut session = rig.connect();
    assert_eq!(session.invite().unwrap().unwrap_err(), InviteNo::Busy);
    // Also while the person there is asked. The phone cannot give that answer.
    rig.pc.thinks.store(true, Ordering::SeqCst);
    let (id, joining) = joins(&at_pc, "Tablet");
    until(|| rig.pc.asked.lock().unwrap().len() == 1);
    assert_eq!(session.invite().unwrap().unwrap_err(), InviteNo::Busy);
    for question in 0..50 {
        assert_eq!(session.invite_answer(question, true).unwrap(), over(InviteEnd::Replaced));
    }
    assert!(!rig.is_paired(id) && !joining.is_finished());
    rig.pc.thinks.store(false, Ordering::SeqCst);
    joining.join().unwrap().unwrap();
    assert!(rig.is_paired(id));

    // "Show the code" at the PC ends a phone's code, and then a phone's question.
    let (code, _) = session.invite().unwrap().unwrap();
    assert_eq!(rig.server.pairing_remaining(), None, "the page there does not take it for its own");
    rig.server.close_pairing();
    assert!(matches!(session.invite_wait(0).unwrap(), InviteNow::Open { .. }), "closing the page is nothing to it");
    open();
    assert_eq!(session.invite_wait(10).unwrap(), over(InviteEnd::Replaced));
    let (id, late) = joins(&code, "Late");
    assert_eq!(late.join().unwrap().unwrap_err(), LinkError::BadCode);
    assert!(!rig.is_paired(id));
    rig.server.close_pairing();
    let (code, _) = session.invite().unwrap().unwrap();
    let (id, joining) = joins(&code, "Third");
    let question = asks(&mut session);
    open();
    assert_eq!(joining.join().unwrap().unwrap_err(), LinkError::Declined);
    assert_eq!(session.invite_answer(question, true).unwrap(), over(InviteEnd::Replaced));
    assert!(!rig.is_paired(id));
}

#[test]
fn eight_devices_and_no_code_for_a_ninth() {
    let rig = rig();
    for n in 2..=7 {
        rig.second(&format!("Device {n}"));
    }
    let (mut session, code) = rig.shows();
    // The eighth place goes to another one while the code is open.
    let last = tether_link::PairedPhone {
        fingerprint: Fingerprint([8; 32]),
        name: "Eighth".into(),
        paired_at: 1,
        own: None,
        added_by: None,
    };
    PhoneStore::add(&rig.store, last).unwrap();
    let (id, ninth) = joins(&code, "Ninth");
    assert_eq!(ninth.join().unwrap().unwrap_err(), LinkError::Declined);
    assert_eq!(session.invite_wait(10).unwrap(), over(InviteEnd::Full));
    assert!(!rig.is_paired(id));
    assert_eq!(session.invite().unwrap().unwrap_err(), InviteNo::Full);
}

#[test]
fn a_phone_that_asks_too_often_has_to_wait() {
    let rig = rig();
    let mut session = rig.connect();
    for _ in 0..5 {
        session.invite().unwrap().unwrap();
    }
    assert_eq!(session.invite().unwrap().unwrap_err(), InviteNo::TooOften);
    // Another connection is no way around it.
    assert_eq!(rig.connect().invite().unwrap().unwrap_err(), InviteNo::TooOften);
}

#[test]
fn a_removed_phone_takes_its_code_and_its_question_with_it() {
    let rig = rig();
    let (mut session, code) = rig.shows();
    let (id, joining) = joins(&code, "Tablet");
    let question = asks(&mut session);
    rig.server.remove_phone(rig.phone.fingerprint()).unwrap();
    assert_eq!(joining.join().unwrap().unwrap_err(), LinkError::Declined);
    assert!(session.invite_answer(question, true).is_err());
    assert!(rig.names().is_empty() && !rig.is_paired(id));
}

#[test]
fn what_a_removed_phone_added_goes_with_it() {
    let rig = rig();
    let (mut session, code) = rig.shows();
    let (id, joining) = joins(&code, "Tablet");
    let question = asks(&mut session);
    session.invite_answer(question, true).unwrap();
    joining.join().unwrap().unwrap();
    let (other, _) = rig.second("Other");
    let first = rig.phone.fingerprint();
    rig.server.remove_phone(first).unwrap();
    assert_eq!(rig.names(), ["Tablet", "Other"], "alone, if the person wants that");
    let through: Vec<_> = rig.store.lock().unwrap().added_through(first).iter().map(|p| p.fingerprint).collect();
    assert_eq!(through, [id]);
    rig.server.remove_phone(id).unwrap();
    assert!(rig.is_paired(other.fingerprint()));
}

#[test]
fn old_phones_and_old_pcs_go_on_as_before() {
    // An old PC says nothing of it, and an old phone does not mind what a new one says.
    let rig = rig();
    rig.pc.old.store(true, Ordering::SeqCst);
    let state = rig.connect().state().unwrap();
    assert_eq!(state.invite, None);
    assert!(!serde_json::to_string(&state).unwrap().contains("invite"));
    assert_eq!(rig.connect().invite().unwrap().unwrap_err(), InviteNo::Unavailable);
    #[derive(serde::Deserialize)]
    struct OldState {
        volume: Option<u8>,
    }
    let new = serde_json::to_string(&State { invite: Some(true), volume: Some(3), ..State::default() }).unwrap();
    assert_eq!(serde_json::from_str::<OldState>(&new).unwrap().volume, Some(3));
    // Nothing else changed for either: what they pair with is as it was.
    let hello = serde_json::to_string(&Response::Refused { why: Refusal::Declined }).unwrap();
    assert_eq!(hello, r#"{"type":"refused","why":"declined"}"#);
    let info = PcInfo { protocol: 1, pc_name: "My-PC".into(), wake: Vec::new(), away: Vec::new() };
    assert_eq!(serde_json::to_string(&info).unwrap(), r#"{"protocol":1,"pc_name":"My-PC","wake":[]}"#);
}

#[test]
fn it_goes_over_under_these_names() {
    let sent = |r: Request| serde_json::to_string(&r).unwrap();
    assert_eq!(sent(Request::Invite), r#"{"type":"invite"}"#);
    assert_eq!(sent(Request::InviteWait { secs: 10 }), r#"{"type":"invite_wait","secs":10}"#);
    assert_eq!(sent(Request::InviteAnswer { id: 3, allow: true }), r#"{"type":"invite_answer","id":3,"allow":true}"#);
    let said = |r: Response| serde_json::to_string(&r).unwrap();
    let now = |now| said(Response::InviteNow { now });
    let code = Response::Invite { code: "tether1:x".into(), secs: 120 };
    assert_eq!(said(code), r#"{"type":"invite","code":"tether1:x","secs":120}"#);
    assert_eq!(said(Response::NoInvite { why: InviteNo::TooOften }), r#"{"type":"no_invite","why":"too_often"}"#);
    assert_eq!(now(InviteNow::Open { secs: 9 }), r#"{"type":"invite_now","now":{"is":"open","secs":9}}"#);
    let asks = |becomes| InviteNow::Asks { id: 3, name: "Tablet".into(), becomes, secs: 60 };
    assert_eq!(
        now(asks(Some("Tablet 2".into()))),
        r#"{"type":"invite_now","now":{"is":"asks","id":3,"name":"Tablet","becomes":"Tablet 2","secs":60}}"#
    );
    assert!(!now(asks(None)).contains("becomes"));
    let added = InviteNow::Added { name: "Tablet".into() };
    assert_eq!(now(added), r#"{"type":"invite_now","now":{"is":"added","name":"Tablet"}}"#);
    let ended = r#"{"type":"invite_now","now":{"is":"over","why":"no_answer"}}"#;
    assert_eq!(now(over(InviteEnd::NoAnswer)), ended);
    // Reasons of a newer PC.
    let newer: Response = serde_json::from_str(&ended.replace("no_answer", "raining")).unwrap();
    assert!(newer == Response::InviteNow { now: over(InviteEnd::Unknown) });
    let newer: Response = serde_json::from_str(r#"{"type":"no_invite","why":"raining"}"#).unwrap();
    assert!(newer == Response::NoInvite { why: InviteNo::Unknown });
}

#[test]
fn the_code_and_the_names_are_never_printed() {
    let code = Response::Invite { code: "tether1:secret".into(), secs: 120 };
    let asks = InviteNow::Asks { id: 3, name: "Kitchen".into(), becomes: Some("Kitchen 2".into()), secs: 60 };
    let added = InviteNow::Added { name: "Kitchen".into() };
    let all = [code, Response::InviteNow { now: asks }, Response::InviteNow { now: added }];
    assert_eq!(format!("{all:?}"), "[Invite, InviteNow Asks 3, InviteNow Added]");
}
