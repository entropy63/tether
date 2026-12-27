//! Does Tether on the PC take connections?

use std::net::{SocketAddr, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// Tries all addresses side by side; true as soon as one opens.
pub fn any_opens(doors: &[SocketAddr], within: Duration) -> bool {
    let (tell, told) = mpsc::channel();
    for door in doors {
        let (door, tell) = (*door, tell.clone());
        let _ = thread::Builder::new().stack_size(crate::server::STACK).spawn(move || {
            let _ = tell.send(TcpStream::connect_timeout(&door, within).is_ok());
        });
    }
    // Ends when the last thread is through.
    drop(tell);
    told.iter().any(|open| open)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::time::Instant;

    #[test]
    fn one_open_door_is_enough() {
        let open = TcpListener::bind("127.0.0.1:0").unwrap();
        let closed = {
            let gone = TcpListener::bind("127.0.0.1:0").unwrap();
            gone.local_addr().unwrap()
        };
        let within = Duration::from_millis(400);
        let start = Instant::now();
        assert!(any_opens(&[closed, open.local_addr().unwrap()], within));
        assert!(!any_opens(&[closed, closed], within));
        assert!(!any_opens(&[], within));
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}
