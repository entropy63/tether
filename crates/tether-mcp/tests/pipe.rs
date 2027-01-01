//! The real pipe of Windows, under names of these tests only.
#![cfg(windows)]

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::json;
use tether_actions::Call;
use tether_mcp::desk::{Desk, Done, No, Switches, Works};
use tether_mcp::mcp::Lost;
use tether_mcp::pipe::{ask, wait_for_news, Place, Server, MAX_CONNECTIONS};
use tether_mcp::wire::{Answer, Ask, MAX_ASK};

const ON: Switches = Switches { on: true, power: true, clipboard: false };

struct Pretend;

impl Works for Pretend {
    fn carry(&self, call: Call) -> Result<Done, No> {
        // Pressing "next" takes a while here.
        if matches!(call, Call::Media(_)) {
            std::thread::sleep(Duration::from_millis(300));
        }
        Ok(Done { value: json!({ "did": call.id(), "long": "x".repeat(100_000) }), line: None })
    }
}

fn names() -> (String, Place) {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let name = format!("{}x{}", std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst));
    let exe = std::env::current_exe().unwrap();
    let place = Place::test(&name, exe.to_str().unwrap());
    (format!(r"\\.\pipe\tether-mcp-test-{name}"), place)
}

fn start(place: &Place) -> (Desk, Server) {
    let desk = Desk::new(Pretend, || {});
    desk.set_switches(ON);
    let server = Server::start(place.clone(), desk.clone()).unwrap();
    (desk, server)
}

fn call(name: &str, values: serde_json::Value) -> Ask {
    Ask::Call { name: name.into(), values: values.as_object().unwrap().clone() }
}

/// A connection that lets Tether see who it is, as the go-between does, or as `level` says.
fn raw(path: &str, level: u32) -> std::io::Result<std::fs::File> {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        match OpenOptions::new().read(true).write(true).security_qos_flags(level).open(path) {
            // All places are taken for the moment.
            Err(e) if e.raw_os_error() == Some(231) && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(10))
            }
            other => return other,
        }
    }
}

const ANONYMOUS: u32 = 0;
const IDENTIFICATION: u32 = 1 << 16;

fn answer_to(file: &mut std::fs::File) -> String {
    let mut text = String::new();
    // Ends with an error once the other end lets go: what came before counts.
    let mut part = [0u8; 4096];
    while let Ok(n @ 1..) = file.read(&mut part) {
        text.push_str(std::str::from_utf8(&part[..n]).unwrap());
        if text.ends_with('\n') {
            break;
        }
    }
    text
}

#[test]
fn a_question_and_its_answer() {
    let (_, place) = names();
    let (_desk, _server) = start(&place);
    let (answer, _) = ask(&place, &call("pc_status", json!({}))).unwrap();
    let Answer::Done { value } = answer else { panic!() };
    assert_eq!(value["did"], "pc_status");
    assert_eq!(value["long"].as_str().unwrap().len(), 100_000, "in many pieces");
    let (answer, _) = ask(&place, &Ask::Tools).unwrap();
    assert!(matches!(answer, Answer::Tools { tools, news: Some(_) } if tools.len() == 19));
}

#[test]
fn off_means_that_there_is_no_pipe() {
    let (path, place) = names();
    assert_eq!(ask(&place, &Ask::Tools).err(), Some(Lost::NotThere));
    for _ in 0..5 {
        let (_desk, server) = start(&place);
        assert!(ask(&place, &Ask::Tools).is_ok());
        drop(server);
        assert_eq!(ask(&place, &Ask::Tools).err(), Some(Lost::NotThere));
        assert_eq!(raw(&path, IDENTIFICATION).unwrap_err().raw_os_error(), Some(2));
    }
}

#[test]
fn turning_it_off_ends_a_call_that_is_on_its_way() {
    let (_, place) = names();
    let (_desk, server) = start(&place);
    std::thread::scope(|s| {
        let asked = s.spawn(|| ask(&place, &call("media", json!({ "key": "next" }))));
        std::thread::sleep(Duration::from_millis(100));
        let start = Instant::now();
        drop(server);
        assert!(start.elapsed() < Duration::from_secs(1));
        let (answer, _) = asked.join().unwrap().unwrap();
        assert!(matches!(answer, Answer::Refused { words } if words.contains("Let Claude use Tether")));
    });
}

#[test]
fn many_at_once_all_get_their_answer() {
    let (_, place) = names();
    let (_desk, _server) = start(&place);
    std::thread::scope(|s| {
        for _ in 0..24 {
            s.spawn(|| {
                for _ in 0..10 {
                    let (answer, _) = ask(&place, &Ask::Tools).unwrap();
                    assert!(matches!(answer, Answer::Tools { .. }));
                }
            });
        }
    });
}

#[test]
fn only_four_at_a_time_and_a_silent_one_is_sent_away() {
    let (path, place) = names();
    let (_desk, _server) = start(&place);
    let mut silent: Vec<_> = (0..MAX_CONNECTIONS).map(|_| raw(&path, IDENTIFICATION).unwrap()).collect();
    std::thread::sleep(Duration::from_millis(100));
    let fifth = OpenOptions::new().read(true).write(true).open(&path);
    assert_eq!(fifth.unwrap_err().raw_os_error(), Some(231), "all places are taken");
    // The go-between waits, and gets in once the silent ones are sent away.
    let start = Instant::now();
    assert!(ask(&place, &Ask::Tools).is_ok());
    assert!(start.elapsed() > Duration::from_secs(1) && start.elapsed() < Duration::from_secs(3));
    assert_eq!(answer_to(&mut silent[0]), "", "they got nothing");
}

#[test]
fn a_question_without_an_end_is_not_read_on() {
    let (path, place) = names();
    let (_desk, _server) = start(&place);
    let mut file = raw(&path, IDENTIFICATION).unwrap();
    let _ = file.write_all(&vec![b'x'; 10 * MAX_ASK]);
    assert!(answer_to(&mut file).contains("too long"));
    // The go-between does not even ask.
    let long = call("list_apps", json!({ "name": "x".repeat(MAX_ASK) }));
    assert_eq!(ask(&place, &long).err(), Some(Lost::TooLong));
    let mut file = raw(&path, IDENTIFICATION).unwrap();
    file.write_all(b"\x00\xff nonsense\n").unwrap();
    assert!(answer_to(&mut file).contains("did not understand"));
    assert!(ask(&place, &Ask::Tools).is_ok());
}

#[test]
fn who_does_not_say_who_they_are_is_turned_away() {
    let (path, place) = names();
    let (_desk, _server) = start(&place);
    let mut hidden = raw(&path, ANONYMOUS).unwrap();
    hidden.write_all(b"{\"ask\":\"tools\"}\n").unwrap();
    assert_eq!(answer_to(&mut hidden), "");
    let mut known = raw(&path, IDENTIFICATION).unwrap();
    known.write_all(b"{\"ask\":\"tools\"}\n").unwrap();
    assert!(answer_to(&mut known).contains("pc_status"));
}

#[test]
fn a_name_that_is_taken_is_not_shared() {
    let (_, place) = names();
    let (desk, _server) = start(&place);
    assert!(Server::start(place.clone(), desk).is_err());
    assert!(ask(&place, &Ask::Tools).is_ok());
}

#[test]
fn another_program_in_tethers_place_is_asked_nothing() {
    let (path, place) = names();
    let (_desk, _server) = start(&place);
    let name = path.rsplit('-').next().unwrap();
    let expects_other = Place::test(name, r"C:\Program Files\Tether\tether.exe");
    assert_eq!(ask(&expects_other, &Ask::Tools).err(), Some(Lost::NotTether));
}

#[test]
fn only_this_account_and_no_lower_program_may_open_it() {
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::Security::Authorization::*;
    use windows::Win32::Security::*;
    let (path, place) = names();
    let (_desk, _server) = start(&place);
    let mut rights = PSECURITY_DESCRIPTOR::default();
    let which = DACL_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION | OWNER_SECURITY_INFORMATION;
    let mut text = PWSTR::null();
    let words = unsafe {
        let (name, kind) = (HSTRING::from(&path), SE_FILE_OBJECT);
        GetNamedSecurityInfoW(&name, kind, which, None, None, None, None, &mut rights).ok().unwrap();
        ConvertSecurityDescriptorToStringSecurityDescriptorW(rights, SDDL_REVISION_1, which, &mut text, None).unwrap();
        text.to_string().unwrap()
    };
    let owner = words.strip_prefix("O:").unwrap().split("D:").next().unwrap();
    assert!(owner.starts_with("S-1-") || owner.len() == 2, "{owner}");
    // "AI" only says how Windows wrote it down.
    let words = words.replace("S:AI(", "S:(");
    assert_eq!(words, format!("O:{owner}D:P(A;;FA;;;{owner})S:(ML;;NWNRNX;;;ME)"));
}

#[test]
fn a_change_wakes_who_waits_for_it() {
    let (_, place) = names();
    let (_desk, server) = start(&place);
    let news = || match ask(&place, &Ask::Tools).unwrap() {
        (Answer::Tools { news, .. }, tether) => (news.unwrap(), tether),
        _ => panic!(),
    };
    let (first, tether) = news();
    assert_eq!(news().0, first, "the same until something changes");
    std::thread::scope(|s| {
        let waits = s.spawn(|| {
            let start = Instant::now();
            wait_for_news(&tether, Some(&first), Duration::from_secs(30));
            start.elapsed()
        });
        std::thread::sleep(Duration::from_millis(200));
        assert!(!waits.is_finished());
        server.changed();
        assert!(waits.join().unwrap() < Duration::from_secs(5));
    });
    let (second, tether) = news();
    assert_ne!(first, second);
    // One that heard of the old name too late does not wait for ever.
    wait_for_news(&tether, Some(&first), Duration::from_secs(30));
    // And the end of it all is news as well.
    std::thread::scope(|s| {
        let waits = s.spawn(|| wait_for_news(&tether, Some(&second), Duration::from_secs(30)));
        std::thread::sleep(Duration::from_millis(100));
        drop(server);
        waits.join().unwrap();
    });
}
