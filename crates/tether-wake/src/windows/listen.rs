//! Waits for the phone on one address, and follows when that address changes.
//! Between two events nothing runs.

use std::ffi::c_void;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::windows::io::AsRawSocket;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, WAIT_FAILED, WAIT_OBJECT_0};
use windows::Win32::NetworkManagement::IpHelper::{
    CancelMibChangeNotify2, NotifyUnicastIpAddressChange, MIB_NOTIFICATION_TYPE, MIB_UNICASTIPADDRESS_ROW,
};
use windows::Win32::Networking::WinSock::{WSAEventSelect, AF_INET, FD_ACCEPT, SOCKET, WSAEVENT};
use windows::Win32::System::Threading::{SetEvent, WaitForMultipleObjects};

use super::Event;
use crate::server::{Helper, World};
use crate::values::is_tailscale;

/// A look without a notice, in case one was missed.
const NOW_AND_THEN: u32 = 5 * 60 * 1000;
/// Without an address, or when Windows does not give the port: seconds to the next try.
const PAUSES: [u32; 5] = [2, 4, 8, 16, 30];

/// Windows tells when an address of Tailscale's range comes, goes or becomes ready.
struct Notice(HANDLE);

impl Notice {
    /// `changed` must outlive the notice.
    fn new(changed: &Event) -> Option<Notice> {
        let mut handle = HANDLE::default();
        // SAFETY: the context is an event handle, valid until `drop` has ended the
        // notices.
        let code = unsafe { NotifyUnicastIpAddressChange(AF_INET, Some(told), Some(changed.0 .0), 0, &mut handle) };
        code.is_ok().then_some(Notice(handle))
    }
}

impl Drop for Notice {
    fn drop(&mut self) {
        // SAFETY: the handle is from the call above. No call back runs after this.
        let _ = unsafe { CancelMibChangeNotify2(self.0) };
    }
}

unsafe extern "system" fn told(context: *const c_void, row: *const MIB_UNICASTIPADDRESS_ROW, _: MIB_NOTIFICATION_TYPE) {
    // SAFETY: Windows passes our event, and a row or nothing.
    unsafe {
        let ours = row
            .as_ref()
            .is_none_or(|row| is_tailscale(Ipv4Addr::from(row.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes())));
        if ours {
            let _ = SetEvent(HANDLE(context.cast_mut()));
        }
    }
}

/// The number of the event that came, or `None` after the time.
fn wait(events: &[&Event], milliseconds: u32) -> Option<usize> {
    let handles: Vec<HANDLE> = events.iter().map(|e| e.0).collect();
    // SAFETY: the events are borrowed, so their handles are open.
    let came = unsafe { WaitForMultipleObjects(&handles, false, milliseconds) };
    if came == WAIT_FAILED {
        // Not expected. Without this the callers would ask again at once, for ever.
        thread::sleep(Duration::from_secs(30));
    }
    let at = came.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
    (at < handles.len()).then_some(at)
}

/// Serve on the address that `find` gives until `stop` is set. False when it ended
/// by itself, because Windows had nothing left to wait with.
#[must_use]
pub fn run<W: World>(find: impl Fn() -> Option<Ipv4Addr>, port: u16, stop: &Event, helper: &Arc<Helper<W>>) -> bool {
    let Ok(changed) = Event::new(false) else { return false };
    let _notice = Notice::new(&changed);
    follow(find, port, stop, &changed, helper)
}

fn follow<W: World>(
    find: impl Fn() -> Option<Ipv4Addr>,
    port: u16,
    stop: &Event,
    changed: &Event,
    helper: &Arc<Helper<W>>,
) -> bool {
    // Lives longer than each listener that sets it.
    let Ok(caller) = Event::new(false) else { return false };
    let mut tries = 0;
    loop {
        let listener = find().and_then(|ip| Some((ip, TcpListener::bind((ip, port)).ok()?)));
        let stopped = match listener {
            Some((ip, listener)) => {
                tries = 0;
                serve(&listener, [stop, changed, &caller], helper, || find() == Some(ip))
            }
            None => {
                let pause = PAUSES[tries.min(PAUSES.len() - 1)] * 1000;
                tries += 1;
                wait(&[stop, changed], pause) == Some(0)
            }
        };
        if stopped {
            return true;
        }
    }
}

/// Take connections until the address changes or it is time to stop (`true`).
fn serve<W: World>(
    listener: &TcpListener,
    [stop, changed, caller]: [&Event; 3],
    helper: &Arc<Helper<W>>,
    still: impl Fn() -> bool,
) -> bool {
    if !tell(listener.as_raw_socket(), Some(caller)) {
        return wait(&[stop], 30_000).is_some();
    }
    loop {
        match wait(&[stop, changed, caller], NOW_AND_THEN) {
            Some(0) => return true,
            // Listen anew even when it is the same address: it may have been away.
            Some(1) => return false,
            Some(_) => {
                while let Ok((stream, from)) = listener.accept() {
                    if plain(&stream) {
                        helper.take(stream, from.ip());
                    }
                }
            }
            None if still() => {}
            None => return false,
        }
    }
}

/// Set the event when somebody calls. The socket no longer blocks after this.
fn tell(socket: u64, event: Option<&Event>) -> bool {
    let what = if event.is_some() { FD_ACCEPT as i32 } else { 0 };
    // SAFETY: socket and event are open; the socket is closed before the event.
    unsafe { WSAEventSelect(SOCKET(socket as usize), event.map(|e| WSAEVENT(e.0 .0 as isize)), what) == 0 }
}

/// A new connection starts with the event of the listener. Make it an ordinary one.
fn plain(stream: &TcpStream) -> bool {
    tell(stream.as_raw_socket(), None) && stream.set_nonblocking(false).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::PATIENCE;
    use crate::worlds::{Play, Pretend};
    use std::io::{Read, Write};
    use std::sync::Mutex;
    use std::time::Instant;

    fn get(ip: Ipv4Addr, port: u16) -> Option<String> {
        let mut stream = TcpStream::connect_timeout(&(ip, port).into(), Duration::from_millis(300)).ok()?;
        stream.write_all(b"GET /state HTTP/1.1\r\nHost: laptop\r\n\r\n").ok()?;
        let mut text = String::new();
        stream.read_to_string(&mut text).ok()?;
        Some(text)
    }

    fn until(what: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !what() {
            assert!(Instant::now() < end, "it never happened");
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// On loopback only: every 127.x address is this computer.
    #[test]
    fn it_waits_for_the_address_and_follows_it() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let address = Mutex::new(None);
        let (stop, changed) = (Event::new(true).unwrap(), Event::new(false).unwrap());
        let helper = Helper::new(Pretend::new(Play::On), PATIENCE);
        let (first, second) = (Ipv4Addr::new(127, 0, 0, 1), Ipv4Addr::new(127, 0, 0, 2));
        thread::scope(|scope| {
            let running = scope.spawn(|| follow(|| *address.lock().unwrap(), port, &stop, &changed, &helper));
            assert_eq!(get(first, port), None);
            *address.lock().unwrap() = Some(first);
            changed.set();
            until(|| get(first, port).is_some_and(|t| t.contains(r#""state":"awake""#)));
            *address.lock().unwrap() = Some(second);
            changed.set();
            until(|| get(second, port).is_some());
            assert_eq!(get(first, port), None);
            // The same address again, right after connections were served on it.
            changed.set();
            until(|| get(second, port).is_some());
            stop.set();
            assert!(running.join().unwrap());
        });
    }

    #[test]
    fn it_stops_while_there_is_no_address() {
        let stop = Event::new(true).unwrap();
        let helper = Helper::new(Pretend::new(Play::On), PATIENCE);
        let start = Instant::now();
        thread::scope(|scope| {
            let running = scope.spawn(|| run(|| None, 1, &stop, &helper));
            thread::sleep(Duration::from_millis(100));
            stop.set();
            assert!(running.join().unwrap());
        });
        assert!(start.elapsed() < Duration::from_secs(1));
    }
}
