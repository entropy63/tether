//! The song and its picture over a real connection, both ways, and what an older PC and an
//! older phone make of it. The songs are pretend ones.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use tether_link::client::{self, LinkError};
use tether_link::song::{Picture, Song, SongNow, MAX_PICTURE};
use tether_link::types::{MediaAction, PhoneMedia, Request, Response};
use tether_link::{
    Command, CommandError, Fingerprint, Handler, Identity, PhoneStore, Server, ServerOptions, Session, State,
    WakeTarget,
};

#[derive(Default)]
struct Pc {
    now: Mutex<SongNow>,
    picture: Mutex<Option<Picture>>,
    /// What came from the phone.
    songs: Mutex<Vec<Option<Song>>>,
    pictures: Mutex<Vec<Picture>>,
}

impl Handler for Pc {
    fn state(&self) -> State {
        State { song: true, phone_sound: true, ..State::default() }
    }
    fn run(&self, command: &Command) -> Result<(), CommandError> {
        assert_eq!(*command, Command::PreviousTrack);
        Ok(())
    }
    fn approve_pairing(&self, _name: &str) -> bool {
        true
    }
    fn media_report(&self, _phone: Fingerprint, _media: PhoneMedia) -> bool {
        true
    }
    fn phone_song(&self, _phone: Fingerprint, song: Option<Song>) {
        self.songs.lock().unwrap().push(song);
    }
    fn phone_picture(&self, _phone: Fingerprint, picture: Picture) {
        self.pictures.lock().unwrap().push(picture);
    }
    fn media_wait(&self, _: Fingerprint, _: Duration, _: &dyn Fn() -> bool) -> Option<Vec<MediaAction>> {
        Some(vec![MediaAction::SongPicture])
    }
    fn song_wait(&self, _: Fingerprint, seen: u64, _: Duration, _: &dyn Fn() -> bool) -> Option<Option<SongNow>> {
        let now = self.now.lock().unwrap().clone();
        Some((now.rev != seen).then_some(now))
    }
    fn song_picture(&self, _phone: Fingerprint, id: &str) -> Option<Picture> {
        self.picture.lock().unwrap().clone().filter(|p| p.id() == id)
    }
    fn pc_name(&self) -> String {
        "My-PC".into()
    }
    fn wake_targets(&self, _reached: Ipv4Addr) -> Vec<WakeTarget> {
        Vec::new()
    }
}

fn connected() -> (Arc<Pc>, Session, Server, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let pc = Arc::new(Pc::default());
    let store = Arc::new(Mutex::new(PhoneStore::load(dir.path().join("phones.json"))));
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &Identity::generate().unwrap(), store, pc.clone()).unwrap();
    let phone = Identity::generate().unwrap();
    let code = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap();
    let record = client::pair(&phone, &code.to_text(), "Phone").unwrap();
    (pc, Session::open(&phone, &record).unwrap(), server, dir)
}

fn picture(len: usize, n: u8) -> Picture {
    let mut jpeg = vec![n; len];
    jpeg[..3].copy_from_slice(&[0xff, 0xd8, 0xff]);
    Picture::new(&jpeg).unwrap()
}

fn ferry(picture: Option<&Picture>) -> Song {
    Song {
        title: "Evening Ferry".into(),
        artist: "The Paper Boats".into(),
        app: "Music".into(),
        playing: true,
        position_ms: Some(84_000),
        length_ms: Some(228_000),
        speed: 100,
        next: true,
        previous: true,
        picture: picture.map(|p| p.id().into()),
    }
}

#[test]
fn the_pcs_song_and_its_picture_reach_the_phone() {
    let (pc, mut session, _server, _dir) = connected();
    assert!(session.state().unwrap().song);
    let whole = picture(MAX_PICTURE, 7);
    *pc.picture.lock().unwrap() = Some(whole.clone());
    // What the PC says is made fit to show on the phone too.
    let said = Song { title: "Evening\nFerry".into(), ..ferry(Some(&whole)) };
    *pc.now.lock().unwrap() = SongNow { rev: 5, song: Some(said) };
    assert_eq!(session.song_wait(5, 0).unwrap(), Some(SongNow { rev: 5, song: Some(ferry(Some(&whole))) }));
    assert_eq!(session.song_wait(5, 5).unwrap(), None);
    assert_eq!(session.song_picture(whole.id()).unwrap(), Some(whole.clone()));
    // Nothing plays any more; and a picture that is gone, or was never there.
    *pc.now.lock().unwrap() = SongNow { rev: 6, song: None };
    *pc.picture.lock().unwrap() = None;
    assert_eq!(session.song_wait(5, 5).unwrap(), Some(SongNow { rev: 6, song: None }));
    assert_eq!(session.song_picture(whole.id()).unwrap(), None);
    assert_eq!(session.song_picture("../../x").unwrap(), None);
    session.run(Command::PreviousTrack).unwrap();
}

#[test]
fn a_song_that_changes_while_its_picture_is_on_the_way_gives_none() {
    let (pc, mut session, _server, _dir) = connected();
    let (one, two) = (picture(90_000, 1), picture(90_000, 2));
    *pc.picture.lock().unwrap() = Some(one.clone());
    let first = session.request(Request::SongPicture { id: one.id().into(), from: 0 }).unwrap();
    assert!(matches!(first, Response::SongPicture { part: Some(_) }));
    *pc.picture.lock().unwrap() = Some(two.clone());
    let second = session.request(Request::SongPicture { id: one.id().into(), from: 45_000 }).unwrap();
    assert_eq!(second, Response::SongPicture { part: None });
    // The connection goes on, and the new one comes whole.
    assert_eq!(session.song_picture(two.id()).unwrap(), Some(two));
}

#[test]
fn the_phones_song_and_its_picture_reach_the_pc() {
    let (pc, mut session, _server, _dir) = connected();
    let media = PhoneMedia { volume: 40, muted: false, playing: true };
    let whole = picture(MAX_PICTURE, 9);
    session.report_song(media, None, Some(ferry(Some(&whole)))).unwrap();
    session.media_report(media).unwrap();
    assert_eq!(*pc.songs.lock().unwrap(), [Some(ferry(Some(&whole))), None]);
    assert_eq!(session.media_wait(5).unwrap(), [MediaAction::SongPicture]);
    session.phone_picture(&whole).unwrap();
    assert_eq!(*pc.pictures.lock().unwrap(), std::slice::from_ref(&whole));
    // A piece out of its place is refused, and the connection goes on.
    let stray = Request::PhonePicture { part: whole.part(45_000).unwrap() };
    assert_eq!(session.request(stray).unwrap_err(), LinkError::Command(CommandError::Invalid));
    session.phone_picture(&picture(100, 3)).unwrap();
    assert_eq!(pc.pictures.lock().unwrap().len(), 2);
}

/// As the versions before this one read and write.
#[test]
fn old_and_new_understand_each_other() {
    // An older PC has no word for it, which reads as "cannot".
    let old: State = serde_json::from_str(r#"{"volume":50,"phone_sound":true}"#).unwrap();
    assert!(!old.song);
    // An older phone does not say what plays.
    let request = json!({"type": "media_report", "media": {"volume": 40, "muted": false, "playing": true}});
    let Request::MediaReport { song, .. } = serde_json::from_value(request.clone()).unwrap() else { panic!() };
    assert_eq!(song, None);
    // Nor does a newer one that may not: the message is then the very same as before.
    let media = PhoneMedia { volume: 40, muted: false, playing: true };
    let same = serde_json::to_value(Request::MediaReport { media, battery: None, song: None }).unwrap();
    assert_eq!(same, request);

    // An older PC skips the field it does not know: its request had only these two.
    #[derive(serde::Deserialize)]
    #[serde(tag = "type", rename_all = "snake_case")]
    enum Older {
        MediaReport {
            media: PhoneMedia,
            #[serde(default)]
            battery: Option<tether_link::types::Battery>,
        },
    }
    let new = serde_json::to_string(&Request::MediaReport { media, battery: None, song: Some(ferry(None)) }).unwrap();
    let Older::MediaReport { media: got, battery } = serde_json::from_str(&new).unwrap();
    assert_eq!((got, battery), (media, None));

    // An older phone passes over the wish for a picture.
    #[derive(serde::Deserialize, Debug, PartialEq)]
    #[serde(tag = "do", rename_all = "snake_case")]
    enum OlderAction {
        Next,
        #[serde(other)]
        Unknown,
    }
    let said = serde_json::to_string(&[MediaAction::SongPicture, MediaAction::Next]).unwrap();
    assert_eq!(said, r#"[{"do":"song_picture"},{"do":"next"}]"#);
    assert_eq!(serde_json::from_str::<Vec<OlderAction>>(&said).unwrap(), [OlderAction::Unknown, OlderAction::Next]);
}

#[test]
fn no_message_prints_what_plays() {
    let whole = picture(100, 1);
    let media = PhoneMedia::default();
    let song = ferry(Some(&whole));
    for said in [
        format!("{:?}", Request::MediaReport { media, battery: None, song: Some(song.clone()) }),
        format!("{:?}", Request::PhonePicture { part: whole.part(0).unwrap() }),
        format!("{:?}", Request::SongPicture { id: whole.id().into(), from: 0 }),
        format!("{:?}", Response::Song { now: Some(SongNow { rev: 1, song: Some(song) }) }),
        format!("{:?}", Response::SongPicture { part: whole.part(0) }),
    ] {
        assert!(!said.contains("Ferry") && !said.contains("Boats") && !said.contains(whole.id()), "{said}");
    }
}
