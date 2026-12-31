//! Every tool, carried out by the real controller on a pretend PC with a pretend phone.

#[path = "../../tether-control/tests/common/gopeed.rs"]
mod gopeed;
mod pretend;

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pretend::common::{self, wait_until, FakeMachine};
use pretend::{pretend, sound, text, App, Pretend, NOW, PHONE};
use serde_json::{json, Value as Json};
use tether_actions::Call;
use tether_clip::{Capture, Content};
use tether_control::{Scale, StartApp};
use tether_link::client;
use tether_link::server::{Server, ServerOptions};
use tether_link::types::{Battery, GpuStats, InviteNow, MediaAction, PhoneMedia, Stats, Usage};
use tether_link::{Fingerprint, Handler, Identity, PhoneStore, Session};
use tether_mcp::desk::{Done, No, Works};
use tether_mcp::work::Work;

struct All {
    rig: Pretend,
    work: Work<FakeMachine, pretend::FakeAround>,
}

fn all_with(pc: FakeMachine) -> All {
    let rig = pretend(pc);
    let work = rig.work();
    All { rig, work }
}

fn all() -> All {
    all_with(FakeMachine::default())
}

impl All {
    fn call(&self, name: &str, values: Json) -> Result<Done, No> {
        self.work.carry(Call::read(name, values.as_object().unwrap()).unwrap())
    }
    /// The line for the list on the PC.
    fn line(&self, name: &str, values: Json) -> String {
        match self.call(name, values) {
            Ok(done) => done.line.unwrap(),
            Err(no) => panic!("{name}: {}", no.words),
        }
    }
    fn value(&self, name: &str, values: Json) -> Json {
        match self.call(name, values) {
            Ok(done) => done.value,
            Err(no) => panic!("{name}: {}", no.words),
        }
    }
    fn no(&self, name: &str, values: Json) -> String {
        match self.call(name, values) {
            Ok(done) => panic!("{name}: {}", done.value),
            Err(no) => no.words,
        }
    }
    fn change(&self, f: impl FnOnce(&mut App)) {
        f(&mut self.rig.app.0.lock().unwrap());
    }
}

impl All {
    /// Every tool with every word it knows, and with as little and as much as it takes. `look`
    /// sees what each one says.
    fn every_tool(&self, look: impl Fn(&str, &str)) {
        use tether_actions::{Value, ACTIONS};
        let mut carried = std::collections::HashSet::new();
        for action in ACTIONS {
            let words = action.fields.iter().filter_map(|f| match f.value {
                Value::Word(words) => Some(words.len()),
                _ => None,
            });
            for n in 0..words.max().unwrap_or(1) {
                for full in [false, true] {
                    let mut values = serde_json::Map::new();
                    for f in action.fields.iter().filter(|f| full || f.needed) {
                        let value = match f.value {
                            Value::Number { from, .. } => json!(from),
                            Value::Flag => json!(true),
                            Value::Word(words) => json!(words[n % words.len()]),
                            Value::Text { .. } => json!("x"),
                        };
                        values.insert(f.name.into(), value);
                    }
                    // Some want at least one of what they can do without.
                    let Ok(call) = Call::read(action.id, &values) else { continue };
                    let said = match self.work.carry(call) {
                        Ok(done) => done.value.to_string(),
                        Err(no) => no.words,
                    };
                    look(action.id, &said);
                    carried.insert(action.id);
                }
            }
        }
        assert_eq!(carried.len(), ACTIONS.len());
    }
}

/// With "Let the phone control administrator windows" on, Claude still has nothing of it.
#[test]
fn no_tool_reaches_the_helper_for_administrator_windows_or_turns_it_on() {
    use tether_actions::{Action, ACTIONS};
    use tether_control::admin::{AdminSays, AdminSwitch};
    let all = all();
    let helper = common::FakeHelper::default();
    let around = common::FakeAround(all.rig.controller.clone());
    let switch = AdminSwitch::new(all.rig.pc.1.clone(), helper.clone(), around);
    let every = || {
        all.every_tool(|id, said| {
            assert!(!said.contains("admin_") && !said.contains("administrator window"), "{id}: {said}");
        });
    };
    every();
    assert_eq!((switch.says(), all.rig.pc.1.on()), (Some(AdminSays::Off), false));
    switch.turn_on(Duration::ZERO);
    every();
    assert_eq!((switch.says(), all.rig.pc.1.on()), (Some(AdminSays::On), true));
    assert_eq!(helper.0.take_input(), [""; 0]);
    let words = |a: &Action| format!("{} {} {}", a.id, a.title, a.about).to_lowercase();
    assert!(ACTIONS.iter().all(|a| !words(a).contains("administrator")));
}

/// Nor can Claude have the processor's temperature read, or that turned on, or its driver
/// installed: there is no tool for it, and "pc_status" goes without it.
#[test]
fn no_tool_reaches_the_reader_for_the_temperature_or_turns_it_on() {
    use tether_actions::{Action, ACTIONS};
    use tether_control::heat::{DriverIs, HeatSays, HeatSwitch};
    let all = all();
    let reader = common::FakeReader::default();
    let around = common::FakeAround(all.rig.controller.clone());
    let place = Arc::new(common::FakePlace(DriverIs::Ready));
    let switch = HeatSwitch::new(all.rig.pc.2.clone(), reader.clone(), place, around);
    let every = || {
        all.every_tool(|id, said| {
            let said = said.to_lowercase();
            assert!(!said.contains("71") && !said.contains("pawnio"), "{id}: {said}");
        });
    };
    every();
    assert_eq!((switch.view().says, reader.used()), (HeatSays::Off, (0, 0)));
    // On, and nothing is read until a phone looks.
    switch.at_start(true);
    every();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!((switch.view().says, reader.used()), (HeatSays::On, (0, 0)));
    let words = |a: &Action| format!("{} {} {}", a.id, a.title, a.about).to_lowercase();
    for word in ["temperature", "driver", "pawnio"] {
        assert!(ACTIONS.iter().all(|a| !words(a).contains(word)), "{word}");
    }
}

/// What somebody listens to is for their own devices only.
#[test]
fn no_tool_tells_or_even_asks_what_plays() {
    use tether_actions::ACTIONS;
    use tether_link::song::Song;
    let pc = FakeMachine::default();
    let song = |title: &str| Song { title: title.into(), artist: "Paper Boats".into(), ..Song::default() };
    pc.plays(Some((song("Evening Ferry"), None)));
    let all = all_with(pc);
    let private = |id: &str, said: &str| {
        assert!(!said.contains("Ferry") && !said.contains("Boats"), "{id}: {said}");
    };
    all.every_tool(private);
    // Not even the players were looked at.
    assert_eq!(all.rig.pc.pc().players.as_ref().unwrap().begun, 0);
    // Nor what a phone with Home open has just been told.
    let now = all.rig.controller.song_wait(PHONE, 0, Duration::from_secs(5), &|| false).unwrap().unwrap();
    assert_eq!(now.song.unwrap().title, "Evening Ferry");
    all.every_tool(private);
    // Nor what the phone plays itself, and it is never asked for the picture.
    let controller = &all.rig.controller;
    controller.media_report(PHONE, PhoneMedia { volume: 40, muted: false, playing: true });
    controller.phone_song(PHONE, Some(Song { picture: Some("00112233445566aa".into()), ..song("Evening Ferry") }));
    let asked = || controller.media_wait(PHONE, Duration::ZERO, &|| false).unwrap();
    asked();
    all.every_tool(private);
    assert!(!asked().contains(&MediaAction::SongPicture));
    assert_eq!(controller.phone_song_of(PHONE).unwrap().0.title, "Evening Ferry");
    assert!(asked().contains(&MediaAction::SongPicture));
    for action in ACTIONS {
        let words = format!("{} {} {}", action.id, action.title, action.about).to_lowercase();
        assert!(!words.contains("song title") && !words.contains("artist"), "{words}");
    }
}

/// What somebody downloads is for their own devices only, and Claude can neither see nor add,
/// stop or delete it, also while a phone does.
#[test]
fn no_tool_tells_of_the_downloads_or_reaches_the_download_manager() {
    use tether_actions::ACTIONS;
    let gopeed = gopeed::Pretend::default();
    gopeed.put(gopeed::row("id-of-it", "Evening Ferry.mkv", "downloading"));
    let pc = FakeMachine::default();
    pc.pc().gopeed = Some(Arc::new(gopeed.clone()));
    let all = all_with(pc);
    let private = |id: &str, said: &str| {
        let lower = said.to_lowercase();
        for word in ["ferry", "id-of-it", "gopeed", "downloading"] {
            assert!(!lower.contains(word), "{id}: {said}");
        }
    };
    let downloads = all.rig.controller.downloads().unwrap();
    all.every_tool(private);
    assert!(!downloads.on(), "it cannot be turned on");
    assert!(downloads.turn_on(gopeed::EXE));
    all.every_tool(private);
    assert_eq!(gopeed.door().asked.len(), 0);
    // And while a phone has the page open.
    let long = Duration::from_secs(5);
    let now = downloads.wait(0, long, &|| false).unwrap();
    assert_eq!(now.rows[0].name, "Evening Ferry.mkv");
    all.every_tool(private);
    assert!(gopeed.door().asked.iter().all(|q| q["do"] == "list"));
    assert!(downloads.on(), "nor turned off");
    for action in ACTIONS {
        let words = format!("{} {} {}", action.id, action.title, action.about).to_lowercase();
        assert!(!words.contains("download") && !words.contains("gopeed"), "{words}");
    }
}

#[test]
fn pc_status_tells_what_the_pc_can_tell() {
    let pc = FakeMachine::default();
    pc.pc().stats = Stats {
        cpu_percent: Some(12),
        cpu_celsius: Some(55),
        memory: Some(Usage { used: 8, total: 32 }),
        gpus: vec![GpuStats { name: "Card".into(), celsius: Some(48), ..Default::default() }],
        ..Stats::default()
    };
    pc.pc().sessions = Some(vec![sound("music")]);
    let all = all_with(pc);
    let status = all.value("pc_status", json!({}));
    assert_eq!((&status["name"], &status["volume"], &status["muted"]), (&json!("Test-PC"), &json!(40), &json!(false)));
    assert_eq!(status["microphone"], json!({ "level": 70, "muted": false }));
    assert_eq!(status["outputs"][0], json!({ "id": "speakers", "name": "SPEAKERS", "current": true }));
    assert_eq!(status["picture_on"], "extend");
    let screen = &status["screens"][0];
    assert_eq!((&screen["screen"], &screen["main"], &screen["scale"]), (&json!("0,0"), &json!(true), &json!(150)));
    assert_eq!(status["app_volumes"][0]["name"], "music");
    assert_eq!((&status["load"]["cpu_celsius"], &status["load"]["gpus"][0]["celsius"]), (&json!(55), &json!(48)));
    assert!(status.get("timer").is_none() && status["load"].get("gpu_name").is_none());
    assert!(!status.to_string().contains("null"), "{status}");
    all.call("set_timer", json!({ "minutes": 30, "then": "sleep" })).ok().unwrap();
    let timer = all.value("pc_status", json!({}))["timer"].clone();
    assert_eq!(timer["then"], "sleep");
    assert!(timer["seconds_left"].as_u64().unwrap() > 1700);
}

/// Adding a device is for the person with the phone. Claude hears nothing of it, and has
/// nothing to do it with: no name of the phones' own requests is a tool.
#[test]
fn a_code_on_a_phone_is_nothing_for_claude() {
    let all = all();
    let store = Arc::new(Mutex::new(PhoneStore::load(all.rig.dir.path().join("phones.json"))));
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let pc: Arc<dyn Handler> = all.rig.controller.clone();
    let server = Server::start(options, &Identity::generate().unwrap(), store, pc).unwrap();
    let code = server.open_pairing(vec![Ipv4Addr::LOCALHOST]).unwrap().to_text();
    let phone = Identity::generate().unwrap();
    let record = client::pair(&phone, &code, "Phone").unwrap();
    let mut session = Session::open(&phone, &record).unwrap();
    assert_eq!(session.state().unwrap().invite, Some(true), "the phone is told");
    let (code, _) = session.invite().unwrap().unwrap();

    let mut told = String::new();
    for tool in ["pc_status", "phone_status"] {
        told += &all.value(tool, json!({})).to_string();
    }
    for tool in tether_actions::ACTIONS {
        told += &format!("{} {}", tool.id, tool.schema());
    }
    let told = told.to_lowercase();
    for word in ["invit", "pairing", "tether1:", "added with", &code.secret.to_lowercase()] {
        assert!(!told.contains(word), "{word}");
    }
    for name in ["invite", "invite_wait", "invite_answer", "pair", "add_device", "phones_answer", "phones_remove"] {
        assert!(Call::read(name, &Default::default()).is_err(), "{name}");
    }
    // Nor did any of that touch the code.
    assert!(matches!(session.invite_wait(0).unwrap(), InviteNow::Open { .. }));
}

#[test]
fn the_volume_and_the_microphone() {
    let all = all();
    assert_eq!(all.line("set_volume", json!({ "percent": 30 })), "set the volume to 30");
    assert_eq!(
        all.line("set_volume", json!({ "percent": 20, "muted": true })),
        "set the volume to 20 and muted the PC"
    );
    assert_eq!(all.rig.pc.pc().volume, Some((20, true)));
    assert_eq!(all.line("set_mic", json!({ "muted": true })), "muted the microphone");
    assert_eq!(all.line("set_mic", json!({ "percent": 55 })), "set the microphone to 55");
    assert_eq!(all.rig.pc.done(), ["mic muted true", "mic 55"]);
    all.rig.pc.pc().volume = None;
    all.rig.pc.pc().mic = None;
    assert_eq!(all.no("set_volume", json!({ "percent": 30 })), "This PC has no sound output now.");
    assert_eq!(all.no("set_mic", json!({ "muted": false })), "This PC has no microphone now.");
}

#[test]
fn a_change_that_was_done_is_told_when_the_next_one_fails() {
    let pc = FakeMachine::default();
    pc.pc().mute_fails = true;
    let all = all_with(pc);
    let no = all.call("set_volume", json!({ "percent": 20, "muted": true })).err().unwrap();
    assert_eq!(all.rig.pc.pc().volume, Some((20, false)));
    assert_eq!(no.line.as_deref(), Some("set the volume to 20"), "the person sees what changed");
    assert_eq!(no.words, "The first change was made, the next one was not. Windows did not do that.");
    let no = all.call("set_volume", json!({ "muted": true })).err().unwrap();
    assert_eq!((no.words.as_str(), no.line), ("Windows did not do that.", None), "nothing changed");
}

#[test]
fn only_an_output_that_is_there_is_chosen() {
    let all = all();
    assert_eq!(all.line("set_output", json!({ "id": "headphones" })), "switched the sound to HEADPHONES");
    assert_eq!(all.rig.pc.done(), ["output headphones"]);
    for id in ["tv", "HEADPHONES", "headphones ", "\\\\.\\x"] {
        assert!(all.no("set_output", json!({ "id": id })).starts_with("There is no such output"), "{id}");
    }
    assert_eq!(all.rig.pc.done().len(), 1);
}

#[test]
fn one_apps_volume() {
    let pc = FakeMachine::default();
    pc.pc().sessions = Some(vec![sound("music"), sound("game")]);
    let all = all_with(pc);
    let listed = all.value("pc_status", json!({}))["app_volumes"].clone();
    let id = listed.as_array().unwrap().iter().find(|a| a["name"] == "music").unwrap()["id"].clone();
    assert_eq!(
        all.line("set_app_volume", json!({ "id": id, "percent": 10, "muted": true })),
        "set the volume of music to 10 and muted music"
    );
    let sessions = all.rig.pc.pc().sessions.clone().unwrap();
    assert_eq!((sessions[0].volume, sessions[0].muted), (10, true));
    assert_eq!((sessions[1].volume, sessions[1].muted), (100, false));
    assert!(all.no("set_app_volume", json!({ "id": "nobody", "percent": 1 })).starts_with("There is no such app"));
}

#[test]
fn media_keys_of_the_pc() {
    let all = all();
    assert_eq!(all.line("media", json!({ "key": "play_pause" })), "pressed play or pause");
    assert_eq!(all.line("media", json!({ "key": "next" })), "skipped to the next track");
    assert_eq!(all.rig.pc.done(), ["play/pause", "next"]);
}

#[test]
fn apps_are_listed_and_only_those_can_be_opened() {
    let pc = FakeMachine::default();
    let app = |key: &str| StartApp { key: key.into(), name: key.into(), look: key.into(), ..Default::default() };
    pc.pc().start_menu = Some(vec![app("Paint"), app("Notes"), app("Painter\u{202e}gpj")]);
    let all = all_with(pc);
    // The list is made aside: the first answer can come before it is there.
    wait_until(|| all.call("list_apps", json!({})).is_ok_and(|d| d.value["apps"].as_array().unwrap().len() == 3));
    let found = all.value("list_apps", json!({ "name": "PAINT" }))["apps"].clone();
    assert_eq!(found.as_array().unwrap().len(), 2);
    let id = |name: &str| found.as_array().unwrap().iter().find(|a| a["name"] == name).unwrap()["id"].clone();
    assert_eq!(all.line("open_app", json!({ "id": id("Paint") })), "opened Paint");
    assert!(all.rig.pc.pc().shell.contains(&"open Paint".to_string()));
    for id in ["Paint", "0000000000000000", "calc.exe", "https://example.com", "C:\\Windows\\System32\\cmd.exe"] {
        assert!(all.no("open_app", json!({ "id": id })).starts_with("There is no such app"), "{id}");
    }
    // It is there, but not now: Claude must not take it for removed.
    all.rig.pc.pc().front = Some(tether_link::types::Blocked::LockScreen);
    assert!(all.no("open_app", json!({ "id": id("Paint") })).starts_with("Not now"));
    all.rig.pc.pc().front = None;
    all.rig.hooks.admin.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(all.no("list_apps", json!({})).contains("administrator"));
}

#[test]
fn the_scale_goes_back_unless_it_is_kept() {
    let all = all();
    let second = Scale { x: 1920, y: 0, percent: 100, recommended: 100, choices: vec![100, 125] };
    all.rig.pc.pc().scales.push(second);
    let done = all.value("set_display_scale", json!({ "percent": 125 }));
    assert_eq!(done, json!({ "done": true, "goes_back_in_seconds": 15 }));
    assert_eq!(all.rig.pc.input(), ["scale 0 0 125"]);
    assert_eq!(all.line("set_display_scale", json!({ "keep": true })), "kept the display scale");
    assert!(all.no("set_display_scale", json!({ "keep": true })).starts_with("There is nothing to keep"));
    let line = all.line("set_display_scale", json!({ "percent": 125, "screen": "1920,0", "keep": true }));
    assert_eq!(line, "set the display scale to 125%");
    assert!(all.rig.controller.state().scales.iter().all(|s| s.undo.is_none()));
    assert_eq!(
        all.no("set_display_scale", json!({ "percent": 300 })),
        "Windows does not offer that for this screen. It offers: 100, 125, 150, 175."
    );
    assert!(all.no("set_display_scale", json!({ "percent": 100, "screen": "5,5" })).starts_with("There is no such"));
}

/// A phone shows the main screen in a size of its own choice.
#[test]
fn while_a_phone_has_the_screen_claude_sets_only_what_goes_back_with_it() {
    let all = all();
    let before = all.value("pc_status", json!({}));
    *all.rig.hooks.viewing.lock().unwrap() = Some(1);
    assert_eq!(all.value("pc_status", json!({})), before, "nothing is said of a size, on trial or not");
    let note = "It goes back when the phone no longer shows this screen, also if it is kept.";
    let done = all.value("set_display_scale", json!({ "percent": 125 }));
    assert_eq!(done, json!({ "done": true, "goes_back_in_seconds": 15, "note": note }));
    assert_eq!(all.value("set_display_scale", json!({ "keep": true })), json!({ "done": true, "note": note }));
    let done = all.value("set_display_scale", json!({ "percent": 175, "keep": true }));
    assert_eq!(done, json!({ "done": true, "note": note }));
    assert_eq!(*all.rig.hooks.scaled.lock().unwrap(), [125, 175]);
    // Another screen is the PC's own.
    all.rig.pc.pc().scales.push(Scale { x: 1920, y: 0, percent: 100, recommended: 100, choices: vec![100, 125] });
    let done = all.value("set_display_scale", json!({ "percent": 125, "screen": "1920,0", "keep": true }));
    assert_eq!(done, json!({ "done": true }));
    // It is over just now: nothing is set, and Claude hears that.
    all.rig.hooks.over.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(all.no("set_display_scale", json!({ "percent": 100 })), "Windows did not do that.");
}

/// By the same way as the phone's.
#[test]
fn before_claude_lets_the_pc_sleep_the_screens_go_back() {
    let all = all();
    let pc = all.rig.pc.clone();
    *all.rig.hooks.before_power.lock().unwrap() = Some(Box::new(move || pc.pc().done.push("screens back".into())));
    for (does, done) in [("sleep", "sleep"), ("restart", "restart"), ("shut_down", "shut down")] {
        all.line("power", json!({ "do": does }));
        wait_until(|| all.rig.pc.done().len() == 2);
        assert_eq!(std::mem::take(&mut all.rig.pc.pc().done), ["screens back", done]);
    }
    all.line("set_timer", json!({ "minutes": 1, "then": "shut_down" }));
    *all.rig.clock.lock().unwrap() += Duration::from_secs(61);
    wait_until(|| all.rig.pc.done() == ["screens back", "shut down"]);
}

#[test]
fn tv_mode_and_lights() {
    let all = all();
    assert_eq!(all.line("set_lights", json!({ "on": false })), "turned the lights off");
    assert_eq!(all.line("set_lights", json!({ "on": true })), "turned the lights on");
    assert_eq!(all.rig.pc.done(), [common::OFF, common::ON]);
    assert_eq!(all.line("set_tv_mode", json!({ "on": true })), "turned TV mode on");
    assert_eq!(all.value("pc_status", json!({}))["tv_mode"], true);
    all.rig.pc.pc().signalrgb = false;
    assert!(all.no("set_lights", json!({ "on": true })).starts_with("This PC cannot do that"));
}

#[test]
fn power_and_the_timer() {
    let all = all();
    assert_eq!(all.line("power", json!({ "do": "lock" })), "locked the PC");
    assert_eq!(all.line("power", json!({ "do": "sleep" })), "let the PC sleep");
    wait_until(|| all.rig.pc.done() == ["lock", "sleep"]);
    assert_eq!(all.line("power", json!({ "do": "restart" })), "restarted the PC");
    wait_until(|| all.rig.pc.done().len() == 3);
    assert_eq!(all.line("power", json!({ "do": "shut_down" })), "shut the PC down");
    wait_until(|| all.rig.pc.done() == ["lock", "sleep", "restart", "shut down"]);
    let timer = json!({ "minutes": 30, "then": "shut_down" });
    assert_eq!(all.line("set_timer", timer), "set a timer: shut down in 30 minutes");
    assert_eq!(all.line("cancel_timer", json!({})), "cancelled the timer that it had set");
    assert!(all.rig.controller.state().timer.is_none());
    let nothing = json!({ "done": false, "why": "No timer is running." });
    assert_eq!(all.value("cancel_timer", json!({})), nothing);
}

#[test]
fn the_phone_is_told_about_only_as_far_as_it_is_known() {
    let all = all();
    let media = PhoneMedia { volume: 30, muted: false, playing: true };
    all.change(|a| a.phone.as_mut().unwrap().media = Some(media));
    assert_eq!(
        all.value("phone_status", json!({})),
        json!({ "paired": true, "name": "Phone", "connected": true, "battery_percent": 80, "charging": false,
            "media": { "volume": 30, "muted": false, "playing": true } })
    );
    all.change(|a| a.phone = None);
    assert_eq!(all.value("phone_status", json!({})), json!({ "paired": false }));
    for (name, values) in [
        ("ring_phone", json!({})),
        ("phone_media", json!({ "muted": true })),
        ("send_file_to_phone", json!({ "path": "C:\\a.txt" })),
    ] {
        all.change(|a| a.connected.clear());
        assert_eq!(all.no(name, values), "No phone is paired with this PC.");
    }
}

#[test]
fn ringing_the_phone_and_taking_the_call_back() {
    let all = all();
    assert_eq!(all.value("stop_ringing", json!({}))["done"], false, "nothing to take back");
    // Nobody picks it up, and the call waits.
    let no = all.call("ring_phone", json!({})).err().unwrap();
    assert!(no.words.starts_with("The phone has not answered"));
    assert_eq!(no.line.as_deref(), Some("tried to ring the phone"));
    let phone = PHONE;
    assert!(all.rig.controller.wait_ring(phone, 0, Duration::ZERO).unwrap().is_some());
    let done = all.call("stop_ringing", json!({})).ok().unwrap();
    assert_eq!(done.line.as_deref(), Some("asked to take back the call to the phone"));
    // It may have been heard in this very moment, and the PC cannot tell yet.
    assert!(done.value["note"].as_str().unwrap().contains("If the phone rings all the same"), "{}", done.value);
    assert_eq!(all.rig.controller.wait_ring(phone, 0, Duration::ZERO), Some(None), "the phone never hears of it");
    // Once a minute, whether it was heard or not.
    let no = all.call("ring_phone", json!({})).err().unwrap();
    assert_eq!((no.words.as_str(), no.line), ("The phone was rung less than a minute ago. Wait a minute.", None));
    assert_eq!(all.rig.controller.wait_ring(phone, 0, Duration::ZERO), Some(None), "it was not called");
    all.change(|a| a.later_ms = 59_999);
    assert!(all.no("ring_phone", json!({})).contains("less than a minute ago"));
    all.change(|a| a.later_ms = 60_000);
    // A phone that waits for calls rings, and then it is too late to take it back.
    std::thread::scope(|s| {
        let phone = s.spawn(|| {
            let number = all.rig.controller.wait_ring(phone, 0, Duration::from_secs(5)).unwrap().unwrap();
            all.rig.controller.wait_ring(phone, number, Duration::ZERO)
        });
        let done = all.value("ring_phone", json!({}));
        assert_eq!(done, json!({ "ringing": ["Phone"], "not_answered": [] }));
        phone.join().unwrap();
    });
    assert!(all.no("stop_ringing", json!({})).contains("stops with Stop on the phone"));
    all.change(|a| a.connected.clear());
    assert!(all.no("ring_phone", json!({})).starts_with("The phone is not connected"));
}

#[test]
fn what_the_phone_plays() {
    let all = all();
    assert!(all.no("phone_media", json!({ "key": "next" })).starts_with("The phone is not connected"));
    let phone = PHONE;
    let controller = &all.rig.controller;
    controller.battery(phone, Some(Battery { percent: 80, charging: false }));
    controller.media_report(phone, PhoneMedia { volume: 50, muted: false, playing: true });
    let line = std::thread::scope(|s| {
        let phone = s.spawn(|| {
            let mut got = Vec::new();
            while got.len() < 3 {
                got.extend(controller.media_wait(phone, Duration::from_secs(5), &|| false).unwrap());
            }
            got
        });
        // The phone has to be waiting.
        wait_until(|| controller.phone_sound().is_some_and(|s| s.reachable));
        let line = all.line("phone_media", json!({ "key": "previous", "percent": 20, "muted": false }));
        let wanted =
            [MediaAction::SetVolume { percent: 20 }, MediaAction::SetMuted { muted: false }, MediaAction::Previous];
        assert_eq!(phone.join().unwrap(), wanted);
        line
    });
    assert_eq!(line, "set the phone's volume to 20 and unmuted the phone's media and went back a track on the phone");
}

/// Status, music and files of Claude are the same device, also while another one plays.
#[test]
fn a_press_is_for_the_device_that_the_person_chose() {
    let all = all();
    let (phone, tablet) = (PHONE, Fingerprint([2; 32]));
    let controller = &all.rig.controller;
    all.change(|a| a.phone.as_mut().unwrap().id = Some(phone));
    for device in [phone, tablet] {
        controller.media_report(device, PhoneMedia { volume: 50, muted: false, playing: device == tablet });
        controller.media_wait(device, Duration::ZERO, &|| false);
    }
    all.line("phone_media", json!({ "key": "next" }));
    assert_eq!(controller.media_wait(tablet, Duration::ZERO, &|| false), Some(vec![]));
    assert_eq!(controller.media_wait(phone, Duration::ZERO, &|| false), Some(vec![MediaAction::Next]));
}

#[cfg(windows)]
#[test]
fn a_file_goes_to_the_phone_only_if_it_is_an_ordinary_one() {
    let all = all();
    let folder = all.rig.folder();
    let make = |name: &str| {
        let path = folder.join(name);
        std::fs::write(&path, b"x").unwrap();
        json!({ "path": path.to_str().unwrap() })
    };
    assert_eq!(all.line("send_file_to_phone", make("photo.jpg")), "sent photo.jpg to the phone");
    let sent = || all.rig.app.0.lock().unwrap().sent.clone();
    assert_eq!(sent(), [folder.join("photo.jpg")]);
    // Under the name it has, and without what turns the text around or hides in it.
    make("photo two.jpg");
    let asked = json!({ "path": folder.join("PHOTO two.JPG").to_str().unwrap() });
    assert_eq!(all.line("send_file_to_phone", asked), "sent photo two.jpg to the phone");
    let odd = make("h\u{2028}o\u{2029}l\u{61c}i\u{202e}d\u{2066}a\u{200b}y\u{200f}.jpg");
    assert_eq!(all.line("send_file_to_phone", odd), "sent holiday.jpg to the phone");
    all.rig.app.0.lock().unwrap().sent.truncate(1);
    // What was tried is in the list on the PC.
    let no = all.call("send_file_to_phone", make("id_rsa")).err().unwrap();
    assert_eq!(no.line.as_deref(), Some("asked to send id_rsa to the phone; it was not sent"));
    assert!(!no.words.contains("id_rsa"));
    all.no("send_file_to_phone", json!({ "path": folder.to_str().unwrap() }));
    all.no("send_file_to_phone", json!({ "path": r"\\My-NAS\a\b.txt" }));
    all.no("send_file_to_phone", json!({ "path": folder.join("not there.txt").to_str().unwrap() }));
    all.change(|a| a.own = vec![folder.clone()]);
    all.no("send_file_to_phone", make("photo.jpg"));
    all.change(|a| (a.own, a.sync) = (vec![], false));
    assert!(all.no("send_file_to_phone", make("photo.jpg")).contains("clipboard sync"));
    assert_eq!(sent().len(), 1);
}

#[test]
fn the_clipboard_history_gives_words_only_and_no_private_ones() {
    let all = all();
    assert_eq!(all.no("search_clipboard", json!({})), "The clipboard history is not open now.");
    let mut store = all.rig.store();
    let mut add =
        |content, private, minutes: u64| store.add(Capture { content, private }, NOW - minutes * 60_000).unwrap();
    add(text("the address of the bakery"), false, 50);
    add(text("hunter2 the password"), true, 40);
    add(Content::Files { paths: vec![r"C:\the list.txt".into()], bytes: 5 }, false, 30);
    add(text(&format!("the long one {}", "\u{e4}".repeat(30_000))), false, 20);
    for i in 0..30 {
        add(text(&format!("number {i}")), false, 10);
    }
    all.change(|a| a.store = Some(store));

    let found = all.value("search_clipboard", json!({ "text": "THE" }))["texts"].clone();
    let found = found.as_array().unwrap();
    assert_eq!(found.len(), 2, "not the private one, and not the file");
    assert!(found[0]["beginning"].as_str().unwrap().starts_with("the long one"), "the newest first");
    assert_eq!(found[1]["beginning"], "the address of the bakery");
    assert_eq!((&found[1]["copied_minutes_ago"], &found[1]["copied_on"]), (&json!(50), &json!("pc")));
    assert_eq!(all.value("search_clipboard", json!({}))["texts"].as_array().unwrap().len(), 20, "at most 20");
    assert_eq!(all.value("search_clipboard", json!({ "most": 3 }))["texts"].as_array().unwrap().len(), 3);
    assert_eq!(all.value("search_clipboard", json!({ "text": "hunter2" })), json!({ "texts": [] }));

    let bakery = all.value("read_clipboard_item", json!({ "id": found[1]["id"] }));
    assert_eq!(bakery, json!({ "text": "the address of the bakery", "whole": true }));
    let long = all.value("read_clipboard_item", json!({ "id": found[0]["id"] }));
    assert_eq!((long["text"].as_str().unwrap().chars().count(), &long["whole"]), (20_000, &json!(false)));
    // The private one and the file cannot be read either, whoever guesses their ids.
    let ids: Vec<String> = {
        let app = all.rig.app.0.lock().unwrap();
        let page = app.store.as_ref().unwrap().list(tether_clip::Tab::History, "", 0, 100);
        page.items.iter().filter(|i| i.private || i.kind != tether_clip::Kind::Text).map(|i| i.id.clone()).collect()
    };
    assert_eq!(ids.len(), 2);
    for id in ids.iter().map(String::as_str).chain(["x", "..\\..\\key"]) {
        assert!(all.no("read_clipboard_item", json!({ "id": id })).starts_with("There is no such text"));
    }
    // The list on the PC never says what was looked for or read.
    assert_eq!(all.line("search_clipboard", json!({ "text": "bakery" })), "looked through the clipboard history");
    assert_eq!(all.line("read_clipboard_item", json!({ "id": found[1]["id"] })), "read a copied text");
}

mod timer_and_switches {
    use tether_link::{Command, TimerAction};
    use tether_mcp::desk::{Desk, Switches};
    use tether_mcp::wire::Answer;

    use super::*;

    const ALL: Switches = Switches { on: true, power: true, clipboard: true };
    const CANCELLED: &str = "Claude's timer was cancelled: Power is off for Claude";

    struct Whole {
        rig: Pretend,
        desk: Desk,
    }

    fn whole() -> Whole {
        let rig = pretend(FakeMachine::default());
        let desk = Desk::new(rig.work(), || {});
        desk.set_switches(ALL);
        Whole { rig, desk }
    }

    impl Whole {
        fn claude_sets(&self, minutes: u32) {
            let line =
                json!({ "ask": "call", "name": "set_timer", "values": { "minutes": minutes, "then": "shut_down" } });
            let answer = self.desk.answer(line.to_string().as_bytes(), None, &|| false);
            assert!(matches!(answer, Answer::Done { .. }), "{answer:?}");
        }
        fn minutes(&self) -> Option<u32> {
            self.rig.controller.state().timer.map(|t| t.total_secs / 60)
        }
        fn newest(&self) -> String {
            self.desk.lines()[0].words.clone()
        }
    }

    #[test]
    fn claudes_timer_ends_with_either_switch_and_the_list_says_so() {
        for off in [Switches { power: false, ..ALL }, Switches { on: false, ..ALL }, Switches::default()] {
            let all = whole();
            all.claude_sets(30);
            assert_eq!(all.newest(), "Claude set a timer: shut down in 30 minutes");
            all.desk.set_switches(Switches { clipboard: false, ..ALL });
            assert_eq!(all.minutes(), Some(30), "that switch has nothing to do with it");
            all.desk.set_switches(off);
            assert_eq!(all.minutes(), None, "{off:?}");
            assert_eq!(all.newest(), CANCELLED);
            // Once, not each time that the settings are looked at.
            let before = all.desk.lines().len();
            all.desk.set_switches(off);
            assert_eq!(all.desk.lines().len(), before);
        }
    }

    #[test]
    fn a_timer_of_the_phone_stays() {
        let phone_sets = |all: &Whole| {
            all.rig.controller.run(&Command::StartTimer { minutes: 20, then: TimerAction::Sleep }).unwrap();
        };
        let all = whole();
        phone_sets(&all);
        all.desk.set_switches(Switches::default());
        assert_eq!(all.minutes(), Some(20), "never Claude's");
        assert!(all.desk.lines().is_empty());

        let all = whole();
        all.claude_sets(30);
        phone_sets(&all);
        all.desk.set_switches(Switches::default());
        assert_eq!(all.minutes(), Some(20), "the phone's took the place of Claude's");
        assert!(!all.newest().contains("cancelled"));

        let all = whole();
        phone_sets(&all);
        all.claude_sets(30);
        all.claude_sets(40);
        all.desk.set_switches(Switches::default());
        assert_eq!(all.minutes(), None, "the last one was Claude's");
    }

    /// Claude Code does not ask before it, so it must never reach the person's own timer.
    #[test]
    fn claude_cancels_only_a_timer_that_claude_set() {
        let all = whole();
        let ask = || {
            let line = json!({ "ask": "call", "name": "cancel_timer", "values": {} });
            match all.desk.answer(line.to_string().as_bytes(), None, &|| false) {
                Answer::Done { value } => value,
                other => panic!("{other:?}"),
            }
        };
        all.rig.controller.run(&Command::StartTimer { minutes: 20, then: TimerAction::Sleep }).unwrap();
        let no = ask();
        assert_eq!(no["done"], false);
        assert!(no["why"].as_str().unwrap().contains("not Claude"), "{no}");
        assert_eq!((all.minutes(), all.desk.lines().len()), (Some(20), 0), "never Claude's");
        all.claude_sets(30);
        all.rig.controller.run(&Command::StartTimer { minutes: 20, then: TimerAction::Sleep }).unwrap();
        assert_eq!((ask()["done"].clone(), all.minutes()), (json!(false), Some(20)), "it took the place of Claude's");
        all.claude_sets(30);
        assert_eq!((ask()["done"].clone(), all.minutes()), (json!(true), None));
    }

    #[test]
    fn muting_and_unmuting_never_go_into_a_line_with_a_level() {
        let words = |calls: &[(&str, Json)]| -> Vec<String> {
            let pc = FakeMachine::default();
            pc.pc().sessions = Some(vec![sound("music"), sound("game")]);
            let rig = pretend(pc);
            let desk = Desk::new(rig.work(), || {});
            desk.set_switches(ALL);
            let apps = rig.work().carry(Call::PcStatus).ok().unwrap().value["app_volumes"].clone();
            for (name, values) in calls {
                let mut values = values.clone();
                if let Some(app) = apps.as_array().unwrap().iter().find(|a| a["name"] == values["id"]) {
                    values["id"] = app["id"].clone();
                }
                let line = json!({ "ask": "call", "name": name, "values": values });
                let answer = desk.answer(line.to_string().as_bytes(), None, &|| false);
                assert!(matches!(answer, Answer::Done { .. }), "{name}: {answer:?}");
            }
            desk.lines().into_iter().map(|l| l.words).collect()
        };
        let set = |percent: u8| ("set_mic", json!({ "percent": percent }));
        let mute = |muted: bool| ("set_mic", json!({ "muted": muted }));
        assert_eq!(
            words(&[mute(false), set(55), set(56), mute(true), mute(false)]),
            [
                "Claude unmuted the microphone, 2 times",
                "Claude muted the microphone",
                "Claude set the microphone to 56, the last of 2 like it",
            ]
        );
        let both = |percent: u8, muted: bool| ("set_mic", json!({ "percent": percent, "muted": muted }));
        assert_eq!(
            words(&[both(40, false), both(41, false), set(55), both(42, true), set(56)]),
            [
                "Claude set the microphone to 56, the last of 2 like it",
                "Claude set the microphone to 42 and muted the microphone",
                "Claude set the microphone to 41 and unmuted the microphone, the last of 2 like it",
            ]
        );
        let app = |name: &str, values: Json| {
            let mut values = values;
            values["id"] = name.into();
            ("set_app_volume", values)
        };
        let lines = words(&[
            app("music", json!({ "muted": true })),
            app("game", json!({ "muted": true })),
            app("game", json!({ "percent": 20 })),
        ]);
        assert_eq!(lines, ["Claude set the volume of game to 20", "Claude muted game", "Claude muted music"]);
    }

    #[test]
    fn the_running_timer_is_shown_whatever_its_age_and_the_lines() {
        let all = whole();
        assert_eq!(all.desk.timer(), None);
        all.claude_sets(180);
        let timer = all.desk.timer().unwrap();
        assert_eq!((timer.then, timer.at), ("shut down", NOW + 180 * 60_000));
        *all.rig.clock.lock().unwrap() += Duration::from_secs(179 * 60);
        assert_eq!(all.desk.timer(), Some(timer), "nearly three hours later");
        *all.rig.clock.lock().unwrap() += Duration::from_secs(60);
        wait_until(|| !all.rig.pc.done().is_empty());
        assert_eq!(all.desk.timer(), None, "it ran out");
    }

    #[test]
    fn the_person_cancels_the_timer_that_is_shown_and_no_other() {
        let phone_sets = |all: &Whole| {
            all.rig.controller.run(&Command::StartTimer { minutes: 20, then: TimerAction::Sleep }).unwrap();
        };
        let all = whole();
        all.claude_sets(30);
        let shown = all.desk.timer().unwrap().number;
        assert!(all.desk.cancel_timer(shown));
        assert_eq!((all.minutes(), all.desk.timer()), (None, None));
        assert_eq!(all.newest(), "You cancelled Claude's timer");
        assert_eq!(all.desk.switches(), ALL, "the switches stay as they are");
        let before = all.desk.lines().len();
        assert!(!all.desk.cancel_timer(shown), "it is gone already");
        assert_eq!(all.desk.lines().len(), before);

        // Claude set another one between the look and the press.
        all.claude_sets(30);
        let shown = all.desk.timer().unwrap().number;
        all.claude_sets(40);
        assert!(!all.desk.cancel_timer(shown));
        assert_eq!(all.minutes(), Some(40));
        let shown = all.desk.timer().unwrap().number;
        phone_sets(&all);
        assert_eq!(all.desk.timer(), None, "a timer of the phone is not Claude's");
        for number in 0..=shown + 1 {
            assert!(!all.desk.cancel_timer(number));
        }
        assert_eq!(all.minutes(), Some(20));
    }
}
