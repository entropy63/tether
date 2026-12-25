//! A socket with one deadline for a whole exchange. A plain read timeout restarts
//! with every byte, so a caller feeding one byte at a time would never time out.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

pub struct Timed {
    pub sock: TcpStream,
    until: Option<Instant>,
}

impl Timed {
    pub fn new(sock: TcpStream) -> Self {
        Self { sock, until: None }
    }

    /// Everything from now must be done within `limit`.
    pub fn within(&mut self, limit: Duration) {
        self.until = Some(Instant::now() + limit);
    }

    /// The other side has closed the connection. Looks without reading or waiting.
    pub fn gone(&self) -> bool {
        if self.sock.set_nonblocking(true).is_err() {
            return true;
        }
        let seen = self.sock.peek(&mut [0]);
        let _ = self.sock.set_nonblocking(false);
        match seen {
            Ok(n) => n == 0,
            Err(e) => !matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted),
        }
    }

    /// No overall deadline any more; each read may wait `idle`.
    pub fn relax(&mut self, idle: Duration) -> io::Result<()> {
        self.until = None;
        self.sock.set_read_timeout(Some(idle))
    }

    fn left(&self) -> io::Result<Option<Duration>> {
        let Some(until) = self.until else { return Ok(None) };
        let left = until.saturating_duration_since(Instant::now());
        if left < Duration::from_millis(1) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(Some(left))
    }
}

impl Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(left) = self.left()? {
            self.sock.set_read_timeout(Some(left))?;
        }
        self.sock.read(buf)
    }
}

impl Write for Timed {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Some(left) = self.left()? {
            self.sock.set_write_timeout(Some(left))?;
        }
        self.sock.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.sock.flush()
    }
}
