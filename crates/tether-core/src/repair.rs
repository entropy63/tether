//! For phone sound that is not heard while the link says it is open.
//!
//! It looks once after a connection and once when the phone starts to play. While the
//! phone plays, Windows showing its source as unplugged means a dead link, and one
//! showing it as active means a working one, whatever the meter says. A dead link is
//! made anew (the Reconnect button's way), once, and not again until sound has been
//! heard: a phone playing to its own headphones may look the same and must not be
//! reconnected over and over.
//!
//! Otherwise the small step is tried: stopping and restarting only the PC's side of
//! the stream, which is harmless while nothing is heard, and no more after a few in a
//! row that changed nothing. Where Windows does not list the source at all, a playing
//! phone with nothing heard gets the new link once.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

/// Restarts in a row that brought no sound before the next one is not tried. Sound,
/// or a new connection, starts the count again.
pub const LIMIT: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    Sound,
    /// Nothing, which is also what a paused phone sounds like.
    Nothing,
    /// The phone is muted or at zero on the PC: the person's choice.
    TurnedDown,
    /// Windows' mixer has no entry for the phone.
    NotListed,
}

/// The phone's sound as the PC plays it. Both calls block for a few seconds.
pub trait PhoneSound {
    /// Listens for a short while, and returns as soon as something is heard.
    fn listen(&mut self) -> Heard;
    /// Stops the PC's side of the stream and starts it again. False if it could not.
    fn restart(&mut self) -> bool;
    /// Whether Windows shows the phone's source as unplugged. `None` if it does not
    /// list one.
    fn unplugged(&mut self) -> Option<bool>;
}

#[derive(Default)]
pub struct Repair {
    failed: u8,
    /// The link has been made anew by itself and no sound has been heard since.
    /// Kept from one connection to the next.
    relinked: bool,
}

impl Repair {
    /// Looks, and restarts the PC's side once if that can help. True if the link
    /// itself should now be made anew.
    #[must_use]
    pub fn check(&mut self, why: &str, playing: bool, sound: &mut impl PhoneSound) -> bool {
        let heard = sound.listen();
        match heard {
            Heard::Sound => {
                self.arrived();
                log::info!("audio repair ({why}): sound is arriving");
                return false;
            }
            Heard::TurnedDown => {
                log::info!("audio repair ({why}): the phone is muted or at zero on the PC, left alone");
                return false;
            }
            Heard::Nothing | Heard::NotListed => {}
        }
        // A paused phone says nothing about the link.
        let unplugged = if playing { sound.unplugged() } else { None };
        if unplugged == Some(true) {
            return self.relink(why, "the phone is playing and its source is unplugged");
        }
        if heard == Heard::NotListed {
            log::info!("audio repair ({why}): the phone is not in the Windows mixer");
        } else if self.failed >= LIMIT {
            log::info!("audio repair ({why}): nothing heard; {LIMIT} restarts did not help, not trying again");
        } else {
            log::info!("audio repair ({why}): nothing heard, restarting the PC's side of the stream");
            if self.restart(why, sound) {
                return false;
            }
            self.failed += 1;
        }
        playing && unplugged.is_none() && self.relink(why, "the phone is playing and nothing is heard")
    }

    /// Whether to make the link anew: once until sound is heard.
    fn relink(&mut self, why: &str, seen: &str) -> bool {
        if self.relinked {
            log::info!("audio repair ({why}): {seen}; a new link did not help, not trying again");
            return false;
        }
        self.relinked = true;
        log::info!("audio repair ({why}): {seen}, making the link anew");
        true
    }

    fn arrived(&mut self) {
        self.failed = 0;
        self.relinked = false;
    }

    /// For the Reconnect button: whether the link still has to be reopened. With
    /// nothing heard the smaller step is tried first.
    pub fn reconnect_needed(&mut self, sound: &mut impl PhoneSound) -> bool {
        let why = "Reconnect pressed";
        // With the source unplugged there is no stream to restart.
        if sound.listen() != Heard::Nothing || sound.unplugged() == Some(true) {
            return true;
        }
        log::info!("audio repair ({why}): nothing heard, restarting the PC's side of the stream first");
        !self.restart(why, sound)
    }

    /// Whether sound came.
    fn restart(&mut self, why: &str, sound: &mut impl PhoneSound) -> bool {
        if !sound.restart() {
            log::warn!("audio repair ({why}): the restart did not work");
            return false;
        }
        let came = sound.listen() == Heard::Sound;
        if came {
            self.arrived();
            log::info!("audio repair ({why}): sound after the restart");
        } else {
            log::info!("audio repair ({why}): still nothing after the restart");
        }
        came
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RepairTiming {
    /// From a new connection to the first look.
    pub after_connect: Duration,
    /// From the phone saying it plays to the look.
    pub after_playing: Duration,
}

impl Default for RepairTiming {
    fn default() -> Self {
        Self { after_connect: Duration::from_secs(4), after_playing: Duration::from_secs(4) }
    }
}

enum Msg {
    Connected(bool),
    Playing(bool),
    Reconnect,
}

/// Cheap to clone. Nothing sent through it waits for the sound to be listened to.
#[derive(Clone)]
pub struct RepairHandle {
    tx: Sender<Msg>,
}

impl RepairHandle {
    /// Tell it of every status change: a change to connected is a new connection.
    pub fn connected(&self, connected: bool) {
        let _ = self.tx.send(Msg::Connected(connected));
    }

    /// The phone says it has started or stopped playing.
    pub fn phone_playing(&self, playing: bool) {
        let _ = self.tx.send(Msg::Playing(playing));
    }

    /// The Reconnect button, while connected.
    pub fn reconnect(&self) {
        let _ = self.tx.send(Msg::Reconnect);
    }
}

/// Starts the thread that does the listening. It sleeps unless a look is due.
/// `reconnect` reopens the link.
pub fn start(
    sound: impl PhoneSound + Send + 'static,
    timing: RepairTiming,
    reconnect: impl Fn() + Send + 'static,
) -> RepairHandle {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("tether-repair".into())
        .spawn(move || run(sound, timing, rx, reconnect))
        .expect("spawn repair thread");
    RepairHandle { tx }
}

fn run(mut sound: impl PhoneSound, timing: RepairTiming, rx: Receiver<Msg>, reconnect: impl Fn()) {
    let mut repair = Repair::default();
    let mut connected = false;
    let mut playing = false;
    let mut due: Option<(Instant, &'static str)> = None;
    loop {
        let msg = match due {
            Some((at, why)) => match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(msg) => msg,
                Err(RecvTimeoutError::Timeout) => {
                    due = None;
                    if repair.check(why, playing, &mut sound) {
                        reconnect();
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match rx.recv() {
                Ok(msg) => msg,
                Err(_) => return,
            },
        };
        match msg {
            Msg::Connected(now) if now != connected => {
                connected = now;
                repair.failed = 0;
                due = now.then(|| (Instant::now() + timing.after_connect, "after connecting"));
            }
            Msg::Connected(_) => {}
            Msg::Playing(now) => {
                playing = now;
                let said = if now { "playing" } else { "not playing" };
                log::info!("audio repair: the phone says it is {said}");
                // A look already due sooner stays.
                let at = Instant::now() + timing.after_playing;
                if now && connected && due.is_none_or(|(sooner, _)| at < sooner) {
                    due = Some((at, "the phone says it is playing"));
                }
            }
            Msg::Reconnect => {
                due = None;
                if repair.reconnect_needed(&mut sound) {
                    reconnect();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    /// What is heard is scripted; after the script, nothing. Every call is recorded.
    #[derive(Clone, Default)]
    struct Fake {
        heard: Arc<Mutex<VecDeque<Heard>>>,
        calls: Arc<Mutex<Vec<&'static str>>>,
        cannot_restart: bool,
        unplugged: Arc<Mutex<Option<bool>>>,
    }

    impl Fake {
        fn hearing(heard: &[Heard]) -> Self {
            Self { heard: Arc::new(Mutex::new(heard.iter().copied().collect())), ..Self::default() }
        }
        fn restarts(&self) -> usize {
            self.calls.lock().unwrap().iter().filter(|c| **c == "restart").count()
        }
        fn shows(self, unplugged: bool) -> Self {
            *self.unplugged.lock().unwrap() = Some(unplugged);
            self
        }
        fn listens(&self) -> usize {
            self.calls.lock().unwrap().iter().filter(|c| **c == "listen").count()
        }
    }

    impl PhoneSound for Fake {
        fn listen(&mut self) -> Heard {
            self.calls.lock().unwrap().push("listen");
            self.heard.lock().unwrap().pop_front().unwrap_or(Heard::Nothing)
        }
        fn restart(&mut self) -> bool {
            self.calls.lock().unwrap().push("restart");
            !self.cannot_restart
        }
        fn unplugged(&mut self) -> Option<bool> {
            *self.unplugged.lock().unwrap()
        }
    }

    #[test]
    fn sound_that_arrives_is_left_alone() {
        let mut fake = Fake::hearing(&[Heard::Sound]);
        let _ = Repair::default().check("test", false, &mut fake);
        assert_eq!(fake.restarts(), 0);
    }

    #[test]
    fn nothing_heard_restarts_once_and_listens_again() {
        let mut fake = Fake::hearing(&[Heard::Nothing, Heard::Sound]);
        let _ = Repair::default().check("test", false, &mut fake);
        assert_eq!(*fake.calls.lock().unwrap(), ["listen", "restart", "listen"]);
    }

    #[test]
    fn a_muted_or_missing_phone_is_not_touched() {
        for heard in [Heard::TurnedDown, Heard::NotListed] {
            let mut fake = Fake::hearing(&[heard]);
            let _ = Repair::default().check("test", false, &mut fake);
            assert_eq!(fake.restarts(), 0, "{heard:?}");
        }
    }

    #[test]
    fn restarts_that_change_nothing_stop_and_sound_starts_the_count_again() {
        let mut fake = Fake::default();
        let mut repair = Repair::default();
        for _ in 0..10 {
            let _ = repair.check("test", false, &mut fake);
        }
        assert_eq!(fake.restarts(), usize::from(LIMIT));

        fake.heard.lock().unwrap().push_back(Heard::Sound);
        let _ = repair.check("test", false, &mut fake);
        let _ = repair.check("test", false, &mut fake);
        assert_eq!(fake.restarts(), usize::from(LIMIT) + 1);
    }

    #[test]
    fn a_restart_that_cannot_be_done_counts_too() {
        let mut fake = Fake { cannot_restart: true, ..Fake::default() };
        let mut repair = Repair::default();
        for _ in 0..10 {
            let _ = repair.check("test", false, &mut fake);
        }
        assert_eq!(fake.restarts(), usize::from(LIMIT));
    }

    #[test]
    fn reconnect_reopens_the_link_only_when_the_restart_does_not_bring_sound() {
        let mut fake = Fake::hearing(&[Heard::Nothing, Heard::Sound]);
        assert!(!Repair::default().reconnect_needed(&mut fake));
        assert_eq!(fake.restarts(), 1);

        let mut fake = Fake::default();
        assert!(Repair::default().reconnect_needed(&mut fake));
        assert_eq!(fake.restarts(), 1);

        // With sound there, or nothing to restart, the button does what it says.
        for heard in [Heard::Sound, Heard::TurnedDown, Heard::NotListed] {
            let mut fake = Fake::hearing(&[heard]);
            assert!(Repair::default().reconnect_needed(&mut fake), "{heard:?}");
            assert_eq!(fake.restarts(), 0);
        }
    }

    fn quick() -> RepairTiming {
        RepairTiming { after_connect: Duration::from_millis(30), after_playing: Duration::from_millis(10) }
    }

    fn until(what: impl Fn() -> bool) {
        for _ in 0..400 {
            if what() {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("did not happen");
    }

    fn settle() {
        thread::sleep(Duration::from_millis(100));
    }

    #[test]
    fn a_new_connection_is_looked_at_once() {
        let fake = Fake::default();
        let handle = start(fake.clone(), quick(), || {});
        handle.connected(true);
        handle.connected(true);
        until(|| fake.restarts() == 1);
        settle();
        assert_eq!((fake.restarts(), fake.listens()), (1, 2));
    }

    #[test]
    fn a_connection_that_ends_before_the_look_is_not_looked_at() {
        let fake = Fake::default();
        let handle = start(fake.clone(), quick(), || {});
        handle.connected(true);
        handle.connected(false);
        handle.phone_playing(true);
        settle();
        assert_eq!(fake.listens(), 0);
    }

    #[test]
    fn the_phone_starting_to_play_is_a_reason_to_look_again() {
        let fake = Fake::default();
        let handle = start(fake.clone(), quick(), || {});
        handle.connected(true);
        until(|| fake.restarts() == 1);
        handle.phone_playing(true);
        until(|| fake.restarts() == 2);
    }

    #[test]
    fn a_new_connection_starts_the_count_again() {
        let fake = Fake::default();
        let handle = start(fake.clone(), quick(), || {});
        handle.connected(true);
        for n in 1..=usize::from(LIMIT) {
            until(|| fake.restarts() == n);
            handle.phone_playing(false);
            handle.phone_playing(true);
        }
        settle();
        assert_eq!(fake.restarts(), usize::from(LIMIT));
        handle.connected(false);
        handle.connected(true);
        until(|| fake.restarts() == usize::from(LIMIT) + 1);
    }

    #[test]
    fn the_button_reopens_the_link_after_a_restart_that_did_not_help() {
        let fake = Fake::default();
        let reopened = Arc::new(Mutex::new(0));
        let count = reopened.clone();
        let slow = RepairTiming { after_connect: Duration::from_secs(60), ..quick() };
        let handle = start(fake.clone(), slow, move || *count.lock().unwrap() += 1);
        handle.connected(true);
        handle.reconnect();
        until(|| *reopened.lock().unwrap() == 1);
        assert_eq!(fake.restarts(), 1);
    }

    #[test]
    fn while_the_phone_plays_silence_makes_the_link_anew_once_until_sound_is_heard() {
        let mut fake = Fake::default();
        let mut repair = Repair::default();
        assert!(repair.check("test", true, &mut fake));
        assert_eq!(fake.restarts(), 1, "the smaller step comes first");
        for _ in 0..5 {
            assert!(!repair.check("test", true, &mut fake));
        }
        fake.heard.lock().unwrap().push_back(Heard::Sound);
        assert!(!repair.check("test", true, &mut fake));
        assert!(repair.check("test", true, &mut fake));
    }

    #[test]
    fn the_link_is_not_made_anew_by_itself_for_a_paused_or_muted_phone() {
        let mut fake = Fake::default();
        assert!(!Repair::default().check("test", false, &mut fake));
        let mut fake = Fake::hearing(&[Heard::TurnedDown]);
        assert!(!Repair::default().check("test", true, &mut fake));
        // Sound after the restart is enough.
        let mut fake = Fake::hearing(&[Heard::Nothing, Heard::Sound]);
        assert!(!Repair::default().check("test", true, &mut fake));
        // No entry at all is silence too.
        let mut fake = Fake::hearing(&[Heard::NotListed]);
        assert!(Repair::default().check("test", true, &mut fake));
    }

    #[test]
    fn a_playing_phone_gets_one_new_link_however_many_connections_follow() {
        let fake = Fake::default();
        let reopened = Arc::new(Mutex::new(0));
        let count = reopened.clone();
        let handle = start(fake.clone(), quick(), move || *count.lock().unwrap() += 1);
        handle.phone_playing(true);
        for n in 1..=4 {
            handle.connected(false);
            handle.connected(true);
            until(|| fake.restarts() >= n.min(usize::from(LIMIT)));
            settle();
        }
        assert_eq!(*reopened.lock().unwrap(), 1);
    }

    #[test]
    fn a_playing_phone_with_an_unplugged_source_gets_one_new_link() {
        let mut fake = Fake::default().shows(true);
        let mut repair = Repair::default();
        assert!(repair.check("test", true, &mut fake));
        assert!(!repair.check("test", true, &mut fake));
        // Muting a stream that is not there does nothing for it.
        assert_eq!(fake.restarts(), 0);
        fake.heard.lock().unwrap().push_back(Heard::Sound);
        assert!(!repair.check("test", true, &mut fake));
        assert!(repair.check("test", true, &mut fake));
    }

    #[test]
    fn an_active_source_is_a_working_link_whatever_the_meter_shows() {
        let mut fake = Fake::default().shows(false);
        assert!(!Repair::default().check("test", true, &mut fake));
        assert_eq!(fake.restarts(), 1);
    }

    #[test]
    fn an_unplugged_source_says_nothing_while_the_phone_is_paused() {
        let mut fake = Fake::default().shows(true);
        assert!(!Repair::default().check("test", false, &mut fake));
        assert_eq!(fake.restarts(), 1);
    }

    #[test]
    fn reconnect_goes_straight_to_the_link_when_the_source_is_unplugged() {
        let mut fake = Fake::default().shows(true);
        assert!(Repair::default().reconnect_needed(&mut fake));
        assert_eq!(fake.restarts(), 0);
    }
}
