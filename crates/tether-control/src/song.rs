//! What the PC plays, for the phones that have Home open (`docs/song.md`).
//!
//! The PC's players are listened to by one thread, and only while a phone asks and for a
//! few seconds after: then the thread ends, and the song and its picture are forgotten.
//! Nothing here is written to a disk or to the log.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use tether_link::song::{Picture, Song, SongNow};

/// The PC's players as the system lists them. Made, used and dropped on one thread.
pub trait SongSource {
    /// What the system calls the current one, with [`Song::position_ms`] as of this moment,
    /// and its picture. `None`: nothing plays that has a name.
    fn read(&mut self) -> Option<(Song, Option<Picture>)>;
    /// Block until something about that may have changed, at most for `most`. `false`:
    /// nothing has.
    fn wait(&mut self, most: Duration) -> bool;
}

/// Makes the source, on the thread that then uses it.
pub type Players = Arc<dyn Fn() -> Option<Box<dyn SongSource>> + Send + Sync>;

/// How long things may take.
#[derive(Clone, Copy, Debug)]
pub struct SongTimes {
    /// The players are listened to for this long after a phone last asked.
    pub keep: Duration,
    /// How often that is looked at, and whether a waiting phone is still connected.
    pub look: Duration,
}

impl Default for SongTimes {
    fn default() -> Self {
        Self { keep: Duration::from_secs(10), look: Duration::from_secs(1) }
    }
}

/// So far may a player's own clock be from ours before it counts as a jump.
const JUMP_MS: u64 = 1_500;

#[derive(Default)]
struct Kept {
    /// The number of what is kept. 0: nothing is known.
    rev: u64,
    /// The last number given, which goes on counting when all else is forgotten.
    last: u64,
    song: Option<Song>,
    /// When its position was true.
    at: Option<Instant>,
    picture: Option<Picture>,
    asked: Option<Instant>,
    /// Phones that wait now.
    waiting: u32,
    /// The thread that listens is there.
    listening: bool,
    closed: bool,
}

impl Kept {
    fn since(&self) -> u64 {
        self.at.map_or(0, |at| at.elapsed().as_millis() as u64)
    }

    fn now(&self) -> SongNow {
        let ms = self.since();
        let on = |s: &Song| Song { position_ms: s.after(ms), ..s.clone() };
        SongNow { rev: self.rev, song: self.song.as_ref().map(on) }
    }

    /// Whether this is something the phones cannot count to by themselves.
    fn is_news(&self, song: Option<&Song>) -> bool {
        match (&self.song, song) {
            (None, None) => false,
            (Some(old), Some(new)) => {
                let jumped = match (old.after(self.since()), new.position_ms) {
                    (Some(a), Some(b)) => a.abs_diff(b) > JUMP_MS,
                    (a, b) => a != b,
                };
                jumped || Song { position_ms: old.position_ms, ..new.clone() } != *old
            }
            _ => true,
        }
    }

    /// `true`: this is news.
    fn take(&mut self, read: Option<(Song, Option<Picture>)>) -> bool {
        let read = read.and_then(|(song, picture)| {
            let id = picture.as_ref().map(|p| p.id().to_string());
            Song { picture: id, ..song }.clean().map(|song| (song, picture))
        });
        let news = self.rev == 0 || self.is_news(read.as_ref().map(|(song, _)| song));
        if news {
            // Not from 1 again after a restart: a phone may still hold a number of before.
            let start = || SystemTime::UNIX_EPOCH.elapsed().map_or(1, |d| d.as_millis() as u64);
            self.last = if self.last == 0 { start().max(1) } else { self.last + 1 };
            self.rev = self.last;
            self.at = Some(Instant::now());
            (self.song, self.picture) = read.map_or((None, None), |(song, picture)| (Some(song), picture));
        }
        news
    }

    fn forget(&mut self) {
        (self.rev, self.song, self.at, self.picture) = (0, None, None, None);
    }
}

#[derive(Default)]
pub struct Songs {
    kept: Arc<(Mutex<Kept>, Condvar)>,
}

fn lock(kept: &Mutex<Kept>) -> MutexGuard<'_, Kept> {
    kept.lock().unwrap_or_else(|p| p.into_inner())
}

impl Songs {
    /// Block until what plays is not what `seen` stands for, or `timeout` has passed, or
    /// `gone` says that the phone has closed the connection.
    pub fn wait(
        &self,
        players: &Players,
        times: &SongTimes,
        seen: u64,
        timeout: Duration,
        gone: &dyn Fn() -> bool,
    ) -> Option<SongNow> {
        let (kept, changed) = &*self.kept;
        let until = Instant::now() + timeout;
        let mut now = lock(kept);
        now.waiting += 1;
        let news = loop {
            // Also when the last one was just ending.
            self.listen(&mut now, players, times);
            if now.rev != 0 && now.rev != seen {
                break Some(now.now());
            }
            let left = until.saturating_duration_since(Instant::now());
            if now.closed || !now.listening || left.is_zero() || gone() {
                break None;
            }
            now = changed.wait_timeout(now, left.min(times.look)).unwrap_or_else(|p| p.into_inner()).0;
        };
        now.waiting -= 1;
        now.asked = Some(Instant::now());
        news
    }

    /// Have the thread there that listens.
    fn listen(&self, now: &mut Kept, players: &Players, times: &SongTimes) {
        if now.listening || now.closed {
            return;
        }
        let (kept, players, times) = (self.kept.clone(), players.clone(), *times);
        let listen = move || {
            let mut source = players();
            loop {
                // Outside the lock: a player may take its time to answer.
                let read = source.as_mut().and_then(|s| s.read());
                if lock(&kept.0).take(read) {
                    kept.1.notify_all();
                }
                loop {
                    let mut now = lock(&kept.0);
                    let wanted = now.waiting > 0 || now.asked.is_none_or(|at| at.elapsed() < times.keep);
                    if now.closed || !wanted {
                        now.forget();
                        drop(now);
                        // Its events end before another thread may begin.
                        drop(source);
                        lock(&kept.0).listening = false;
                        kept.1.notify_all();
                        return;
                    }
                    drop(now);
                    match &mut source {
                        Some(source) => {
                            if source.wait(times.look) {
                                break;
                            }
                        }
                        None => std::thread::sleep(times.look),
                    }
                }
            }
        };
        now.listening = std::thread::Builder::new().name("control-song".into()).spawn(listen).is_ok();
    }

    /// The picture of what plays now, if this is it.
    pub fn picture(&self, id: &str) -> Option<Picture> {
        lock(&self.kept.0).picture.clone().filter(|p| p.id() == id)
    }

    /// Whether the players are listened to now, and whether anything is kept of them.
    pub fn holds(&self) -> (bool, bool) {
        let now = lock(&self.kept.0);
        (now.listening, now.song.is_some() || now.picture.is_some())
    }

    /// Wake everyone who waits, for good.
    pub fn close(&self) {
        lock(&self.kept.0).closed = true;
        self.kept.1.notify_all();
    }
}

/// Where a song is, from what a player says about it now and then. Players tell a position
/// and when it was true, and not all of them tell again when they pause.
#[derive(Default)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Place {
    last: Option<Told>,
}

#[derive(Clone, Copy)]
struct Told {
    said: (i64, i64),
    at_ms: u64,
    read: Instant,
    playing: bool,
    speed: u16,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Place {
    /// `position` and `updated`, the time it was true, and `now` count in Windows' steps of
    /// 100 nanoseconds. `read` is `now` by the clock that never jumps.
    pub fn now(&mut self, position: i64, updated: i64, playing: bool, speed: u16, now: i64, read: Instant) -> u64 {
        const STEPS: i64 = 10_000;
        let on = |ms: u64, speed: u16| ms.saturating_mul(u64::from(speed)) / 100;
        let at_ms = match self.last.filter(|l| l.said == (position, updated)) {
            // It has said nothing since: count on from there, for as long as it played.
            Some(l) if l.playing => l.at_ms + on(read.saturating_duration_since(l.read).as_millis() as u64, l.speed),
            Some(l) => l.at_ms,
            None => {
                let since = now.saturating_sub(updated) / STEPS;
                // A time that nobody set, or from another day, is no time.
                let since = if playing && (0..24 * 3_600_000).contains(&since) { since as u64 } else { 0 };
                (position / STEPS).max(0) as u64 + on(since, speed)
            }
        };
        self.last = Some(Told { said: (position, updated), at_ms, read, playing, speed });
        at_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: i64 = 10_000_000;
    const NOW: i64 = 1_000_000 * SECOND;

    #[test]
    fn a_place_is_counted_from_when_it_was_true() {
        let read = Instant::now();
        let later = |secs| read + Duration::from_secs(secs);
        let mut place = Place::default();
        // Told 5 seconds ago, while it plays.
        assert_eq!(place.now(60 * SECOND, NOW - 5 * SECOND, true, 100, NOW, read), 65_000);
        // It pauses 3 seconds later and does not say where: it stays where it had come to.
        let at = place.now(60 * SECOND, NOW - 5 * SECOND, false, 100, NOW + 3 * SECOND, later(3));
        assert_eq!(at, 68_000);
        assert_eq!(place.now(60 * SECOND, NOW - 5 * SECOND, false, 100, NOW + 9 * SECOND, later(9)), 68_000);
        // It goes on, and only then does it say where it is.
        assert_eq!(place.now(60 * SECOND, NOW - 5 * SECOND, true, 100, NOW + 10 * SECOND, later(10)), 68_000);
        assert_eq!(place.now(60 * SECOND, NOW - 5 * SECOND, true, 100, NOW + 12 * SECOND, later(12)), 70_000);
        assert_eq!(place.now(20 * SECOND, NOW + 12 * SECOND, true, 100, NOW + 12 * SECOND, later(12)), 20_000);
    }

    #[test]
    fn a_time_nobody_set_is_no_time() {
        let at = |updated, playing, speed| Place::default().now(SECOND, updated, playing, speed, NOW, Instant::now());
        assert_eq!(at(0, true, 100), 1_000);
        assert_eq!(at(NOW + 90 * SECOND, true, 100), 1_000);
        assert_eq!(at(NOW - 4 * SECOND, false, 100), 1_000);
        assert_eq!(at(NOW - 4 * SECOND, true, 150), 7_000);
    }
}
