//! The calls exactly as the Android app makes them, against a fake PC.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use tether_jni::{api, camera};
use tether_link::downloads::{
    Download, DownloadsAnswer, DownloadsAre, DownloadsAsk, DownloadsCard, DownloadsDone, DownloadsNow,
};
use tether_link::server::{Handler, Server, ServerOptions, WaitAsk, Woken};
use tether_link::song::{Picture, Song, SongNow};
use tether_link::types::{AppEntry, AppIcon, AppList};
use tether_link::{Command, CommandError, Fingerprint, PhoneStore, Projection, State, TimerAction, WakeTarget};

/// With this number the PC holds the wait for the downloads.
const HELD: u64 = 99;

#[derive(Default)]
struct Fake(Mutex<Vec<Command>>, Mutex<Vec<String>>);

/// The picture of the PC's pretend song.
fn cover() -> Picture {
    let mut jpeg = vec![7; 70_000];
    jpeg[..3].copy_from_slice(&[0xff, 0xd8, 0xff]);
    Picture::new(&jpeg).unwrap()
}

impl Handler for Fake {
    fn state(&self) -> State {
        State { projection: Some(Projection::Extend), muted: Some(false), ..State::default() }
    }
    fn run(&self, c: &Command) -> Result<(), CommandError> {
        self.0.lock().unwrap().push(c.clone());
        Ok(())
    }
    fn apps(&self, _phone: Fingerprint, seen: u64) -> Option<Option<AppList>> {
        let app = AppEntry { id: "9f2c51d07a3be846".into(), name: "Calculator".into(), stamp: 514_229 };
        Some((seen != 8123).then(|| AppList { rev: 8123, apps: vec![app] }))
    }
    fn app_icons(&self, _phone: Fingerprint, ids: &[String]) -> Option<Vec<AppIcon>> {
        Some(ids.iter().map(|id| AppIcon { id: id.clone(), png: Some("AAAA".into()) }).collect())
    }
    fn song_wait(&self, _phone: Fingerprint, seen: u64, _: Duration, _: &dyn Fn() -> bool) -> Option<Option<SongNow>> {
        let song = Song { title: "Evening Ferry".into(), picture: Some(cover().id().into()), ..Song::default() };
        Some((seen != u64::MAX).then_some(SongNow { rev: u64::MAX, song: Some(song) }))
    }
    fn song_picture(&self, _phone: Fingerprint, id: &str) -> Option<Picture> {
        Some(cover()).filter(|p| p.id() == id)
    }
    fn media_report(&self, _: Fingerprint, _: tether_link::types::PhoneMedia) -> bool {
        true
    }
    fn phone_song(&self, _: Fingerprint, song: Option<Song>) {
        self.1.lock().unwrap().push(song.map_or("none".into(), |s| s.title));
    }
    fn phone_picture(&self, _: Fingerprint, picture: Picture) {
        self.1.lock().unwrap().push(picture.id().into());
    }
    fn wait_all(&self, _: Fingerprint, ask: &WaitAsk, _: Duration, _: &dyn Fn() -> bool) -> Option<Woken> {
        let downloads = ask.downloads.map(|mark| DownloadsDone { mark: mark + 2, count: 2 });
        Some(Woken { paused: ask.paused, downloads, ..Woken::default() })
    }
    fn downloads_wait(
        &self,
        _: Fingerprint,
        seen: u64,
        most: Duration,
        gone: &dyn Fn() -> bool,
    ) -> Option<Option<DownloadsNow>> {
        if seen == HELD {
            self.1.lock().unwrap().push("held".into());
            let start = Instant::now();
            while start.elapsed() < most && !gone() {
                std::thread::sleep(Duration::from_millis(10));
            }
            self.1.lock().unwrap().push(if gone() { "gone" } else { "waited" }.into());
            return Some(None);
        }
        let row = Download { id: "id-1".into(), name: "رحلة.mp4".into(), ..Download::default() };
        let now = DownloadsNow {
            rev: 7,
            is: DownloadsAre::List,
            full: true,
            rows: vec![row],
            can_keep: true,
            ..DownloadsNow::default()
        };
        Some((seen != 7).then_some(now))
    }
    fn downloads_card(
        &self,
        _: Fingerprint,
        seen: u64,
        _: Duration,
        _: &dyn Fn() -> bool,
    ) -> Option<Option<DownloadsCard>> {
        Some((seen != 7).then_some(DownloadsCard { rev: 7, downloading: 2, ..DownloadsCard::default() }))
    }
    fn downloads(&self, _: Fingerprint, _: u64, ask: DownloadsAsk, _: &dyn Fn() -> bool) -> Option<DownloadsAnswer> {
        self.1.lock().unwrap().push(format!("{ask:?}"));
        Some(match ask {
            DownloadsAsk::LookTorrent { .. } => DownloadsAnswer::Look { look: "a3f5".into() },
            DownloadsAsk::Cancel { keep, .. } => {
                DownloadsAnswer::Removed { moved: u32::from(!keep), stayed: 0, why: None, folder_stays: false }
            }
            _ => DownloadsAnswer::Ok,
        })
    }
    fn approve_pairing(&self, _name: &str) -> bool {
        true
    }
    fn pc_name(&self) -> String {
        "Test-PC".into()
    }
    fn may_invite(&self) -> bool {
        true
    }
    fn invite_addresses(&self) -> Vec<Ipv4Addr> {
        vec![Ipv4Addr::LOCALHOST]
    }
    fn wake_targets(&self, _: Ipv4Addr) -> Vec<WakeTarget> {
        vec![WakeTarget { mac: "aa:bb:cc:dd:ee:ff".into(), broadcast: "127.255.255.255".into() }]
    }
}

fn parse(s: String) -> Value {
    serde_json::from_str(&s).unwrap()
}

#[test]
fn pair_open_run_close() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Arc::new(Fake::default());
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("p.json"))));
    let identity = tether_link::Identity::generate().unwrap();
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &identity, store, pc.clone()).unwrap();
    let qr = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap().to_text();

    let phone = api::new_identity();
    let paired = parse(api::pair(&phone, &qr, "S23"));
    assert_eq!(paired["ok"]["name"], "Test-PC", "{paired}");
    let record = paired["ok"].to_string();

    let opened = parse(api::open(&phone, &record));
    let handle = opened["ok"]["handle"].as_i64().unwrap();
    assert_eq!(opened["ok"]["record"]["wake"][0]["mac"], "aa:bb:cc:dd:ee:ff");

    assert_eq!(parse(api::state(handle))["ok"]["projection"], "extend");
    let commands = [
        r#"{"do":"sleep"}"#,
        r#"{"do":"restart"}"#,
        r#"{"do":"shut_down"}"#,
        r#"{"do":"lock"}"#,
        r#"{"do":"start_timer","minutes":30,"then":"shut_down"}"#,
        r#"{"do":"cancel_timer"}"#,
        r#"{"do":"set_volume","percent":40}"#,
        r#"{"do":"set_muted","muted":true}"#,
        r#"{"do":"play_pause"}"#,
        r#"{"do":"next_track"}"#,
        r#"{"do":"previous_track"}"#,
        r#"{"do":"set_output","id":"x"}"#,
        r#"{"do":"set_projection","mode":"second_only"}"#,
        r#"{"do":"set_lights","on":false}"#,
        r#"{"do":"set_tv_mode","on":true}"#,
        r#"{"do":"set_phone_audio_paused","paused":true}"#,
        r#"{"do":"open_app","id":"9f2c51d07a3be846"}"#,
    ];
    for command in commands {
        let answer = parse(api::run(handle, command));
        assert!(answer.get("ok").is_some(), "{command}: {answer}");
    }
    {
        let ran = pc.0.lock().unwrap();
        assert_eq!(ran.len(), commands.len());
        assert_eq!(ran[4], Command::StartTimer { minutes: 30, then: TimerAction::ShutDown });
    }
    assert_eq!(parse(api::run(handle, r#"{"do":"run","text":"calc.exe"}"#))["error"], "invalid");

    assert_eq!(
        parse(api::apps(handle, 0)),
        serde_json::json!({"ok": {"rev": 8123, "apps": [
            {"id": "9f2c51d07a3be846", "name": "Calculator", "stamp": 514229}]}})
    );
    assert_eq!(parse(api::apps(handle, 8123)), serde_json::json!({ "ok": null }));
    assert_eq!(
        parse(api::app_icons(handle, r#"["9f2c51d07a3be846"]"#)),
        serde_json::json!({"ok": [{"id": "9f2c51d07a3be846", "png": "AAAA"}]})
    );
    assert_eq!(parse(api::app_icons(handle, "nonsense"))["error"], "invalid");
    assert_eq!(parse(api::app_icons(handle, r#"["calc.exe"]"#))["error"], "invalid");

    let now = parse(api::song_wait(handle, 1, 0));
    assert_eq!((&now["ok"]["rev"], &now["ok"]["song"]["title"]), (&u64::MAX.into(), &"Evening Ferry".into()));
    // Java holds the number as -1.
    assert_eq!(parse(api::song_wait(handle, 1, -1i64 as u64)), serde_json::json!({ "ok": null }));
    assert_eq!(api::song_picture(handle, now["ok"]["song"]["picture"].as_str().unwrap()), cover().jpeg());
    assert!(api::song_picture(handle, "0000000000000000").is_empty());
    for media in [
        r#"{"volume":40,"muted":false,"playing":true,"song":{"title":"Clay Hills","playing":true}}"#,
        r#"{"volume":40,"muted":false,"playing":true}"#,
    ] {
        assert_eq!(parse(api::media_report(handle, media)), serde_json::json!({ "ok": null }));
    }
    assert_eq!(parse(api::phone_picture(handle, cover().jpeg())), serde_json::json!({ "ok": null }));
    assert_eq!(parse(api::phone_picture(handle, b"no picture"))["error"], "invalid");
    assert_eq!(*pc.1.lock().unwrap(), ["Clay Hills", "none", cover().id()]);

    api::close(handle);
    assert_eq!(parse(api::state(handle))["error"], "unreachable");
    assert!(api::song_picture(handle, cover().id()).is_empty());
}

#[test]
fn a_phone_shows_a_code_and_lets_another_one_in() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Arc::new(Fake::default());
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("p.json"))));
    let identity = tether_link::Identity::generate().unwrap();
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &identity, store, pc).unwrap();
    let at_pc = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap().to_text();
    let phone = api::new_identity();
    let record = parse(api::pair(&phone, &at_pc, "Phone"))["ok"].to_string();
    let handle = parse(api::open(&phone, &record))["ok"]["handle"].as_i64().unwrap();
    assert_eq!(parse(api::state(handle))["ok"]["invite"], true);

    server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
    assert_eq!(parse(api::invite(handle)), serde_json::json!({ "ok": { "is": "no", "why": "busy" } }));
    server.close_pairing();
    let shown = parse(api::invite(handle));
    assert_eq!((&shown["ok"]["is"], &shown["ok"]["secs"]), (&"shown".into(), &120.into()));
    assert_eq!(parse(api::invite_wait(handle, 0))["ok"]["is"], "open");
    let code = shown["ok"]["code"].as_str().unwrap().to_string();
    let joining = std::thread::spawn(move || parse(api::pair(&api::new_identity(), &code, "Tablet")));
    let asks = parse(api::invite_wait(handle, 10));
    assert_eq!((&asks["ok"]["is"], &asks["ok"]["name"]), (&"asks".into(), &"Tablet".into()));
    let id = asks["ok"]["id"].as_i64().unwrap();
    assert_eq!(parse(api::invite_answer(handle, -1, true))["ok"]["is"], "asks", "not a question");
    let added = serde_json::json!({ "ok": { "is": "added", "name": "Tablet" } });
    assert_eq!(parse(api::invite_answer(handle, id, true)), added);
    assert_eq!(joining.join().unwrap()["ok"]["name"], "Test-PC");
    api::close(handle);
    assert_eq!(parse(api::invite(handle))["error"], "unreachable");
}

#[test]
fn bad_input_is_an_error_not_a_crash() {
    assert_eq!(parse(api::pair(b"junk", "junk", "x"))["error"], "protocol");
    assert_eq!(parse(api::pair(&api::new_identity(), "junk", "x"))["error"], "bad_code");
    assert_eq!(parse(api::open(&api::new_identity(), "{}"))["error"], "protocol");
    assert_eq!(parse(api::wake("nope"))["error"], "protocol");
}

#[test]
fn the_downloads_as_the_phone_reads_them() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let pc = Arc::new(Fake::default());
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("p.json"))));
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &tether_link::Identity::generate().unwrap(), store, pc.clone()).unwrap();
    let qr = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap().to_text();
    let phone = api::new_identity();
    let record = parse(api::pair(&phone, &qr, "S23"))["ok"].to_string();
    let handle = parse(api::open(&phone, &record))["ok"]["handle"].as_i64().unwrap();

    assert_eq!(
        parse(api::downloads_wait(handle, 5, 0)),
        json!({"ok": {"rev": 7, "is": "list", "full": true, "finished": 0, "can_keep": true, "rows": [
            {"id": "id-1", "name": "رحلة.mp4", "state": "unknown", "done": 0, "added": 0}]}})
    );
    assert_eq!(parse(api::downloads_wait(handle, 5, 7)), json!({ "ok": null }));
    assert_eq!(parse(api::downloads_card(handle, 5, 0))["ok"]["downloading"], 2);
    assert_eq!(parse(api::downloads_card(handle, 5, 7)), json!({ "ok": null }));
    let news = json!({"ok": {"ring": null, "paused": true, "downloads": {"mark": 7, "count": 2}, "camera": null}});
    let wait = |paused, mark| parse(camera::wait_all(handle, 5, 0, paused, mark, -1, 0, ""));
    assert_eq!(wait(1, 5), news);
    assert_eq!(wait(-1, 5)["ok"]["paused"], Value::Null);
    assert_eq!(wait(-1, 0)["ok"]["downloads"]["mark"], 2, "0 is said too");
    assert_eq!(wait(1, -1)["ok"]["downloads"], Value::Null, "it asked for none");

    let done = json!({ "ok": { "is": "ok" } });
    assert_eq!(parse(api::downloads(handle, r#"{"do":"pause","id":"id-1"}"#)), done);
    assert_eq!(parse(api::downloads(handle, r#"{"do":"download","look":"a3f5","folder":0,"files":[0,2]}"#)), done);
    let removed = |moved: u32| json!({ "ok": { "is": "removed", "moved": moved, "stayed": 0, "folder_stays": false } });
    assert_eq!(parse(api::downloads(handle, r#"{"do":"cancel","id":"id-1","keep":true}"#)), removed(0));
    assert_eq!(parse(api::downloads(handle, r#"{"do":"cancel","id":"id-1"}"#)), removed(1));
    let no = |why: &str| json!({ "ok": { "is": "no", "why": why } });
    assert_eq!(parse(api::downloads(handle, r#"{"do":"look","link":"file:///C:/x"}"#)), no("bad_link"));
    assert_eq!(parse(api::downloads(handle, r#"{"do":"run","path":"C:/x"}"#)), no("unknown_action"));
    // What cannot be read is not quoted.
    assert_eq!(api::downloads(handle, r#"{"do":"look","link":"https://secret.example"#), r#"{"error":"invalid"}"#);
    let look = json!({ "ok": { "is": "look", "look": "a3f5" } });
    assert_eq!(parse(api::downloads_torrent(handle, b"d8:announce0:e")), look);
    assert_eq!(parse(api::downloads_torrent(handle, b"<html>")), no("bad_torrent"));
    assert!(pc.1.lock().unwrap().iter().all(|said| !said.contains("id-1") && !said.contains("example")));
    api::close(handle);
}

#[test]
fn cut_ends_a_wait_for_the_downloads_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Arc::new(Fake::default());
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("p.json"))));
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &tether_link::Identity::generate().unwrap(), store, pc.clone()).unwrap();
    let qr = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap().to_text();
    let phone = api::new_identity();
    let record = parse(api::pair(&phone, &qr, "S23"))["ok"].to_string();
    let handle = parse(api::open(&phone, &record))["ok"]["handle"].as_i64().unwrap();
    let said = |what: &str| {
        let until = Instant::now() + Duration::from_secs(5);
        while !pc.1.lock().unwrap().iter().any(|s| s == what) {
            assert!(Instant::now() < until, "never {what}: {:?}", pc.1.lock().unwrap());
            std::thread::sleep(Duration::from_millis(5));
        }
    };

    let waits = std::thread::spawn(move || (api::downloads_wait(handle, 30, HELD), Instant::now()));
    said("held");
    let cut = Instant::now();
    api::cut(handle);
    let (answer, ended) = waits.join().unwrap();
    // On Windows the PC's last word can still come, and that has nothing in it.
    assert!([r#"{"error":"unreachable"}"#, r#"{"ok":null}"#].contains(&answer.as_str()), "{answer}");
    assert!(ended - cut < Duration::from_secs(1), "{:?}", ended - cut);
    // And the PC does not go on for nobody.
    said("gone");
    assert!(cut.elapsed() < Duration::from_secs(2), "{:?}", cut.elapsed());
}
