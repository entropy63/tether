//! The PC's apps as a phone lists, shows and opens them: a real phone session against
//! the real controller, with a pretend PC, on this machine only.

mod common;

use std::time::{Duration, Instant};

use common::*;
use tether_control::StartApp;
use tether_link::client::LinkError;
use tether_link::types::{AppIcon, AppList, Blocked};
use tether_link::{Command, CommandError};

fn app(name: &str) -> StartApp {
    StartApp { key: format!("Vendor.{name}"), name: name.into(), look: format!("{name} 1"), ..StartApp::default() }
}

fn menu() -> Vec<StartApp> {
    let website = StartApp { key: "https://editor.test/".into(), ..app("Editor Online") };
    vec![app("Paint"), app("Calculator"), website, app("Editor"), app("Plain")]
}

/// Times that a test can wait for.
fn rig_of(entries: Vec<StartApp>) -> Rig {
    rig_keeping(entries, Duration::from_millis(700))
}

fn rig_keeping(entries: Vec<StartApp>, keep: Duration) -> Rig {
    let pc = FakeMachine::default();
    pc.pc().start_menu = Some(entries);
    rig_built(pc, |o| {
        o.apps.fresh = Duration::from_millis(200);
        o.apps.keep = keep;
        o.apps.entry = Duration::from_millis(150);
        o.apps.list = Duration::from_millis(1500);
        o.apps.icons = Duration::from_millis(1500);
        o.apps.open = Duration::from_millis(200);
    })
}

fn list(rig: &mut Rig) -> AppList {
    rig.session.apps(0).unwrap().expect("a list")
}

fn names(list: &AppList) -> Vec<&str> {
    list.apps.iter().map(|a| a.name.as_str()).collect()
}

fn id(list: &AppList, name: &str) -> String {
    list.apps.iter().find(|a| a.name == name).unwrap().id.clone()
}

fn asked(rig: &Rig, what: &str) -> usize {
    rig.pc.pc().shell.iter().filter(|s| s.starts_with(what)).count()
}

fn open(rig: &mut Rig, id: &str) -> Result<(), CommandError> {
    match rig.session.run(Command::OpenApp { id: id.into() }) {
        Ok(_) => Ok(()),
        Err(LinkError::Command(e)) => Err(e),
        Err(other) => panic!("{other:?}"),
    }
}

#[test]
fn it_goes_with_the_right_to_use_the_mouse_and_keyboard() {
    let mut rig = rig_of(menu());
    assert!(rig.session.state().unwrap().apps);
    let paint = id(&list(&mut rig), "Paint");
    let refused = |rig: &mut Rig| {
        let no = LinkError::Command(CommandError::Unavailable);
        assert!(!rig.session.state().unwrap().apps);
        assert_eq!(rig.session.apps(0).unwrap_err(), no);
        assert_eq!(rig.session.app_icons(vec![paint.clone()]).unwrap_err(), no);
        assert_eq!(open(rig, &paint), Err(CommandError::Unavailable));
    };
    // Tether runs as administrator: nothing is started with those rights.
    rig.app.admin.store(true, std::sync::atomic::Ordering::SeqCst);
    refused(&mut rig);
    rig.app.admin.store(false, std::sync::atomic::Ordering::SeqCst);
    rig.pc.pc().can_input = false;
    refused(&mut rig);
    rig.pc.pc().can_input = true;
    rig.pc.pc().start_menu = None;
    refused(&mut rig);
    assert_eq!((asked(&rig, "open"), asked(&rig, "icon")), (0, 0));
}

#[test]
fn the_apps_are_listed_in_order_without_what_is_none() {
    let mut rig = rig_of(menu());
    let first = list(&mut rig);
    assert_eq!(names(&first), ["Calculator", "Editor", "Paint", "Plain"]);
    assert_eq!(rig.session.apps(first.rev).unwrap(), None);
    // Asked again at once, Windows is not.
    assert_eq!(asked(&rig, "keys"), 1);

    // A new app is there the next time the page opens.
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(rig.session.apps(first.rev).unwrap(), None);
    assert_eq!(asked(&rig, "keys"), 2);
    std::thread::sleep(Duration::from_millis(250));
    rig.pc.pc().start_menu.as_mut().unwrap().push(app("Beads"));
    let next = rig.session.apps(first.rev).unwrap().unwrap();
    assert_eq!(names(&next), ["Beads", "Calculator", "Editor", "Paint", "Plain"]);
    assert_eq!(id(&next, "Paint"), id(&first, "Paint"));
}

#[test]
fn nothing_is_asked_before_a_phone_asks_and_nothing_stays_after() {
    let mut rig = rig_of(menu());
    rig.session.state().unwrap();
    assert!(rig.pc.pc().shell.is_empty());
    assert_eq!(rig.controller.start_menu_holds(), (false, 0));
    let paint = id(&list(&mut rig), "Paint");
    rig.session.app_icons(vec![paint.clone()]).unwrap();
    assert!(rig.controller.start_menu_holds().0);
    wait_until(|| rig.controller.start_menu_holds() == (false, 0));
    // An id from before still opens the app: it is looked up in a new list.
    assert_eq!(open(&mut rig, &paint), Ok(()));
    assert_eq!(asked(&rig, "open Vendor.Paint"), 1);
}

#[test]
fn many_phones_at_once_make_one_reading() {
    let rig = rig_of((0..60).map(|n| app(&format!("App {n}"))).collect());
    rig.pc.pc().hangs = vec!["Vendor.App 0".into()];
    let phones: Vec<_> = (0..4)
        .map(|_| {
            let mut session = rig.connect();
            std::thread::spawn(move || session.apps(0).unwrap().unwrap().apps.len())
        })
        .collect();
    assert_eq!(phones.into_iter().map(|p| p.join().unwrap()).collect::<Vec<_>>(), [59; 4]);
    // The thread that goes on after the entry that hangs does not start over.
    assert_eq!(asked(&rig, "keys"), 1);
    assert_eq!(asked(&rig, "read"), 60);
    rig.pc.pc().hangs.clear();
}

#[test]
fn an_entry_that_hangs_or_is_broken_loses_only_itself() {
    let mut entries = menu();
    entries.insert(1, app("broken"));
    let mut rig = rig_of(entries);
    rig.pc.pc().hangs = vec!["Vendor.Calculator".into()];
    let began = Instant::now();
    assert_eq!(names(&list(&mut rig)), ["Editor", "Paint", "Plain"]);
    assert!(began.elapsed() < Duration::from_secs(1), "{:?}", began.elapsed());
    // It is not waited for a second time while the list is kept.
    std::thread::sleep(Duration::from_millis(250));
    list(&mut rig);
    assert_eq!(asked(&rig, "read Vendor.Calculator"), 1);
    // The stuck thread ends when Windows lets it go.
    assert_eq!(rig.controller.start_menu_holds().1, 1);
    rig.pc.pc().hangs.clear();
    wait_until(|| rig.controller.start_menu_holds().1 == 0);
}

#[test]
fn a_start_menu_that_hangs_whole_ends_and_is_not_asked_for_ever() {
    let mut rig = rig_keeping(menu(), Duration::from_secs(20));
    let known = list(&mut rig);
    std::thread::sleep(Duration::from_millis(250));
    rig.pc.pc().hangs = vec![String::new()];
    // What was known is still good, and the link is not held up.
    let mut other = rig.connect();
    let waiting = std::thread::spawn(move || other.apps(0).unwrap().unwrap());
    std::thread::sleep(Duration::from_millis(100));
    rig.session.run(Command::SetVolume { percent: 20 }).unwrap();
    assert!(!waiting.is_finished());
    assert!(waiting.join().unwrap() == known);

    // With nothing known there is nothing to say; the threads stay few.
    let mut rig = rig_of(menu());
    rig.pc.pc().hangs = vec![String::new()];
    for _ in 0..7 {
        assert_eq!(rig.session.apps(0).unwrap_err(), LinkError::Command(CommandError::Unavailable));
    }
    assert_eq!(rig.controller.start_menu_holds().1, 6);
    rig.pc.pc().hangs.clear();
    wait_until(|| rig.controller.start_menu_holds().1 == 0);
    assert_eq!(list(&mut rig).apps.len(), 4);
}

#[test]
fn icons_come_in_the_order_asked_and_are_drawn_once() {
    let mut rig = rig_of(menu());
    let all = list(&mut rig);
    let (paint, plain, unknown) = (id(&all, "Paint"), id(&all, "Plain"), "0000000000000000".to_string());
    let ids = vec![paint.clone(), unknown.clone(), plain.clone(), paint.clone()];
    let expected = [
        AppIcon::new(&paint, Some(b"Paint 1")),
        AppIcon::new(&unknown, None),
        AppIcon::new(&plain, None),
        AppIcon::new(&paint, Some(b"Paint 1")),
    ];
    for _ in 0..2 {
        assert_eq!(rig.session.app_icons(ids.clone()).unwrap(), expected);
    }
    assert_eq!(asked(&rig, "icon"), 2, "once each, also the one without a picture");
    assert_eq!(asked(&rig, "keys"), 1);

    // An updated app has another stamp, and its new icon is drawn.
    std::thread::sleep(Duration::from_millis(250));
    rig.pc.pc().start_menu.as_mut().unwrap()[0].look = "Paint 2".into();
    let now = list(&mut rig);
    assert_eq!(id(&now, "Paint"), paint);
    assert_eq!(rig.session.app_icons(vec![paint.clone()]).unwrap(), [AppIcon::new(&paint, Some(b"Paint 2"))]);
}

#[test]
fn what_is_not_drawn_in_time_is_left_for_the_next_request() {
    let pc = FakeMachine::default();
    pc.pc().start_menu = Some(menu());
    // One entry may take longer than the whole message.
    let mut rig = rig_built(pc, |o| {
        o.apps.fresh = Duration::ZERO;
        o.apps.icons = Duration::from_millis(200);
    });
    let all = list(&mut rig);
    let ids = vec![id(&all, "Calculator"), id(&all, "Paint"), id(&all, "Editor")];
    assert_eq!(rig.session.app_icons(ids.clone()).unwrap().len(), 3);
    // Paint was updated and is slow now: its old icon is not sent for the new one.
    rig.pc.pc().start_menu.as_mut().unwrap()[0].look = "Paint 2".into();
    list(&mut rig);
    rig.pc.pc().hangs = vec!["Vendor.Paint".into()];
    let some = rig.session.app_icons(ids.clone()).unwrap();
    assert_eq!(some, [AppIcon::new(&ids[0], Some(b"Calculator 1"))]);
    rig.pc.pc().hangs.clear();
    let rest = rig.session.app_icons(ids[1..].to_vec()).unwrap();
    assert_eq!(rest[0], AppIcon::new(&ids[1], Some(b"Paint 2")));
    assert_eq!(rest.len(), 2);
}

#[test]
fn an_icon_that_hangs_is_none_and_the_app_stays_in_the_list() {
    let mut rig = rig_of(menu());
    let all = list(&mut rig);
    rig.pc.pc().hangs = vec!["Vendor.Calculator".into()];
    let ids: Vec<String> = all.apps.iter().map(|a| a.id.clone()).collect();
    let icons = rig.session.app_icons(ids).unwrap();
    assert_eq!(icons.iter().map(|i| i.png.is_some()).collect::<Vec<_>>(), [false, true, true, false]);
    rig.pc.pc().hangs.clear();
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(rig.session.apps(all.rev).unwrap(), None);
}

#[test]
fn an_app_is_opened_by_what_the_pc_calls_it() {
    let mut rig = rig_of(menu());
    let all = list(&mut rig);
    assert_eq!(open(&mut rig, &id(&all, "Editor")), Ok(()));
    assert_eq!(asked(&rig, "open"), 1);
    assert_eq!(asked(&rig, "open Vendor.Editor"), 1);

    // Windows said no.
    rig.pc.pc().opens = Err(CommandError::Failed);
    assert_eq!(open(&mut rig, &id(&all, "Editor")), Err(CommandError::Failed));

    // Not in the list: also not when the PC has it but does not offer it.
    assert_eq!(open(&mut rig, "0000000000000000"), Err(CommandError::Invalid));
    assert_eq!(asked(&rig, "open"), 2);
}

#[test]
fn a_locked_pc_opens_nothing() {
    let mut rig = rig_of(menu());
    let paint = id(&list(&mut rig), "Paint");
    rig.pc.pc().front = Some(Blocked::LockScreen);
    assert_eq!(open(&mut rig, &paint), Err(CommandError::Unavailable));
    assert_eq!(asked(&rig, "open"), 0);
    // A window with administrator rights in front is no reason not to.
    rig.pc.pc().front = Some(Blocked::AdminWindow);
    assert_eq!(open(&mut rig, &paint), Ok(()));
}

#[test]
fn a_removed_app_is_gone_from_the_next_list_at_once() {
    let mut rig = rig_of(menu());
    let all = list(&mut rig);
    rig.pc.pc().start_menu.as_mut().unwrap().retain(|a| a.name != "Paint");
    assert_eq!(open(&mut rig, &id(&all, "Paint")), Err(CommandError::Invalid));
    assert_eq!(names(&rig.session.apps(all.rev).unwrap().unwrap()), ["Calculator", "Editor", "Plain"]);
}

#[test]
fn an_app_that_asks_something_first_holds_up_nothing() {
    let mut rig = rig_of(menu());
    let paint = id(&list(&mut rig), "Paint");
    rig.pc.pc().hangs = vec!["Vendor.Paint".into()];
    let mut other = rig.connect();
    let opening = std::thread::spawn(move || other.run(Command::OpenApp { id: paint }).map(|_| ()));
    wait_until(|| asked(&rig, "open") == 1);
    let began = Instant::now();
    rig.session.run(Command::SetVolume { percent: 20 }).unwrap();
    assert!(began.elapsed() < Duration::from_millis(150));
    // Windows' question waits for the person; the phone does not.
    assert_eq!(opening.join().unwrap(), Ok(()));
    rig.pc.pc().hangs.clear();
}
