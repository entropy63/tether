//! One message: 4 bytes of length, then that many bytes of JSON.

use serde::{de::DeserializeOwned, Serialize};
use std::io::{self, Read, Write};
use zeroize::Zeroizing;

/// No message is anywhere near this; a bigger one is refused before reading it.
pub const MAX_FRAME: usize = 64 * 1024;

/// A message on its way out, wiped after use, as one that came in: it may hold a password or what
/// was typed. A `Vec` alone would leave a copy behind each time it grows.
struct Wiped(Zeroizing<Vec<u8>>);

impl Write for Wiped {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let needs = self.0.len() + bytes.len();
        if needs > self.0.capacity() {
            let mut larger = Zeroizing::new(Vec::with_capacity(needs.max(2 * self.0.capacity())));
            larger.extend_from_slice(&self.0);
            self.0 = larger;
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub fn write<T: Serialize>(w: &mut impl Write, value: &T) -> io::Result<()> {
    let mut out = Wiped(Zeroizing::new(Vec::with_capacity(256)));
    // The length, once it is known.
    out.write_all(&[0; 4])?;
    serde_json::to_writer(&mut out, value).map_err(io::Error::other)?;
    let length = out.0.len() - 4;
    if length > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message too big"));
    }
    out.0[..4].copy_from_slice(&(length as u32).to_be_bytes());
    w.write_all(&out.0)?;
    w.flush()
}

pub fn read<T: DeserializeOwned>(r: &mut impl Read) -> io::Result<T> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message too big"));
    }
    let mut body = Zeroizing::new(vec![0; len]);
    r.read_exact(&mut body)?;
    // The error text could quote the message, so it is dropped.
    serde_json::from_slice(&body).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "unreadable message"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut buf = Vec::new();
        write(&mut buf, &vec![1, 2, 3]).unwrap();
        assert_eq!(read::<Vec<u8>>(&mut buf.as_slice()).unwrap(), vec![1, 2, 3]);
    }

    #[test]
    fn the_largest_message_goes_and_one_byte_more_does_not() {
        let mut buf = Vec::new();
        // Two for the quotes.
        let text = "a".repeat(MAX_FRAME - 2);
        write(&mut buf, &text).unwrap();
        assert_eq!((buf.len(), &buf[..4]), (MAX_FRAME + 4, &(MAX_FRAME as u32).to_be_bytes()[..]));
        assert!(read::<String>(&mut buf.as_slice()).unwrap() == text);
        buf.clear();
        assert_eq!(write(&mut buf, &(text + "a")).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert!(buf.is_empty(), "nothing of it was sent");
    }

    #[test]
    fn a_huge_length_is_refused_without_allocating() {
        let data = u32::MAX.to_be_bytes();
        assert_eq!(read::<Vec<u8>>(&mut data.as_slice()).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn garbage_is_an_error_without_the_content_in_it() {
        let mut data = 6u32.to_be_bytes().to_vec();
        data.extend_from_slice(b"secret");
        let e = read::<u32>(&mut data.as_slice()).unwrap_err();
        assert!(!e.to_string().contains("secret"));
    }
}
