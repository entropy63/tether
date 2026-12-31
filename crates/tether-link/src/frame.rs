//! One message: 4 bytes of length, then that many bytes of JSON.

use serde::{de::DeserializeOwned, Serialize};
use std::io::{self, Read, Write};
use zeroize::Zeroizing;

/// No message is anywhere near this; a bigger one is refused before reading it.
pub const MAX_FRAME: usize = 64 * 1024;

pub fn write<T: Serialize>(w: &mut impl Write, value: &T) -> io::Result<()> {
    // Wiped after use, as below: it may hold a password or what was typed.
    let body = Zeroizing::new(serde_json::to_vec(value).map_err(io::Error::other)?);
    if body.len() > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message too big"));
    }
    let mut out = Zeroizing::new(Vec::with_capacity(body.len() + 4));
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(&body);
    w.write_all(&out)?;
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
