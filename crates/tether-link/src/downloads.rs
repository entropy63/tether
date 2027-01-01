//! The downloads of the PC's download manager, for the phone. See `docs/downloads.md`.
//!
//! What somebody downloads is private. Nothing here prints a name, a link, a torrent or a
//! password, and nothing writes one to a disk.

use base64::Engine;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use zeroize::Zeroizing;

pub mod board;

/// Longest a phone may ask the PC to hold a wait for the downloads, in seconds: short, so
/// that the PC soon stops asking once the page is closed.
pub const MAX_DOWNLOADS_WAIT_SECS: u32 = 30;
/// Longest link, in bytes.
pub const MAX_LINK: usize = 8 * 1024;
/// Largest torrent file, in bytes.
pub const MAX_TORRENT: usize = 4 * 1024 * 1024;
/// How much of a torrent goes in one message: in base64 it must fit in
/// [`crate::frame::MAX_FRAME`] with what is around it.
pub const TORRENT_PART: usize = 45_000;
/// Longest password, in bytes.
pub const MAX_PASSWORD: usize = 1024;
/// The highest number of a file that can be picked, and one more. As bits they fit in one message.
pub const MAX_PICKED: u32 = 200_000;
/// Rows on a page of finished downloads, and files on a page of what a link leads to.
pub const FINISHED_PAGE: usize = 50;
pub const FILES_PAGE: usize = 100;
/// Most folders that are offered.
pub const MAX_FOLDERS: usize = 6;
/// What a name may take in a message, in bytes: more than the longest that Windows has.
pub const MAX_NAME: usize = 720;
/// What the downloads may take of a frame: the rest is for what is around them.
pub const DOWNLOADS_ROOM: usize = crate::frame::MAX_FRAME - 512;

/// Why something was refused, why a download, a look or an unpacking failed, or why files
/// stayed. The phone has its own words for each.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    // From Tether itself.
    /// Switched off on the PC.
    Off,
    NotRunning,
    /// The download manager is not on this PC, or another program is in its place.
    NoGopeed,
    /// It runs, but does not answer.
    NoAnswer,
    /// It runs, but lets nobody in: its own switch for Tether is off, or it is an older one.
    DoorClosed,
    /// Tether itself has administrator rights on the PC, and starts no program with them.
    NotAllowed,

    // The question was refused.
    BadRequest,
    UnknownAction,
    TooLarge,
    NoSuch,
    WrongState,
    StillWorking,
    Busy,
    Closing,
    BadLink,
    BadTorrent,
    TooManyLooks,
    NoSuchLook,
    NotReady,
    BadFolder,
    BadFiles,

    // A download, a look or an unpacking failed.
    NobodyFound,
    /// The file is not on the server any more.
    NotFound,
    NeedsSignIn,
    ServerBusy,
    ServerError,
    Refused,
    NoConnection,
    Timeout,
    BadCertificate,
    Changed,
    Damaged,
    DiskFull,
    NoAccess,
    Missing,
    UnsafeName,
    BadName,
    AlreadyThere,
    Unsupported,
    NeedsPassword,
    WrongPassword,
    NoArchive,
    ArchiveKept,
    NotFinished,

    // Files stayed.
    NoBin,
    TooBig,
    InUse,
    Shared,
    Finished,
    WrongName,
    ThereBefore,
    OtherFile,

    /// Not known, or from a newer PC.
    #[default]
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DownloadState {
    Downloading,
    /// For its turn.
    Waiting,
    Paused,
    Failed,
    Finished,
    #[default]
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UnpackState {
    Waiting,
    Running,
    Done,
    Failed,
    #[default]
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Unpacking {
    pub state: UnpackState,
    /// 0 to 100.
    pub percent: u8,
    /// Also with [`UnpackState::Done`]: the archive was kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<Why>,
}

fn is_false(b: &bool) -> bool {
    !b
}

/// One download.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Download {
    /// Opaque, to be repeated exactly.
    pub id: String,
    /// Fit to show. Empty while the PC does not know it yet.
    pub name: String,
    pub state: DownloadState,
    /// Bytes; `None` while the PC does not know.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    pub done: u64,
    /// Bytes a second.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<u32>,
    #[serde(skip_serializing_if = "is_false")]
    pub torrent: bool,
    /// A finished torrent that still gives to others.
    #[serde(skip_serializing_if = "is_false")]
    pub uploading: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub up_speed: Option<u64>,
    #[serde(skip_serializing_if = "is_false")]
    pub can_unpack: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unpack: Option<Unpacking>,
    /// Only with [`DownloadState::Failed`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<Why>,
    /// Milliseconds since 1970.
    pub added: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AfterAction {
    #[default]
    Nothing,
    Sleep,
    ShutDown,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AfterPhase {
    #[default]
    Off,
    /// For the downloads.
    Waiting,
    /// Down to it.
    Counting,
    #[serde(other)]
    Unknown,
}

/// What happens when all downloads have finished.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct After {
    /// `false`: this PC cannot, and only "nothing" is taken.
    pub can: bool,
    pub action: AfterAction,
    pub phase: AfterPhase,
    /// Left while counting.
    pub seconds: u32,
    /// So many paused downloads hold it up.
    pub paused: u32,
    /// The last one did not work.
    pub failed: bool,
}

/// How the downloads stand.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DownloadsAre {
    /// Here they are.
    List,
    /// Switched off on the PC.
    Off,
    /// The download manager does not run.
    NotRunning,
    /// It is not on this PC, or another program is in its place.
    NoGopeed,
    /// It runs and does not answer.
    NoAnswer,
    /// It runs, but its own switch for Tether is off, or it is a build without one.
    DoorClosed,
    #[default]
    #[serde(other)]
    Unknown,
}

/// What there is to say about the downloads since the phone last heard.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct DownloadsNow {
    /// For the next question; never 0. Do not compare sizes.
    pub rev: u64,
    pub is: DownloadsAre,
    /// With [`DownloadsAre::NotRunning`]: it was started just now, and is not there yet.
    #[serde(skip_serializing_if = "is_false")]
    pub starting: bool,
    // The rest only with `List`.
    /// Forget all rows known so far.
    #[serde(skip_serializing_if = "is_false")]
    pub full: bool,
    /// Ask again at once: there is more of the same.
    #[serde(skip_serializing_if = "is_false")]
    pub more: bool,
    /// New or changed ones.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Download>,
    /// Ids that are not in the list any more.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<String>,
    /// How many finished ones there are in all.
    pub finished: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<After>,
    /// One that is not finished can go off the list and keep what has arrived: `keep` of
    /// [`DownloadsAsk::Cancel`]. `false` with an older download manager or PC.
    #[serde(skip_serializing_if = "is_false")]
    pub can_keep: bool,
}

/// The same in short, for Home.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct DownloadsCard {
    /// As in [`DownloadsNow`], but a number of its own.
    pub rev: u64,
    pub is: DownloadsAre,
    pub downloading: u32,
    pub waiting: u32,
    pub paused: u32,
    pub failed: u32,
    pub unpacking: u32,
    /// How far those are that download and have a known size, all together. `None`: none has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
    /// Bytes a second, all together.
    pub speed: u64,
    /// How many finished ones there are in all, as in [`DownloadsNow`]. `None`: not known, as
    /// from a PC that does not say it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished: Option<u32>,
}

/// How many downloads have finished since the phone last heard.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct DownloadsDone {
    /// For the next [`Request::Wait`](crate::types::Request::Wait). Do not compare sizes.
    pub mark: u64,
    /// 0 also when the PC cannot tell, as for a phone that asks for the first time.
    pub count: u32,
}

/// Which files of a torrent: the numbers they have in the list. In a message it is one bit
/// for each in base64, the lowest first, so that also very many fit in one. A list of
/// numbers is understood too.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Picked(Vec<u8>);

impl Picked {
    /// `None`: one is [`MAX_PICKED`] or more.
    pub fn new(numbers: &[u32]) -> Option<Self> {
        let most = numbers.iter().copied().max();
        if most.is_some_and(|m| m >= MAX_PICKED) {
            return None;
        }
        let mut bits = vec![0u8; most.map_or(0, |m| m as usize / 8 + 1)];
        for n in numbers {
            bits[*n as usize / 8] |= 1 << (n % 8);
        }
        Some(Self(bits))
    }

    pub fn numbers(&self) -> Vec<u32> {
        let of = |(at, byte): (usize, &u8)| {
            let byte = *byte;
            (0..8).filter(move |bit| byte & (1 << bit) != 0).map(move |bit| at as u32 * 8 + bit)
        };
        self.0.iter().enumerate().flat_map(of).collect()
    }
}

impl Serialize for Picked {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&base64::engine::general_purpose::STANDARD.encode(&self.0))
    }
}

impl<'de> Deserialize<'de> for Picked {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Either {
            Bits(String),
            Numbers(Vec<u32>),
        }
        let picked = match Either::deserialize(from)? {
            Either::Bits(bits) => base64::engine::general_purpose::STANDARD
                .decode(bits)
                .ok()
                .filter(|b| b.len() <= MAX_PICKED as usize / 8)
                .map(Self),
            Either::Numbers(numbers) => Self::new(&numbers),
        };
        picked.ok_or_else(|| serde::de::Error::custom("no files"))
    }
}

/// The password of an archive. Wiped when it is dropped, and never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(Zeroizing<String>);

impl Password {
    pub fn new(text: String) -> Self {
        Self(Zeroizing::new(text))
    }
    pub fn text(&self) -> &str {
        &self.0
    }
}

impl Serialize for Password {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Password {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        String::deserialize(from).map(Self::new)
    }
}

/// Everything the phone can have done with the downloads. There is nothing that takes a path
/// or the name of a file, and nothing for all downloads at once.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum DownloadsAsk {
    /// Start the download manager, without its window.
    Start,
    Pause {
        id: String,
    },
    GoOn {
        id: String,
    },
    TryAgain {
        id: String,
    },
    /// A finished one leaves the list. Its file stays.
    Remove {
        id: String,
    },
    /// A finished one leaves the list, and its file goes to the Recycle Bin.
    RemoveFile {
        id: String,
    },
    /// The same for one that is not finished. With `keep` what has arrived stays where it is, as
    /// with [`DownloadsAsk::Remove`]: only to a PC that says [`DownloadsNow::can_keep`], as one
    /// that does not know the field would delete it.
    Cancel {
        id: String,
        #[serde(default, skip_serializing_if = "is_false")]
        keep: bool,
    },
    /// A page of the finished ones, from 1, the newest first.
    Finished {
        page: u32,
    },
    /// Look at a web address or a magnet link. The look lasts as long as this connection.
    Look {
        link: String,
    },
    /// Look at a torrent file: a piece of it, in base64, that begins at `from`.
    LookTorrent {
        /// Bytes of the whole file.
        size: u32,
        from: u32,
        data: String,
    },
    /// What was found, as soon as that is known, or after `secs` seconds.
    LookResult {
        look: String,
        /// Of the files, from 1.
        #[serde(default)]
        page: u32,
        #[serde(default)]
        secs: u32,
    },
    /// Give up looking, or give back what was found.
    LookStop {
        look: String,
    },
    /// Download what was looked at.
    Download {
        look: String,
        /// The number of a folder that was offered.
        folder: u32,
        /// `None`: all.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        files: Option<Picked>,
    },
    Unpack {
        id: String,
        /// The archive goes to the Recycle Bin once all of it is unpacked.
        #[serde(default)]
        delete: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<Password>,
    },
    After {
        action: AfterAction,
    },
    /// From a newer phone.
    #[serde(other)]
    Unknown,
}

/// Whether this looks like the id of a download or of a look.
pub fn is_download_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// Whether the PC may look at this at all. The download manager looks closer.
fn is_link(link: &str) -> bool {
    let begins = |with: &str| link.get(..with.len()).is_some_and(|b| b.eq_ignore_ascii_case(with));
    let known = begins("http://") || begins("https://") || begins("magnet:?");
    known && !link.chars().any(|c| c.is_control())
}

impl DownloadsAsk {
    /// No longer wait than both sides hold one.
    pub fn limited(mut self) -> Self {
        if let Self::LookResult { secs, .. } = &mut self {
            *secs = (*secs).min(MAX_DOWNLOADS_WAIT_SECS);
        }
        self
    }

    /// Bounds that hold for every PC. The PC checks more, such as the state of the download.
    pub fn check(&self) -> Result<(), Why> {
        use DownloadsAsk::*;
        let fine = |fine: bool, why| if fine { Ok(()) } else { Err(why) };
        match self {
            Start => Ok(()),
            Pause { id } | GoOn { id } | TryAgain { id } | Remove { id } | RemoveFile { id } | Cancel { id, .. } => {
                fine(is_download_id(id), Why::NoSuch)
            }
            Finished { page } => fine(*page >= 1, Why::BadRequest),
            Look { link } if link.len() > MAX_LINK => Err(Why::TooLarge),
            Look { link } => fine(is_link(link), Why::BadLink),
            LookTorrent { size, .. } if *size as usize > MAX_TORRENT => Err(Why::TooLarge),
            LookTorrent { .. } => Ok(()),
            LookResult { look, .. } | LookStop { look } => fine(is_download_id(look), Why::NoSuchLook),
            Download { look, files, .. } => {
                fine(is_download_id(look), Why::NoSuchLook)?;
                fine(files.as_ref().is_none_or(|f| f.0.iter().any(|b| *b != 0)), Why::BadFiles)
            }
            Unpack { id, password, .. } => {
                fine(is_download_id(id), Why::NoSuch)?;
                fine(password.as_ref().is_none_or(|p| p.text().len() <= MAX_PASSWORD), Why::BadRequest)
            }
            After { action } => fine(*action != AfterAction::Unknown, Why::BadRequest),
            Unknown => Err(Why::UnknownAction),
        }
    }
}

/// One file of what a link leads to.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct FoundFile {
    /// The number to pick it by: its place in the whole list, from 0 to [`Found::count`] - 1.
    pub n: u32,
    pub name: String,
    /// The last folder it is in.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub folder: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

/// A folder on the PC that a download can go to.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Folder {
    /// The number to choose it by.
    pub n: u32,
    pub name: String,
}

/// What a link leads to.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Found {
    /// Empty if there is none.
    pub name: String,
    /// Of all files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(skip_serializing_if = "is_false")]
    pub torrent: bool,
    /// The server sent a web page, often to sign in at, and not a file.
    #[serde(skip_serializing_if = "is_false")]
    pub web_page: bool,
    /// How many files there are.
    pub count: u32,
    pub page: u32,
    pub pages: u32,
    pub files: Vec<FoundFile>,
    /// Empty: nothing can be downloaded until a folder is set in the download manager.
    pub folders: Vec<Folder>,
}

/// A page of the finished downloads.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct FinishedPage {
    pub page: u32,
    pub pages: u32,
    /// In all.
    pub count: u32,
    pub rows: Vec<Download>,
}

/// What became of a [`DownloadsAsk`].
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum DownloadsAnswer {
    /// Done, and there is no more to say.
    Ok,
    /// It was not done.
    No {
        why: Why,
    },
    /// The download as it is now.
    Row {
        row: Download,
    },
    /// It is off the list.
    Removed {
        /// Files that are in the Recycle Bin now.
        moved: u32,
        /// Files that are still on the disk.
        stayed: u32,
        /// Why, for the first that stayed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<Why>,
        /// It had a folder of its own, which is still there.
        #[serde(default)]
        folder_stays: bool,
    },
    Finished(FinishedPage),
    /// Go on with the piece of the torrent that begins here.
    More {
        from: u32,
    },
    /// The look has begun.
    Look {
        look: String,
    },
    /// It still goes on.
    Looking,
    /// Nothing came of it.
    LookFailed {
        why: Why,
    },
    Ready(Found),
    Added {
        /// Nearly always one. At most 100.
        ids: Vec<String>,
        /// So many more could not be added: the phone says "2 of 5 could not be added".
        #[serde(default)]
        missing: u32,
    },
    After {
        after: After,
    },
    /// From a newer PC.
    #[serde(other)]
    Unknown,
}

/// How much room a text takes in JSON, without the quotes.
fn json_len(text: &str) -> usize {
    let of = |c: char| match c {
        '"' | '\\' => 2,
        c if c.is_control() => 6,
        c => c.len_utf8(),
    };
    text.chars().map(of).sum()
}

/// A name that is fit to show: one line, nothing in it that turns the text around, no
/// slashes, and at most `most` bytes. A longer one loses its middle, so that its ending
/// stays. It keeps the marks that Persian and Indic words are joined and parted with.
pub fn shown_name(raw: &str, most: usize) -> String {
    let text: String = raw
        .chars()
        .filter_map(|c| match c {
            '/' | '\\' => Some('_'),
            '\u{2028}' | '\u{2029}' => Some(' '),
            c if c.is_whitespace() => Some(' '),
            '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' => None,
            '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{061c}' => None,
            c if c.is_control() => None,
            c => Some(c),
        })
        // The PC's program gives at most 1 KB; another one could give a megabyte.
        .take(4 * MAX_NAME)
        .collect();
    let text = text.trim();
    if json_len(text) <= most {
        return text.to_string();
    }
    let room = most.saturating_sub('…'.len_utf8());
    let fits = |chars: &mut dyn Iterator<Item = char>, mut left: usize| {
        let whole = |c: &char| {
            let need = json_len(c.encode_utf8(&mut [0; 4]));
            let fits = need <= left;
            left -= if fits { need } else { left };
            fits
        };
        chars.take_while(whole).collect::<Vec<char>>()
    };
    let end = fits(&mut text.chars().rev(), room / 3);
    let start = fits(&mut text.chars(), room - room / 3);
    start.into_iter().chain(std::iter::once('…')).chain(end.into_iter().rev()).collect()
}

fn size_of(value: &impl Serialize) -> usize {
    serde_json::to_vec(value).map_or(usize::MAX, |v| v.len())
}

impl Download {
    /// Make what the other side says fit to show. `None`: it has no proper id.
    pub fn clean(mut self) -> Option<Self> {
        self.fit(MAX_NAME);
        is_download_id(&self.id).then_some(self)
    }

    fn fit(&mut self, most: usize) {
        self.name = shown_name(&self.name, most);
        if let Some(unpack) = &mut self.unpack {
            unpack.percent = unpack.percent.min(100);
        }
    }

    /// Bytes it takes in a message, with a comma.
    pub fn len_in_message(&self) -> usize {
        size_of(self) + 1
    }
}

impl DownloadsNow {
    /// Once more on the phone.
    pub fn clean(mut self) -> Self {
        self.rows = self.rows.into_iter().filter_map(Download::clean).collect();
        self.gone.retain(|id| is_download_id(id));
        self
    }
}

impl DownloadsAnswer {
    /// Make the names fit to show, and all of it fit into one message: names get shorter where
    /// there are too many long ones, and nothing is left out.
    pub fn fit(mut self) -> Self {
        for most in [MAX_NAME, 320, 200, 100, 40] {
            let name = |text: &mut String| *text = shown_name(text, most);
            match &mut self {
                Self::Row { row } => row.fit(most),
                Self::Finished(page) => {
                    page.rows.truncate(FINISHED_PAGE);
                    page.rows.retain(|r| is_download_id(&r.id));
                    page.rows.iter_mut().for_each(|r| r.fit(most));
                }
                Self::Ready(found) => {
                    name(&mut found.name);
                    found.files.truncate(FILES_PAGE);
                    found.files.iter_mut().for_each(|f| {
                        name(&mut f.name);
                        name(&mut f.folder);
                    });
                    found.folders.truncate(MAX_FOLDERS);
                    found.folders.iter_mut().for_each(|f| name(&mut f.name));
                }
                Self::Added { ids, .. } => {
                    ids.truncate(100);
                    ids.retain(|id| is_download_id(id));
                }
                _ => return self,
            }
            if size_of(&self) <= DOWNLOADS_ROOM {
                break;
            }
        }
        self
    }
}

/// One piece of a torrent, from `from` on. `None`: that is not inside it.
pub fn torrent_part(torrent: &[u8], from: usize) -> Option<DownloadsAsk> {
    let rest = torrent.get(from..).filter(|r| !r.is_empty())?;
    Some(DownloadsAsk::LookTorrent {
        size: torrent.len() as u32,
        from: from as u32,
        data: base64::engine::general_purpose::STANDARD.encode(&rest[..rest.len().min(TORRENT_PART)]),
    })
}

/// Puts the pieces of a torrent together again.
#[derive(Default)]
pub struct TorrentParts {
    size: usize,
    bytes: Vec<u8>,
}

/// How a torrent stands after a piece.
#[derive(PartialEq, Eq)]
pub enum TorrentPieces {
    /// Go on from here.
    More(u32),
    Whole(Vec<u8>),
    /// The piece does not belong here, or this is no torrent. Nothing is left of it.
    Bad(Why),
}

impl TorrentParts {
    /// A piece that begins at 0 begins a new one.
    pub fn add(&mut self, size: u32, from: u32, data: &str) -> TorrentPieces {
        let size = size as usize;
        if from == 0 {
            *self = Self { size, bytes: Vec::new() };
        }
        let taken = (|| {
            if size > MAX_TORRENT {
                return Err(Why::TooLarge);
            }
            let fits = size > 0
                && size == self.size
                && from as usize == self.bytes.len()
                && data.len() <= TORRENT_PART.div_ceil(3) * 4;
            let piece = fits.then(|| base64::engine::general_purpose::STANDARD.decode(data).ok()).flatten();
            let piece = piece.filter(|p| !p.is_empty() && self.bytes.len() + p.len() <= size).ok_or(Why::BadRequest)?;
            // Each begins with the "d" of a dictionary: what does not is not sent to the end.
            if from == 0 && piece[0] != b'd' {
                return Err(Why::BadTorrent);
            }
            self.bytes.extend(piece);
            Ok(())
        })();
        if let Err(why) = taken {
            *self = Self::default();
            return TorrentPieces::Bad(why);
        }
        if self.bytes.len() < size {
            return TorrentPieces::More(self.bytes.len() as u32);
        }
        TorrentPieces::Whole(std::mem::take(self).bytes)
    }
}

/// Never print what somebody downloads.
impl std::fmt::Debug for Download {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Download {} {:?}", self.id, self.state)
    }
}

impl std::fmt::Debug for DownloadsNow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (rows, gone) = (self.rows.len(), self.gone.len());
        write!(f, "DownloadsNow {:?} with {rows}, {gone} gone, full {}, more {}", self.is, self.full, self.more)
    }
}

impl std::fmt::Debug for Picked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picked {}", self.0.iter().map(|b| b.count_ones()).sum::<u32>())
    }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Password")
    }
}

impl std::fmt::Debug for DownloadsAsk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl DownloadsAsk {
    /// Its name only, for the log.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Pause { .. } => "Pause",
            Self::GoOn { .. } => "GoOn",
            Self::TryAgain { .. } => "TryAgain",
            Self::Remove { .. } => "Remove",
            Self::RemoveFile { .. } => "RemoveFile",
            Self::Cancel { .. } => "Cancel",
            Self::Finished { .. } => "Finished",
            Self::Look { .. } => "Look",
            Self::LookTorrent { .. } => "LookTorrent",
            Self::LookResult { .. } => "LookResult",
            Self::LookStop { .. } => "LookStop",
            Self::Download { .. } => "Download",
            Self::Unpack { .. } => "Unpack",
            Self::After { .. } => "After",
            Self::Unknown => "Unknown",
        }
    }
}

impl std::fmt::Debug for Found {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Found {} files, page {} of {}", self.count, self.page, self.pages)
    }
}

impl std::fmt::Debug for FinishedPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FinishedPage {} of {}, {} in all", self.page, self.pages, self.count)
    }
}

impl std::fmt::Debug for TorrentPieces {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::More(from) => write!(f, "More from {from}"),
            Self::Whole(bytes) => write!(f, "Whole, {} bytes", bytes.len()),
            Self::Bad(why) => write!(f, "Bad {why:?}"),
        }
    }
}

impl std::fmt::Debug for DownloadsAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ok => f.write_str("Ok"),
            Self::No { why } => write!(f, "No {why:?}"),
            Self::Row { row } => write!(f, "Row {row:?}"),
            Self::Removed { moved, stayed, why, folder_stays } => {
                write!(f, "Removed {moved}, stayed {stayed} {why:?}, folder stays {folder_stays}")
            }
            Self::Finished(page) => write!(f, "{page:?}"),
            Self::More { from } => write!(f, "More from {from}"),
            Self::Look { .. } => f.write_str("Look"),
            Self::Looking => f.write_str("Looking"),
            Self::LookFailed { why } => write!(f, "LookFailed {why:?}"),
            Self::Ready(found) => write!(f, "{found:?}"),
            Self::Added { ids, missing } => write!(f, "Added {}, missing {missing}", ids.len()),
            Self::After { after } => write!(f, "{after:?}"),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(name: &str) -> Download {
        Download { id: "V1StGXR8_Z5jdHi6B-myT".into(), name: name.into(), ..Download::default() }
    }

    #[test]
    fn a_name_is_shown_as_text_and_keeps_its_ending() {
        let shown = |t: &str| shown_name(t, MAX_NAME);
        for whole in ["رحلة العائلة إلى الجبل.mp4", "می\u{200c}خواهم.zip", "夜.iso", "", "a b.txt"]
        {
            assert_eq!(shown(whole), whole);
        }
        // Without the sign that turns it around, the ending is where it belongs.
        assert_eq!(shown("holiday-\u{202e}4pm.exe"), "holiday-4pm.exe");
        assert_eq!(shown("\u{2067}a\u{2069}\u{200f}\u{061c}.zip"), "a.zip");
        assert_eq!(shown(r"..\../x"), ".._.._x");
        assert_eq!(shown(" two\r\nlines\u{0}\u{7}\t"), "two  lines");
        let long = format!("{}.part1.zip", "ع".repeat(2_000));
        let short = shown(&long);
        assert!(short.len() <= MAX_NAME && short.starts_with("عع") && short.ends_with(".part1.zip"), "{short}");
        assert_eq!(short.matches('…').count(), 1);
        let quotes = shown_name(&"\"".repeat(500), 100);
        assert!(serde_json::to_string(&quotes).unwrap().len() <= 102);
    }

    #[test]
    fn what_a_row_leaves_out_is_not_sent() {
        let text = serde_json::to_string(&row("a.iso")).unwrap();
        assert_eq!(text, r#"{"id":"V1StGXR8_Z5jdHi6B-myT","name":"a.iso","state":"unknown","done":0,"added":0}"#);
        // From a newer PC: what is not known here does not make the rest unreadable.
        let newer =
            json!({ "id": "a1", "state": "resting", "why": "sunspots", "colour": 3, "unpack": { "state": "x" } });
        let read: Download = serde_json::from_value(newer).unwrap();
        assert_eq!((read.state, read.why), (DownloadState::Unknown, Some(Why::Unknown)));
        assert_eq!(read.unpack.unwrap().state, UnpackState::Unknown);
    }

    #[test]
    fn cancel_stays_as_it_was_unless_something_is_to_be_kept() {
        let cancel = |keep| DownloadsAsk::Cancel { id: "a".into(), keep };
        let (before, kept) = (json!({ "do": "cancel", "id": "a" }), json!({ "do": "cancel", "id": "a", "keep": true }));
        assert_eq!(serde_json::to_value(cancel(false)).unwrap(), before);
        assert_eq!(serde_json::to_value(cancel(true)).unwrap(), kept);
        assert!(serde_json::from_value::<DownloadsAsk>(before).unwrap() == cancel(false));
        assert!(serde_json::from_value::<DownloadsAsk>(kept).unwrap() == cancel(true));
        // The list of a PC that cannot, to the letter as before.
        let list = serde_json::to_value(DownloadsNow { rev: 3, ..DownloadsNow::default() }).unwrap();
        assert!(list.get("can_keep").is_none(), "{list}");
        let can = serde_json::to_value(DownloadsNow { can_keep: true, ..DownloadsNow::default() }).unwrap();
        assert_eq!(can["can_keep"], true);
        assert!(!serde_json::from_value::<DownloadsNow>(list).unwrap().can_keep);
    }

    #[test]
    fn a_card_without_the_finished_ones_stays_as_it_was() {
        let known: DownloadsCard = serde_json::from_value(json!({ "rev": 3, "is": "list", "paused": 1 })).unwrap();
        assert_eq!((known.paused, known.finished), (1, None));
        let mut value = serde_json::to_value(known).unwrap();
        assert!(value.get("finished").is_none(), "{value}");
        value["finished"] = json!(0);
        assert_eq!(serde_json::from_value::<DownloadsCard>(value).unwrap().finished, Some(0));
    }

    #[test]
    fn what_a_row_says_is_bounded_in_every_answer() {
        let unpack = Some(Unpacking { state: UnpackState::Running, percent: 255, why: None });
        let wrong = Download { unpack, ..row("film\u{202e}4pm.exe") };
        let right = |r: &Download| (r.name.as_str(), r.unpack.unwrap().percent) == ("film4pm.exe", 100);
        assert!(right(&wrong.clone().clean().unwrap()));
        let DownloadsAnswer::Row { row } = (DownloadsAnswer::Row { row: wrong.clone() }).fit() else { panic!() };
        assert!(right(&row));
        let mut board = board::Board::default();
        board.change(true, vec![wrong, Download::default()], &[], 0);
        let now = board.now(0).unwrap();
        assert!(now.rows.len() == 1 && right(&now.rows[0]), "{:?}", now.rows);
    }

    #[test]
    fn nobody_waits_longer_for_a_look_than_the_link_does() {
        let ask = |secs: u32| {
            let ask = json!({ "do": "look_result", "look": "a3f5", "secs": secs });
            serde_json::to_value(serde_json::from_value::<DownloadsAsk>(ask).unwrap().limited()).unwrap()["secs"]
                .clone()
        };
        assert_eq!((ask(20), ask(120)), (json!(20), json!(30)));
    }

    #[test]
    fn an_ask_is_checked_before_anybody_does_it() {
        let ask = |v: serde_json::Value| serde_json::from_value::<DownloadsAsk>(v).unwrap().check();
        for fine in [
            json!({ "do": "start" }),
            json!({ "do": "pause", "id": "V1StGXR8_Z5jdHi6B-myT" }),
            json!({ "do": "finished", "page": 1 }),
            json!({ "do": "look", "link": "https://example.org/a.zip" }),
            json!({ "do": "look", "link": "HTTP://example.org" }),
            json!({ "do": "look", "link": "magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a" }),
            json!({ "do": "look_result", "look": "a3f5c0d1e2b49786" }),
            json!({ "do": "download", "look": "a3f5c0d1e2b49786", "folder": 0 }),
            json!({ "do": "download", "look": "a3f5c0d1e2b49786", "folder": 0, "files": [0, 5] }),
            json!({ "do": "unpack", "id": "a", "delete": true, "password": "كلمة السر" }),
            json!({ "do": "after", "action": "shut_down" }),
        ] {
            assert_eq!(ask(fine.clone()), Ok(()), "{fine}");
        }
        let long = format!("https://example.org/{}", "a".repeat(MAX_LINK));
        for (bad, why) in [
            (json!({ "do": "pause", "id": "" }), Why::NoSuch),
            (json!({ "do": "cancel", "id": r"..\.." }), Why::NoSuch),
            (json!({ "do": "remove_file", "id": "a".repeat(65) }), Why::NoSuch),
            (json!({ "do": "finished", "page": 0 }), Why::BadRequest),
            (json!({ "do": "look", "link": "file:///C:/Windows" }), Why::BadLink),
            (json!({ "do": "look", "link": "data:application/x-bittorrent;base64,ZA==" }), Why::BadLink),
            (json!({ "do": "look", "link": "https://example.org/\n" }), Why::BadLink),
            (json!({ "do": "look", "link": "ftp://é" }), Why::BadLink),
            (json!({ "do": "look", "link": long }), Why::TooLarge),
            (json!({ "do": "look_torrent", "size": MAX_TORRENT + 1, "from": 0, "data": "" }), Why::TooLarge),
            (json!({ "do": "look_stop", "look": "a b" }), Why::NoSuchLook),
            (json!({ "do": "download", "look": "a", "folder": 0, "files": [] }), Why::BadFiles),
            (json!({ "do": "unpack", "id": "a", "password": "x".repeat(MAX_PASSWORD + 1) }), Why::BadRequest),
            (json!({ "do": "after", "action": "explode" }), Why::BadRequest),
            // Not on the list, and from a newer phone: an answer, not a broken link.
            (json!({ "do": "delete_everything", "path": "C:\\" }), Why::UnknownAction),
        ] {
            assert_eq!(ask(bad.clone()), Err(why), "{bad}");
        }
    }

    #[test]
    fn very_many_files_can_be_picked_in_one_message() {
        let every_other: Vec<u32> = (0..MAX_PICKED).step_by(2).collect();
        let picked = Picked::new(&every_other).unwrap();
        assert_eq!(picked.numbers(), every_other);
        let ask = DownloadsAsk::Download { look: "a".into(), folder: 5, files: Some(picked) };
        let text = serde_json::to_string(&ask).unwrap();
        assert!(text.len() < DOWNLOADS_ROOM);
        assert!(serde_json::from_str::<DownloadsAsk>(&text).unwrap() == ask);
        assert_eq!(serde_json::to_value(Picked::new(&[0, 9, 3, 3]).unwrap()).unwrap(), json!("CQI="));
        assert_eq!(Picked::new(&[MAX_PICKED]), None);
        assert!(serde_json::from_value::<Picked>(json!([MAX_PICKED])).is_err());
        assert!(serde_json::from_value::<Picked>(json!("A".repeat(40_000))).is_err());
    }

    #[test]
    fn a_torrent_goes_in_parts_and_comes_together() {
        for len in [1, TORRENT_PART, TORRENT_PART + 1, MAX_TORRENT] {
            let mut torrent: Vec<u8> = (0..len).map(|i| (i * 7 % 251) as u8).collect();
            torrent[0] = b'd';
            let (mut parts, mut from) = (TorrentParts::default(), 0);
            loop {
                let ask = torrent_part(&torrent, from).unwrap();
                assert!(serde_json::to_vec(&ask).unwrap().len() < DOWNLOADS_ROOM);
                let DownloadsAsk::LookTorrent { size, from: at, data } = ask else { panic!() };
                match parts.add(size, at, &data) {
                    TorrentPieces::More(next) => from = next as usize,
                    TorrentPieces::Whole(got) => break assert!(got == torrent),
                    TorrentPieces::Bad(why) => panic!("{len} {why:?}"),
                }
            }
            assert!(torrent_part(&torrent, len).is_none());
        }
    }

    #[test]
    fn parts_out_of_order_or_too_big_are_no_torrent() {
        let torrent = vec![b'd'; 100_000];
        let of = |from: usize| match torrent_part(&torrent, from) {
            Some(DownloadsAsk::LookTorrent { size, from, data }) => (size, from, data),
            _ => panic!(),
        };
        let mut parts = TorrentParts::default();
        let mut add = |(size, from, data): (u32, u32, String)| parts.add(size, from, &data);
        assert_eq!(add(of(TORRENT_PART)), TorrentPieces::Bad(Why::BadRequest));
        assert_eq!(add(of(0)), TorrentPieces::More(TORRENT_PART as u32));
        assert_eq!(add(of(2 * TORRENT_PART)), TorrentPieces::Bad(Why::BadRequest));
        // What was there is not taken up again.
        assert_eq!(add(of(TORRENT_PART)), TorrentPieces::Bad(Why::BadRequest));
        let (size, from, data) = of(0);
        for (bad, why) in [
            ((MAX_TORRENT as u32 + 1, from, data.clone()), Why::TooLarge),
            ((u32::MAX, from, data.clone()), Why::TooLarge),
            ((0, from, data.clone()), Why::BadRequest),
            ((10, from, data.clone()), Why::BadRequest),
            ((size, from, "no base64".into()), Why::BadRequest),
            ((size, from, String::new()), Why::BadRequest),
            ((size, from, "ZA==".repeat(20_000)), Why::BadRequest),
            ((size, from, "PGh0bWw+".into()), Why::BadTorrent),
        ] {
            assert_eq!(add(bad), TorrentPieces::Bad(why));
        }
    }

    #[test]
    fn the_longest_pages_fit_into_a_message() {
        let worst = |n: usize| Download {
            id: format!("{n:064}"),
            name: "\"夜".repeat(600),
            state: DownloadState::Downloading,
            size: Some(u64::MAX),
            done: u64::MAX,
            speed: Some(u64::MAX),
            files: Some(u32::MAX),
            torrent: true,
            uploading: true,
            up_speed: Some(u64::MAX),
            can_unpack: true,
            unpack: Some(Unpacking { state: UnpackState::Waiting, percent: 255, why: Some(Why::BadCertificate) }),
            why: Some(Why::BadCertificate),
            added: u64::MAX,
            finished: Some(u64::MAX),
        };
        let page = FinishedPage { page: 1, pages: 9, count: 500, rows: (0..60).map(worst).collect() };
        let answer = DownloadsAnswer::Finished(page).fit();
        assert!(size_of(&answer) <= DOWNLOADS_ROOM);
        assert!(matches!(&answer, DownloadsAnswer::Finished(p) if p.rows.len() == FINISHED_PAGE));
        let long = "夜".repeat(1_000);
        let file = |n| FoundFile { n, name: format!("{long}.mkv"), folder: long.clone(), size: Some(u64::MAX) };
        let folders = (0..9).map(|n| Folder { n, name: long.clone() }).collect();
        let found = Found { name: long.clone(), files: (0..150).map(file).collect(), folders, ..Found::default() };
        let answer = DownloadsAnswer::Ready(found).fit();
        assert!(size_of(&answer) <= DOWNLOADS_ROOM);
        let DownloadsAnswer::Ready(found) = answer else { panic!() };
        assert_eq!((found.files.len(), found.folders.len()), (FILES_PAGE, MAX_FOLDERS));
        assert!(found.files.iter().all(|f| f.name.ends_with(".mkv")));
        // Short names are not touched for it.
        let DownloadsAnswer::Row { row } = (DownloadsAnswer::Row { row: row("a.iso") }).fit() else { panic!() };
        assert_eq!(row.name, "a.iso");
    }

    #[test]
    fn nothing_prints_what_is_private() {
        let link = "https://example.org/secret-film.mkv";
        let asks = [
            DownloadsAsk::Look { link: link.into() },
            torrent_part(b"d8:announce", 0).unwrap(),
            DownloadsAsk::Unpack { id: "a".into(), delete: true, password: Some(Password::new("secret-word".into())) },
        ];
        let file = FoundFile { name: "secret".into(), ..FoundFile::default() };
        let folder = Folder { name: "secret".into(), n: 0 };
        let found = Found { name: "secret".into(), files: vec![file], folders: vec![folder], ..Found::default() };
        let now = DownloadsNow { rows: vec![row("secret")], ..DownloadsNow::default() };
        let page = FinishedPage { rows: vec![row("secret")], ..FinishedPage::default() };
        let answers = [
            DownloadsAnswer::Row { row: row("secret") },
            DownloadsAnswer::Ready(found),
            DownloadsAnswer::Finished(page),
        ];
        let said = format!("{asks:?} {answers:?} {now:?} {:?}", TorrentPieces::Whole(b"secret".to_vec()));
        for private in ["secret", "example", "announce", "ZDg6"] {
            assert!(!said.contains(private), "{said}");
        }
    }
}
