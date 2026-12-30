//! What the PC's players say of themselves: Windows' own list of media sessions, the one
//! behind the media box of its lock screen. It is only read; keys are pressed elsewhere.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tether_link::song::{Picture, Song};
use windows::core::{Result, HSTRING};
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::Com::COINIT_MULTITHREADED;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

use super::art::{self, within};
use super::com::Com;
use super::start_menu;
use crate::song::{Place, SongSource};

/// What an event was about.
const SESSION: u8 = 1;
const MEDIA: u8 = 2;
const STATE: u8 = 4;

/// Says from Windows' threads what is to be read again. Several events are one signal.
#[derive(Clone)]
struct Bell {
    what: Arc<AtomicU8>,
    ring: Sender<()>,
}

impl Bell {
    fn ring(&self, what: u8) {
        if self.what.fetch_or(what, Ordering::SeqCst) == 0 {
            let _ = self.ring.send(());
        }
    }
}

/// The current session, with its events for as long as this lives.
struct Current {
    session: Session,
    tokens: [i64; 3],
    app: String,
    /// What it says of the song itself, read only when that has changed.
    media: Option<(String, String, Option<Picture>)>,
    place: Place,
}

impl Current {
    fn new(session: Session, bell: &Bell) -> Result<Self> {
        let (a, b, c) = (bell.clone(), bell.clone(), bell.clone());
        let media = session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
            a.ring(MEDIA);
            Ok(())
        }))?;
        let state = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            b.ring(STATE);
            Ok(())
        }))?;
        let time = session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
            c.ring(STATE);
            Ok(())
        }))?;
        let app = app_name(&session.SourceAppUserModelId().unwrap_or_default());
        Ok(Self { session, tokens: [media, state, time], app, media: None, place: Place::default() })
    }

    fn read_media(&mut self) -> Result<()> {
        let media = within(self.session.TryGetMediaPropertiesAsync())?;
        // No picture is an error here; so is one that its program does not hand over in time.
        let picture = media.Thumbnail().and_then(|t| within(t.OpenReadAsync())).ok();
        let picture = picture.and_then(|stream| art::picture(&windows::core::Interface::cast(&stream).ok()?));
        let artist = media.Artist().unwrap_or_default().to_string_lossy();
        let artist = if artist.trim().is_empty() { media.AlbumArtist()?.to_string_lossy() } else { artist };
        self.media = Some((media.Title()?.to_string_lossy(), artist, picture));
        Ok(())
    }

    fn song(&mut self) -> Result<Option<(Song, Option<Picture>)>> {
        let Some((title, artist, picture)) = self.media.clone() else { return Ok(None) };
        let info = self.session.GetPlaybackInfo()?;
        let status = info.PlaybackStatus()?;
        if matches!(status, Status::Closed | Status::Opened) {
            return Ok(None);
        }
        let playing = status == Status::Playing;
        let can = info.Controls()?;
        let speed = info.PlaybackRate().and_then(|r| r.Value()).unwrap_or(1.0);
        let speed = if (0.1..=10.0).contains(&speed) { (speed * 100.0).round() as u16 } else { 100 };
        let time = self.session.GetTimelineProperties()?;
        let (start, end) = (time.StartTime()?.duration, time.EndTime()?.duration);
        let (position, updated) = (time.Position()?.duration, time.LastUpdatedTime()?.universal_time);
        // A player without a clock leaves all of it at zero.
        let known = end > start || position > start;
        let at = self.place.now(position.saturating_sub(start), updated, playing, speed, now(), Instant::now());
        let song = Song {
            title,
            artist,
            app: self.app.clone(),
            playing,
            position_ms: known.then_some(at),
            length_ms: (end > start).then(|| (end.saturating_sub(start) / 10_000) as u64),
            speed,
            next: can.IsNextEnabled().unwrap_or(false),
            previous: can.IsPreviousEnabled().unwrap_or(false),
            picture: None,
        };
        Ok(Some((song, picture)))
    }
}

impl Drop for Current {
    fn drop(&mut self) {
        let [media, state, time] = self.tokens;
        let _ = self.session.RemoveMediaPropertiesChanged(media);
        let _ = self.session.RemovePlaybackInfoChanged(state);
        let _ = self.session.RemoveTimelinePropertiesChanged(time);
    }
}

/// Now, in steps of 100 nanoseconds as Windows' times count.
fn now() -> i64 {
    // SAFETY: takes nothing and only gives the time.
    let time = unsafe { GetSystemTimeAsFileTime() };
    (i64::from(time.dwHighDateTime) << 32) | i64::from(time.dwLowDateTime)
}

/// What a person calls the player: its name in the Start menu, or that of its file.
fn app_name(id: &HSTRING) -> String {
    let id = id.to_string_lossy();
    start_menu::name_of(&id).unwrap_or_else(|| plain_name(&id))
}

/// For a program that is not in the Start menu Windows says its file or whatever it called
/// itself. Only what looks like a name is shown.
fn plain_name(id: &str) -> String {
    let file = id.rsplit(['\\', '/']).next().unwrap_or_default();
    let name = file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file);
    if name == id && (id.contains(['!', '_', '.']) || id.bytes().all(|b| b.is_ascii_hexdigit())) {
        return String::new();
    }
    name.into()
}

pub struct Players {
    /// Let go of before `manager`, and all of it before COM is.
    current: Option<Current>,
    manager: Manager,
    token: i64,
    bell: Bell,
    rung: Receiver<()>,
    _com: Com,
}

impl Players {
    /// `None`: this Windows does not tell.
    pub fn new() -> Option<Self> {
        let com = Com::new(COINIT_MULTITHREADED);
        let manager = within(Manager::RequestAsync()).ok()?;
        let (ring, rung) = channel();
        // The first reading looks at everything.
        let bell = Bell { what: Arc::new(AtomicU8::new(SESSION)), ring };
        let changed = bell.clone();
        let token = manager
            .CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                changed.ring(SESSION);
                Ok(())
            }))
            .ok()?;
        Some(Self { current: None, manager, token, bell, rung, _com: com })
    }
}

impl SongSource for Players {
    fn read(&mut self) -> Option<(Song, Option<Picture>)> {
        // Taken before anything is read: what changes meanwhile rings again.
        let mut what = self.bell.what.swap(0, Ordering::SeqCst);
        if what & SESSION != 0 {
            self.current = None;
            self.current = self.manager.GetCurrentSession().and_then(|s| Current::new(s, &self.bell)).ok();
            what |= MEDIA;
        }
        let current = self.current.as_mut()?;
        if what & MEDIA != 0 && current.read_media().is_err() {
            current.media = None;
        }
        current.song().ok().flatten()
    }

    fn wait(&mut self, most: Duration) -> bool {
        match self.rung.recv_timeout(most) {
            Ok(()) => true,
            // Its other end lives in `bell`, so it is never gone.
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => false,
        }
    }
}

impl Drop for Players {
    fn drop(&mut self) {
        self.current = None;
        let _ = self.manager.RemoveCurrentSessionChanged(self.token);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_without_a_place_in_start_is_called_by_its_file() {
        assert_eq!(plain_name("Player.exe"), "Player");
        assert_eq!(plain_name(r"C:\Program Files\Some Player\play.EXE"), "play");
        assert_eq!(plain_name("Chrome"), "Chrome");
        // Not made for people.
        assert_eq!(plain_name("308046B0AF4A39CB"), "");
        assert_eq!(plain_name("Vendor.Player_8wekyb3d8bbwe!App"), "");
    }

    #[test]
    fn many_events_are_one_signal() {
        let (ring, rung) = channel();
        let bell = Bell { what: Arc::default(), ring };
        for what in [MEDIA, STATE, STATE] {
            bell.ring(what);
        }
        assert_eq!(rung.try_iter().count(), 1);
        assert_eq!(bell.what.swap(0, Ordering::SeqCst), MEDIA | STATE);
    }

    #[test]
    fn the_time_is_windows_own() {
        let since_1970 = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
        assert!((now() / 10_000_000 - 11_644_473_600 - since_1970).abs() <= 2);
    }
}
