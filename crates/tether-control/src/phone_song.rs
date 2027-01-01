//! What each phone plays, for the small window at the clock (`docs/song.md`).
//!
//! It comes with a phone's own reports and is kept in memory only: the last song of each
//! phone, and its picture once the window has asked for it.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tether_link::song::{Picture, Song};
use tether_link::Fingerprint;

/// A picture that did not come within this time is asked for once more.
const ASK_AGAIN: Duration = Duration::from_secs(5);
/// So far may a phone's position be from where it was counted to before it is a jump.
const JUMP_MS: u64 = 1_500;

struct Told {
    song: Song,
    at: Instant,
    picture: Option<Picture>,
    asked: Option<Instant>,
}

impl Told {
    fn now(&self) -> Song {
        let ms = self.at.elapsed().as_millis() as u64;
        Song { position_ms: self.song.after(ms), ..self.song.clone() }
    }
}

#[derive(Default)]
pub struct PhoneSongs(Mutex<HashMap<Fingerprint, Told>>);

impl PhoneSongs {
    fn told(&self) -> MutexGuard<'_, HashMap<Fingerprint, Told>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// What `phone` plays now; `None` forgets what it said before. `true`: that is news.
    pub fn report(&self, phone: Fingerprint, song: Option<Song>) -> bool {
        let mut told = self.told();
        let Some(song) = song else { return told.remove(&phone).is_some() };
        let old = told.remove(&phone);
        let news = old.as_ref().is_none_or(|old| {
            let before = old.now();
            let jumped = match (before.position_ms, song.position_ms) {
                (Some(a), Some(b)) => a.abs_diff(b) > JUMP_MS,
                (a, b) => a != b,
            };
            jumped || Song { position_ms: before.position_ms, ..song.clone() } != before
        });
        // The next song of an album has the same picture.
        let same = old.filter(|old| old.song.picture == song.picture);
        let (picture, asked) = same.map_or((None, None), |old| (old.picture, old.asked));
        told.insert(phone, Told { song, at: Instant::now(), picture, asked });
        news
    }

    /// A picture that was asked for. `true`: it is that of the song; any other is dropped.
    pub fn picture(&self, phone: Fingerprint, picture: Picture) -> bool {
        match self.told().get_mut(&phone).filter(|t| t.asked.is_some()) {
            Some(told) if told.song.picture.as_deref() == Some(picture.id()) => {
                told.picture = Some(picture);
                true
            }
            _ => false,
        }
    }

    /// The song with its position as of now, and its picture if that is here.
    pub fn of(&self, phone: Fingerprint) -> Option<(Song, Option<Picture>)> {
        self.told().get(&phone).map(|told| (told.now(), told.picture.clone()))
    }

    /// Whether the picture has to be asked for now. Counts as asked.
    pub fn lacks(&self, phone: Fingerprint) -> bool {
        let mut told = self.told();
        let Some(told) = told.get_mut(&phone) else { return false };
        let wanted = told.song.picture.is_some() && told.picture.is_none();
        let ask = wanted && told.asked.is_none_or(|at| at.elapsed() >= ASK_AGAIN);
        if ask {
            told.asked = Some(Instant::now());
        }
        ask
    }

    pub fn forget(&self, phone: Fingerprint) {
        self.told().remove(&phone);
    }

    pub fn close(&self) {
        self.told().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: Fingerprint = Fingerprint([1; 32]);
    const OTHER: Fingerprint = Fingerprint([2; 32]);

    fn cover(last: u8) -> Picture {
        Picture::new(&[0xff, 0xd8, 0xff, last]).unwrap()
    }

    fn song(title: &str, picture: Option<&Picture>) -> Song {
        Song {
            title: title.into(),
            playing: true,
            position_ms: Some(84_000),
            length_ms: Some(228_000),
            speed: 100,
            picture: picture.map(|p| p.id().into()),
            ..Song::default()
        }
    }

    #[test]
    fn a_song_is_news_once_and_two_phones_are_kept_apart() {
        let songs = PhoneSongs::default();
        assert!(!songs.report(PHONE, None));
        assert!(songs.report(PHONE, Some(song("Evening Ferry", None))));
        assert!(!songs.report(PHONE, Some(song("Evening Ferry", None))));
        assert!(songs.report(PHONE, Some(Song { position_ms: Some(10_000), ..song("Evening Ferry", None) })));
        assert!(songs.report(OTHER, Some(song("Clay Hills", None))));
        assert_eq!(songs.of(PHONE).unwrap().0.title, "Evening Ferry");
        assert!(songs.report(PHONE, None));
        assert!(songs.of(PHONE).is_none());
        assert_eq!(songs.of(OTHER).unwrap().0.title, "Clay Hills");
        songs.forget(OTHER);
        assert!(songs.of(OTHER).is_none());
    }

    #[test]
    fn a_picture_is_asked_for_once_and_only_the_right_one_is_kept() {
        let songs = PhoneSongs::default();
        let (ferry, hills) = (cover(1), cover(2));
        songs.report(PHONE, Some(song("Evening Ferry", Some(&ferry))));
        assert!(!songs.picture(PHONE, ferry.clone()), "nobody has asked");
        assert!(songs.lacks(PHONE) && !songs.lacks(PHONE));
        // It changes under the picture that is on its way.
        songs.report(PHONE, Some(song("Clay Hills", Some(&hills))));
        assert!(songs.lacks(PHONE));
        assert!(!songs.picture(PHONE, ferry));
        assert!(songs.picture(PHONE, hills.clone()) && !songs.lacks(PHONE));
        // The next one of the same album keeps it.
        songs.report(PHONE, Some(song("Clay Road", Some(&hills))));
        assert_eq!(songs.of(PHONE).unwrap().1.unwrap().id(), hills.id());
        songs.report(PHONE, Some(song("No picture", None)));
        assert!(songs.of(PHONE).unwrap().1.is_none() && !songs.lacks(PHONE));
    }
}
