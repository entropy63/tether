//! What Tether and the camera part agree on, byte by byte: the pipe's format, how a
//! picture is laid out, when a request is answered, and what is said in words.
//! Only bytes and rules, so all of it is tested on every system.

mod pace;
mod picture;
mod wire;
mod words;

pub use pace::{Pace, Thin};
pub use picture::{own_words, put, test_picture, Kind};
pub use wire::{is_pipe_suffix, Ask, Format, Head, Offer, Sealed, Size, FAST, FPS, HEAD, HELLO, PIPE_PREFIX};
pub use words::{Say, Words};
