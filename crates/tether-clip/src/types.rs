//! What a copy is, shared by the Windows part, the store and the app.

use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::Place;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Text,
    Photo,
    Video,
    File,
}

/// The data of one copy, complete enough to put it back on the clipboard.
#[derive(Clone, PartialEq, Eq)]
pub enum Content {
    Text {
        text: String,
        /// The "HTML Format" clipboard data, as the copying app wrote it.
        html: Option<Vec<u8>>,
        /// The "Rich Text Format" clipboard data.
        rtf: Option<Vec<u8>>,
    },
    Image {
        png: Vec<u8>,
        width: u32,
        height: u32,
        /// A small PNG for the list, at most 88 pixels on its longer side.
        thumb: Vec<u8>,
    },
    /// Copied files are remembered by where they are; their data is not copied.
    Files {
        paths: Vec<String>,
        /// Size of the files on disk when copied, for display.
        bytes: u64,
    },
}

/// Never prints what was copied.
impl std::fmt::Debug for Content {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Content::Text { .. } => "Content::Text",
            Content::Image { .. } => "Content::Image",
            Content::Files { .. } => "Content::Files",
        })
    }
}

const PHOTO: [&str; 9] = ["png", "jpg", "jpeg", "gif", "bmp", "webp", "heic", "tif", "tiff"];
const VIDEO: [&str; 8] = ["mp4", "mkv", "mov", "avi", "webm", "wmv", "m4v", "flv"];

impl Content {
    pub fn kind(&self) -> Kind {
        match self {
            Content::Text { .. } => Kind::Text,
            Content::Image { .. } => Kind::Photo,
            Content::Files { paths, .. } => {
                let all = |list: &[&str]| {
                    !paths.is_empty()
                        && paths.iter().all(|p| {
                            Path::new(p)
                                .extension()
                                .and_then(|e| e.to_str())
                                .is_some_and(|e| list.iter().any(|x| e.eq_ignore_ascii_case(x)))
                        })
                };
                if all(&VIDEO) {
                    Kind::Video
                } else if all(&PHOTO) {
                    Kind::Photo
                } else {
                    Kind::File
                }
            }
        }
    }
}

/// One copy as Windows reported it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capture {
    pub content: Content,
    /// The copying app marked it as private (password managers do).
    pub private: bool,
}

/// One row of the history. Holds text from the copy: never log it.
#[derive(Clone)]
pub struct Item {
    /// 32 hex digits, stable for good (sync will need that).
    pub id: String,
    pub kind: Kind,
    pub private: bool,
    pub saved: bool,
    /// Name given to a saved text.
    pub title: Option<String>,
    pub created_ms: u64,
    /// When it was last copied. Order and cleaning go by this.
    pub copied_ms: u64,
    /// Bytes this item takes in the store (what the size limit counts).
    pub size: u64,
    /// Start of the text, or the file names, on one line, at most 300 characters.
    pub preview: String,
    pub width: u32,
    pub height: u32,
    pub file_count: u32,
    pub file_bytes: u64,
    /// The latest copy was made on the phone (otherwise on the PC).
    pub from_phone: bool,
    /// The device it was made on, when that is another one and its name is known.
    pub from: Option<Place>,
    /// The content is still on the other device and can be fetched with Transfer.
    pub away: bool,
    /// The key of the device it is on. `None`: not known, or the content is here.
    pub home: Option<String>,
    /// Small PNG, images only.
    pub thumb: Option<std::sync::Arc<Vec<u8>>>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Tab {
    History,
    Saved,
}

/// Auto clean rules. A day count of 0 keeps that type for ever; `max_bytes` 0 is no limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub text_days: u32,
    pub photo_days: u32,
    pub video_days: u32,
    pub file_days: u32,
    pub max_bytes: u64,
}

impl Limits {
    pub fn days(&self, kind: Kind) -> u32 {
        match kind {
            Kind::Text => self.text_days,
            Kind::Photo => self.photo_days,
            Kind::Video => self.video_days,
            Kind::File => self.file_days,
        }
    }
}

pub struct Page {
    pub items: Vec<Item>,
    /// How many match in all, for scrolling.
    pub total: usize,
}
