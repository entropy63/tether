//! What one item looks like when it goes to another device, and how arriving state
//! is described. The same types travel on the wire (crates/tether-sync).

use crate::{Content, Kind};
use serde::{Deserialize, Serialize};

/// Which device a store belongs to. Its own copies are marked as coming from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Device {
    #[default]
    Pc,
    Phone,
}

/// One of the two things that can be changed about an item (in History, in Saved):
/// its state and when it last changed.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    pub on: bool,
    /// Milliseconds since 1970 on the clock of whoever holds this value.
    pub at: u64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct FileInfo {
    pub name: String,
    pub size: u64,
}

/// What is in an item. Big content is not in here: it is asked for separately.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ChangeBody {
    Text {
        /// Of the plain text, to know that two items are the same.
        hash: String,
        /// Length of the text in bytes.
        len: u64,
        /// The whole text, when it is short.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    Image {
        hash: String,
        /// Length of the PNG in bytes.
        len: u64,
        width: u32,
        height: u32,
        /// Length of the small preview PNG.
        thumb: u32,
    },
    /// Copied files: only their names and sizes travel until Transfer is pressed.
    Files { files: Vec<FileInfo> },
}

/// The state of one item, or of a deletion (both marks off, no body).
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Change {
    pub id: String,
    pub kind: Kind,
    #[serde(default)]
    pub private: bool,
    #[serde(default)]
    pub created: u64,
    /// `None` = "nothing to say about this", which only the phone does when pushing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<Mark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<Mark>,
    /// Goes with `saved`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The latest copy was made on the phone.
    #[serde(default)]
    pub from_phone: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<ChangeBody>,
}

impl Change {
    /// Gone from both History and Saved.
    pub fn is_deletion(&self) -> bool {
        let on = |m: &Option<Mark>| m.is_some_and(|m| m.on);
        !on(&self.history) && !on(&self.saved)
    }
}

/// Never prints what was copied.
impl std::fmt::Debug for Change {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Change({}, history {:?}, saved {:?})", self.id, self.history, self.saved)
    }
}

impl std::fmt::Debug for ChangeBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ChangeBody::Text { .. } => "Text",
            ChangeBody::Image { .. } => "Image",
            ChangeBody::Files { .. } => "Files",
        })
    }
}

impl std::fmt::Debug for FileInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FileInfo({} bytes)", self.size)
    }
}

/// The content that came with a change.
#[derive(Debug)]
pub enum Arrived {
    /// Complete: text or picture.
    Full(Content),
    /// The content stays on the other device (files, big pictures); `thumb` may be empty.
    /// `home` is the key of that device, where there can be more than one.
    Away { thumb: Vec<u8>, home: Option<String> },
    /// Nothing came: fine when the item is already here.
    Nothing,
}

/// Who wins when an arriving mark and the stored one differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// The PC: the later change wins, and the PC's own wins a tie.
    Newer,
    /// The phone: the PC has decided, except for what the phone changed since and
    /// has not sent yet.
    Theirs,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Applied {
    /// Stored (or nothing to do). `id` is the item's id here, which differs when the
    /// same content was already stored under another.
    Done { id: String },
    /// The item is not here and needs its content first. Nothing was changed.
    NeedContent { id: String },
}
