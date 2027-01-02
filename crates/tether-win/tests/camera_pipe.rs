//! Tether's end of the camera's pipe, with this process as the caller. No camera is
//! made, nothing is registered, and no administrator is needed.
#![cfg(windows)]

use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use tether_frames::{Ask, Size, FPS, HELLO, PIPE_PREFIX};
use tether_win::camera::{
    my_sid, Address, Listener, Used, Who, ATTR_MOST, ATTR_OWNER, ATTR_PIPE, ATTR_RATE, CLSID, FRAME_SERVER,
};
use windows::core::{w, HSTRING, PWSTR};
use windows::Win32::Foundation::{
    GetLastError, LocalFree, ERROR_ACCESS_DENIED, ERROR_BROKEN_PIPE, ERROR_PIPE_NOT_CONNECTED, FILETIME, HANDLE, HLOCAL,
};
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, GetSecurityInfo, SE_KERNEL_OBJECT};
use windows::Win32::Security::{
    LookupAccountNameW, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SID_NAME_USE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
    SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Pipes::{CreateNamedPipeW, PIPE_TYPE_BYTE};
use windows::Win32::System::Threading::GetThreadTimes;

/// The rights the camera part asks for.
const RIGHTS: u32 = 0x0012_0083;
const LONG: Duration = Duration::from_secs(10);

fn name(address: &Address) -> HSTRING {
    HSTRING::from(format!("{PIPE_PREFIX}{}", address.suffix))
}

/// As the camera part opens it, but for a waiting client: simpler to read from.
fn client(address: &Address) -> File {
    let until = Instant::now() + LONG;
    loop {
        let how = SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
        match unsafe { CreateFileW(&name(address), RIGHTS, FILE_SHARE_NONE, None, OPEN_EXISTING, how, None) } {
            Ok(handle) => return unsafe { File::from_raw_handle(handle.0) },
            // Between two callers there is a moment without a free instance.
            Err(e) => assert!(Instant::now() < until, "{e}"),
        }
        thread::sleep(Duration::from_millis(1));
    }
}

fn listen(who: Who) -> (Listener, Address, Receiver<Used>) {
    let (tell, told) = channel();
    let (listener, address) = Listener::start(who, Box::new(move |used| drop(tell.send(used)))).unwrap();
    (listener, address, told)
}

fn hello() -> [u8; HELLO] {
    Ask { size: Size::P1080, fps: FPS }.to_bytes()
}

/// How long until the other end is closed.
fn closed_after(client: &mut File) -> Duration {
    let begin = Instant::now();
    let error = client.read(&mut [0]);
    match error {
        Ok(length) => assert_eq!(length, 0),
        // The second: Tether let go of the caller and keeps its end for the next one.
        Err(e) => {
            let code = e.raw_os_error().unwrap() as u32;
            assert!([ERROR_BROKEN_PIPE.0, ERROR_PIPE_NOT_CONNECTED.0].contains(&code), "{e}");
        }
    }
    begin.elapsed()
}

fn text(sid: PSID) -> String {
    unsafe {
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut text).unwrap();
        let copy = text.to_string().unwrap();
        LocalFree(Some(HLOCAL(text.0.cast())));
        copy
    }
}

#[test]
fn the_services_sid_is_the_one_windows_gives() {
    let (mut sid, mut domain) = ([0u64; 16], [0u16; 256]);
    let (mut sid_length, mut domain_length) = (size_of_val(&sid) as u32, domain.len() as u32);
    let sid = PSID(sid.as_mut_ptr().cast());
    unsafe {
        LookupAccountNameW(
            None,
            w!("NT SERVICE\\FrameServer"),
            Some(sid),
            &mut sid_length,
            Some(PWSTR(domain.as_mut_ptr())),
            &mut domain_length,
            &mut SID_NAME_USE::default(),
        )
        .unwrap();
    }
    assert_eq!(text(sid), FRAME_SERVER);
}

#[test]
fn the_guids_are_the_dlls() {
    use tether_camera as dll;
    assert_eq!((CLSID, ATTR_PIPE, ATTR_OWNER), (dll::CLSID_TETHER_CAMERA, dll::ATTR_PIPE, dll::ATTR_OWNER));
    assert_eq!((ATTR_MOST, ATTR_RATE), (dll::ATTR_MOST, dll::ATTR_RATE));
}

#[test]
fn a_good_hello_arrives() {
    let (_listener, address, told) = listen(Who::Me);
    assert!(tether_frames::is_pipe_suffix(&address.suffix));
    assert_eq!(address.owner, my_sid().unwrap());
    let mut client = client(&address);
    client.write_all(&hello()).unwrap();
    let used = told.recv_timeout(LONG).unwrap();
    assert_eq!(used.ask, Ask { size: Size::P1080, fps: FPS });

    let picture: Vec<u8> = (0..3_000_000u32).map(|i| i as u8).collect();
    let writer = {
        let picture = picture.clone();
        thread::spawn(move || File::from(used.pipe).write_all(&picture).unwrap())
    };
    let mut got = vec![0; picture.len()];
    client.read_exact(&mut got).unwrap();
    assert!(got == picture);
    writer.join().unwrap();
    closed_after(&mut client);
    assert!(told.try_recv().is_err(), "told twice");
}

#[test]
fn odd_hellos_are_closed() {
    let (_listener, address, told) = listen(Who::Me);
    let mut odd = client(&address);
    odd.write_all(b"GET / HTTP/1").unwrap();
    assert!(closed_after(&mut odd) < Duration::from_millis(900));
    let mut short = client(&address);
    short.write_all(&hello()[..5]).unwrap();
    let after = closed_after(&mut short);
    assert!((Duration::from_millis(900)..Duration::from_secs(3)).contains(&after), "{after:?}");
    assert!(told.try_recv().is_err());
}

#[test]
fn another_program_gets_nothing() {
    let (_listener, address, told) = listen(Who::CameraService);
    // Opening works, since this account owns the pipe.
    let mut client = client(&address);
    client.write_all(&hello()).unwrap();
    // First this: a pipe that was handed out would stay open.
    assert!(told.recv_timeout(Duration::from_millis(300)).is_err());
    closed_after(&mut client);
}

#[test]
fn the_owner_reads_as_me() {
    let (_listener, address, _told) = listen(Who::Me);
    let client = client(&address);
    unsafe {
        let (mut owner, mut all) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
        GetSecurityInfo(
            HANDLE(client.as_raw_handle()),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            Some(&mut all),
        )
        .ok()
        .unwrap();
        assert_eq!(text(owner), my_sid().unwrap());
        LocalFree(Some(HLOCAL(all.0)));
    }
}

#[test]
fn the_name_cannot_be_taken_first() {
    let (_listener, address, _told) = listen(Who::Me);
    unsafe {
        let how = PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE;
        let second = CreateNamedPipeW(&name(&address), how, PIPE_TYPE_BYTE, 4, 64, 64, 0, None);
        assert_eq!(GetLastError(), ERROR_ACCESS_DENIED);
        assert!(second.is_invalid());
    }
}

#[test]
fn the_next_app_can_connect_while_one_is_on() {
    let (_listener, address, told) = listen(Who::Me);
    let mut on = Vec::new();
    for _ in 0..3 {
        let mut client = client(&address);
        client.write_all(&hello()).unwrap();
        on.push((client, told.recv_timeout(LONG).unwrap()));
    }
    for (client, used) in &mut on {
        File::from(used.pipe.try_clone().unwrap()).write_all(b"x").unwrap();
        client.read_exact(&mut [0]).unwrap();
    }
}

/// Four at once is the end; the listener goes on, and one that leaves makes room.
#[test]
fn too_many_do_no_harm() {
    let (_listener, address, told) = listen(Who::Me);
    let mut on = Vec::new();
    for _ in 0..3 {
        let mut client = client(&address);
        client.write_all(&hello()).unwrap();
        on.push((client, told.recv_timeout(LONG).unwrap()));
    }
    let mut fourth = client(&address);
    closed_after(&mut fourth);
    on.clear();
    let mut next = client(&address);
    next.write_all(&hello()).unwrap();
    told.recv_timeout(LONG).unwrap();
}

#[test]
fn ending_does_not_hang() {
    let (listener, address, _told) = listen(Who::Me);
    let mut client = client(&address);
    client.write_all(&hello()[..6]).unwrap();
    thread::sleep(Duration::from_millis(50));
    let begin = Instant::now();
    drop(listener);
    assert!(begin.elapsed() < Duration::from_millis(200), "{:?}", begin.elapsed());
    closed_after(&mut client);
}

#[test]
fn waiting_costs_nothing() {
    let (listener, _address, _told) = listen(Who::CameraService);
    let spent = || unsafe {
        let mut times = [FILETIME::default(); 4];
        let [made, ended, kernel, user] = &mut times;
        GetThreadTimes(HANDLE(listener.thread().as_raw_handle()), made, ended, kernel, user).unwrap();
        [kernel, user].map(|t| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime))
    };
    thread::sleep(Duration::from_millis(100));
    let before = spent();
    thread::sleep(Duration::from_secs(2));
    assert_eq!(spent(), before);
    assert_eq!(listener.turns(), 0);
}

/// A program that connects again and again must not keep the processor busy.
#[test]
fn a_program_that_keeps_trying_is_slowed_down() {
    let served = Arc::new(AtomicU32::new(0));
    let count = served.clone();
    let used = Box::new(move |_| {
        count.fetch_add(1, Ordering::Relaxed);
    });
    let (listener, address) = Listener::start(Who::CameraService, used).unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        let mut client = client(&address);
        let _ = client.write_all(&hello());
        closed_after(&mut client);
    }
    assert!(listener.turns() <= 10, "{}", listener.turns());
    assert_eq!(served.load(Ordering::Relaxed), 0);
}
