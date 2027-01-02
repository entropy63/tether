//! When the phone is called, what the app sees meanwhile, and how it goes on after
//! everything that can go wrong. Nothing here waits or looks at a clock: times come in.

use std::time::{Duration, Instant};

use tether_frames::{Ask, Say, Size, Words, FPS};
use tether_link::camera::{
    CameraCall, CameraInfo, CameraKept, CameraNo, CameraPhones, CameraReady, CameraView, NoCamera, Stands,
};
use tether_link::Fingerprint;

use super::rate::Rate;

/// Some apps open a camera only to look at it. Nobody is called for that.
const PEEK: Duration = Duration::from_millis(300);
/// An app that lets go and comes back at once keeps the phone's camera on.
const LINGER: Duration = Duration::from_secs(3);
/// The phone has this long to open its connection.
const ANSWER: Duration = Duration::from_secs(4);
/// And this long from then to its first picture.
const FIRST: Duration = Duration::from_secs(10);
/// The last picture may stand still for this long.
const STALE: Duration = Duration::from_secs(1);
/// The same after another lens or size was asked for.
const SETTLE: Duration = Duration::from_secs(3);
/// After a cut the phone tries again by itself for about this long.
const RECONNECT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    /// An app asked; it may only be looking.
    Peek {
        since: Instant,
    },
    /// The call stands and the phone has not taken it.
    Calling {
        since: Instant,
    },
    /// The phone is connected; no picture yet. `again`: there were some before.
    Opened {
        link: u64,
        since: Instant,
        again: bool,
    },
    Live {
        link: u64,
        last: Instant,
    },
    /// The connection ended; the phone tries again by itself.
    Lost {
        since: Instant,
        last: Option<Instant>,
    },
    /// No video for this reason. The call still stands, if there is one.
    No(Words),
}

pub(super) struct Desk {
    allowed: bool,
    pub phones: CameraPhones,
    /// The apps that have the camera open, and what each takes.
    apps: Vec<(u64, Ask)>,
    opened: u64,
    /// The largest of those; the last one's while none has it.
    size: Size,
    /// The same for the pictures a second.
    fps: u16,
    /// The last app let go then, and the phone is not told yet.
    free: Option<Instant>,
    call: Option<u64>,
    last_call: u64,
    phase: Phase,
    links: u64,
    /// Until then no picture is no fault.
    settles: Option<Instant>,
    /// Of the phone's last [`tether_link::camera::Packet::Look`].
    pub turn: u8,
    /// Where the picture was when it was taken hold of.
    held: Option<CameraView>,
    /// Of the connection that counts.
    rate: Rate,
}

fn words_for(why: CameraNo) -> Words {
    match why {
        CameraNo::Off | CameraNo::Stopped => Words::Off,
        CameraNo::Touch => Words::Tap,
        CameraNo::InUse => Words::InUse,
        CameraNo::TooHot => Words::TooHot,
        CameraNo::Failed => Words::Failed,
    }
}

impl Desk {
    pub fn new(kept: CameraKept) -> Self {
        Self {
            allowed: false,
            phones: CameraPhones::new(kept),
            apps: Vec::new(),
            opened: 0,
            size: Size::P720,
            fps: FPS,
            free: None,
            call: None,
            last_call: 0,
            phase: Phase::Idle,
            links: 0,
            settles: None,
            turn: 0,
            held: None,
            rate: Rate::default(),
        }
    }

    pub fn allowed(&self) -> bool {
        self.allowed
    }

    /// An app has the camera open.
    pub fn using(&self) -> bool {
        !self.apps.is_empty()
    }

    /// The phone whose video is shown, or was a moment ago.
    pub fn user(&self) -> Option<Fingerprint> {
        let on = matches!(self.phase, Phase::Opened { .. } | Phase::Live { .. } | Phase::Lost { .. });
        self.phones.chosen().filter(|_| on && self.using())
    }

    /// The call that stands, whatever phone it is for.
    pub fn standing(&self) -> Option<u64> {
        self.call
    }

    /// What `phone` is to send, if it is the one that is called.
    pub fn wanted_of(&self, phone: Fingerprint) -> Option<(u64, CameraInfo)> {
        let call = self.call.filter(|_| self.phones.chosen() == Some(phone))?;
        // No more pictures than the app that takes most of them: they would only be thrown away.
        Some((call, self.phones.info(phone, self.size.height() as u16, self.fps as u8)?))
    }

    pub fn news(&self, phone: Fingerprint, ready: &CameraReady) -> Option<CameraCall> {
        ready.news(self.wanted_of(phone).map(|(call, info)| CameraCall::new(call, &info)))
    }

    /// `takes`: a [`Size`] alone is one with 30 pictures a second.
    pub fn app_opens(&mut self, takes: impl Into<Ask>, now: Instant) -> u64 {
        self.opened += 1;
        self.sizes(now, |apps, opened| apps.push((opened, takes.into())));
        self.free = None;
        if self.phase == Phase::Idle {
            self.phase = Phase::Peek { since: now };
        }
        self.opened
    }

    pub fn app_closes(&mut self, app: u64, now: Instant) {
        self.sizes(now, |apps, _| apps.retain(|(id, _)| *id != app));
        if self.using() || self.free.is_some() || self.phase == Phase::Idle {
            return;
        }
        if self.call.is_some() {
            self.free = Some(now);
        } else {
            self.release();
        }
    }

    fn sizes(&mut self, now: Instant, change: impl FnOnce(&mut Vec<(u64, Ask)>, u64)) {
        self.changing(now, |desk| {
            change(&mut desk.apps, desk.opened);
            let takes = || desk.apps.iter().map(|(_, takes)| takes);
            if let (Some(size), Some(fps)) = (takes().map(|t| t.size).max(), takes().map(|t| t.fps).max()) {
                (desk.size, desk.fps) = (size, fps);
            }
        });
    }

    /// Nobody wants the camera any more.
    fn release(&mut self) {
        self.call = None;
        self.free = None;
        self.settles = None;
        self.held = None;
        self.phase = Phase::Idle;
        self.phones.off();
    }

    pub fn allow(&mut self, on: bool, now: Instant) {
        self.allowed = on;
        if !on && self.phase != Phase::Idle {
            self.release();
            if self.using() {
                self.phase = Phase::No(Words::OffHere);
            }
        } else if on && self.phase == Phase::No(Words::OffHere) {
            self.phase = Phase::Peek { since: now };
        }
    }

    /// Whatever `what` does to the choice of the phone: a call that stands goes to the new one
    /// under a new number, since the one before may be chosen again and has heard the old one.
    pub fn choose<T>(&mut self, now: Instant, what: impl FnOnce(&mut CameraPhones) -> T) -> T {
        let before = self.phones.chosen();
        let done = what(&mut self.phones);
        if before != self.phones.chosen() && self.call.is_some() {
            self.last_call += 1;
            self.call = Some(self.last_call);
            (self.settles, self.held, self.turn) = (None, None, 0);
            self.phase = self.calls(now);
        }
        done
    }

    /// Whatever `what` does to what the phone is to send: a new lens or size takes a moment.
    pub fn changing<T>(&mut self, now: Instant, what: impl FnOnce(&mut Self) -> T) -> T {
        let sends = |desk: &Self| {
            let info = desk.phones.chosen().and_then(|phone| desk.wanted_of(phone));
            info.map(|(_, info)| CameraInfo { view: CameraView::default(), ..info })
        };
        let before = sends(self);
        let done = what(self);
        if before.is_some() && sends(self) != before {
            (self.settles, self.held) = (Some(now + SETTLE), None);
        }
        done
    }

    /// The chosen phone is called, unless it is known that it would be for nothing.
    fn calls(&self, now: Instant) -> Phase {
        match self.phones.stands(now) {
            None | Some(Stands::Cannot) => Phase::No(Words::NotSetUp),
            Some(Stands::Off) => Phase::No(Words::Off),
            // One that is away may be just coming back.
            Some(Stands::Ready | Stands::Away | Stands::InUse) => Phase::Calling { since: now },
        }
    }

    /// A phone at home begins to wait. `ready` `None`: it did not speak of a camera. `true`:
    /// what is kept has changed.
    pub fn comes(&mut self, phone: Fingerprint, ready: Option<&CameraReady>, now: Instant) -> bool {
        let changed = self.changing(now, |desk| desk.choose(now, |phones| phones.comes(phone, ready)));
        let open = matches!(self.phase, Phase::Calling { .. } | Phase::No(_));
        let (Some(call), true) = (self.call, open && self.phones.chosen() == Some(phone)) else { return changed };
        match self.calls(now) {
            // It has not heard of this call yet. One that has, and said no, stays at no.
            Phase::Calling { .. } if ready.is_some_and(|r| r.seen != call) => {
                if !matches!(self.phase, Phase::Calling { .. }) {
                    self.phase = Phase::Calling { since: now };
                }
            }
            Phase::Calling { .. } => {}
            no => self.phase = no,
        }
        changed
    }

    pub fn opens(&mut self, phone: Fingerprint, call: u64, now: Instant) -> Result<(u64, CameraInfo), NoCamera> {
        if !self.allowed {
            return Err(NoCamera::Off);
        }
        self.call.filter(|standing| *standing == call).ok_or(NoCamera::Gone)?;
        let (_, info) = self.wanted_of(phone).ok_or(NoCamera::Taken)?;
        let again = matches!(self.phase, Phase::Live { .. } | Phase::Lost { .. } | Phase::Opened { again: true, .. });
        self.links += 1;
        self.rate = Rate::default();
        self.settles = None;
        self.phase = Phase::Opened { link: self.links, since: now, again };
        Ok((self.links, info))
    }

    /// Whether this connection is the one that counts.
    pub fn counts(&self, link: u64) -> bool {
        matches!(self.phase, Phase::Opened { link: l, .. } | Phase::Live { link: l, .. } if l == link)
    }

    pub fn picture(&mut self, link: u64, now: Instant) -> bool {
        let counts = self.counts(link);
        if counts {
            self.phase = Phase::Live { link, last: now };
            self.rate.comes(now);
        }
        counts
    }

    /// How many pictures a second the phone sends. `None`: the app does not see its video.
    pub fn rate(&self, now: Instant) -> Option<u16> {
        let live = self.using() && matches!(self.phase, Phase::Live { .. }) && self.shown(now).is_none();
        self.rate.now(now).filter(|_| live)
    }

    pub fn closed(&mut self, link: u64, now: Instant) {
        if self.counts(link) {
            let last = if let Phase::Live { last, .. } = self.phase { Some(last) } else { None };
            self.settles = None;
            self.phase = Phase::Lost { since: now, last };
        }
    }

    /// The phone ends the video with a word.
    pub fn ended(&mut self, link: u64, why: CameraNo) {
        if self.counts(link) {
            self.phase = Phase::No(words_for(why));
        }
    }

    /// It answers the call with a word, and no video.
    pub fn says_no(&mut self, phone: Fingerprint, call: u64, why: CameraNo) {
        let playing = matches!(self.phase, Phase::Opened { .. } | Phase::Live { .. });
        if self.call == Some(call) && self.phones.chosen() == Some(phone) && !playing {
            self.phase = Phase::No(words_for(why));
        }
    }

    /// The phone was removed from Tether.
    pub fn forget(&mut self, phone: Fingerprint, now: Instant) -> bool {
        self.choose(now, |phones| phones.forget(phone))
    }

    /// `millis`: the wall clock, so that the numbers of calls grow over restarts of Tether too.
    pub fn tick(&mut self, now: Instant, millis: u64) {
        if self.free.is_some_and(|at| now >= at + LINGER) {
            self.release();
        }
        self.phase = match self.phase {
            Phase::Peek { since } if now >= since + PEEK => {
                if self.allowed {
                    self.last_call = millis.max(self.last_call + 1);
                    self.call = Some(self.last_call);
                    self.turn = 0;
                    self.calls(now)
                } else {
                    Phase::No(Words::OffHere)
                }
            }
            Phase::Calling { since } if now >= since + ANSWER => Phase::No(Words::NotReachable),
            Phase::Opened { since, .. } if now >= since + FIRST => Phase::No(Words::Failed),
            Phase::Lost { since, .. } if now >= since + RECONNECT => Phase::No(Words::NotReachable),
            other => other,
        };
    }

    fn stale(&self, last: Instant) -> Instant {
        self.settles.map_or(last + STALE, |at| at.max(last + STALE))
    }

    /// What the app is to see; `None`: the video.
    pub fn shown(&self, now: Instant) -> Option<Say> {
        let words = match self.phase {
            Phase::Idle | Phase::Peek { .. } | Phase::Calling { .. } | Phase::Opened { again: false, .. } => {
                Words::Starting
            }
            Phase::Live { last, .. } | Phase::Lost { last: Some(last), .. } if now < self.stale(last) => return None,
            Phase::Opened { .. } | Phase::Live { .. } | Phase::Lost { .. } => Words::Reconnecting,
            Phase::No(words) => words,
        };
        let device = self.phones.chosen().and_then(|phone| self.phones.device(phone));
        Some(Say { words, tablet: device.is_some_and(|d| d.tablet) })
    }

    /// When something changes by itself. `None`: never, so nobody has to wake.
    pub fn next(&self, now: Instant) -> Option<Instant> {
        let stale = |last: Instant| Some(self.stale(last)).filter(|at| *at > now);
        let phase = match self.phase {
            Phase::Peek { since } => Some(since + PEEK),
            Phase::Calling { since } => Some(since + ANSWER),
            Phase::Opened { since, .. } => Some(since + FIRST),
            Phase::Live { last, .. } => stale(last),
            Phase::Lost { since, last } => last.and_then(stale).or(Some(since + RECONNECT)),
            Phase::Idle | Phase::No(_) => None,
        };
        [phase, self.free.map(|at| at + LINGER), self.phones.all(now).1].into_iter().flatten().min()
    }

    /// The picture was dragged so far: see `docs/camera-page.md`.
    pub fn drag(&mut self, phone: Fingerprint, right: f64, down: f64, begin: bool) {
        if begin || self.held.is_none() {
            self.held = self.phones.view(phone);
        }
        let Some(held) = self.held.filter(|_| right.is_finite() && down.is_finite()) else { return };
        // Upright it fills only so much of the width of the picture that the person sees.
        const UPRIGHT: f64 = 9.0 / 16.0 * 9.0 / 16.0;
        let right = if self.turn % 2 == 1 { right / UPRIGHT } else { right };
        self.phones.look(phone, held.dragged(right, down, self.turn, false));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;

    use tether_link::camera::{Lens, LensId, LensKind, Rate};

    use super::*;

    const A: Fingerprint = Fingerprint([1; 32]);
    const B: Fingerprint = Fingerprint([2; 32]);

    fn at(ms: u64) -> Instant {
        static START: OnceLock<Instant> = OnceLock::new();
        *START.get_or_init(Instant::now) + Duration::from_millis(ms)
    }

    fn lens(id: &str, front: bool, sizes: &[u16]) -> Lens {
        let kind = if front { LensKind::Front } else { LensKind::Main };
        let id = LensId::new(id).unwrap();
        let rates = [15, 24, 30, 60].map(|fps| Rate { fps, most: 1080 }).into();
        Lens { id, front, kind, zoom: 100, least: 100, most: 800, moves: true, sizes: sizes.into(), rates }
    }

    fn ready(on: bool, seen: u64, tablet: bool) -> CameraReady {
        let lenses = vec![lens("1", true, &[360, 720]), lens("0", false, &[360, 720, 1080])];
        CameraReady { on, seen, tablet, lenses }
    }

    /// Phone A is the camera and waits.
    fn desk() -> Desk {
        let mut desk = Desk::new(CameraKept::default());
        desk.allow(true, at(0));
        desk.comes(A, Some(&ready(true, 0, false)), at(0));
        desk
    }

    /// An app opened at 0 and the phone is called.
    fn asked(desk: &mut Desk) -> (u64, u64) {
        let app = desk.app_opens(Size::P720, at(0));
        desk.tick(at(300), 1_000);
        (app, desk.standing().unwrap())
    }

    fn sees(desk: &Desk, ms: u64) -> Option<Words> {
        desk.shown(at(ms)).map(|say| say.words)
    }

    fn live(desk: &mut Desk) -> (u64, u64, u64) {
        let (app, call) = asked(desk);
        let (link, _) = desk.opens(A, call, at(500)).unwrap();
        assert!(desk.picture(link, at(600)));
        (app, call, link)
    }

    #[test]
    fn a_peek_calls_nobody() {
        let mut desk = desk();
        let app = desk.app_opens(Size::P720, at(0));
        desk.tick(at(299), 1_000);
        assert_eq!((desk.standing(), sees(&desk, 299)), (None, Some(Words::Starting)));
        desk.app_closes(app, at(299));
        desk.tick(at(5_000), 1_000);
        assert_eq!((desk.standing(), desk.next(at(5_000))), (None, None));
    }

    #[test]
    fn opening_and_closing_in_a_hurry_is_one_call() {
        let mut desk = desk();
        let (mut app, call) = asked(&mut desk);
        for i in 0..10u64 {
            desk.app_closes(app, at(400 + i * 200));
            desk.tick(at(450 + i * 200), 2_000);
            app = desk.app_opens(Size::P1080, at(500 + i * 200));
            desk.tick(at(550 + i * 200), 2_000);
            assert_eq!(desk.standing(), Some(call));
        }
    }

    #[test]
    fn it_ends_a_moment_after_the_last_app() {
        let mut desk = desk();
        let (app, _, link) = live(&mut desk);
        let other = desk.app_opens(Size::P1080, at(700));
        desk.phones.look(A, CameraView { zoom: 200, x: 0, y: 0 });
        desk.app_closes(app, at(800));
        desk.app_closes(app, at(800));
        assert!(desk.using());
        desk.app_closes(other, at(1_000));
        desk.picture(link, at(3_900));
        assert!(!desk.using() && desk.user().is_none());
        assert!(desk.next(at(3_900)).unwrap() <= at(4_000));
        desk.tick(at(3_999), 2_000);
        assert!(desk.counts(link));
        desk.tick(at(4_000), 2_000);
        assert!(!desk.counts(link));
        // Its zoom is forgotten, and its next wait hears that the call is over.
        assert_eq!(desk.phones.view(A), Some(CameraView::default()));
        assert_eq!(desk.news(A, &ready(true, 1_000, false)), Some(CameraCall::default()));
        assert_eq!((desk.standing(), desk.next(at(4_000))), (None, None));
    }

    #[test]
    fn only_the_chosen_one_is_called() {
        let mut desk = desk();
        desk.comes(B, Some(&ready(true, 0, true)), at(0));
        let (_, call, old) = live(&mut desk);
        let heard = desk.news(A, &ready(true, 0, false)).unwrap();
        assert_eq!((heard.call, heard.height), (call, 720));
        assert_eq!(desk.news(B, &ready(true, 0, true)), None);
        assert_eq!(desk.opens(B, call, at(700)).unwrap_err(), NoCamera::Taken);
        // The person chooses the tablet: a new call for it, and the phone is let go.
        assert!(desk.choose(at(800), |phones| phones.pick(B)));
        let next = desk.standing().unwrap();
        assert!(next > call && !desk.counts(old));
        assert_eq!(desk.shown(at(810)), Some(Say { words: Words::Starting, tablet: true }));
        assert_eq!(desk.news(B, &ready(true, 0, true)).unwrap().call, next);
        assert_eq!(desk.news(A, &ready(true, call, false)), Some(CameraCall::default()));
        assert_eq!(desk.opens(A, call, at(900)).unwrap_err(), NoCamera::Gone);
        assert_eq!(desk.opens(A, next, at(900)).unwrap_err(), NoCamera::Taken);
        desk.opens(B, next, at(900)).unwrap();
        // The end of the old one is nothing to the new one.
        desk.closed(old, at(950));
        assert_eq!(desk.user(), Some(B));
    }

    #[test]
    fn the_old_connection_ending_late_changes_nothing() {
        let mut desk = desk();
        let (_, call, old) = live(&mut desk);
        let (new, _) = desk.opens(A, call, at(2_000)).unwrap();
        assert!(desk.picture(new, at(2_100)));
        desk.closed(old, at(2_200));
        assert!(!desk.picture(old, at(2_250)));
        assert_eq!(sees(&desk, 2_300), None);
    }

    #[test]
    fn a_cut_shows_the_last_picture_then_words() {
        let mut desk = desk();
        let (_, call, link) = live(&mut desk);
        desk.closed(link, at(700));
        assert_eq!((sees(&desk, 1_500), desk.next(at(1_500))), (None, Some(at(1_600))));
        assert_eq!((sees(&desk, 1_600), desk.next(at(1_600))), (Some(Words::Reconnecting), Some(at(10_700))));
        let (link, _) = desk.opens(A, call, at(3_000)).unwrap();
        assert_eq!(sees(&desk, 3_000), Some(Words::Reconnecting));
        desk.picture(link, at(3_100));
        assert_eq!(sees(&desk, 3_100), None);
    }

    #[test]
    fn the_rate_is_told_only_of_video_that_is_seen() {
        let mut desk = desk();
        let (app, call, link) = live(&mut desk);
        assert_eq!(desk.rate(at(600)), None, "it has only just begun");
        (1..60).for_each(|i| assert!(desk.picture(link, at(600 + i * 1000 / 30))));
        assert_eq!(desk.rate(at(2_600)), Some(30));
        // Nothing comes: it falls, and is gone with the words.
        assert!(desk.rate(at(3_500)).unwrap() < 30);
        assert_eq!((sees(&desk, 3_600), desk.rate(at(3_600))), (Some(Words::Reconnecting), None));
        // A new lens takes its time, without words: then it is really 0.
        desk.picture(link, at(4_000));
        desk.changing(at(4_000), |desk| desk.phones.use_side(A, false));
        assert_eq!((sees(&desk, 6_500), desk.rate(at(6_500))), (None, Some(0)));
        // The line is cut: gone at once, and the next one counts for itself.
        desk.picture(link, at(6_600));
        desk.closed(link, at(6_700));
        assert_eq!((sees(&desk, 6_700), desk.rate(at(6_700))), (None, None));
        let (link, _) = desk.opens(A, call, at(6_800)).unwrap();
        (0..15).for_each(|i| assert!(desk.picture(link, at(6_900 + i * 1000 / 15))));
        assert_eq!((desk.rate(at(7_300)), desk.rate(at(7_880))), (None, Some(15)));
        desk.ended(link, CameraNo::InUse);
        assert_eq!(desk.rate(at(7_880)), None);
        // Nobody looks any more, though the phone still sends for a moment.
        let (link, _) = desk.opens(A, call, at(8_000)).unwrap();
        (0..15).for_each(|i| assert!(desk.picture(link, at(8_000 + i * 1000 / 15))));
        desk.app_closes(app, at(8_950));
        assert_eq!(desk.rate(at(8_960)), None);
    }

    #[test]
    fn an_hour_of_sleep_is_a_cut() {
        let mut desk = desk();
        let (_, call, link) = live(&mut desk);
        let woke = 3_600_000;
        desk.tick(at(woke), 5_000);
        assert_eq!(sees(&desk, woke), Some(Words::Reconnecting));
        desk.closed(link, at(woke + 10));
        // Not the old face again for a second.
        assert_eq!(sees(&desk, woke + 20), Some(Words::Reconnecting));
        desk.tick(at(woke + 10_010), 5_000);
        assert_eq!(sees(&desk, woke + 10_010), Some(Words::NotReachable));
        // It still counts, so the phone may come back.
        assert!(desk.opens(A, call, at(woke + 20_000)).is_ok());
    }

    #[test]
    fn a_stop_on_the_phone_is_not_undone_by_its_next_wait() {
        let mut desk = desk();
        let (app, call, link) = live(&mut desk);
        desk.ended(link, CameraNo::Stopped);
        desk.comes(A, Some(&ready(true, call, false)), at(700));
        desk.tick(at(9_000), 1_000);
        assert_eq!((sees(&desk, 9_000), desk.next(at(9_000))), (Some(Words::Off), None));
        // The next time an app opens the camera it is called again.
        desk.app_closes(app, at(9_000));
        desk.tick(at(12_000), 9_000);
        desk.app_opens(Size::P720, at(13_000));
        desk.tick(at(13_300), 10_000);
        assert_eq!(desk.news(A, &ready(true, call, false)).unwrap().call, 10_000);
    }

    #[test]
    fn each_no_has_its_words_and_the_call_stands() {
        for (why, words) in [
            (CameraNo::Off, Words::Off),
            (CameraNo::Touch, Words::Tap),
            (CameraNo::InUse, Words::InUse),
            (CameraNo::TooHot, Words::TooHot),
            (CameraNo::Failed, Words::Failed),
        ] {
            let mut desk = desk();
            let (_, call) = asked(&mut desk);
            desk.says_no(B, call, why);
            desk.says_no(A, call - 1, why);
            assert_eq!(sees(&desk, 400), Some(Words::Starting));
            desk.says_no(A, call, why);
            assert_eq!((sees(&desk, 400), desk.next(at(400))), (Some(words), None));
            // The camera is free, or the notice was tapped.
            let (link, _) = desk.opens(A, call, at(60_000)).unwrap();
            // Too late: it plays.
            desk.says_no(A, call, why);
            assert!(desk.picture(link, at(60_100)));
        }
    }

    #[test]
    fn a_phone_that_does_not_come_is_waited_for() {
        let mut desk = desk();
        let (_, call) = asked(&mut desk);
        assert_eq!(desk.next(at(300)), Some(at(4_300)));
        desk.tick(at(4_300), 1_000);
        assert_eq!((sees(&desk, 4_300), desk.standing()), (Some(Words::NotReachable), Some(call)));
        // Back home: its wait has not heard of the call.
        desk.comes(A, Some(&ready(true, 0, false)), at(50_000));
        assert_eq!(sees(&desk, 50_000), Some(Words::Starting));
        // One that connects and then sends nothing.
        desk.opens(A, call, at(51_000)).unwrap();
        desk.tick(at(61_000), 1_000);
        assert_eq!(sees(&desk, 61_000), Some(Words::Failed));
    }

    #[test]
    fn nobody_is_called_for_nothing() {
        // None was ever turned on.
        let mut none = Desk::new(CameraKept::default());
        none.allow(true, at(0));
        none.comes(A, None, at(0));
        asked(&mut none);
        assert_eq!(sees(&none, 300), Some(Words::NotSetUp));
        // It is turned on now.
        none.comes(A, Some(&ready(false, 0, true)), at(1_000));
        assert_eq!(sees(&none, 1_000), Some(Words::NotSetUp), "none is chosen yet");
        none.comes(A, Some(&ready(true, 0, true)), at(2_000));
        assert_eq!(none.shown(at(2_000)), Some(Say { words: Words::Starting, tablet: true }));
        // The chosen one is off, and on again.
        let mut off = desk();
        off.comes(A, Some(&ready(false, 0, false)), at(0));
        asked(&mut off);
        assert_eq!(sees(&off, 300), Some(Words::Off));
        off.comes(A, Some(&ready(true, 0, false)), at(1_000));
        assert_eq!(sees(&off, 1_000), Some(Words::Starting));
    }

    #[test]
    fn the_switch_on_this_pc_ends_it_at_once() {
        let mut desk = desk();
        let (_, call, link) = live(&mut desk);
        desk.allow(false, at(700));
        assert!(!desk.counts(link) && desk.standing().is_none());
        assert_eq!(desk.opens(A, call, at(710)).unwrap_err(), NoCamera::Off);
        assert_eq!((sees(&desk, 710), desk.next(at(710))), (Some(Words::OffHere), None));
        desk.allow(true, at(800));
        desk.tick(at(1_100), 2_000);
        assert_eq!(desk.standing(), Some(2_000));
        // Off before an app comes: nobody is called.
        let mut off = self::desk();
        off.allow(false, at(0));
        off.app_opens(Size::P720, at(0));
        off.tick(at(300), 1_000);
        assert_eq!((off.standing(), sees(&off, 300)), (None, Some(Words::OffHere)));
    }

    #[test]
    fn a_removed_phone_is_out() {
        let mut desk = desk();
        let (_, call, link) = live(&mut desk);
        assert!(desk.forget(A, at(700)));
        assert!(!desk.counts(link) && desk.opens(A, call, at(710)).is_err());
        assert_eq!(sees(&desk, 710), Some(Words::NotSetUp));
    }

    /// Another lens, and another app that takes more: the same call, and no words for a moment.
    #[test]
    fn a_change_takes_its_time() {
        let mut desk = desk();
        desk.phones.use_side(A, false);
        desk.phones.use_height(A, LensId::new("0").unwrap(), 1080);
        let (_, call, link) = live(&mut desk);
        assert_eq!(desk.wanted_of(A).unwrap().1.height, 720);
        let more = desk.app_opens(Size::P1080, at(700));
        assert_eq!(desk.wanted_of(A).unwrap(), (call, CameraInfo::new(LensId::new("0").unwrap(), 1080).held(30)));
        assert_eq!((sees(&desk, 3_600), sees(&desk, 3_700)), (None, Some(Words::Reconnecting)));
        desk.picture(link, at(3_000));
        desk.changing(at(3_000), |desk| desk.phones.use_side(A, true));
        assert_eq!((sees(&desk, 5_900), desk.next(at(5_900))), (None, Some(at(6_000))));
        // Another rate opens the phone's camera anew, as another size does.
        desk.picture(link, at(6_500));
        desk.changing(at(6_500), |desk| desk.phones.use_rate(A, LensId::new("1").unwrap(), 15));
        assert_eq!((desk.wanted_of(A).unwrap().1.fps, sees(&desk, 9_400)), (15, None));
        // No app takes 60 here.
        desk.phones.use_rate(A, LensId::new("1").unwrap(), 60);
        assert_eq!(desk.wanted_of(A).unwrap().1.fps, 30);
        // Zooming changes nothing of that kind.
        desk.picture(link, at(10_000));
        desk.changing(at(10_000), |desk| desk.phones.look(A, CameraView { zoom: 300, x: 0, y: 0 }));
        assert_eq!(sees(&desk, 11_000), Some(Words::Reconnecting));
        desk.app_closes(more, at(11_000));
        assert_eq!(desk.wanted_of(A).unwrap().1.height, 720);
    }

    /// The phone sends 60 only while an app takes 60, whatever else is open.
    #[test]
    fn no_more_pictures_than_an_app_takes() {
        let mut desk = desk();
        let lens = LensId::new("1").unwrap();
        let asked = |desk: &mut Desk, chosen| {
            desk.phones.use_rate(A, lens, chosen);
            desk.phones.info(A, 360, desk.fps as u8).unwrap().fps
        };
        let slow = desk.app_opens(Size::P1080, at(0));
        assert_eq!((asked(&mut desk, 60), asked(&mut desk, 30), asked(&mut desk, 15)), (30, 30, 15));
        let fast = desk.app_opens(Ask { size: Size::P360, fps: 60 }, at(10));
        assert_eq!((asked(&mut desk, 60), asked(&mut desk, 30), desk.size), (60, 30, Size::P1080));
        desk.app_closes(fast, at(20));
        assert_eq!(asked(&mut desk, 60), 30);
        // The last one's stays until the phone is let go.
        let fast = desk.app_opens(Ask { size: Size::P360, fps: 60 }, at(30));
        desk.app_closes(slow, at(40));
        desk.app_closes(fast, at(50));
        assert_eq!((asked(&mut desk, 60), desk.size), (60, Size::P360));
    }

    #[test]
    fn a_drag_is_counted_from_where_it_began() {
        let mut desk = desk();
        live(&mut desk);
        desk.phones.look(A, CameraView { zoom: 200, x: 0, y: 0 });
        desk.drag(A, -0.1, 0.0, true);
        assert_eq!(desk.phones.view(A).unwrap().x, 200);
        desk.drag(A, -0.2, 0.1, false);
        assert_eq!(desk.phones.view(A), Some(CameraView { zoom: 200, x: 400, y: -200 }));
        desk.drag(A, f64::NAN, 0.1, false);
        assert_eq!(desk.phones.view(A).unwrap().x, 400);
        // Upright the picture is narrow: the same way is much more of it.
        desk.phones.look(A, CameraView { zoom: 200, x: 0, y: 0 });
        desk.turn = 1;
        desk.drag(A, -0.1, 0.0, true);
        assert_eq!(desk.phones.view(A), Some(CameraView { zoom: 200, x: 0, y: -632 }));
    }
}
