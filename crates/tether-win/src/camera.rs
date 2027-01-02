//! The phone as a camera of this PC. Windows' camera service loads the small DLL of
//! `tether-camera`; what is here is Tether's side of it: the camera itself, which is
//! there as long as [`Device`] lives, the pipe the DLL fetches its pictures from, and the second
//! process ([`Child`]) that makes them of the phone's video.
//!
//! An open pipe is the truth about "an app uses the camera". Nothing here polls.

mod care;
mod child;
mod decode;
mod device;
mod fit;
mod icons;
mod mic;
mod parent;
mod pipe;
mod preview;
mod turn;
mod wire;
mod words;

pub use child::{probe_card, serve_camera};
pub use mic::{chosen_ear, Ear, NoEar, Sound};
pub use parent::{Asks, Child, Ended};

pub use device::{Device, Hear, NAME};
#[doc(hidden)]
pub use device::{ATTR_MOST, ATTR_OWNER, ATTR_PIPE, ATTR_RATE, CLSID};
#[doc(hidden)]
pub use mic::Hearing;
#[doc(hidden)]
pub use pipe::FRAME_SERVER;
pub use pipe::{my_sid, Address, Listener, Used, Who};
#[doc(hidden)]
pub use words::draw as draw_words;
