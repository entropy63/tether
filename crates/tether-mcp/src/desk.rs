//! The running Tether's side of the pipe: every question from there is taken as if a
//! stranger had typed it. The switches, the limits and the values are checked here.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{json, Map, Value as Json};
use tether_actions::{find, Action, Call, Effect, Refused, Switch, ACTIONS};

use crate::lines::{Kind, Like, Line, Lines};
use crate::wire::{Answer, Ask};

/// Most calls in one second, all Claudes together.
pub const CALLS_A_SECOND: usize = 5;
/// Most calls at work at once; also those that take too long and are no longer waited for.
pub const MAX_AT_WORK: usize = 4;
/// A call is answered after this, done or not.
pub const LONGEST: Duration = Duration::from_secs(10);
/// How often a waiting call looks whether it is still wanted.
const LOOK: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Switches {
    /// "Let Claude use Tether".
    pub on: bool,
    /// "Power too".
    pub power: bool,
    /// "Clipboard history too".
    pub clipboard: bool,
}

impl Switches {
    pub fn allow(&self, switch: Switch) -> bool {
        self.on
            && match switch {
                Switch::Use => true,
                Switch::Power => self.power,
                Switch::Clipboard => self.clipboard,
            }
    }
}

/// A call that was carried out.
pub struct Done {
    /// Plain values for Claude.
    pub value: Json,
    /// What was done, after the word "Claude", for the list on the PC. `None`: only looked.
    pub line: Option<String>,
}

/// A call that was not carried out.
pub struct No {
    pub words: String,
    /// For the list on the PC, when the person should know that it was tried.
    pub line: Option<String>,
}

impl From<&str> for No {
    fn from(words: &str) -> Self {
        No { words: words.into(), line: None }
    }
}

/// A timer of Claude's that is running, for the page on the PC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Timer {
    /// Cancelling names it, so that it is never another one.
    pub number: u64,
    /// "shut down" or "sleep".
    pub then: &'static str,
    /// When, in milliseconds since 1970.
    pub at: u64,
}

/// Carries calls out. Every value in the call is within the limits of the list.
pub trait Works: Send + Sync + 'static {
    fn carry(&self, call: Call) -> Result<Done, No>;

    /// Power is not allowed any more: end what a call started and what would still happen.
    /// The whole sentence for the list on the PC, if there was something.
    fn power_off(&self) -> Option<&'static str> {
        None
    }

    /// The timer that a call set, while it is the one that runs.
    fn timer(&self) -> Option<Timer> {
        None
    }

    /// Cancel that timer. `false`: it is not running any more, and nothing was touched.
    fn cancel_timer(&self, _number: u64) -> bool {
        false
    }
}

struct Inner {
    works: Box<dyn Works>,
    switches: Mutex<Switches>,
    /// When the last calls came.
    calls: Mutex<VecDeque<Instant>>,
    at_work: AtomicUsize,
    lines: Mutex<Lines>,
    /// Told after a new line, and when nobody can reach the desk any more.
    heard: Box<dyn Fn() + Send + Sync>,
    longest: Duration,
}

/// Cheap to clone: all of them are the same desk.
#[derive(Clone)]
pub struct Desk(Arc<Inner>);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Where a line belongs in the list of what Claude did, and the mark of those it is like.
/// Only where nothing is lost with the words of the others: never a name of what was opened
/// or sent, and never a timer. `muting` as [`muting`] gives it: a line about it never goes
/// into one that says nothing of it, or the person would not see that the microphone is open.
fn place(action: &Action, muting: Option<(bool, bool)>, done: bool) -> (Kind, Option<Like>) {
    match (action.switch, action.id) {
        (Switch::Power, _) => (Kind::Power, None),
        (Switch::Clipboard, _) => (Kind::Clipboard, None),
        (Switch::Use, "send_file_to_phone") if done => (Kind::SentFile, None),
        (Switch::Use, "send_file_to_phone") => (Kind::RefusedFile, Some((action.id, None))),
        (Switch::Use, "open_app" | "ring_phone" | "stop_ringing") => (Kind::Rest, None),
        (Switch::Use, _) => match muting {
            None => (Kind::Rest, Some((action.id, None))),
            Some((muted, true)) if done => (Kind::Rest, Some((action.id, Some(muted)))),
            // Nothing else, or only a part of it was done.
            Some(_) => (Kind::Rest, None),
        },
    }
}

/// Whether a call mutes or unmutes something, and whether it does more than that.
fn muting(call: &Call) -> Option<(bool, bool)> {
    match call {
        Call::SetVolume { percent, muted }
        | Call::SetMic { percent, muted }
        | Call::SetAppVolume { percent, muted, .. } => muted.map(|m| (m, percent.is_some())),
        Call::PhoneMedia { key, percent, muted } => muted.map(|m| (m, percent.is_some() || key.is_some())),
        _ => None,
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The tool as MCP describes it.
pub fn tool(action: &Action) -> Json {
    let (reads, destroys, again) = match action.effect {
        Effect::Reads => (true, false, true),
        Effect::Changes { again } => (false, false, again),
        Effect::Destroys => (false, true, false),
    };
    let mut tool = json!({
        "name": action.id,
        "title": action.title,
        "description": action.about,
        "inputSchema": action.schema(),
        "annotations": {
            "title": action.title,
            "readOnlyHint": reads,
            "destructiveHint": destroys,
            "idempotentHint": again,
            // All of it stays between this PC and the person's own phone.
            "openWorldHint": false,
        },
    });
    if action.asks {
        // Claude Code then shows its question at every call, whatever was allowed before.
        tool["_meta"] = json!({ "anthropic/requiresUserInteraction": true });
    }
    tool
}

fn how_to_allow(switch: Switch) -> &'static str {
    match switch {
        Switch::Use => {
            "Claude may not use Tether. It is allowed in Tether's settings on the PC, on the page Claude, with \
             \"Let Claude use Tether\"."
        }
        Switch::Power => {
            "Claude may not lock the PC, let it sleep, restart it or shut it down. It is allowed in Tether's settings \
             on the PC, on the page Claude, with \"Power too\"."
        }
        Switch::Clipboard => {
            "Claude may not read the clipboard history. It is allowed in Tether's settings on the PC, on the page \
             Claude, with \"Clipboard history too\"."
        }
    }
}

impl Desk {
    pub fn new(works: impl Works, heard: impl Fn() + Send + Sync + 'static) -> Self {
        Self::with_longest(works, heard, LONGEST)
    }

    /// `longest` so that a test need not wait for it.
    pub fn with_longest(works: impl Works, heard: impl Fn() + Send + Sync + 'static, longest: Duration) -> Self {
        Self(Arc::new(Inner {
            works: Box::new(works),
            switches: Mutex::default(),
            calls: Mutex::default(),
            at_work: AtomicUsize::new(0),
            lines: Mutex::default(),
            heard: Box::new(heard),
            longest,
        }))
    }

    pub fn switches(&self) -> Switches {
        *lock(&self.0.switches)
    }

    /// Counts from the next call on, also for a Claude that is connected. Every change comes
    /// through here, whoever made it. What Claude started with "Power too" ends with it.
    pub fn set_switches(&self, switches: Switches) {
        *lock(&self.0.switches) = switches;
        self.end_power();
    }

    /// Nothing of Claude's goes on in the PC's power while that is not allowed.
    fn end_power(&self) {
        if self.switches().allow(Switch::Power) {
            return;
        }
        if let Some(sentence) = self.0.works.power_off() {
            self.note((Kind::Power, None), sentence.into());
        }
    }

    /// The last things done, the newest first.
    pub fn lines(&self) -> Vec<Line> {
        lock(&self.0.lines).shown(now())
    }

    /// Claude's timer while it runs, whatever is in the list.
    pub fn timer(&self) -> Option<Timer> {
        self.0.works.timer()
    }

    /// The person cancels Claude's timer with this number, whatever the switches say.
    pub fn cancel_timer(&self, number: u64) -> bool {
        let done = self.0.works.cancel_timer(number);
        if done {
            self.note((Kind::Power, None), "You cancelled Claude's timer".into());
        }
        done
    }

    /// The tools of the switches that are on, always in the same order.
    pub fn tools(&self) -> Vec<Json> {
        let switches = self.switches();
        ACTIONS.iter().filter(|a| switches.allow(a.switch)).map(tool).collect()
    }

    /// Answer one line from the pipe. `news` goes with the list of tools; `gone` says that
    /// nobody waits for the answer any more.
    pub fn answer(&self, line: &[u8], news: Option<String>, gone: &dyn Fn() -> bool) -> Answer {
        match serde_json::from_slice::<Ask>(line) {
            Err(_) => Answer::refused("Tether did not understand that."),
            Ok(Ask::Tools) if !self.switches().on => Answer::refused(how_to_allow(Switch::Use)),
            Ok(Ask::Tools) => Answer::Tools { tools: self.tools(), news },
            Ok(Ask::Call { name, values }) => self.call(&name, &values, gone),
        }
    }

    fn may_come(&self) -> bool {
        let now = Instant::now();
        let mut calls = lock(&self.0.calls);
        while calls.front().is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(1)) {
            calls.pop_front();
        }
        let room = calls.len() < CALLS_A_SECOND;
        if room {
            calls.push_back(now);
        }
        room
    }

    fn call(&self, name: &str, values: &Map<String, Json>, gone: &dyn Fn() -> bool) -> Answer {
        let Some(action) = find(name) else { return Answer::Unknown };
        if !self.switches().allow(action.switch) {
            return Answer::refused(how_to_allow(action.switch));
        }
        if !self.may_come() {
            return Answer::refused("That is too much at once: at most 5 calls a second. Wait a second and try again.");
        }
        let call = match Call::read(name, values) {
            Ok(call) => call,
            Err(Refused::Unknown) => return Answer::Unknown,
            Err(Refused::Value(words)) => return Answer::Refused { words },
        };
        if self.0.at_work.fetch_add(1, Ordering::SeqCst) >= MAX_AT_WORK {
            self.0.at_work.fetch_sub(1, Ordering::SeqCst);
            return Answer::refused("Tether is still busy with earlier calls. Try again in a moment.");
        }
        let muting = muting(&call);
        // On a thread of its own: Windows can hang, and the answer must come all the same.
        let (sender, done) = mpsc::channel();
        let desk = self.clone();
        let started = std::thread::Builder::new().name("claude-call".into()).spawn(move || {
            // The switch may have gone off since.
            let result = if desk.switches().allow(action.switch) {
                desk.0.works.carry(call)
            } else {
                Err(how_to_allow(action.switch).into())
            };
            let (answer, line) = match result {
                Ok(Done { value, line }) => (Answer::Done { value }, line.map(|l| (true, l))),
                Err(No { words, line }) => (Answer::Refused { words }, line.map(|l| (false, l))),
            };
            desk.0.at_work.fetch_sub(1, Ordering::SeqCst);
            if let Some((done, words)) = line {
                desk.note(place(action, muting, done), format!("Claude {words}"));
            }
            // The switch went off while this was at work: it ran before there was anything
            // to end.
            if action.switch == Switch::Power {
                desk.end_power();
            }
            let _ = sender.send(answer);
        });
        if started.is_err() {
            self.0.at_work.fetch_sub(1, Ordering::SeqCst);
            return Answer::refused("The PC has no room for that now. Try again in a moment.");
        }
        let until = Instant::now() + self.0.longest;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match done.recv_timeout(left.min(LOOK)) {
                Ok(answer) => return answer,
                Err(RecvTimeoutError::Disconnected) => return Answer::refused("That did not work."),
                Err(RecvTimeoutError::Timeout) if gone() => return Answer::refused(how_to_allow(Switch::Use)),
                Err(RecvTimeoutError::Timeout) if left.is_zero() => {
                    return Answer::refused(
                        "The PC took too long to answer. It may still happen: look before you try again.",
                    )
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    fn note(&self, (kind, like): (Kind, Option<Like>), sentence: String) {
        lock(&self.0.lines).add(kind, like, sentence, now());
        self.tell();
    }

    /// Something on the page is not as it was.
    pub fn tell(&self) {
        (self.0.heard)();
    }
}
