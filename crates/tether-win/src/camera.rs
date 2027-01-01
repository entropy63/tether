//! The phone as a camera of this PC. Windows' camera service loads the small DLL of
//! `tether-camera`; what is here is Tether's side of it: the camera itself, which is
//! there as long as [`Device`] lives, and the pipe the DLL fetches its pictures from.
//!
//! An open pipe is the truth about "an app uses the camera". Nothing here polls.

mod device;
mod pipe;

pub use device::{Device, Hear, NAME};
#[doc(hidden)]
pub use device::{ATTR_MOST, ATTR_OWNER, ATTR_PIPE, CLSID};
#[doc(hidden)]
pub use pipe::FRAME_SERVER;
pub use pipe::{my_sid, Address, Listener, Used, Who};
