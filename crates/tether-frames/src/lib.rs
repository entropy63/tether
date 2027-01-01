//! What Tether and the camera part agree on, byte by byte: the pipe's format, how a
//! picture is laid out, when a request is answered, and what is said in words.
//! Only bytes and rules, so all of it is tested on every system.

mod pace;
mod picture;
mod wire;
mod words;

pub use pace::Pace;
pub use picture::{own_words, put, test_picture, Kind};
pub use wire::{is_pipe_suffix, Ask, Head, Sealed, Size, FPS, HEAD, HELLO, PIPE_PREFIX};
pub use words::{Say, Words};
