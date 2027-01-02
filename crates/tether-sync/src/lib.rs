//! Clipboard sync between the PC and a paired phone, over the encrypted link. No
//! Windows or Android calls: the PC runs [`hub::Hub`], the phone [`replica::Replica`],
//! both on a `tether_clip::Store`. The protocol is described in docs/sync-protocol.md.

pub mod files;
pub mod hub;
pub mod lane;
pub mod replica;
pub mod wire;

pub use hub::{Effects, Hub, Library, Sending, Sent, Transfer, TransferState};
pub use lane::{FetchLane, GiveLane, Moved, Wanted};
pub use replica::{Channel, News, Outcome, Progress, Replica, SyncError, Waiter};
pub use tether_link::LinkError;
