//! Clipboard history, free of any Windows call so that it is tested on any OS.
//!
//! On disk, inside one folder:
//!
//! * `key.bin`: the random data key, sealed by the [`Protector`] (DPAPI on Windows).
//! * `log.bin`: an append-only log of encrypted records, the whole state of every item.
//! * `blobs/`: one encrypted file per big piece of content (images, large or rich text),
//!   under a random name.
//!
//! Nothing that was copied is ever written in plain text, and nothing is ever logged but
//! counts and error kinds. A store that cannot be read is never emptied or overwritten.

mod before;
mod change;
mod crypto;
mod disk;
mod record;
mod store;
mod types;

pub use before::COPY_KEPT_MS;
pub use change::*;
pub use crypto::KeyProtector;
pub use store::{content_hash, Store};
pub use types::*;

/// Seals and unseals the data key. Implemented by tether-win with DPAPI; tests use a fake.
pub trait Protector {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String>;
    fn unprotect(&self, sealed: &[u8]) -> Result<Vec<u8>, String>;
}

/// Why a store did not open. Nothing is deleted or overwritten in either case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenError {
    /// The key file cannot be unsealed, or is missing while history exists. Nothing is touched.
    Locked,
    /// Disk or permission trouble.
    Io(std::io::ErrorKind),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::Locked => f.write_str("the clipboard history is locked"),
            OpenError::Io(kind) => write!(f, "the clipboard history could not be opened: {kind}"),
        }
    }
}

impl std::error::Error for OpenError {}

impl From<std::io::Error> for OpenError {
    fn from(e: std::io::Error) -> Self {
        OpenError::Io(e.kind())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OpenReport {
    /// Records that could not be read. When > 0 the damaged files were first copied aside.
    pub damaged: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    pub id: String,
    /// The same content was already there and moved to the top.
    pub repeated: bool,
}
