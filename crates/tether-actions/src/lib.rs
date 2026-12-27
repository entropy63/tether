//! The one list of what others may ask Tether to do. Claude reads it today, through the
//! `tether-mcp` crate; a voice button and other assistants are to read the same one.
//!
//! [`ACTIONS`] says for each what it is called, what it does, which values it takes within
//! which limits, which switch it needs and whether it changes anything. [`Call::read`]
//! turns a name and values from outside into a [`Call`], and nothing that breaks a limit
//! gets through it. What only the PC knows (which outputs there are, whether a file
//! exists) is checked where the call is carried out.
//!
//! Every text in here is fixed. Names of apps, songs and files come from others and are
//! never put into it: an assistant would read them as if Tether had said them.

mod call;
mod list;

pub use call::{Call, MediaKey, PhoneKey, Power, Refused, TimerThen};
pub use list::{find, Action, Effect, Field, Switch, Value, ACTIONS};

/// Longest timer, one day.
pub const MAX_TIMER_MINUTES: u32 = 24 * 60;
/// Most entries of the clipboard history in one answer.
pub const MAX_CLIPBOARD_ENTRIES: u32 = 20;
