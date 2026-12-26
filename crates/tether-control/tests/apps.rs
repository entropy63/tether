//! The PC's apps as a phone lists, shows and opens them: a real phone session against
//! the real controller, with a pretend PC, on this machine only.

mod common;

use std::time::{Duration, Instant};

use common::*;
use tether_control::{AppTimes, StartApp};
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

/// With the real times, except those that `change` sets.
fn rig_timed(entries: Vec<StartApp>, change: impl FnOnce(&mut AppTimes)) -> Rig {
    let pc = FakeMachine::default();
    pc.pc().start_menu = Some(entries);
    rig_built(pc, |o| change(&mut o.apps))
}

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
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

    // With nothing known there is nothing to say, and one thread waits for Windows.
    let mut rig = rig_of(menu());
    rig.pc.pc().hangs = vec![String::new()];
    for _ in 0..7 {
        assert_eq!(rig.session.apps(0).unwrap_err(), LinkError::Command(CommandError::Unavailable));
    }
    assert_eq!(rig.controller.start_menu_holds().1, 1);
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
    // As the phone does it: Home has its connection, the page with the apps another.
    let mut page = rig.connect();
    let paint = id(&page.apps(0).unwrap().unwrap(), "Paint");
    page.app_icons(vec![paint.clone()]).unwrap();
    rig.pc.pc().hangs = vec!["open Vendor.Paint".into()];
    let command = Command::OpenApp { id: paint.clone() };
    let opening = std::thread::spawn(move || (page.run(command).map(|_| ()), page));
    wait_until(|| asked(&rig, "open") == 1);
    let began = Instant::now();
    rig.session.run(Command::SetVolume { percent: 20 }).unwrap();
    rig.session.run(Command::Sleep).unwrap();
    assert!(began.elapsed() < ms(150));
    // Windows' question waits for the person; the phone does not.
    let (opened, mut page) = opening.join().unwrap();
    assert_eq!(opened, Ok(()));
    assert!(page.apps(0).unwrap().is_some());
    page.app_icons(vec![paint.clone()]).unwrap();
    // Asked again, the question is not put a second time.
    page.run(Command::OpenApp { id: paint }).unwrap();
    assert_eq!(asked(&rig, "open"), 1);
    wait_until(|| rig.pc.done().iter().any(|d| d == "sleep"));
    rig.pc.pc().hangs.clear();
}

#[test]
fn entries_that_hang_for_good_cost_a_thread_each_and_nothing_else() {
    let mut entries = menu();
    entries.push(app("Stuck"));
    let mut rig = rig_timed(entries, |t| {
        t.keep = ms(250);
        t.entry = ms(150);
        t.open = ms(150);
    });
    let bad = ["read Vendor.Stuck", "icon Vendor.Calculator", "open Vendor.Editor"];
    rig.pc.pc().hangs = bad.map(String::from).to_vec();
    for visit in 1..=20 {
        let all = list(&mut rig);
        assert_eq!(names(&all), ["Calculator", "Editor", "Paint", "Plain"], "visit {visit}");
        let ids = all.apps.iter().map(|a| a.id.clone()).collect();
        let icons = rig.session.app_icons(ids).unwrap();
        assert_eq!(icons.iter().map(|i| i.png.is_some()).collect::<Vec<_>>(), [false, true, true, false]);
        assert_eq!(open(&mut rig, &id(&all, "Editor")), Ok(()));
        assert_eq!(open(&mut rig, &id(&all, "Paint")), Ok(()));
        assert_eq!(asked(&rig, "open Vendor.Paint"), visit);
        // All that was read is gone before the next visit.
        wait_until(|| !rig.controller.start_menu_holds().0);
        assert!(rig.controller.start_menu_holds().1 <= 3, "visit {visit}");
    }
    assert_eq!(bad.map(|what| asked(&rig, what)), [1, 1, 1]);
    // Those that answer after all are back.
    rig.pc.pc().hangs.clear();
    wait_until(|| rig.controller.start_menu_holds().1 == 0);
    let all = list(&mut rig);
    assert_eq!(names(&all), ["Calculator", "Editor", "Paint", "Plain", "Stuck"]);
    assert!(rig.session.app_icons(vec![id(&all, "Calculator")]).unwrap()[0].png.is_some());
    assert_eq!(open(&mut rig, &id(&all, "Editor")), Ok(()));
    assert_eq!(asked(&rig, "open Vendor.Editor"), 2);
}

#[test]
fn an_icon_that_was_late_is_tried_once_more() {
    let mut rig = rig_timed(menu(), |t| t.entry = ms(100));
    let paint = id(&list(&mut rig), "Paint");
    let icon = |rig: &mut Rig| rig.session.app_icons(vec![paint.clone()]).unwrap()[0].png.is_some();
    let hangs = |rig: &Rig, yes: bool| {
        rig.pc.pc().hangs = if yes { vec!["icon Vendor.Paint".into()] } else { Vec::new() };
    };
    hangs(&rig, true);
    assert!(!icon(&mut rig));
    // Not while its thread is still at it.
    assert!(!icon(&mut rig));
    assert_eq!(asked(&rig, "icon"), 1);
    hangs(&rig, false);
    wait_until(|| rig.controller.start_menu_holds().1 == 0);
    hangs(&rig, true);
    assert!(!icon(&mut rig));
    assert_eq!(asked(&rig, "icon"), 2);
    hangs(&rig, false);
    wait_until(|| rig.controller.start_menu_holds().1 == 0);
    assert!(!icon(&mut rig));
    assert_eq!(asked(&rig, "icon"), 2);
}

#[test]
fn opening_ends_in_time_also_when_the_list_hangs() {
    // Another phone has the list read, and that hangs.
    let mut rig = rig_timed(menu(), |t| {
        t.list = ms(1500);
        t.whole = ms(400);
    });
    let paint = id(&list(&mut rig_of(menu())), "Paint");
    rig.pc.pc().hangs = vec![String::new()];
    let mut other = rig.connect();
    let reading = std::thread::spawn(move || other.apps(0).is_err());
    wait_until(|| asked(&rig, "keys") == 1);
    let began = Instant::now();
    assert_eq!(open(&mut rig, &paint), Err(CommandError::Failed));
    assert!(began.elapsed() < ms(900), "{:?}", began.elapsed());
    rig.pc.pc().hangs.clear();
    reading.join().unwrap();
    wait_until(|| rig.controller.start_menu_holds().1 == 0);
    assert_eq!(asked(&rig, "open"), 0);
}

#[test]
fn an_app_that_was_not_tried_in_time_is_not_started_later() {
    // The list is known, but Windows' shell does not come.
    let mut rig = rig_timed(menu(), |t| t.open = ms(200));
    let paint = id(&list(&mut rig), "Paint");
    rig.pc.pc().hangs = vec!["shell".into()];
    assert_eq!(open(&mut rig, &paint), Err(CommandError::Failed));
    rig.pc.pc().hangs.clear();
    wait_until(|| rig.controller.start_menu_holds().1 == 0);
    assert_eq!(asked(&rig, "open"), 0);
    assert_eq!(open(&mut rig, &paint), Ok(()));
}

#[test]
fn right_and_lock_are_looked_at_again_just_before_the_start() {
    let rig = rig_timed(menu(), |_| {});
    let paint = id(&rig.connect().apps(0).unwrap().unwrap(), "Paint");
    let meanwhile = |change: &dyn Fn(bool)| {
        wait_until(|| rig.controller.start_menu_holds().1 == 0);
        let mut page = rig.connect();
        rig.pc.pc().hangs = vec!["shell".into()];
        let command = Command::OpenApp { id: paint.clone() };
        let opening = std::thread::spawn(move || page.run(command).map(|_| ()));
        wait_until(|| rig.controller.start_menu_holds().1 == 1);
        change(true);
        rig.pc.pc().hangs.clear();
        assert_eq!(opening.join().unwrap(), Err(LinkError::Command(CommandError::Unavailable)));
        change(false);
    };
    meanwhile(&|locked| rig.pc.pc().front = locked.then_some(Blocked::LockScreen));
    meanwhile(&|admin| rig.app.admin.store(admin, std::sync::atomic::Ordering::SeqCst));
    assert_eq!(asked(&rig, "open"), 0);
}

fn ten() -> Vec<StartApp> {
    (0..10).map(|n| app(&format!("App {n}"))).collect()
}

/// A PC that needs longer for its list than it has.
fn slow_rig() -> Rig {
    let rig = rig_timed(ten(), |t| t.list = ms(300));
    rig.pc.pc().slow = ms(55);
    rig
}

#[test]
fn part_of_the_list_is_followed_by_the_whole_at_once() {
    let mut rig = slow_rig();
    let part = list(&mut rig);
    assert!((1..10).contains(&part.apps.len()), "{}", part.apps.len());
    // A shorter one is no better.
    rig.pc.pc().slow = ms(130);
    assert_eq!(rig.session.apps(part.rev).unwrap(), None);
    // What is there can be used, without another reading.
    let read = asked(&rig, "keys");
    assert_eq!(read, 2);
    assert!(rig.session.app_icons(vec![part.apps[0].id.clone()]).unwrap()[0].png.is_some());
    assert_eq!(open(&mut rig, &part.apps[0].id), Ok(()));
    assert_eq!(asked(&rig, "keys"), read);
    rig.pc.pc().slow = Duration::ZERO;
    let whole = rig.session.apps(part.rev).unwrap().expect("another list");
    assert_eq!(whole.apps.len(), 10);
    // That one is kept for the usual time.
    let read = asked(&rig, "keys");
    assert_eq!(rig.session.apps(whole.rev).unwrap(), None);
    assert_eq!(asked(&rig, "keys"), read);
}

#[test]
fn part_of_the_list_never_replaces_what_a_phone_has() {
    // Tether has just started: it has no whole list of its own.
    let mut rig = slow_rig();
    assert_eq!(rig.session.apps(5).unwrap(), None);
    // A phone that has nothing is better off with the part.
    let part = list(&mut rig);
    assert!((1..10).contains(&part.apps.len()), "{}", part.apps.len());
    assert_eq!(rig.session.apps(5).unwrap(), None);
    rig.pc.pc().slow = Duration::ZERO;
    assert_eq!(rig.session.apps(5).unwrap().expect("the whole list").apps.len(), 10);
}

#[test]
fn icons_of_apps_that_a_part_lacks_are_not_said_to_be_none() {
    let mut rig = slow_rig();
    // The phone has the whole list from before.
    let last = id(&list(&mut rig_of(vec![app("App 9")])), "App 9");
    let first = list(&mut rig).apps[0].id.clone();
    let asked_for = vec![first.clone(), last.clone(), first.clone()];
    let icons = rig.session.app_icons(asked_for).unwrap();
    assert_eq!(icons, [AppIcon::new(&first, Some(b"App 0 1"))]);
    assert_eq!(asked(&rig, "keys"), 1);
    // The first one asked for: the list is read again, and if that does not help, nothing
    // is said of it.
    let no = LinkError::Command(CommandError::Unavailable);
    assert_eq!(rig.session.app_icons(vec![last.clone()]).unwrap_err(), no);
    assert_eq!(asked(&rig, "keys"), 2);
    rig.pc.pc().slow = Duration::ZERO;
    let unknown = "0000000000000000".to_string();
    let icons = rig.session.app_icons(vec![last.clone(), unknown.clone()]).unwrap();
    assert_eq!(icons, [AppIcon::new(&last, Some(b"App 9 1")), AppIcon::new(&unknown, None)]);
    assert_eq!(asked(&rig, "keys"), 3);
}

#[test]
fn an_entry_left_early_is_not_waited_for_past_the_end() {
    let mut rig = rig_timed(ten(), |t| {
        t.list = ms(200);
        t.whole = ms(400);
    });
    rig.pc.pc().hangs = vec!["read Vendor.App 3".into()];
    assert_eq!(list(&mut rig).apps.len(), 3);
    let began = Instant::now();
    assert_eq!(open(&mut rig, "0000000000000000"), Err(CommandError::Failed));
    assert!(began.elapsed() < ms(900), "{:?}", began.elapsed());
    let began = Instant::now();
    assert_eq!(list(&mut rig).apps.len(), 3);
    assert!(began.elapsed() < ms(900), "{:?}", began.elapsed());
    rig.pc.pc().hangs.clear();
}

#[test]
fn a_start_that_never_ends_counts_as_opened_only_for_a_while() {
    let mut rig = rig_timed(menu(), |t| {
        t.open = ms(50);
        t.pending = ms(600);
    });
    let paint = id(&list(&mut rig), "Paint");
    rig.pc.pc().hangs = vec!["open Vendor.Paint".into()];
    assert_eq!(open(&mut rig, &paint), Ok(()));
    assert_eq!(open(&mut rig, &paint), Ok(()));
    std::thread::sleep(ms(650));
    assert_eq!(open(&mut rig, &paint), Err(CommandError::Failed));
    assert_eq!(asked(&rig, "open"), 1);
    rig.pc.pc().hangs.clear();
    wait_until(|| rig.controller.start_menu_holds().1 == 0);
    assert_eq!(open(&mut rig, &paint), Ok(()));
}

#[test]
fn a_whole_list_is_better_than_part_of_a_new_one() {
    let mut rig = rig_timed(ten(), |t| {
        t.list = ms(300);
        t.fresh = ms(50);
    });
    let whole = list(&mut rig);
    rig.pc.pc().slow = ms(55);
    std::thread::sleep(ms(60));
    assert!(rig.session.apps(0).unwrap().unwrap() == whole);
    assert_eq!(asked(&rig, "keys"), 2);
}

#[test]
fn an_app_missing_from_part_of_the_list_is_not_said_to_be_gone() {
    let mut rig = slow_rig();
    // An id is the same on every PC.
    let last = id(&list(&mut rig_of(vec![app("App 9")])), "App 9");
    assert!(list(&mut rig).apps.iter().all(|a| a.id != last));
    assert_eq!(open(&mut rig, &last), Err(CommandError::Failed));
    assert_eq!(asked(&rig, "keys"), 2, "it was looked for again");
    rig.pc.pc().slow = Duration::ZERO;
    assert_eq!(open(&mut rig, &last), Ok(()));
    assert_eq!(open(&mut rig, "0000000000000000"), Err(CommandError::Invalid));
}

#[test]
fn nor_is_one_missing_from_an_old_list_or_one_that_hangs() {
    let mut rig = rig_timed(ten(), |t| {
        t.list = ms(300);
        t.entry = ms(100);
        t.fresh = ms(50);
    });
    list(&mut rig);
    // The new list was cut short, so nothing is known of an app that the old one lacks.
    rig.pc.pc().slow = ms(55);
    std::thread::sleep(ms(60));
    assert_eq!(open(&mut rig, "0000000000000000"), Err(CommandError::Failed));
    rig.pc.pc().slow = Duration::ZERO;
    wait_until(|| rig.controller.start_menu_holds().1 == 0);
    rig.pc.pc().hangs = vec!["read Vendor.App 9".into()];
    let hangs = id(&list(&mut rig_of(vec![app("App 9")])), "App 9");
    std::thread::sleep(ms(60));
    assert_eq!(list(&mut rig).apps.len(), 9);
    assert_eq!(open(&mut rig, &hangs), Err(CommandError::Failed));
    assert_eq!(open(&mut rig, "0000000000000000"), Err(CommandError::Invalid));
    rig.pc.pc().hangs.clear();
}
