//! For CI on Windows: the real controller and the real PC behind a link server on
//! this machine only, driven one line at a time by `ci/input.ps1`.
//!
//! It really moves the mouse and types. Never run it on a PC in use. It sends no
//! command, so nothing sleeps, locks or shuts down.
//!
//! `input-probe <folder>` keeps its test keys in `<folder>` and answers each line
//! on its input with one line: `open`, `send <JSON events>`, `drop` (close the
//! connection), `state`, `stats` and `quit`.

use std::io::{BufRead, Write};
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use tether_control::{Controller, Hooks, SystemMachine};
use tether_link::client::{self, PcRecord};
use tether_link::server::{Server, ServerOptions};
use tether_link::types::InputEvent;
use tether_link::{CommandError, Identity, PhoneStore, Session};

struct App;

impl Hooks for App {
    fn phone_audio_paused(&self) -> Option<bool> {
        None
    }
    fn set_phone_audio_paused(&self, _paused: bool) -> Result<(), CommandError> {
        Err(CommandError::Unavailable)
    }
    fn approve_pairing(&self, _name: &str) -> bool {
        // Only this program's own pretend phone can reach it.
        true
    }
}

fn answer(line: &str, phone: &Identity, record: &PcRecord, session: &mut Option<Session>) -> Result<String, String> {
    let (command, rest) = line.split_once(' ').unwrap_or((line, ""));
    let failed = |e: client::LinkError| format!("{e:?}");
    if command == "open" {
        *session = Some(Session::open(phone, record).map_err(failed)?);
        return Ok(String::new());
    }
    if command == "drop" {
        *session = None;
        return Ok(String::new());
    }
    let session = session.as_mut().ok_or("not connected")?;
    match command {
        "send" => {
            let events: Vec<InputEvent> = serde_json::from_str(rest).map_err(|_| "bad events")?;
            let blocked = session.input(events).map_err(failed)?;
            serde_json::to_value(blocked).map(|v| v.as_str().unwrap_or("none").to_string()).map_err(|e| e.to_string())
        }
        "state" => {
            let state = session.state().map_err(failed)?;
            Ok(format!("input={} stats={}", state.input, state.stats))
        }
        "stats" => {
            let started = Instant::now();
            let stats = session.stats().map_err(failed)?;
            let json = serde_json::to_string(&stats).map_err(|e| e.to_string())?;
            Ok(format!("{} {json}", started.elapsed().as_millis()))
        }
        _ => Err("unknown".into()),
    }
}

fn run(folder: PathBuf) -> Result<(), String> {
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let phones = folder.join("phones.json");
    let _ = std::fs::remove_file(&phones);
    let controller = Arc::new(Controller::new(SystemMachine::default(), App, folder.join("control.json")));
    let store = Arc::new(Mutex::new(PhoneStore::load(phones)));
    let identity = Identity::generate()?;
    let options = ServerOptions { port: 0, discovery_port: 0, loopback_only: true };
    let server = Server::start(options, &identity, store, controller)?;
    let phone = Identity::generate()?;
    let code = server.open_pairing(vec![Ipv4Addr::LOCALHOST])?;
    let record = client::pair(&phone, &code.to_text(), "CI phone").map_err(|e| format!("{e:?}"))?;
    let mut session = Some(Session::open(&phone, &record).map_err(|e| format!("{e:?}"))?);

    let mut out = std::io::stdout();
    let mut say = |line: String| {
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    };
    say("ready".into());
    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let line = line.trim_start_matches('\u{feff}').trim();
        if line == "quit" {
            break;
        }
        match answer(line, &phone, &record, &mut session) {
            Ok(said) => say(format!("ok {said}")),
            Err(e) => say(format!("err {e}")),
        }
    }
    Ok(())
}

fn main() {
    let Some(folder) = std::env::args_os().nth(1) else {
        eprintln!("usage: input-probe <folder>");
        std::process::exit(2);
    };
    if let Err(e) = run(folder.into()) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
