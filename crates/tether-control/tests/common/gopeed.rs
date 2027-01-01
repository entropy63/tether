//! A pretend Gopeed Custom that answers as its door does. No pipe, no program: nothing here
//! touches the one of this PC.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tether_control::gopeed::{is_same, Gopeed, OpenNo, Program, Stream};
use tether_link::downloads::Why;

pub const EXE: &str = r"D:\Tools\Gopeed Custom\gopeed.exe";

/// How it answers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Fine,
    /// Takes the question, and says nothing.
    Dead,
    /// Never stops talking, without an end of a line.
    Babbles,
    /// Says more than it was asked.
    Twice,
    /// Something that is no JSON.
    Broken,
    /// A newer version of its messages.
    Newer,
    /// Closes the pipe in the place of an answer.
    HangsUp,
}

pub struct Door {
    /// It runs, and its pipe is open.
    pub open: bool,
    /// It runs, with or without the pipe.
    pub runs: bool,
    /// All places are taken so many times more.
    pub busy: u32,
    /// The program behind the pipe.
    pub program: PathBuf,
    /// Where one is on the disk.
    pub on_disk: Vec<PathBuf>,
    pub installed: Option<PathBuf>,
    pub start: Result<(), Why>,
    /// What was started.
    pub started: Vec<PathBuf>,
    pub mood: Mood,
    /// So long each answer takes.
    pub slow: Duration,
    /// Its list never comes to an end.
    pub endless: bool,
    /// It can take an unfinished one off the list and keep what has arrived. `false`: one of before,
    /// which does not say anything of it.
    pub can_keep: bool,
    /// Every question that was asked, and how often the pipe was opened.
    pub asked: Vec<Value>,
    pub opened: u32,
    /// Connections open now, and the most there ever were.
    pub lines: (u32, u32),
    pub wrote: u64,
    /// Rows in one answer.
    pub part: usize,
    /// How a look stands.
    pub looks: BTreeMap<String, Value>,
    pub look: Value,
    /// Refuse this action with this code.
    pub refuse: Option<(&'static str, &'static str)>,
    run: u32,
    counter: u64,
    rows: Vec<(Value, u64)>,
    gone: Vec<(String, u64)>,
    after: Value,
    made: u32,
}

#[derive(Clone)]
pub struct Pretend(Arc<Mutex<Door>>);

pub fn row(id: &str, name: &str, state: &str) -> Value {
    json!({ "id": id, "name": name, "state": state, "size": 1000, "done": 100, "files": 1, "added": 5 })
}

impl Default for Pretend {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Door {
            open: true,
            runs: true,
            busy: 0,
            program: EXE.into(),
            on_disk: vec![EXE.into()],
            installed: Some(EXE.into()),
            start: Ok(()),
            started: Vec::new(),
            mood: Mood::Fine,
            slow: Duration::ZERO,
            endless: false,
            can_keep: true,
            asked: Vec::new(),
            opened: 0,
            lines: (0, 0),
            wrote: 0,
            part: 200,
            looks: BTreeMap::new(),
            look: json!({ "state": "looking" }),
            refuse: None,
            run: 1,
            counter: 0,
            rows: Vec::new(),
            gone: Vec::new(),
            after: json!({ "can": true, "action": "nothing", "phase": "off", "seconds": 0, "paused": 0, "failed": false }),
            made: 0,
        })))
    }
}

fn quiet(row: &Value) -> bool {
    row["state"] == "finished" && row["uploading"] != true && row["unpack"]["state"] != "running"
}

impl Pretend {
    pub fn door(&self) -> MutexGuard<'_, Door> {
        self.0.lock().unwrap()
    }
    /// A download is new, or not as it was.
    pub fn put(&self, row: Value) {
        self.door().put(row);
    }
    /// Change one field.
    pub fn set(&self, id: &str, field: &str, value: Value) {
        self.door().set(id, field, value);
    }
    pub fn take(&self, id: &str) {
        self.door().take(id);
    }
    /// It ends, and is there again.
    pub fn restart(&self) {
        self.door().run += 1;
    }
    /// How often this was asked.
    pub fn count(&self, what: &str) -> usize {
        self.door().asked.iter().filter(|q| q["do"] == what).count()
    }
}

impl Door {
    fn put(&mut self, row: Value) {
        self.counter += 1;
        self.wrote += 8192;
        self.rows.retain(|(r, _)| r["id"] != row["id"]);
        self.rows.push((row, self.counter));
    }
    fn set(&mut self, id: &str, field: &str, value: Value) {
        let mut row = self.row(id).expect("no such download");
        row[field] = value;
        self.put(row);
    }
    fn take(&mut self, id: &str) {
        self.counter += 1;
        self.rows.retain(|(r, _)| r["id"] != id);
        self.gone.push((id.into(), self.counter));
    }
    fn row(&self, id: &str) -> Option<Value> {
        self.rows.iter().find(|(r, _)| r["id"] == id).map(|(r, _)| r.clone())
    }
    fn finished(&self) -> Vec<Value> {
        let mut rows: Vec<Value> = self.rows.iter().map(|r| r.0.clone()).filter(|r| r["state"] == "finished").collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r["finished"].as_u64()));
        rows
    }

    fn list(&self, question: &Value) -> Value {
        let run = format!("run-{}", self.run);
        let since = question["since"].as_u64().filter(|_| question["run"] == run.as_str());
        let full = since.is_none() || self.counter == 0;
        let from = since.unwrap_or(0);
        let mut news: Vec<(u64, Result<&Value, &String>)> = self
            .rows
            .iter()
            .filter(|(r, rev)| *rev > from && !(full && quiet(r)))
            .map(|(r, rev)| (*rev, Ok(r)))
            .chain(self.gone.iter().filter(|g| !full && g.1 > from).map(|(id, rev)| (*rev, Err(id))))
            .collect();
        news.sort_by_key(|n| n.0);
        let more = news.len() > self.part || self.endless;
        news.truncate(self.part);
        let counter = news.last().filter(|_| more).map_or(self.counter, |n| n.0);
        let rows: Vec<&Value> = news.iter().filter_map(|n| n.1.ok()).collect();
        let gone: Vec<&String> = news.iter().filter_map(|n| n.1.err()).collect();
        let mut list = json!({ "run": run, "counter": counter, "full": full, "more": more, "rows": rows, "gone": gone,
            "finished": self.finished().len(), "after": self.after });
        if self.can_keep {
            list["canKeep"] = true.into();
        }
        list
    }

    /// What the door says to one question, without what is around it.
    fn answer(&mut self, question: &Value) -> Result<Value, &'static str> {
        let what = question["do"].as_str().unwrap_or_default().to_string();
        if let Some((_, code)) = self.refuse.filter(|r| r.0 == what) {
            return Err(code);
        }
        let id = question["id"].as_str().unwrap_or_default().to_string();
        let look = question["look"].as_str().unwrap_or_default().to_string();
        let to = |door: &mut Self, state: &str| {
            door.row(&id).ok_or("no-such")?;
            door.set(&id, "state", state.into());
            Ok(json!({ "row": door.row(&id) }))
        };
        match what.as_str() {
            "list" => Ok(self.list(question)),
            "finished" => {
                let (rows, page) = (self.finished(), question["page"].as_u64().unwrap() as usize);
                let shown: Vec<&Value> = rows.iter().skip((page - 1) * 50).take(50).collect();
                Ok(json!({ "page": page, "pages": rows.len().div_ceil(50).max(1), "count": rows.len(), "rows": shown }))
            }
            "pause" => to(self, "paused"),
            "go-on" | "try-again" => to(self, "downloading"),
            "remove" | "remove-file" | "cancel" => {
                // A field that it does not know.
                if question.get("keep").is_some() && !self.can_keep {
                    return Err("bad-request");
                }
                self.row(&id).ok_or("no-such")?;
                self.take(&id);
                Ok(if what == "remove" || question["keep"] == true {
                    json!({})
                } else {
                    json!({ "moved": 1, "stayed": 0, "folderStays": false })
                })
            }
            "look" => {
                self.made += 1;
                let look = format!("look{}", self.made);
                self.looks.insert(look.clone(), question.clone());
                Ok(json!({ "look": look }))
            }
            "look-result" if self.looks.contains_key(&look) => {
                let mut found = self.look.clone();
                if let Some(files) = found["files"].as_array().filter(|f| f.len() > 100) {
                    let page = question["page"].as_u64().unwrap_or(1) as usize;
                    let shown: Vec<Value> = files.iter().skip((page - 1) * 100).take(100).cloned().collect();
                    (found["page"], found["pages"]) = (page.into(), files.len().div_ceil(100).into());
                    found["files"] = shown.into();
                }
                Ok(found)
            }
            "look-stop" => self.looks.remove(&look).map(|_| json!({})).ok_or("no-such-look"),
            "download" => {
                self.looks.remove(&look).ok_or("no-such-look")?;
                self.put(row("new-1", "new.zip", "downloading"));
                Ok(json!({ "ids": ["new-1"] }))
            }
            "unpack" | "unpack-delete" => {
                self.row(&id).ok_or("no-such")?;
                match question["password"].as_str() {
                    None => Err("needs-password"),
                    Some("Open sesame") => {
                        self.set(&id, "unpack", json!({ "state": "running", "percent": 1 }));
                        Ok(json!({ "row": self.row(&id) }))
                    }
                    Some(_) => Err("wrong-password"),
                }
            }
            "after" => {
                self.after["action"] = question["action"].clone();
                self.after["phase"] = if question["action"] == "nothing" { "off" } else { "waiting" }.into();
                Ok(json!({ "after": self.after }))
            }
            "look-result" => Err("no-such-look"),
            _ => Err("unknown-action"),
        }
    }
}

struct Pipe {
    door: Pretend,
    run: u32,
    asks: Vec<u8>,
    says: Vec<u8>,
    /// When it says it.
    at: Instant,
    closed: bool,
}

impl Pipe {
    /// It has ended, or was started anew since.
    fn over(&self) -> bool {
        let door = self.door.door();
        self.closed || !door.open || door.run != self.run
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        self.door.door().lines.0 -= 1;
    }
}

struct Process(Pretend, u32);

impl Program for Process {
    fn wrote(&self) -> Option<u64> {
        let door = self.0.door();
        (door.runs && door.run == self.1).then_some(door.wrote)
    }
}

impl Stream for Pipe {
    fn send(&mut self, bytes: &[u8], _: Instant) -> bool {
        if self.over() {
            return false;
        }
        self.asks.extend(bytes);
        self.at = Instant::now() + self.door.door().slow;
        while let Some(end) = self.asks.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.asks.drain(..=end).collect();
            let question: Value = serde_json::from_slice(&line).unwrap();
            let mut door = self.door.door();
            door.asked.push(question.clone());
            let mood = door.mood;
            let mut answer = match (mood, mood == Mood::Fine || mood == Mood::Twice) {
                (_, true) => match door.answer(&question) {
                    Ok(mut answer) => {
                        answer["ok"] = true.into();
                        answer
                    }
                    Err(code) => json!({ "ok": false, "code": code, "text": "A sentence." }),
                },
                _ => json!({ "ok": true }),
            };
            answer["v"] = if mood == Mood::Newer { 2 } else { 1 }.into();
            answer["n"] = question["n"].clone();
            answer["something new"] = json!([1, 2]);
            let line = format!("{answer}\n");
            door.wrote += line.len() as u64;
            match mood {
                Mood::Fine | Mood::Newer => self.says.extend(line.as_bytes()),
                Mood::Twice => self.says.extend(format!("{line}{line}").as_bytes()),
                Mood::Broken => self.says.extend(b"{\"v\":1,\"n\":\n"),
                Mood::HangsUp => self.closed = true,
                Mood::Dead | Mood::Babbles => {}
            }
        }
        true
    }

    fn take(&mut self, room: &mut [u8], until: Instant) -> Option<usize> {
        loop {
            if self.door.door().mood == Mood::Babbles {
                room.fill(b'a');
                return Some(room.len());
            }
            if !self.says.is_empty() && Instant::now() >= self.at {
                let length = room.len().min(self.says.len());
                room[..length].copy_from_slice(&self.says[..length]);
                self.says.drain(..length);
                return Some(length);
            }
            if self.over() {
                return Some(0);
            }
            if Instant::now() >= until {
                return None;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn quiet(&mut self) -> bool {
        !self.over() && self.says.is_empty()
    }

    fn program(&self) -> Arc<dyn Program> {
        Arc::new(Process(self.door.clone(), self.run))
    }
}

impl Gopeed for Pretend {
    fn open(&self, exe: &Path) -> Result<Box<dyn Stream>, OpenNo> {
        let mut door = self.door();
        door.opened += 1;
        if !door.open {
            return Err(OpenNo::NotThere);
        }
        if door.busy > 0 {
            door.busy -= 1;
            return Err(OpenNo::Busy);
        }
        if !is_same(&door.program, exe) {
            return Err(OpenNo::Another);
        }
        door.lines.0 += 1;
        door.lines.1 = door.lines.1.max(door.lines.0);
        let run = door.run;
        drop(door);
        Ok(Box::new(Pipe {
            door: self.clone(),
            run,
            asks: Vec::new(),
            says: Vec::new(),
            at: Instant::now(),
            closed: false,
        }))
    }
    fn behind(&self) -> Option<PathBuf> {
        let door = self.door();
        door.open.then(|| door.program.clone())
    }
    fn installed(&self) -> Option<PathBuf> {
        self.door().installed.clone()
    }
    fn is_there(&self, exe: &Path) -> bool {
        self.door().on_disk.iter().any(|e| is_same(e, exe))
    }
    fn runs(&self, exe: &Path) -> bool {
        let door = self.door();
        door.runs && is_same(&door.program, exe)
    }
    fn start(&self, exe: &Path) -> Result<(), Why> {
        let mut door = self.door();
        door.started.push(exe.into());
        door.start
    }
}
