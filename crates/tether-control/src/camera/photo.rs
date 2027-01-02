//! A photo with the phone's camera: asked for over the video's connection, and it comes over one of
//! its own. See "A photo" in `docs/camera.md`.
//!
//! One at a time. Until it is whole it is a `….jpg.part`, and only then it gets its name, never that
//! of a file that is there. Where it lies is for the app to know and never written to a log.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use tether_link::camera::{NoCamera, PhotoAsk, PhotoNo};
use tether_link::photo::{NotKept, PhotoSink};
use tether_link::Fingerprint;

use super::{lock, CameraRoom, Shared};

/// The video's connection takes the word along after this at most, or there is none.
const HEARD: Duration = Duration::from_secs(3);
/// The phone takes it and begins to send after this at most.
const COMES: Duration = Duration::from_secs(20);
/// How often it is looked whether the camera is still on, only while a photo is waited for.
const LOOK: Duration = Duration::from_millis(250);

/// A photo that is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub path: PathBuf,
    /// The same as a small upright JPEG, 160 on its longer side, for the page. `None`: Windows could not read it.
    pub thumb: Option<Vec<u8>>,
}

/// Why there is none. As text it is the sentence for the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoPhoto {
    /// One is being taken.
    Busy,
    /// The phone's Tether cannot do it.
    OldPhone,
    /// There is no video to take it from.
    NoVideo,
    /// The camera went off before it was there.
    Ended,
    /// The phone's camera would not.
    Failed,
    NoAnswer,
    /// It broke off on its way.
    Lost,
    Space,
    Folder,
}

impl std::fmt::Display for NoPhoto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            NoPhoto::Busy => "The last photo is still being taken.",
            NoPhoto::OldPhone => "Update Tether on the phone to take photos.",
            NoPhoto::NoVideo => "There is no picture from the phone now, so no photo was taken.",
            NoPhoto::Ended => "The camera went off before the photo was taken.",
            NoPhoto::Failed => "The phone could not take a photo now. Try again.",
            NoPhoto::NoAnswer => "The phone sent no photo in time. Try again.",
            NoPhoto::Lost => "The photo did not arrive. Try again.",
            NoPhoto::Space => "The disk is full, so the photo was not saved.",
            NoPhoto::Folder => "The photo could not be saved in its folder.",
        })
    }
}

impl std::error::Error for NoPhoto {}

enum How {
    Wanted,
    /// The phone has heard of it.
    Told,
    Coming,
    Done(Result<PathBuf, NoPhoto>),
}

struct Asked {
    ask: PhotoAsk,
    phone: Fingerprint,
    folder: PathBuf,
    how: How,
}

/// The photo that somebody waits for, if any. Its lock may be held when the desk's is taken, never the
/// other way round.
#[derive(Default)]
pub(super) struct Photos {
    now: Mutex<(u64, Option<Asked>)>,
    changed: Condvar,
}

impl Photos {
    /// Blocks until it is there or will not come. `still`: the camera is on for this call.
    fn take(&self, phone: Fingerprint, call: u64, folder: &Path, still: impl Fn() -> bool) -> Result<PathBuf, NoPhoto> {
        let mut now = lock(&self.now);
        if now.1.is_some() {
            return Err(NoPhoto::Busy);
        }
        now.0 += 1;
        let ask = PhotoAsk { photo: now.0, call };
        now.1 = Some(Asked { ask, phone, folder: folder.into(), how: How::Wanted });
        let begun = Instant::now();
        let done = loop {
            let over = match now.1.as_ref().map(|asked| &asked.how) {
                Some(How::Done(done)) => break done.clone(),
                // Its connection has limits of its own.
                Some(How::Coming) => None,
                Some(How::Wanted) if begun.elapsed() >= HEARD => Some(NoPhoto::NoVideo),
                Some(How::Told) if begun.elapsed() >= COMES => Some(NoPhoto::NoAnswer),
                Some(_) if !still() => Some(NoPhoto::Ended),
                Some(_) => None,
                None => Some(NoPhoto::Lost),
            };
            if let Some(why) = over {
                break Err(why);
            }
            now = self.changed.wait_timeout(now, LOOK).unwrap_or_else(|p| p.into_inner()).0;
        };
        now.1 = None;
        done
    }

    /// What the phone is to hear of it on the connection of this call, once.
    pub fn say(&self, phone: Fingerprint, call: u64) -> Option<PhotoAsk> {
        let mut now = lock(&self.now);
        let mine = |asked: &&mut Asked| asked.phone == phone && asked.ask.call == call;
        let asked = now.1.as_mut().filter(mine).filter(|asked| matches!(asked.how, How::Wanted))?;
        asked.how = How::Told;
        Some(asked.ask)
    }

    /// The phone says that there will be none.
    pub fn no(&self, phone: Fingerprint, photo: u64, why: PhotoNo) {
        log::info!("camera: no photo: {why:?}");
        let why = match why {
            PhotoNo::Busy => NoPhoto::Busy,
            PhotoNo::Failed => NoPhoto::Failed,
            PhotoNo::Lost => NoPhoto::Lost,
        };
        self.done(Some(phone), photo, Err(why));
    }

    /// The first word counts. `false`: nobody waits for it any more.
    fn done(&self, phone: Option<Fingerprint>, photo: u64, done: Result<PathBuf, NoPhoto>) -> bool {
        let mut now = lock(&self.now);
        let mine = |asked: &&mut Asked| asked.ask.photo == photo && phone.is_none_or(|phone| phone == asked.phone);
        let Some(asked) = now.1.as_mut().filter(mine).filter(|asked| !matches!(asked.how, How::Done(_))) else {
            return false;
        };
        asked.how = How::Done(done);
        self.changed.notify_all();
        true
    }

    /// Whether it is this one that is waited for now; from here on it is on its way.
    fn comes(&self, phone: Fingerprint, ask: PhotoAsk) -> Option<PathBuf> {
        let mut now = lock(&self.now);
        let asked = now.1.as_mut().filter(|asked| asked.phone == phone && asked.ask == ask)?;
        if !matches!(asked.how, How::Wanted | How::Told) {
            return None;
        }
        asked.how = How::Coming;
        Some(asked.folder.clone())
    }

    fn coming(&self, photo: u64) -> bool {
        let now = lock(&self.now);
        now.1.as_ref().is_some_and(|asked| asked.ask.photo == photo && matches!(asked.how, How::Coming))
    }
}

/// A photo on its way.
struct Part {
    shared: Arc<Shared>,
    photo: u64,
    folder: PathBuf,
    path: PathBuf,
    /// `None`: it is over.
    file: Option<File>,
    begun: bool,
}

const ENDS: &str = ".jpg.part";

impl Part {
    fn new(shared: Arc<Shared>, photo: u64, folder: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&folder)?;
        // Only one comes at a time: any other was left behind when the PC went off.
        for entry in fs::read_dir(&folder)?.flatten() {
            if entry.file_name().to_str().is_some_and(|name| name.starts_with("Photo ") && name.ends_with(ENDS)) {
                let _ = fs::remove_file(entry.path());
            }
        }
        let path = folder.join(format!("Photo {}{ENDS}", stamp()));
        let file = OpenOptions::new().write(true).create_new(true).open(&path)?;
        Ok(Self { shared, photo, folder, path, file: Some(file), begun: false })
    }

    /// Nothing of it stays.
    fn give_up(&mut self, why: NoPhoto) {
        drop(self.file.take());
        let _ = fs::remove_file(&self.path);
        self.shared.photos.done(None, self.photo, Err(why));
    }

    fn fails(&mut self, e: &io::Error) -> NotKept {
        log::warn!("camera: a photo could not be written: {}", e.kind());
        let (not_kept, why) = match e.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => (NotKept::Space, NoPhoto::Space),
            _ => (NotKept::Disk, NoPhoto::Folder),
        };
        self.give_up(why);
        not_kept
    }

    fn finish(&self, mut file: &File) -> io::Result<PathBuf> {
        file.flush()?;
        file.sync_all()?;
        let name = self.path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        publish(&self.path, &self.folder, name.trim_end_matches(ENDS), "jpg")
    }
}

impl PhotoSink for Part {
    fn piece(&mut self, bytes: &[u8]) -> Result<(), NotKept> {
        let Some(mut file) = self.file.as_ref() else { return Err(NotKept::Disk) };
        // It is given the name of a picture, so it has to be one.
        if !std::mem::replace(&mut self.begun, true) && !bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            self.give_up(NoPhoto::Failed);
            return Err(NotKept::Disk);
        }
        file.write_all(bytes).map_err(|e| self.fails(&e))
    }

    fn keep(mut self: Box<Self>) -> Result<(), NotKept> {
        let Some(file) = self.file.take() else { return Err(NotKept::Disk) };
        // Given up meanwhile: then nobody hears of it, so it must not be there either.
        if !self.shared.photos.coming(self.photo) {
            drop(file);
            self.give_up(NoPhoto::Lost);
            return Err(NotKept::Disk);
        }
        match self.finish(&file) {
            Ok(path) => {
                log::info!("camera: a photo of {} KB", file.metadata().map_or(0, |data| data.len() / 1024));
                if self.shared.photos.done(None, self.photo, Ok(path.clone())) {
                    return Ok(());
                }
                // Nobody would hear of it.
                let _ = fs::remove_file(path);
                Err(NotKept::Disk)
            }
            Err(e) => {
                drop(file);
                Err(self.fails(&e))
            }
        }
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        if self.file.is_some() {
            self.give_up(NoPhoto::Lost);
        }
    }
}

/// Gives a whole file that is written and flushed its name, and no other file loses its own: then it is
/// "… (2)".
pub(super) fn publish(part: &Path, folder: &Path, name: &str, ending: &str) -> io::Result<PathBuf> {
    for n in 1..10_000 {
        let path = folder.join(if n == 1 { format!("{name}.{ending}") } else { format!("{name} ({n}).{ending}") });
        // Claimed first: renaming onto a file would take its place.
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(claim) => drop(claim),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
        return match fs::rename(part, &path) {
            Ok(()) => Ok(path),
            Err(e) => {
                let _ = fs::remove_file(&path);
                Err(e)
            }
        };
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// For the name of a file, by the clock on the wall: "2027-01-02 21.40.07".
pub(super) fn stamp() -> String {
    let [year, month, day, hour, minute, second] = crate::local_time();
    format!("{year:04}-{month:02}-{day:02} {hour:02}.{minute:02}.{second:02}")
}

impl CameraRoom {
    /// Whether the chosen phone can take photos. `None`: none is chosen, or it has not been heard of since
    /// Tether started.
    pub fn can_photo(&self) -> Option<bool> {
        let desk = lock(&self.shared.desk);
        desk.phones.can(desk.phones.chosen()?).map(|can| can.photo)
    }

    /// Take a photo with the phone, of what its lens sees now, into `folder`, which is made if it is not there.
    /// Blocks until it is there or has failed: a few seconds, 80 at most. While one is taken, a second one is
    /// [`NoPhoto::Busy`] at once.
    pub fn photo(&self, folder: &Path) -> Result<Saved, NoPhoto> {
        if self.can_photo() == Some(false) {
            return Err(NoPhoto::OldPhone);
        }
        let shared = &self.shared;
        let calls = || {
            let desk = lock(&shared.desk);
            let phone = desk.phones.chosen()?;
            let sees = desk.using() && desk.shown(Instant::now()).is_none();
            Some((phone, desk.wanted_of(phone)?.0, sees))
        };
        let Some((phone, call, true)) = calls() else { return Err(NoPhoto::NoVideo) };
        let still = || calls().is_some_and(|(p, c, _)| (p, c) == (phone, call));
        let path = shared.photos.take(phone, call, folder, still)?;
        let thumb = fs::read(&path).ok().and_then(|jpeg| crate::small_photo(&jpeg));
        Ok(Saved { path, thumb })
    }

    pub(crate) fn photo_comes(
        &self,
        phone: Fingerprint,
        call: u64,
        photo: u64,
    ) -> Result<Box<dyn PhotoSink>, NoCamera> {
        let folder = self.shared.photos.comes(phone, PhotoAsk { photo, call }).ok_or(NoCamera::Gone)?;
        match Part::new(self.shared.clone(), photo, folder) {
            Ok(part) => Ok(Box::new(part)),
            Err(e) => {
                log::warn!("camera: no file for a photo: {}", e.kind());
                let full = matches!(e.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded);
                self.shared.photos.done(None, photo, Err(if full { NoPhoto::Space } else { NoPhoto::Folder }));
                Err(NoCamera::Gone)
            }
        }
    }
}
