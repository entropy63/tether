//! The downloads over a real connection, and what an older PC and an older phone make of
//! them. The downloads are pretend ones.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use tether_link::client::{self, LinkError, PcRecord};
use tether_link::downloads::*;
use tether_link::server::{WaitAsk, Woken};
use tether_link::types::{Request, Response};
use tether_link::{
    Command, CommandError, Fingerprint, Handler, Identity, PhoneStore, Server, ServerOptions, Session, State,
    WakeTarget,
};

#[derive(Default)]
struct Pc {
    /// An older one, or one that cannot.
    without: bool,
    now: Mutex<Option<DownloadsNow>>,
    asks: Mutex<Vec<DownloadsAsk>>,
    torrent: Mutex<TorrentParts>,
    whole: Mutex<Vec<u8>>,
    ended: Mutex<Vec<u64>>,
}

impl Handler for Pc {
    fn state(&self) -> State {
        State { downloads: (!self.without).then_some(true), ..State::default() }
    }
    fn run(&self, _: &Command) -> Result<(), CommandError> {
        Ok(())
    }
    fn approve_pairing(&self, _name: &str) -> bool {
        true
    }
    fn wait_ring_or_audio(&self, _: Fingerprint, _: u64, _: bool, _: Duration) -> Option<(Option<u64>, Option<bool>)> {
        Some((Some(4), Some(false)))
    }
    fn wait_all(&self, phone: Fingerprint, ask: &WaitAsk, timeout: Duration, _: &dyn Fn() -> bool) -> Option<Woken> {
        // Said also to one that did not ask: the link itself keeps it back.
        let downloads = Some(DownloadsDone { mark: ask.downloads.unwrap_or(0) + 1, count: 1 });
        let (ring, paused) = match (ask.downloads, ask.paused) {
            (None, Some(paused)) => self.wait_ring_or_audio(phone, ask.seen, paused, timeout)?,
            (_, paused) => (None, paused),
        };
        Some(Woken { ring, paused, downloads, camera: None })
    }
    fn downloads_wait(
        &self,
        _: Fingerprint,
        seen: u64,
        _: Duration,
        _: &dyn Fn() -> bool,
    ) -> Option<Option<DownloadsNow>> {
        let now = self.now.lock().unwrap().clone();
        (!self.without).then_some(now.filter(|n| n.rev != seen))
    }
    fn downloads_card(
        &self,
        _: Fingerprint,
        seen: u64,
        _: Duration,
        _: &dyn Fn() -> bool,
    ) -> Option<Option<DownloadsCard>> {
        let card = DownloadsCard {
            rev: 3,
            is: DownloadsAre::List,
            downloading: 2,
            percent: Some(43),
            finished: Some(3),
            ..Default::default()
        };
        (!self.without).then_some((seen != 3).then_some(card))
    }
    fn downloads(&self, _: Fingerprint, _: u64, ask: DownloadsAsk, _: &dyn Fn() -> bool) -> Option<DownloadsAnswer> {
        if self.without {
            return None;
        }
        let answer = match &ask {
            DownloadsAsk::LookTorrent { size, from, data } => {
                match self.torrent.lock().unwrap().add(*size, *from, data) {
                    TorrentPieces::More(from) => DownloadsAnswer::More { from },
                    TorrentPieces::Bad(why) => DownloadsAnswer::No { why },
                    TorrentPieces::Whole(bytes) => {
                        *self.whole.lock().unwrap() = bytes;
                        DownloadsAnswer::Look { look: "a3f5".into() }
                    }
                }
            }
            DownloadsAsk::Finished { page } => {
                let row = |n| Download { id: format!("id-{n}"), name: "夜".repeat(700), ..Download::default() };
                let rows = (0..50).map(row).collect();
                DownloadsAnswer::Finished(FinishedPage { page: *page, pages: 9, count: 450, rows })
            }
            DownloadsAsk::Look { .. } => DownloadsAnswer::Look { look: "a3f5".into() },
            _ => DownloadsAnswer::Ok,
        };
        self.asks.lock().unwrap().push(ask);
        Some(answer)
    }
    fn downloads_ended(&self, _: Fingerprint, connection: u64) {
        self.ended.lock().unwrap().push(connection);
    }
    fn pc_name(&self) -> String {
        "My-PC".into()
    }
    fn wake_targets(&self, _reached: Ipv4Addr) -> Vec<WakeTarget> {
        Vec::new()
    }
}

fn connected(pc: Pc) -> (Arc<Pc>, Session, Server, tempfile::TempDir) {
    let (pc, phone, record, server, dir) = paired(pc);
    (pc, Session::open(&phone, &record).unwrap(), server, dir)
}

fn paired(pc: Pc) -> (Arc<Pc>, Identity, PcRecord, Server, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let pc = Arc::new(pc);
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("phones.json"))));
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &Identity::generate().unwrap(), store, pc.clone()).unwrap();
    let phone = Identity::generate().unwrap();
    let code = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
    let record = client::pair(&phone, &code.to_text(), "Phone").unwrap();
    (pc, phone, record, server, dir)
}

fn row(name: &str) -> Download {
    Download { id: "id-1".into(), name: name.into(), state: DownloadState::Paused, ..Download::default() }
}

#[test]
fn the_list_and_the_card_reach_the_phone() {
    let (pc, mut session, _server, _dir) = connected(Pc::default());
    assert_eq!(session.state().unwrap().downloads, Some(true));
    // A name that a careless PC lets through is made fit to show here too.
    let rows = vec![row("\u{202e}4pm.مسلسل"), Download { id: r"..\..".into(), ..row("x") }];
    let now = DownloadsNow { rev: 9, is: DownloadsAre::List, full: true, rows, ..DownloadsNow::default() };
    *pc.now.lock().unwrap() = Some(now.clone());
    let got = session.downloads_wait(5, 0).unwrap().unwrap();
    assert!(got.full && got.rows == [row("4pm.مسلسل")]);
    assert_eq!(session.downloads_wait(5, 9).unwrap(), None);
    let card = session.downloads_card(5, 0).unwrap().unwrap();
    assert_eq!((card.downloading, card.percent, card.finished), (2, Some(43), Some(3)));
    assert_eq!(session.downloads_card(5, 3).unwrap(), None);
}

#[test]
fn an_ask_is_done_or_refused_and_the_connection_goes_on() {
    let (pc, mut session, _server, _dir) = connected(Pc::default());
    let pause = DownloadsAsk::Pause { id: "id-1".into() };
    assert_eq!(session.downloads(pause.clone()).unwrap(), DownloadsAnswer::Ok);
    // What is out of bounds never comes to the PC's part, also from a phone that does not look.
    let bad = Request::Downloads { ask: DownloadsAsk::Look { link: "file:///C:/".into() } };
    let no = |why| Response::Downloads { answer: DownloadsAnswer::No { why } };
    assert_eq!(session.request(bad).unwrap(), no(Why::BadLink));
    assert_eq!(session.request(Request::Downloads { ask: DownloadsAsk::Unknown }).unwrap(), no(Why::UnknownAction));
    assert_eq!(*pc.asks.lock().unwrap(), [pause]);
    // The longest page comes whole.
    let page = session.downloads(DownloadsAsk::Finished { page: 2 }).unwrap();
    assert!(matches!(page, DownloadsAnswer::Finished(p) if p.rows.len() == 50 && p.page == 2));
}

#[test]
fn a_torrent_comes_whole_and_a_wrong_one_does_not_travel() {
    let (pc, mut session, _server, _dir) = connected(Pc::default());
    let mut torrent: Vec<u8> = (0..1_000_000).map(|i| (i * 7 % 251) as u8).collect();
    torrent[0] = b'd';
    assert_eq!(session.downloads_torrent(&torrent).unwrap(), DownloadsAnswer::Look { look: "a3f5".into() });
    assert!(*pc.whole.lock().unwrap() == torrent);
    pc.asks.lock().unwrap().clear();
    for (bad, why) in [
        (Vec::new(), Why::BadTorrent),
        (vec![b'<'; 300_000], Why::BadTorrent),
        (vec![b'd'; MAX_TORRENT + 1], Why::TooLarge),
    ] {
        assert_eq!(session.downloads_torrent(&bad).unwrap(), DownloadsAnswer::No { why });
    }
    // The second was refused with its first piece.
    assert!(pc.asks.lock().unwrap().len() <= 1);
}

#[test]
fn the_pc_hears_when_a_connection_that_looked_is_over() {
    let (pc, mut session, server, _dir) = connected(Pc::default());
    session.downloads(DownloadsAsk::Finished { page: 1 }).unwrap();
    session.downloads(DownloadsAsk::Look { link: "https://example.org/a".into() }).unwrap();
    assert!(pc.ended.lock().unwrap().is_empty());
    drop(session);
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while pc.ended.lock().unwrap().is_empty() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(pc.ended.lock().unwrap().len(), 1);
    drop(server);
}

#[test]
fn finished_downloads_come_with_the_wait_only_when_asked_for() {
    let (_pc, mut session, _server, _dir) = connected(Pc::default());
    let done = Some(DownloadsDone { mark: 8, count: 1 });
    assert_eq!(
        session.wait_all(5, 0, Some(true), Some(7), None).unwrap(),
        Woken { paused: Some(true), downloads: done, ..Woken::default() }
    );
    assert_eq!(session.wait_watching(5, 0, true).unwrap(), (Some(4), Some(false)));
    assert_eq!(session.wait_all(5, 0, None, None, None).unwrap(), Woken::default());
    // As before to the letter, for a phone and a PC of before.
    let wait = Request::Wait { secs: 5, seen: 0, paused: Some(true), downloads: None, camera: None };
    let text = json!({ "type": "wait", "secs": 5, "seen": 0, "paused": true });
    assert_eq!(serde_json::to_value(&wait).unwrap(), text);
    let answer = Response::Wait { ring: None, paused: None, downloads: None, camera: None };
    assert_eq!(serde_json::to_value(&answer).unwrap(), json!({ "type": "wait", "ring": null, "paused": null }));
    assert!(serde_json::from_value::<Request>(text).is_ok());
}

/// The connections a phone can have at once, as counted in its code: clipboard 2, waiting to be
/// called 1, sound 2, its own 1, Downloads 4 (the list, what is done, when all finish, a link that is
/// looked at), a link shared from another app 1, and for a moment those of Home that is being left: the
/// song, the card, the mixer. After a change of the network the first six may be there twice.
#[test]
fn a_phone_with_everything_open_loses_no_connection() {
    let (_pc, phone, record, _server, _dir) = paired(Pc::default());
    // Each says something before the next comes, which proves whose it is.
    let connect = || {
        let mut session = Session::open(&phone, &record).unwrap();
        session.state().unwrap();
        session
    };
    let mut open: Vec<Session> = (0..14 + 6).map(|_| connect()).collect();
    for (n, session) in open.iter_mut().enumerate() {
        assert!(session.state().is_ok(), "the PC ended number {n}");
    }
    // One more than it can have: the oldest goes, which is dead if any is.
    open.push(connect());
    assert!(open[20].state().is_ok() && open[0].state().is_err() && open[1].state().is_ok());
}

#[test]
fn a_pc_without_downloads_says_so() {
    let (_pc, mut session, _server, _dir) = connected(Pc { without: true, ..Pc::default() });
    let state = session.state().unwrap();
    assert_eq!(state.downloads, None);
    assert!(serde_json::to_value(&state).unwrap().get("downloads").is_none());
    let no = LinkError::Command(CommandError::Unavailable);
    assert_eq!(session.downloads_wait(1, 0).unwrap_err(), no);
    assert_eq!(session.downloads_card(1, 0).unwrap_err(), no);
    assert_eq!(session.downloads(DownloadsAsk::Start).unwrap_err(), no);
    session.state().unwrap();
}

#[path = "../examples/fake-pc-downloads/pretend.rs"]
mod pretend;

/// What the phone's part is tried with must answer as the documentation says.
#[test]
fn the_pretend_downloads_can_be_seen_and_steered() {
    let dir = tempfile::tempdir().unwrap();
    let pc = pretend::Downloads::new(dir.path().into());
    let phone = Fingerprint([1; 32]);
    let ask = |v: serde_json::Value| pc.ask(phone, 1, serde_json::from_value(v).unwrap(), &|| false);
    let (long, no) = (Duration::from_secs(5), |why| DownloadsAnswer::No { why });
    let now = pc.list(0, long, &|| false).unwrap();
    assert!(now.full && now.is == DownloadsAre::List && now.finished > 100);
    assert!(now.rows.iter().any(|r| r.name == "رحلة العائلة إلى الجبل.mp4" && r.state == DownloadState::Paused));
    let running = now.rows.iter().find(|r| r.state == DownloadState::Downloading).unwrap();
    // It moves, and only what has changed comes.
    let later = pc.list(now.rev, long, &|| false).unwrap();
    assert!(!later.full && later.rows.len() < now.rows.len());
    assert!(later.rows.iter().any(|r| r.id == running.id && r.done > running.done));
    let paused = ask(json!({ "do": "pause", "id": running.id }));
    assert!(
        matches!(paused, DownloadsAnswer::Row { row } if row.state == DownloadState::Paused && row.speed.is_none())
    );
    assert_eq!(ask(json!({ "do": "remove", "id": running.id })), no(Why::WrongState));
    assert_eq!(ask(json!({ "do": "pause", "id": "nope" })), no(Why::NoSuch));
    let page = ask(json!({ "do": "finished", "page": 3 }));
    let DownloadsAnswer::Finished(page) = page else { panic!() };
    assert!(page.pages == 3 && !page.rows.is_empty() && page.rows.len() < 50);

    let mark = pc.done(0, long).unwrap();
    assert_eq!(mark.count, 0);
    let DownloadsAnswer::Look { look } = ask(json!({ "do": "look", "link": "https://example.org/files/a.zip" })) else {
        panic!()
    };
    assert_eq!(ask(json!({ "do": "look_result", "look": look })), DownloadsAnswer::Looking);
    let found = ask(json!({ "do": "look_result", "look": look, "secs": 5 }));
    assert!(matches!(&found, DownloadsAnswer::Ready(f) if f.name == "a.zip" && f.folders.len() == 3), "{found:?}");
    assert_eq!(ask(json!({ "do": "download", "look": look, "folder": 9 })), no(Why::BadFolder));
    assert_eq!(ask(json!({ "do": "download", "look": look, "folder": 0, "files": [1] })), no(Why::BadFiles));
    assert!(matches!(ask(json!({ "do": "download", "look": look, "folder": 0 })), DownloadsAnswer::Added { .. }));
    assert_eq!(ask(json!({ "do": "look_result", "look": look })), no(Why::NoSuchLook));

    // Home has the same in short, and a look ends with its connection.
    let card = pc.card(0, long, &|| false).unwrap();
    assert!(card.is == DownloadsAre::List && card.paused >= 1 && card.finished.is_some());
    let DownloadsAnswer::Look { look } = ask(json!({ "do": "look", "link": "https://example.org/files/b.zip" })) else {
        panic!()
    };
    pc.ended(2);
    assert_eq!(ask(json!({ "do": "look_result", "look": look })), DownloadsAnswer::Looking);
    pc.ended(1);
    assert_eq!(ask(json!({ "do": "look_result", "look": look })), no(Why::NoSuchLook));

    // One goes and keeps what has arrived, one does not, and an older download manager cannot.
    let now = pc.list(0, long, &|| false).unwrap();
    assert!(now.can_keep);
    let mut left = now.rows.iter().filter(|r| r.state == DownloadState::Paused).map(|r| r.id.clone());
    let removed = |moved| DownloadsAnswer::Removed { moved, stayed: 0, why: None, folder_stays: false };
    assert_eq!(ask(json!({ "do": "cancel", "id": left.next(), "keep": true })), removed(0));
    std::fs::write(dir.path().join("downloads-no-keep"), "").unwrap();
    let mut older = pc.list(now.rev, long, &|| false).unwrap();
    while older.can_keep {
        older = pc.list(older.rev, long, &|| false).unwrap();
    }
    let id = left.next();
    assert_eq!(ask(json!({ "do": "cancel", "id": id, "keep": true })), no(Why::Unsupported));
    assert_eq!(ask(json!({ "do": "cancel", "id": id })), removed(1), "it was still there");

    std::fs::write(dir.path().join("downloads-off"), "").unwrap();
    // The wait is held all the same: a phone asks again as soon as it ends.
    let start = std::time::Instant::now();
    assert_eq!((pc.on(), pc.done(mark.mark, Duration::from_millis(400))), (Some(false), None));
    assert!(start.elapsed() >= Duration::from_millis(400));
    let mut seen = now.rev;
    loop {
        let now = pc.list(seen, long, &|| false).unwrap();
        seen = now.rev;
        if now.is == DownloadsAre::Off {
            break;
        }
    }
}
