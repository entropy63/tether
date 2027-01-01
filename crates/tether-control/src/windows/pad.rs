//! A virtual Xbox 360 controller through the driver ViGEmBus, which the person installs.
//! Tether only speaks to it: the numbers are those of `BusShared.h` and `Common.h` of its
//! public client.
//!
//! The handle to the driver is held only while a controller is plugged in. If Tether dies,
//! Windows closes the handle and the driver takes the controller out by itself.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tether_link::pad::PadState;
use tether_link::types::PadNo;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_PropertyW, CM_Locate_DevNodeW, CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
    CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_DriverVersion, DEVPKEY_Device_InstanceId, DEVPROPTYPE, DEVPROP_TYPE_STRING,
};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_BUSY, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_IO_PENDING, ERROR_NOT_READY,
    ERROR_NOT_SUPPORTED, ERROR_NO_MORE_ITEMS, ERROR_OPERATION_ABORTED, GENERIC_READ, GENERIC_WRITE, HANDLE,
    WAIT_OBJECT_0, WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Threading::{
    CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE,
};
use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED};

use crate::pad::{Pad, PadDriver, PadError};

const INTERFACE: GUID = GUID::from_u128(0x96e42b22_f5e9_42f8_b043_ed0f932f014f);
const SERVICE: &str = r"SYSTEM\CurrentControlSet\Services\ViGEmBus";

const PLUG_IN: u32 = 0x2a_a004;
const UNPLUG: u32 = 0x2a_a008;
const CHECK_VERSION: u32 = 0x2a_a00c;
const WAIT_READY: u32 = 0x2a_a010;
const REPORT: u32 = 0x2a_a808;
const NOTICE: u32 = 0x2a_e804;

/// What the driver and its client agree on, not the version of the driver.
const COMMON_VERSION: u32 = 1;
/// The first driver that can say when a controller is ready.
const OLDEST: (u32, u32) = (1, 17);

/// Numbers of controllers tried. Other programs have theirs in the same list.
const NUMBERS: u32 = 64;
/// The driver itself gives up after a second. The very first controller of a PC may take
/// longer, because Windows sets it up. In all about five seconds: the phone waits eight.
const READY_TRIES: u32 = 5;
const READY_LAST: Duration = Duration::from_millis(4500);
/// Before the driver is asked anything after a failed wait: it is still putting that wait
/// away, and would look at a thread that is gone.
const SETTLE: Duration = Duration::from_millis(50);
const CALL: Duration = Duration::from_secs(2);
/// A state that takes this long is refused; the next one is already on its way.
const REPORT_CALL: Duration = Duration::from_millis(100);
/// Letting go before unplugging.
const LAST_WORD: Duration = Duration::from_millis(5);

fn words<const N: usize, const B: usize>(values: [u32; N]) -> [u8; B] {
    let mut bytes = [0; B];
    for (place, value) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(values) {
        *place = value.to_le_bytes();
    }
    bytes
}

/// `VIGEM_PLUGIN_TARGET`: an Xbox 360 controller with a cable (kind 0). Without a maker and
/// a product the driver takes Microsoft's.
fn plug_in(number: u32) -> [u8; 16] {
    words([16, number, 0, 0])
}

/// `VIGEM_UNPLUG_TARGET` and `VIGEM_WAIT_DEVICE_READY`; with the version for a number also
/// `VIGEM_CHECK_VERSION`.
fn short(number: u32) -> [u8; 8] {
    words([8, number])
}

/// `XUSB_REQUEST_NOTIFICATION`. The answer has the large motor at 8 and the small at 9.
fn notice(number: u32) -> [u8; 12] {
    words([12, number])
}

/// `XUSB_SUBMIT_REPORT`.
fn report(number: u32, state: &PadState) -> [u8; 20] {
    let mut bytes = words([20, number]);
    bytes[8..10].copy_from_slice(&state.buttons.to_le_bytes());
    bytes[10] = state.lt;
    bytes[11] = state.rt;
    for (at, axis) in [state.lx, state.ly, state.rx, state.ry].into_iter().enumerate() {
        bytes[12 + 2 * at..14 + 2 * at].copy_from_slice(&axis.to_le_bytes());
    }
    bytes
}

fn too_old(version: &str) -> bool {
    let mut parts = version.split('.').map(|p| p.parse::<u32>());
    match (parts.next(), parts.next()) {
        (Some(Ok(major)), Some(Ok(minor))) => (major, minor) < OLDEST,
        // It says nothing we can read: plugging in will show it.
        _ => false,
    }
}

struct Handle(HANDLE);

// SAFETY: a file or event handle may be used and closed from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: made by `Bus::open` and closed only here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn event() -> windows::core::Result<Handle> {
    // SAFETY: a new event without a name; closed by `Handle`.
    unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map(Handle)
}

fn code(e: windows::core::Error) -> WIN32_ERROR {
    WIN32_ERROR::from_error(&e).unwrap_or(WIN32_ERROR(u32::MAX))
}

/// What is said to the driver, so that the order of it can be tested without one.
trait Talk: Send + Sync + 'static {
    /// One request, for at most `limit`. Only the thread that owns the controller calls it.
    fn call(&self, what: u32, bytes: &mut [u8], limit: Duration) -> Result<(), WIN32_ERROR>;
    /// Wait until the motors change. `false`: [`Talk::stop`] was called. Only the rumble
    /// thread calls it.
    fn notice(&self, bytes: &mut [u8]) -> Result<bool, WIN32_ERROR>;
    /// `true` when [`Talk::stop`] was called meanwhile.
    fn rest(&self, time: Duration) -> bool;
    fn stop(&self);
    /// The clock that plugging in goes by.
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn pause(&self, time: Duration) {
        std::thread::sleep(time);
    }
}

/// The one handle to the driver, for requests that end later.
struct Bus {
    file: Handle,
    called: Handle,
    noticed: Handle,
    stop: Handle,
}

impl Bus {
    /// `path` ends with a zero.
    fn open(path: &[u16]) -> windows::core::Result<Self> {
        debug_assert_eq!(path.last(), Some(&0));
        // SAFETY: the path ends with a zero and outlives the call.
        let file = Handle(unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )?
        });
        Ok(Self { file, called: event()?, noticed: event()?, stop: event()? })
    }

    /// Start a request and let `wait` decide whether its end is waited for. It is over in
    /// any case when this returns, so nothing writes to `bytes` afterwards.
    fn run(
        &self,
        done: &Handle,
        what: u32,
        bytes: &mut [u8],
        wait: impl FnOnce() -> bool,
    ) -> Result<bool, WIN32_ERROR> {
        let size = bytes.len() as u32;
        let at: *mut c_void = bytes.as_mut_ptr().cast();
        // Only this one is answered with more than yes or no.
        let (out, room) = if what == NOTICE { (Some(at), size) } else { (None, 0) };
        let mut state = OVERLAPPED { hEvent: done.0, ..Default::default() };
        // SAFETY: `bytes` and `state` live until the request is over: it either ended here,
        // or `GetOverlappedResult` below waits for its end.
        let started = unsafe {
            DeviceIoControl(self.file.0, what, Some(at.cast_const()), size, out, room, None, Some(&mut state))
        };
        match started.map_err(code) {
            Ok(()) => return Ok(true),
            Err(ERROR_IO_PENDING) => {}
            Err(e) => return Err(e),
        }
        let waited = wait();
        let mut moved = 0;
        // SAFETY: the same file and the same request.
        unsafe {
            if !waited {
                let _ = CancelIoEx(self.file.0, Some(&state));
            }
            match GetOverlappedResult(self.file.0, &state, &mut moved, true).map_err(code) {
                Ok(()) => Ok(true),
                Err(ERROR_OPERATION_ABORTED) if !waited => Ok(false),
                Err(e) => Err(e),
            }
        }
    }
}

impl Talk for Bus {
    fn call(&self, what: u32, bytes: &mut [u8], limit: Duration) -> Result<(), WIN32_ERROR> {
        // SAFETY: the event lives as long as `self`.
        let wait = || unsafe { WaitForSingleObject(self.called.0, limit.as_millis() as u32) } == WAIT_OBJECT_0;
        match self.run(&self.called, what, bytes, wait)? {
            true => Ok(()),
            false => Err(ERROR_OPERATION_ABORTED),
        }
    }

    fn notice(&self, bytes: &mut [u8]) -> Result<bool, WIN32_ERROR> {
        // The end comes first in the list, so that it wins when both are there.
        // SAFETY: both events live as long as `self`.
        let wait = || {
            let ends = unsafe { WaitForMultipleObjects(&[self.stop.0, self.noticed.0], false, INFINITE) };
            ends.0 == WAIT_OBJECT_0.0 + 1
        };
        self.run(&self.noticed, NOTICE, bytes, wait)
    }

    fn rest(&self, time: Duration) -> bool {
        // SAFETY: the event lives as long as `self`.
        unsafe { WaitForSingleObject(self.stop.0, time.as_millis() as u32) == WAIT_OBJECT_0 }
    }

    fn stop(&self) {
        // SAFETY: as above.
        let _ = unsafe { SetEvent(self.stop.0) };
    }
}

/// Keep `motors` as the game wants them, large one on top, until it is told to stop.
fn follow(bus: &impl Talk, number: u32, motors: &AtomicU16) {
    let mut failed = 0;
    // Refused again and again the controller is gone, which the next state will show.
    while failed < 20 {
        let mut bytes = notice(number);
        match bus.notice(&mut bytes) {
            Ok(true) => {
                failed = 0;
                motors.store(u16::from_be_bytes([bytes[8], bytes[9]]), Ordering::Relaxed);
            }
            Ok(false) => return,
            Err(_) => failed += 1,
        }
        // Without a stop in between a driver that fails at once would keep a core busy.
        if bus.rest(if failed > 0 { Duration::from_millis(50) } else { Duration::ZERO }) {
            return;
        }
    }
    motors.store(0, Ordering::Relaxed);
    log::warn!("control: the driver no longer says how the gamepad shakes");
}

/// A controller games can see.
struct Plugged<T: Talk> {
    bus: Arc<T>,
    number: u32,
    motors: Arc<AtomicU16>,
    rumble: Option<JoinHandle<()>>,
}

impl<T: Talk> Plugged<T> {
    fn new(bus: T) -> Result<Self, PadNo> {
        let failed = |what: &str, e: WIN32_ERROR| {
            log::warn!("control: {what} failed, windows code {}", e.0);
            PadNo::Failed
        };
        let mut number = 1;
        while let Err(e) = bus.call(PLUG_IN, &mut plug_in(number), CALL) {
            // The number is taken, by us or by another program.
            if e != ERROR_INVALID_PARAMETER || number == NUMBERS {
                return Err(failed("plugging the gamepad in", e));
            }
            number += 1;
        }
        let start = bus.now();
        let mut tries = 1;
        while let Err(e) = bus.call(WAIT_READY, &mut short(number), CALL) {
            bus.pause(SETTLE);
            if tries == READY_TRIES || bus.now() - start > READY_LAST {
                let _ = bus.call(UNPLUG, &mut short(number), CALL);
                return Err(failed("waiting for the gamepad", e));
            }
            tries += 1;
        }
        // From here on dropping it unplugs it.
        let mut pad = Self { bus: Arc::new(bus), number, motors: Arc::default(), rumble: None };
        let (bus, motors) = (pad.bus.clone(), pad.motors.clone());
        pad.rumble = std::thread::Builder::new()
            .name("control-rumble".into())
            .spawn(move || follow(&*bus, number, &motors))
            // It then only does not shake.
            .inspect_err(|_| log::warn!("control: no thread for the gamepad's motors"))
            .ok();
        Ok(pad)
    }
}

impl<T: Talk> Pad for Plugged<T> {
    fn set(&mut self, state: &PadState) -> Result<(), PadError> {
        self.bus.call(REPORT, &mut report(self.number, state), REPORT_CALL).map_err(|e| match e {
            // The first is the driver's word for "the PC has not fetched the last one yet".
            ERROR_NO_MORE_ITEMS | ERROR_NOT_READY | ERROR_BUSY | ERROR_OPERATION_ABORTED => PadError::NotTaken,
            _ => {
                log::warn!("control: the gamepad failed, windows code {}", e.0);
                PadError::Gone
            }
        })
    }

    fn rumble(&self) -> (u8, u8) {
        let [large, small] = self.motors.load(Ordering::Relaxed).to_be_bytes();
        (large, small)
    }

    fn hush(&self) {
        self.motors.store(0, Ordering::Relaxed);
    }
}

impl<T: Talk> Drop for Plugged<T> {
    fn drop(&mut self) {
        let start = Instant::now();
        while self.set(&PadState::default()) == Err(PadError::NotTaken) && start.elapsed() < LAST_WORD {
            std::thread::sleep(Duration::from_micros(500));
        }
        self.bus.stop();
        if let Some(rumble) = self.rumble.take() {
            let _ = rumble.join();
        }
        if let Err(e) = self.bus.call(UNPLUG, &mut short(self.number), CALL) {
            // Closing the handle takes it out as well.
            log::warn!("control: unplugging the gamepad failed, windows code {}", e.0);
        }
    }
}

/// Every place where the driver answers now, each ending with a zero.
fn places() -> Vec<Vec<u16>> {
    let mut size = 0;
    // SAFETY: `size` outlives the call.
    let asked = unsafe {
        CM_Get_Device_Interface_List_SizeW(&mut size, &INTERFACE, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT)
    };
    if asked != CR_SUCCESS || size <= 1 {
        return Vec::new();
    }
    let mut list = vec![0; size as usize];
    // SAFETY: the list is as long as it says.
    let asked = unsafe {
        CM_Get_Device_Interface_ListW(&INTERFACE, PCWSTR::null(), &mut list, CM_GET_DEVICE_INTERFACE_LIST_PRESENT)
    };
    if asked != CR_SUCCESS {
        return Vec::new();
    }
    list.split_inclusive(|c| *c == 0).filter(|path| path.len() > 1).map(<[u16]>::to_vec).collect()
}

/// The text that `ask` writes: it is given the room, its size in bytes and the kind.
fn text(ask: impl FnOnce(*mut u8, &mut u32, &mut DEVPROPTYPE) -> bool) -> Option<Vec<u16>> {
    let mut room = [0_u16; 260];
    let mut size = size_of_val(&room) as u32;
    let mut kind = DEVPROPTYPE::default();
    if !ask(room.as_mut_ptr().cast(), &mut size, &mut kind) || kind != DEVPROP_TYPE_STRING {
        return None;
    }
    let end = room.iter().position(|c| *c == 0)?;
    Some(room[..=end].to_vec())
}

/// The version of the driver behind `place`, such as `1.21.442.0`.
fn version(place: &[u16]) -> Option<String> {
    // SAFETY, all three: every text ends with a zero, and `text` gives the size of its room.
    let device = text(|room, size, kind| unsafe {
        CM_Get_Device_Interface_PropertyW(PCWSTR(place.as_ptr()), &DEVPKEY_Device_InstanceId, kind, Some(room), size, 0)
            == CR_SUCCESS
    })?;
    let mut node = 0;
    if unsafe { CM_Locate_DevNodeW(&mut node, PCWSTR(device.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
        return None;
    }
    let version = text(|room, size, kind| unsafe {
        CM_Get_DevNode_PropertyW(node, &DEVPKEY_Device_DriverVersion, kind, Some(room), size, 0) == CR_SUCCESS
    })?;
    Some(String::from_utf16_lossy(&version[..version.len() - 1]))
}

/// What it means that the driver did not take the version call. One that does not know our
/// version, or not the call, is old; one that hangs or refuses for another reason is not.
fn unversioned(e: WIN32_ERROR) -> PadDriver {
    match e {
        ERROR_NOT_SUPPORTED | ERROR_INVALID_FUNCTION | ERROR_INVALID_PARAMETER => PadDriver::Old,
        _ => PadDriver::Off,
    }
}

/// The driver, or why there is none. Changes nothing.
fn find() -> Result<Bus, PadDriver> {
    let installed = || windows_registry::LOCAL_MACHINE.open(SERVICE).is_ok();
    let mut why = None;
    for place in places() {
        if version(&place).is_some_and(|v| too_old(&v)) {
            why = Some(PadDriver::Old);
            continue;
        }
        let bus = match Bus::open(&place) {
            Ok(bus) => bus,
            Err(e) => {
                log::warn!("control: opening the gamepad driver failed, windows code {:#x}", e.code().0);
                why = why.or(Some(PadDriver::Off));
                continue;
            }
        };
        let Err(e) = bus.call(CHECK_VERSION, &mut short(COMMON_VERSION), CALL) else { return Ok(bus) };
        log::warn!("control: the gamepad driver did not take our version, windows code {}", e.0);
        why = match unversioned(e) {
            PadDriver::Old => Some(PadDriver::Old),
            other => why.or(Some(other)),
        };
    }
    Err(why.unwrap_or_else(|| if installed() { PadDriver::Off } else { PadDriver::Missing }))
}

pub fn driver() -> PadDriver {
    match find() {
        Ok(_) => PadDriver::Ready,
        Err(why) => why,
    }
}

pub fn plug() -> Result<Box<dyn Pad>, PadNo> {
    let bus = find().map_err(|why| match why {
        PadDriver::Missing => PadNo::NoDriver,
        PadDriver::Off => PadNo::DriverOff,
        PadDriver::Old => PadNo::DriverOld,
        PadDriver::Ready => PadNo::Failed,
    })?;
    Ok(Box::new(Plugged::new(bus)?))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::sync::{Mutex, MutexGuard};

    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_DEVICE_NOT_CONNECTED, ERROR_GEN_FAILURE};
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};

    use super::*;

    const A: PadState = PadState { buttons: 0x1000, lt: 0, rt: 0, lx: 0, ly: 0, rx: 0, ry: 0 };

    #[test]
    fn every_request_is_as_the_drivers_headers_say() {
        // CTL_CODE(FILE_DEVICE_BUS_EXTENDER, base + n, METHOD_BUFFERED, access).
        let ctl = |n: u32, access: u32| 0x2a << 16 | access << 14 | (0x801 + n) << 2;
        assert_eq!([PLUG_IN, UNPLUG, CHECK_VERSION, WAIT_READY], [0, 1, 2, 3].map(|n| ctl(n, 2)));
        assert_eq!((REPORT, NOTICE), (ctl(0x201, 2), ctl(0x200, 3)));

        assert_eq!(plug_in(3), [16, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(short(0x0102_0304), [8, 0, 0, 0, 4, 3, 2, 1]);
        assert_eq!(notice(2), [12, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]);
        let state = PadState { buttons: 0x1234, lt: 5, rt: 6, lx: 0x0708, ly: -2, rx: i16::MIN, ry: i16::MAX };
        let bytes = [20, 0, 0, 0, 1, 0, 0, 0, 0x34, 0x12, 5, 6, 8, 7, 0xfe, 0xff, 0, 0x80, 0xff, 0x7f];
        assert_eq!(report(1, &state), bytes);
    }

    #[test]
    fn only_a_driver_before_1_17_is_too_old() {
        for old in ["1.16.112.0", "1.0.0.0", "0.99.1.1"] {
            assert!(too_old(old), "{old}");
        }
        // Release 1.22 says 1.21.442.
        for good in ["1.17.333.0", "1.21.442.0", "2.0.0.0", "", "x.y", "1"] {
            assert!(!too_old(good), "{good}");
        }
    }

    #[test]
    fn only_a_driver_that_does_not_know_us_is_called_old() {
        for old in [ERROR_NOT_SUPPORTED, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER] {
            assert_eq!(unversioned(old), PadDriver::Old, "{old:?}");
        }
        // Out of time, refused, gone.
        for off in [ERROR_OPERATION_ABORTED, ERROR_ACCESS_DENIED, ERROR_DEVICE_NOT_CONNECTED, ERROR_GEN_FAILURE] {
            assert_eq!(unversioned(off), PadDriver::Off, "{off:?}");
        }
    }

    /// A driver that writes down what it is told.
    struct Fake {
        log: Arc<Mutex<Vec<String>>>,
        taken: u32,
        never_ready: bool,
        /// How long each wait for it takes, by a clock that only this moves.
        waits: Duration,
        passed: Arc<Mutex<Duration>>,
        began: Instant,
        refuses: Arc<Mutex<Option<WIN32_ERROR>>>,
        motors: Mutex<Receiver<Option<[u8; 2]>>>,
        tell: Sender<Option<[u8; 2]>>,
        stopped: std::sync::atomic::AtomicBool,
    }

    impl Fake {
        fn new() -> Self {
            let (tell, motors) = channel();
            Self {
                log: Arc::default(),
                taken: 0,
                never_ready: false,
                waits: Duration::ZERO,
                passed: Arc::default(),
                began: Instant::now(),
                refuses: Arc::default(),
                motors: Mutex::new(motors),
                tell,
                stopped: Default::default(),
            }
        }
        fn with(change: impl FnOnce(&mut Self)) -> Self {
            let mut fake = Self::new();
            change(&mut fake);
            fake
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.log.lock().unwrap().push("closed".into());
        }
    }

    impl Talk for Fake {
        fn call(&self, what: u32, bytes: &mut [u8], _: Duration) -> Result<(), WIN32_ERROR> {
            let number = bytes[4];
            if what == WAIT_READY {
                self.pause(self.waits);
            }
            let (word, answer) = match what {
                PLUG_IN if u32::from(number) <= self.taken => ("taken", Err(ERROR_INVALID_PARAMETER)),
                PLUG_IN => ("in", Ok(())),
                WAIT_READY if self.never_ready => ("not ready", Err(ERROR_GEN_FAILURE)),
                WAIT_READY => ("ready", Ok(())),
                UNPLUG => ("out", Ok(())),
                REPORT => match *self.refuses.lock().unwrap() {
                    Some(e) => ("refused", Err(e)),
                    None if bytes[8..] == [0; 12] => ("none", Ok(())),
                    None => ("pressed", Ok(())),
                },
                _ => ("?", Ok(())),
            };
            self.log.lock().unwrap().push(format!("{word} {number}"));
            answer
        }
        fn notice(&self, bytes: &mut [u8]) -> Result<bool, WIN32_ERROR> {
            match self.motors.lock().unwrap().recv().unwrap() {
                Some(motors) => {
                    bytes[8..10].copy_from_slice(&motors);
                    Ok(true)
                }
                None if self.stopped.load(Ordering::SeqCst) => Ok(false),
                None => Err(ERROR_GEN_FAILURE),
            }
        }
        fn rest(&self, _: Duration) -> bool {
            self.stopped.load(Ordering::SeqCst)
        }
        fn stop(&self) {
            self.stopped.store(true, Ordering::SeqCst);
            self.tell.send(None).unwrap();
        }
        fn now(&self) -> Instant {
            self.began + *self.passed.lock().unwrap()
        }
        fn pause(&self, time: Duration) {
            *self.passed.lock().unwrap() += time;
        }
    }

    fn until(what: impl Fn() -> bool) {
        let start = Instant::now();
        while !what() {
            assert!(start.elapsed() < Duration::from_secs(5), "it did not happen");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn the_first_free_number_is_taken_and_dropping_lets_go_first() {
        let fake = Fake::with(|f| f.taken = 2);
        let log = fake.log.clone();
        let mut pad = Plugged::new(fake).unwrap();
        pad.set(&A).unwrap();
        drop(pad);
        let log = log.lock().unwrap();
        assert_eq!(*log, ["taken 1", "taken 2", "in 3", "ready 3", "pressed 3", "none 3", "out 3", "closed"]);
    }

    #[test]
    fn what_fails_on_the_way_leaves_nothing_behind() {
        let fake = Fake::with(|f| f.never_ready = true);
        let log = fake.log.clone();
        assert_eq!(Plugged::new(fake).err(), Some(PadNo::Failed));
        let not = "not ready 1";
        assert_eq!(*log.lock().unwrap(), ["in 1", not, not, not, not, not, "out 1", "closed"]);

        let fake = Fake::with(|f| f.taken = u32::MAX);
        let log = fake.log.clone();
        assert_eq!(Plugged::new(fake).err(), Some(PadNo::Failed));
        let log = log.lock().unwrap();
        assert_eq!((log.len(), log.last().unwrap().as_str()), (65, "closed"));
    }

    /// The real driver answers after a second. The phone waits eight for everything.
    #[test]
    fn a_slow_first_controller_gets_about_five_seconds() {
        // How long each try takes, how many that leaves, and all of it together.
        for (waits, tries, whole) in [(1000, 5, 5250), (1500, 3, 4650), (4600, 1, 4650)] {
            let fake = Fake::with(|f| (f.never_ready, f.waits) = (true, Duration::from_millis(waits)));
            let (log, passed) = (fake.log.clone(), fake.passed.clone());
            assert_eq!(Plugged::new(fake).err(), Some(PadNo::Failed));
            assert_eq!(log.lock().unwrap().iter().filter(|l| l.starts_with("not ready")).count(), tries);
            assert_eq!(*passed.lock().unwrap(), Duration::from_millis(whole));
        }
    }

    #[test]
    fn a_refusal_for_now_is_not_the_end() {
        let fake = Fake::new();
        let (log, refuses) = (fake.log.clone(), fake.refuses.clone());
        let mut pad = Plugged::new(fake).unwrap();
        *refuses.lock().unwrap() = Some(ERROR_NO_MORE_ITEMS);
        assert_eq!(pad.set(&A), Err(PadError::NotTaken));
        *refuses.lock().unwrap() = Some(ERROR_DEVICE_NOT_CONNECTED);
        assert_eq!(pad.set(&A), Err(PadError::Gone));
        // Letting go is tried for a moment, and then it goes out all the same.
        *refuses.lock().unwrap() = Some(ERROR_NO_MORE_ITEMS);
        let start = Instant::now();
        drop(pad);
        assert!(start.elapsed() < Duration::from_millis(200));
        let log = log.lock().unwrap();
        assert_eq!(log[log.len() - 2..], ["out 1", "closed"]);
        assert!(log.len() > 6, "{log:?}");
    }

    #[test]
    fn the_motors_are_followed() {
        let fake = Fake::new();
        let tell = fake.tell.clone();
        let pad = Plugged::new(fake).unwrap();
        assert_eq!(pad.rumble(), (0, 0));
        tell.send(Some([200, 30])).unwrap();
        until(|| pad.rumble() == (200, 30));
        // A failure in between changes nothing.
        tell.send(None).unwrap();
        tell.send(Some([0, 255])).unwrap();
        until(|| pad.rumble() == (0, 255));
        // Hushed, until the game asks again, be it for the same.
        pad.hush();
        assert_eq!(pad.rumble(), (0, 0));
        tell.send(Some([0, 255])).unwrap();
        until(|| pad.rumble() == (0, 255));
        // A driver that only fails: the motors stop, and so does the thread.
        for _ in 0..20 {
            tell.send(None).unwrap();
        }
        until(|| pad.rumble() == (0, 0));
        until(|| pad.rumble.as_ref().unwrap().is_finished());
    }

    /// The tests below count the handles of the whole program, one after the other.
    fn alone() -> MutexGuard<'static, ()> {
        static ALONE: Mutex<()> = Mutex::new(());
        ALONE.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn handles() -> u32 {
        let mut count = 0;
        // SAFETY: `count` outlives the call.
        unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) }.unwrap();
        count
    }

    /// Other tests open and close a few at the same time, so many rounds are compared.
    fn keeps_no_handles(what: impl Fn()) {
        let _alone = alone();
        what();
        let before = handles();
        (0..200).for_each(|_| what());
        assert!(handles() < before + 100, "{before} grew to {}", handles());
    }

    #[test]
    fn a_file_that_is_no_driver_is_refused_and_closed() {
        let nul: Vec<u16> = "\\\\.\\NUL\0".encode_utf16().collect();
        let none: Vec<u16> = "\\\\.\\TetherNoSuchDevice\0".encode_utf16().collect();
        keeps_no_handles(|| {
            assert!(Bus::open(&none).is_err());
            assert_eq!(Plugged::new(Bus::open(&nul).unwrap()).err(), Some(PadNo::Failed));
        });
    }

    /// A file that asks to hear when somebody else opens it is as patient as a driver whose
    /// game never shakes.
    #[test]
    fn a_request_without_an_answer_ends_in_time_and_when_stopped() {
        /// FSCTL_REQUEST_OPLOCK_LEVEL_1.
        const LISTEN: u32 = 0x9_0000;
        let file = tempfile::NamedTempFile::new().unwrap().into_temp_path();
        let path: Vec<u16> = file.to_str().unwrap().encode_utf16().chain([0]).collect();
        let bus = Bus::open(&path).unwrap();
        let start = Instant::now();
        assert_eq!(bus.call(LISTEN, &mut short(1), Duration::from_millis(100)), Err(ERROR_OPERATION_ABORTED));
        assert!((Duration::from_millis(80)..Duration::from_secs(1)).contains(&start.elapsed()));
        std::thread::scope(|s| {
            let waiting = s.spawn(|| {
                let wait = || {
                    // SAFETY: the events outlive the scope.
                    let ends = unsafe { WaitForMultipleObjects(&[bus.stop.0, bus.noticed.0], false, INFINITE) };
                    ends.0 == WAIT_OBJECT_0.0 + 1
                };
                bus.run(&bus.noticed, LISTEN, &mut short(1), wait)
            });
            std::thread::sleep(Duration::from_millis(50));
            assert!(!waiting.is_finished());
            bus.stop();
            assert_eq!(waiting.join().unwrap(), Ok(false));
        });
        assert!(bus.rest(Duration::ZERO));
    }

    /// Only asks. It plugs nothing in, whatever this PC has.
    #[test]
    fn asking_for_the_driver_keeps_nothing_open() {
        let first = driver();
        println!("{first:?} {:?}", places().iter().map(|p| version(p)).collect::<Vec<_>>());
        keeps_no_handles(|| assert_eq!(driver(), first));
    }

    /// The real thing: games on this PC see a controller for a moment. Only by hand, and
    /// only when the owner of the PC has said so.
    #[test]
    #[ignore = "plugs a controller into this PC; the owner says when"]
    fn a_real_controller_comes_and_goes() {
        let mut pad = plug().unwrap();
        pad.set(&A).unwrap();
        pad.set(&PadState::default()).unwrap();
        assert_eq!(pad.rumble(), (0, 0));
        drop(pad);
        assert_eq!(driver(), PadDriver::Ready);
    }
}
