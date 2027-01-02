//! The link between the PC and the phone. Both halves use this one crate, so they
//! cannot disagree about how to pair, talk or find each other.
//!
//! * Encryption and identity: TLS 1.3 (rustls) with a self-signed certificate on
//!   each side. Each side pins the other's certificate; there is no other trust.
//! * Pairing: the PC shows a QR code holding its certificate fingerprint and a
//!   one-time secret. The phone pins the fingerprint, proves the secret over the
//!   encrypted connection, and the PC pins the phone's certificate.
//! * Commands are the fixed list in [`types::Command`]. Nothing the phone sends is
//!   ever run as text.
//!
//! Nothing here is platform specific. Later parts (clipboard sync) add their own
//! messages beside the control ones.

pub mod camera;
pub mod client;
pub mod discovery;
pub mod downloads;
pub mod files;
pub mod frame;
pub mod identity;
mod invite;
pub mod pad;
pub mod pairing;
pub mod photo;
pub mod screen;
pub mod server;
pub mod song;
pub mod store;
mod timed;
mod tls;
pub mod types;
pub mod wol;

pub use client::{LinkError, PcRecord, Session};
pub use identity::{Fingerprint, Identity};
pub use pairing::PairCode;
pub use server::{Handler, Server, ServerOptions};
pub use store::{shown, AddedBy, NameNo, PairedPhone, PhoneStore, MAX_PHONES};
pub use types::{Command, CommandError, Projection, State, TimerAction, WakeTarget};

/// Version of the messages. A PC and phone with different major versions say so.
pub const PROTOCOL: u32 = 1;
/// TCP port the PC listens on (another is used if it is taken).
pub const DEFAULT_PORT: u16 = 47820;
/// UDP port on which the PC answers "where are you".
pub const DISCOVERY_PORT: u16 = 47821;
