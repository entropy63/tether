//! The running Tether's rules, with a pretend that carries the calls out.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value as Json};
use tether_actions::{Call, Switch, ACTIONS};
use tether_mcp::desk::{Desk, Done, No, Switches, Works, CALLS_A_SECOND, MAX_AT_WORK};
use tether_mcp::lines::MAX_LINES;
use tether_mcp::wire::{Answer, MAX_ANSWER};

const ALL: Switches = Switches { on: true, power: true, clipboard: true };
const ONLY: Switches = Switches { on: true, power: false, clipboard: false };

#[derive(Clone, Default)]
struct Pretend {
    calls: Arc<Mutex<Vec<&'static str>>>,
    /// Calls do not return while this is set.
    stuck: Arc<AtomicBool>,
    /// The line for the list on the PC is numbered.
    number: Arc<AtomicUsize>,
    /// How often it was told that power is off.
    power_off: Arc<AtomicUsize>,
}

impl Works for Pretend {
    fn carry(&self, call: Call) -> Result<Done, No> {
        self.calls.lock().unwrap().push(call.id());
        while self.stuck.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        let n = self.number.fetch_add(1, Ordering::SeqCst);
        match call {
            Call::PcStatus => Ok(Done { value: json!({ "name": "My-PC" }), line: None }),
            Call::SendFile { path } if !path.contains("good") => {
                Err(No { words: "No.".into(), line: Some(format!("did not do thing {n}")) })
            }
            _ => Ok(Done { value: json!({ "done": true }), line: Some(format!("did thing {n}")) }),
        }
    }
    fn power_off(&self) -> Option<&'static str> {
        self.power_off.fetch_add(1, Ordering::SeqCst);
        None
    }
}

struct Rig {
    desk: Desk,
    pretend: Pretend,
    heard: Arc<AtomicUsize>,
}

fn rig(switches: Switches) -> Rig {
    let pretend = Pretend::default();
    let heard = Arc::new(AtomicUsize::new(0));
    let count = heard.clone();
    let hear = move || {
        count.fetch_add(1, Ordering::SeqCst);
    };
    let desk = Desk::with_longest(pretend.clone(), hear, Duration::from_millis(300));
    desk.set_switches(switches);
    Rig { desk, pretend, heard }
}

impl Rig {
    fn call(&self, name: &str, values: Json) -> Answer {
        let line = json!({ "ask": "call", "name": name, "values": values }).to_string();
        self.desk.answer(line.as_bytes(), None, &|| false)
    }
    /// As if a second had passed since the last call.
    fn calls(&self) -> Vec<&'static str> {
        self.pretend.calls.lock().unwrap().clone()
    }
}

fn words(answer: Answer) -> String {
    match answer {
        Answer::Refused { words } => words,
        other => panic!("{other:?}"),
    }
}

fn names(tools: &[Json]) -> Vec<&str> {
    tools.iter().map(|t| t["name"].as_str().unwrap()).collect()
}

/// Enough to be let through again.
fn a_second() {
    std::thread::sleep(Duration::from_millis(1010));
}

#[test]
fn a_tool_is_listed_only_with_its_switch() {
    let rig = rig(ONLY);
    let list = |switches| {
        rig.desk.set_switches(switches);
        rig.desk.tools()
    };
    let with = |switches: Switches| -> Vec<&str> {
        ACTIONS.iter().filter(|a| switches.allow(a.switch)).map(|a| a.id).collect()
    };
    assert_eq!(names(&list(ONLY)), with(ONLY));
    assert!(!names(&list(ONLY)).contains(&"power") && !names(&list(ONLY)).contains(&"search_clipboard"));
    assert_eq!(names(&list(Switches { power: true, ..ONLY }))[16..], ["power", "set_timer", "cancel_timer"]);
    assert_eq!(names(&list(Switches { clipboard: true, ..ONLY }))[16..], ["search_clipboard", "read_clipboard_item"]);
    assert_eq!(list(ALL).len(), ACTIONS.len());
    // The other two mean nothing without the first.
    assert!(list(Switches { on: false, ..ALL }).is_empty());
    let off = rig.desk.answer(br#"{"ask":"tools"}"#, None, &|| false);
    assert!(words(off).contains("Let Claude use Tether"));
}

#[test]
fn a_tool_says_what_it_does_to_the_pc() {
    let rig = rig(ALL);
    let tools = rig.desk.tools();
    let hints = |name: &str| {
        let tool = tools.iter().find(|t| t["name"] == name).unwrap();
        let h = |k: &str| tool["annotations"][k].as_bool().unwrap();
        (h("readOnlyHint"), h("destructiveHint"), h("idempotentHint"), h("openWorldHint"))
    };
    assert_eq!(hints("pc_status"), (true, false, true, false));
    assert_eq!(hints("set_volume"), (false, false, true, false));
    assert_eq!(hints("open_app"), (false, false, false, false));
    assert_eq!(hints("power"), (false, true, false, false));
    assert_eq!(hints("set_timer"), (false, true, false, false));
    for tool in &tools {
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert!(tool["title"].is_string() && tool["description"].is_string());
    }
}

#[test]
fn the_switch_counts_from_the_next_call_on() {
    let rig = rig(ALL);
    assert!(matches!(rig.call("power", json!({ "do": "lock" })), Answer::Done { .. }));
    rig.desk.set_switches(ONLY);
    assert!(words(rig.call("power", json!({ "do": "lock" }))).contains("\"Power too\""));
    assert!(words(rig.call("cancel_timer", json!({}))).contains("\"Power too\""));
    assert!(words(rig.call("search_clipboard", json!({}))).contains("\"Clipboard history too\""));
    rig.desk.set_switches(Switches::default());
    assert!(words(rig.call("pc_status", json!({}))).contains("\"Let Claude use Tether\""));
    assert_eq!(rig.calls(), ["power"], "nothing else was carried out");
}

/// It was let in, and only then the switch went: what it started must not go on.
#[test]
fn a_timer_that_is_just_being_set_does_not_slip_past_the_switch() {
    let rig = rig(ALL);
    rig.pretend.stuck.store(true, Ordering::SeqCst);
    std::thread::scope(|s| {
        let call = s.spawn(|| rig.call("set_timer", json!({ "minutes": 30, "then": "shut_down" })));
        while rig.calls().is_empty() {
            std::thread::sleep(Duration::from_millis(2));
        }
        rig.desk.set_switches(ONLY);
        assert_eq!(rig.pretend.power_off.load(Ordering::SeqCst), 1);
        rig.pretend.stuck.store(false, Ordering::SeqCst);
        call.join().unwrap();
    });
    assert_eq!(rig.pretend.power_off.load(Ordering::SeqCst), 2, "looked at again once it was done");
}

#[test]
fn a_question_that_makes_no_sense_is_refused() {
    let rig = rig(ALL);
    for line in [
        &b""[..],
        b"x",
        b"{}",
        b"[]",
        b"null",
        br#"{"ask":"settings"}"#,
        br#"{"ask":"call"}"#,
        b"\xff\xfe",
        br#"{"ask":"call","name":"pc_status","values":[]}"#,
        br#"{"ask":"call","name":"pc_status","as":"me"}"#,
    ] {
        let answer = rig.desk.answer(line, None, &|| false);
        assert_eq!(words(answer), "Tether did not understand that.", "{:?}", String::from_utf8_lossy(line));
    }
    assert_eq!(rig.call("run_program", json!({})), Answer::Unknown);
    assert_eq!(
        words(rig.call("set_volume", json!({ "percent": 101 }))),
        "percent has to be a whole number from 0 to 100."
    );
    assert!(rig.calls().is_empty());
}

#[test]
fn no_more_than_five_calls_a_second() {
    let rig = rig(ALL);
    let start = Instant::now();
    for _ in 0..CALLS_A_SECOND {
        assert!(matches!(rig.call("pc_status", json!({})), Answer::Done { .. }));
    }
    let more = rig.call("pc_status", json!({}));
    if start.elapsed() < Duration::from_millis(900) {
        assert!(words(more).starts_with("That is too much at once"));
        assert_eq!(rig.calls().len(), CALLS_A_SECOND);
        // Refused ones do not count, or a busy Claude would never be let in again.
        a_second();
        assert!(matches!(rig.call("pc_status", json!({})), Answer::Done { .. }));
    }
}

#[test]
fn a_call_that_hangs_is_answered_all_the_same_and_only_so_many_may_hang() {
    let rig = rig(ALL);
    rig.pretend.stuck.store(true, Ordering::SeqCst);
    let start = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..MAX_AT_WORK {
            s.spawn(|| assert!(words(rig.call("pc_status", json!({}))).starts_with("The PC took too long")));
        }
    });
    assert!(start.elapsed() < Duration::from_secs(2));
    a_second();
    assert!(words(rig.call("pc_status", json!({}))).contains("still busy"));
    assert_eq!(rig.calls().len(), MAX_AT_WORK);
    // They come back, and there is room again.
    rig.pretend.stuck.store(false, Ordering::SeqCst);
    a_second();
    assert!(matches!(rig.call("pc_status", json!({})), Answer::Done { .. }));
}

#[test]
fn nobody_waits_for_a_claude_that_has_gone() {
    let rig = rig(ALL);
    rig.pretend.stuck.store(true, Ordering::SeqCst);
    let start = Instant::now();
    let line = br#"{"ask":"call","name":"pc_status"}"#;
    rig.desk.answer(line, None, &|| true);
    assert!(start.elapsed() < Duration::from_millis(290));
    rig.pretend.stuck.store(false, Ordering::SeqCst);
}

#[test]
fn what_was_done_is_listed_the_newest_first_and_each_kind_in_its_place() {
    let rig = rig(ALL);
    let words = || -> Vec<String> { rig.desk.lines().into_iter().map(|l| l.words).collect() };
    let file = |path: &str| rig.call("send_file_to_phone", json!({ "path": path }));
    rig.call("pc_status", json!({}));
    assert!(words().is_empty(), "only looking is not in the list");
    rig.call("set_timer", json!({ "minutes": 30, "then": "shut_down" }));
    rig.call("set_timer", json!({ "minutes": 40, "then": "sleep" }));
    rig.call("search_clipboard", json!({}));
    file("C:\\good.txt");
    a_second();
    file("C:\\good too.txt");
    file("C:\\id_rsa");
    file("C:\\id_dsa");
    rig.call("set_volume", json!({ "percent": 30 }));
    rig.call("set_volume", json!({ "percent": 31 }));
    let kept =
        ["Claude did thing 5", "Claude did thing 4", "Claude did thing 3", "Claude did thing 2", "Claude did thing 1"];
    let first = ["Claude did thing 9, the last of 2 like it", "Claude did not do thing 7, the last of 2 like it"];
    assert_eq!(words(), [&first[..], &kept[..]].concat(), "timers and sent files keep a line each");
    assert_eq!(rig.heard.load(Ordering::SeqCst), 9);
    // Harmless things that are not alike take only their own places.
    for i in 0..MAX_LINES {
        if i % CALLS_A_SECOND == 0 {
            a_second();
        }
        rig.call("open_app", json!({ "id": "x" }));
    }
    let after = words();
    assert_eq!(after[0], format!("Claude did thing {}", MAX_LINES + 9));
    assert_eq!(after[MAX_LINES..], kept, "timer, clipboard and sent files stay");
    assert!(rig.desk.lines()[0].at > 1_700_000_000_000);
}

#[test]
fn a_person_has_to_agree_to_every_call_that_costs_something() {
    let rig = rig(ALL);
    let tools = rig.desk.tools();
    let asked: Vec<&str> = tools
        .iter()
        .filter(|t| t["_meta"] == json!({ "anthropic/requiresUserInteraction": true }))
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(asked, ["power", "set_timer", "search_clipboard", "read_clipboard_item"]);
    assert_eq!(tools.iter().filter(|t| t.get("_meta").is_some()).count(), asked.len());
}

#[test]
fn an_answer_is_one_line_and_never_too_long() {
    let done = |text: &str| Answer::Done { value: json!({ "text": text }) }.line();
    assert!(!done("two\nlines").contains('\n'));
    let long = done(&"x".repeat(MAX_ANSWER));
    assert!(long.len() < 100 && long.contains("too long"));
    assert!(matches!(serde_json::from_str(&long), Ok(Answer::Refused { .. })));
}

#[test]
fn every_switch_of_the_list_is_one_the_person_can_find() {
    let rig = rig(Switches::default());
    for action in ACTIONS {
        // Names the page and the switch as they are written on it.
        let said = words(rig.call(action.id, json!({})));
        assert!(said.contains("on the page Claude"), "{said}");
    }
    rig.desk.set_switches(ONLY);
    for action in ACTIONS.iter().filter(|a| a.switch != Switch::Use) {
        assert!(words(rig.call(action.id, json!({}))).contains(" too\""));
    }
}
