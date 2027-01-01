//! The song the PC plays, as phones hear of it: real phone sessions against the real
//! controller, with pretend players. Nothing here plays, pauses or reads anything real.

mod common;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use tether_control::SongTimes;
use tether_link::client::LinkError;
use tether_link::song::{Picture, Song, SongNow};
use tether_link::types::{MediaAction, PhoneMedia};
use tether_link::{client, Command, CommandError, Identity, Session};

const KEEP: Duration = Duration::from_millis(400);

fn picture(n: u8) -> Picture {
    let mut jpeg = vec![n; 60_000];
    jpeg[..3].copy_from_slice(&[0xff, 0xd8, 0xff]);
    Picture::new(&jpeg).unwrap()
}

fn song(title: &str) -> Song {
    Song {
        title: title.into(),
        artist: "The Paper Boats".into(),
        app: "Music".into(),
        playing: true,
        position_ms: Some(10_000),
        length_ms: Some(228_000),
        speed: 100,
        next: true,
        previous: true,
        picture: None,
    }
}

fn playing(what: Option<(Song, Option<Picture>)>) -> Rig {
    let pc = FakeMachine::default();
    pc.plays(what);
    rig_built(pc, |o| o.song = SongTimes { keep: KEEP, look: Duration::from_millis(30) })
}

fn now(session: &mut Session, seen: u64) -> SongNow {
    session.song_wait(5, seen).unwrap().expect("something else plays")
}

fn title(now: &SongNow) -> &str {
    now.song.as_ref().map_or("", |s| s.title.as_str())
}

fn players(rig: &Rig) -> Players {
    rig.pc.pc().players.clone().unwrap()
}

#[test]
fn a_pc_that_cannot_tell_says_so_and_never_goes_back() {
    let mut rig = rig();
    assert!(!rig.session.state().unwrap().song);
    assert_eq!(rig.session.song_wait(0, 0).unwrap_err(), LinkError::Command(CommandError::Unavailable));
    assert_eq!(rig.refused(Command::PreviousTrack), CommandError::Unavailable);
    assert_eq!(rig.controller.song_holds(), (false, false));
}

#[test]
fn the_song_and_its_picture_come_and_change() {
    let one = picture(1);
    let mut rig = playing(Some((song("Evening Ferry"), Some(one.clone()))));
    assert!(rig.session.state().unwrap().song);
    let first = now(&mut rig.session, 0);
    let got = first.song.clone().unwrap();
    assert_eq!(
        (got.title.as_str(), got.artist.as_str(), got.app.as_str()),
        ("Evening Ferry", "The Paper Boats", "Music")
    );
    assert_eq!((got.playing, got.next, got.previous, got.length_ms), (true, true, true, Some(228_000)));
    assert_eq!(got.picture.as_deref(), Some(one.id()));
    assert_eq!(rig.session.song_picture(one.id()).unwrap(), Some(one.clone()));

    // Held until something changes.
    let mut waiting = rig.connect();
    let seen = first.rev;
    let phone = std::thread::spawn(move || now(&mut waiting, seen));
    std::thread::sleep(Duration::from_millis(100));
    assert!(!phone.is_finished());
    rig.pc.plays(Some((song("Clay Hills"), None)));
    let second = phone.join().unwrap();
    assert_eq!((title(&second), second.song.as_ref().unwrap().picture.as_deref()), ("Clay Hills", None));
    // The picture of the one before is gone.
    assert_eq!(rig.session.song_picture(one.id()).unwrap(), None);

    // Paused, and then the player is closed.
    rig.pc.plays(Some((Song { playing: false, ..song("Clay Hills") }, None)));
    let third = now(&mut rig.session, second.rev);
    assert!(!third.song.as_ref().unwrap().playing);
    rig.pc.plays(None);
    let last = now(&mut rig.session, third.rev);
    assert_eq!(last.song, None);
    assert!(first.rev < second.rev && second.rev < third.rev && third.rev < last.rev);

    rig.session.run(Command::PreviousTrack).unwrap();
    assert_eq!(rig.pc.done(), ["previous"]);
}

#[test]
fn time_going_by_is_not_told_but_a_jump_is() {
    let mut rig = playing(Some((song("Evening Ferry"), None)));
    let first = now(&mut rig.session, 0);
    let began = Instant::now();
    // The player says where it is, again and again.
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(100));
        let at = 10_000 + began.elapsed().as_millis() as u64;
        rig.pc.plays(Some((Song { position_ms: Some(at), ..song("Evening Ferry") }, None)));
        assert_eq!(rig.session.song_wait(0, first.rev).unwrap(), None);
    }
    assert!(players(&rig).reads >= 5);
    // Who asks afresh hears where it is now.
    let again = now(&mut rig.session, 0);
    let at = again.song.unwrap().position_ms.unwrap();
    assert_eq!(again.rev, first.rev);
    assert!((10_450..13_000).contains(&at), "{at}");

    rig.pc.plays(Some((Song { position_ms: Some(90_000), ..song("Evening Ferry") }, None)));
    let jumped = now(&mut rig.session, first.rev).song.unwrap();
    assert!((90_000..92_000).contains(&jumped.position_ms.unwrap()));
}

#[test]
fn odd_songs_are_made_fit_or_left_out() {
    let long = "طويل ".repeat(400);
    let mut rig = playing(Some((Song { title: format!("{long}\n"), length_ms: None, ..song("") }, None)));
    let radio = now(&mut rig.session, 0);
    let got = radio.song.clone().unwrap();
    assert!(got.title.starts_with("طويل طويل") && got.title.chars().count() <= 200);
    assert_eq!(got.length_ms, None);
    // One that is called nothing is none.
    rig.pc.plays(Some((Song { artist: String::new(), ..song(" ") }, Some(picture(3)))));
    assert_eq!(now(&mut rig.session, radio.rev).song, None);
    assert_eq!(rig.session.song_picture(picture(3).id()).unwrap(), None);
}

#[test]
fn nobody_looking_is_nobody_listening() {
    let mut rig = playing(Some((song("Evening Ferry"), Some(picture(1)))));
    std::thread::sleep(Duration::from_millis(100));
    rig.session.state().unwrap();
    assert_eq!((players(&rig).begun, rig.controller.song_holds()), (0, (false, false)));

    let first = now(&mut rig.session, 0);
    assert_eq!((players(&rig).listeners, rig.controller.song_holds()), (1, (true, true)));
    // A phone that asks again and again keeps the one listener.
    for _ in 0..4 {
        std::thread::sleep(KEEP / 2);
        assert_eq!(rig.session.song_wait(0, first.rev).unwrap(), None);
    }
    assert_eq!(players(&rig).begun, 1);

    // Home is left: soon nothing listens, and nothing is kept of the song.
    wait_until(|| rig.controller.song_holds() == (false, false));
    assert_eq!(players(&rig).listeners, 0);
    let reads = players(&rig).reads;
    rig.pc.plays(Some((song("Clay Hills"), None)));
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(players(&rig).reads, reads);

    // Home is open again: the number of before stands for nothing any more.
    let second = now(&mut rig.session, first.rev);
    assert_eq!(title(&second), "Clay Hills");
    assert_eq!(players(&rig).begun, 2);
}

#[test]
fn a_phone_that_hangs_up_is_not_waited_for() {
    let rig = playing(Some((song("Evening Ferry"), None)));
    let mut waiting = rig.connect();
    let first = now(&mut waiting, 0);
    let closer = waiting.closer().unwrap();
    let phone = std::thread::spawn(move || waiting.song_wait(30, first.rev));
    std::thread::sleep(Duration::from_millis(100));
    closer.close();
    let _ = phone.join().unwrap();
    wait_until(|| rig.controller.song_holds() == (false, false));
}

#[test]
fn two_phones_share_one_listener() {
    let mut rig = playing(Some((song("Evening Ferry"), Some(picture(1)))));
    let tablet = Identity::generate().unwrap();
    let code = rig.server.open_pairing(vec![std::net::Ipv4Addr::LOCALHOST]).unwrap();
    let record = client::pair(&tablet, &code.to_text(), "Tablet").unwrap();
    let mut other = Session::open(&tablet, &record).unwrap();
    let (a, b) = (now(&mut rig.session, 0), now(&mut other, 0));
    assert_eq!((title(&a), a.rev), (title(&b), b.rev));
    let mine = rig.connect();
    let waits: Vec<_> = [mine, other]
        .into_iter()
        .map(|mut s| std::thread::spawn(move || (now(&mut s, a.rev), s.song_picture(picture(2).id()).unwrap())))
        .collect();
    std::thread::sleep(Duration::from_millis(50));
    rig.pc.plays(Some((song("Clay Hills"), Some(picture(2)))));
    for wait in waits {
        let (next, art) = wait.join().unwrap();
        assert_eq!((title(&next), art), ("Clay Hills", Some(picture(2))));
    }
    assert_eq!(players(&rig).begun, 1);
}

#[test]
fn stopping_tether_wakes_whoever_waits() {
    let rig = playing(Some((song("Evening Ferry"), Some(picture(1)))));
    let mut waiting = rig.connect();
    let seen = now(&mut waiting, 0).rev;
    let phone = std::thread::spawn(move || waiting.song_wait(30, seen).unwrap());
    std::thread::sleep(Duration::from_millis(50));
    let controller = Arc::clone(&rig.controller);
    controller.stop();
    assert_eq!(phone.join().unwrap(), None);
    wait_until(|| controller.song_holds() == (false, false));
}

const HERE: PhoneMedia = PhoneMedia { volume: 40, muted: false, playing: true };

/// A phone's own song, which it tells with its sound.
#[test]
fn the_phones_song_comes_with_its_picture_only_when_somebody_looks() {
    let mut rig = rig_built(FakeMachine::default(), |o| o.media_linger = Duration::from_millis(600));
    let phone = rig.phone.fingerprint();
    let cover = picture(3);
    let ferry = Song { picture: Some(cover.id().into()), ..song("Evening Ferry\n") };
    rig.session.report_song(HERE, None, Some(ferry.clone())).unwrap();
    assert!(rig.controller.phone_song_of(phone).is_none(), "it is not there");
    assert_eq!(rig.session.media_wait(0).unwrap(), vec![], "nobody has looked, so nothing is asked for");

    // The small window opens: the picture is asked for, once.
    let (told, none) = rig.controller.phone_song_of(phone).unwrap();
    assert_eq!((told.title.as_str(), none.is_none()), ("Evening Ferry", true));
    assert!((10_000..12_000).contains(&told.position_ms.unwrap()));
    assert!(rig.controller.phone_song_of(phone).is_some());
    assert_eq!(rig.session.media_wait(0).unwrap(), vec![MediaAction::SongPicture]);
    let before = rig.app.media.load(Ordering::SeqCst);
    rig.session.phone_picture(&picture(9)).unwrap();
    assert!(rig.controller.phone_song_of(phone).unwrap().1.is_none(), "that of another song");
    rig.session.phone_picture(&cover).unwrap();
    assert_eq!(rig.controller.phone_song_of(phone).unwrap().1.unwrap().jpeg(), cover.jpeg());
    assert_eq!(rig.app.media.load(Ordering::SeqCst), before + 1, "the window is told once");

    // The same news again is none, whatever the volume does.
    rig.session.report_song(HERE, None, Some(ferry)).unwrap();
    assert_eq!(rig.app.media.load(Ordering::SeqCst), before + 1);
    // Switched off or taken away on the phone: forgotten. So is it with an older phone app.
    rig.session.media_report(HERE).unwrap();
    assert!(rig.controller.phone_song_of(phone).is_none());
    assert_eq!(rig.app.media.load(Ordering::SeqCst), before + 2);
    assert_eq!(rig.session.media_wait(0).unwrap(), vec![]);
}

#[test]
fn a_removed_phone_takes_its_song_along() {
    let mut rig = rig();
    let phone = rig.phone.fingerprint();
    rig.session.report_song(HERE, None, Some(song("Evening Ferry"))).unwrap();
    rig.session.media_wait(0).unwrap();
    assert!(rig.controller.phone_song_of(phone).is_some());
    rig.controller.forget_phone(phone);
    assert!(rig.controller.phone_song_of(phone).is_none());
}
