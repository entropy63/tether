//! Tether as a tool for Claude on the same PC.
//!
//! ```text
//! Claude --stdin/stdout--> tether.exe --mcp --local pipe--> the running Tether --> Controller
//! ```
//!
//! * [`serve`] is `tether.exe --mcp`: it speaks MCP ([`mcp`]) and passes every call on. It
//!   decides nothing. It opens no window, starts no Tether, and ends with its input.
//! * [`pipe`] is the way between the two: for the same person in the same Windows session
//!   only, and there only while the switch is on.
//! * [`desk`] is the running Tether's side. It trusts nothing that comes through the pipe:
//!   switches, limits and values are checked there, by the list in `tether-actions`.
//! * [`lines`] is what the person sees of it on the PC: what Claude did last.
//! * [`work`] carries a call out with the same `Controller` that answers the phone,
//!   [`files`] says which file may go to the phone, [`texts`] what of the clipboard history
//!   may be read.
//!
//! Nothing here listens on a network.

pub mod connect;
pub mod desk;
pub mod files;
pub mod lines;
pub mod mcp;
#[cfg(windows)]
pub mod pipe;
#[cfg(windows)]
pub mod serve;
pub mod texts;
pub mod wire;
pub mod work;

/// Starts the program as the go-between.
pub const FLAG: &str = "--mcp";
