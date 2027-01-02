//! The phone sends the files that the PC asked for.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tether_clip::{Content, Store};
use tether_link::files::{live, Came, FileLine, SILENCE};
use tether_link::LinkError;

use super::{lost, Giver, Moved, Out, Took, Word, AHEAD, TICK, TRIES};
use crate::hub::Library;
use crate::replica::{Progress, SyncError};
use crate::wire::{Part, Why};

struct Item {
    id: String,
    /// What the PC calls it.
    name: String,
    /// Empty: a picture.
    paths: Vec<PathBuf>,
    picture: Vec<u8>,
    bytes: u64,
    /// The next file to announce.
    next: usize,
    /// Files the PC has, and their bytes.
    kept: usize,
    whole: u64,
    tries: u32,
    told: Option<u64>,
    took: Took,
}

impl Item {
    fn count(&self) -> usize {
        self.paths.len().max(1)
    }
}

/// A file that was announced; `ready` once the PC has said from where on.
struct Announced {
    out: Out,
    ready: bool,
}

/// A connection on which the phone sends files. As [`super::FetchLane`], the other way.
pub struct GiveLane {
    line: FileLine,
    lib: Arc<dyn Library>,
    giver: Giver,
    next: u32,
    items: Vec<Item>,
    /// In the order they were announced, which is that of the PC's answers.
    outs: VecDeque<Announced>,
    /// Sent, and the PC has not said that it has them: the item and the length.
    sent: HashMap<u32, (String, u64)>,
}

enum Found {
    Files(Vec<PathBuf>, u64),
    Picture(Vec<u8>),
}

fn find(store: &Store, id: &str) -> Option<Found> {
    match store.content(id).ok().filter(|_| store.is_shared(id))? {
        Content::Files { paths, bytes } => Some(Found::Files(paths.into_iter().map(PathBuf::from).collect(), bytes)),
        Content::Image { png, .. } => Some(Found::Picture(png)),
        Content::Text { .. } => None,
    }
}

impl GiveLane {
    pub fn new(line: FileLine, lib: Arc<dyn Library>) -> Self {
        Self { line, lib, giver: Giver::new(), next: 1, items: Vec::new(), outs: VecDeque::new(), sent: HashMap::new() }
    }

    /// Send for at most about `most`; otherwise as [`super::FetchLane::step`].
    pub fn step(&mut self, ids: &[String], most: Duration) -> Result<Vec<Moved>, SyncError> {
        let until = Instant::now() + most;
        let mut over = self.look(ids)?;
        loop {
            over.extend(self.announce()?);
            let left = until.saturating_duration_since(Instant::now());
            if !over.is_empty() || left.is_zero() || self.items.is_empty() {
                break;
            }
            let can = self.giver.flow.room() && self.outs.front().is_some_and(|o| o.ready);
            let wait = if can { Duration::ZERO } else { left.min(TICK) };
            match self.line.next(wait).map_err(lost)? {
                Some(Came::Word(word)) => {
                    over.extend(self.heard(word)?);
                    continue;
                }
                Some(Came::Data { .. }) => return Err(SyncError::Protocol),
                None if can => {}
                None if self.line.quiet() > SILENCE => return Err(SyncError::Link(LinkError::Unreachable)),
                None => continue,
            }
            let Some(front) = self.outs.front_mut() else { continue };
            let before = front.out.at;
            let end = self.giver.go_on(&mut self.line, &mut front.out).map_err(lost)?;
            let Some(i) = self.items.iter().position(|i| i.id == front.out.id) else { continue };
            self.items[i].took.bytes += front.out.at - before;
            let Some(end) = end else { continue };
            self.items[i].took.storage += end.storage;
            let Some(Announced { out, .. }) = self.outs.pop_front() else { continue };
            if end.same {
                self.sent.insert(out.n, (out.id, out.total));
                continue;
            }
            self.items[i].tries += 1;
            if self.items[i].tries >= TRIES {
                over.push(self.cannot(&out.id)?);
            } else if let Part::File(at) = out.part {
                over.extend(self.put(i, at as usize)?);
            }
        }
        self.line.flush().map_err(lost)?;
        over.extend(self.progress());
        Ok(over)
    }

    fn look(&mut self, ids: &[String]) -> Result<Vec<Moved>, SyncError> {
        let still: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let gone: Vec<String> =
            self.items.iter().filter(|i| !still.contains(i.id.as_str())).map(|i| i.id.clone()).collect();
        for id in gone {
            self.cannot(&id)?;
        }
        let mut over = Vec::new();
        for id in ids {
            if self.items.iter().any(|i| i.id == *id) {
                continue;
            }
            let mut found = None;
            self.lib.with_store(&mut |store| found = find(store, id));
            let (paths, picture, bytes) = match found {
                Some(Found::Files(paths, bytes)) if !paths.is_empty() => (paths, Vec::new(), bytes),
                Some(Found::Picture(png)) => {
                    let bytes = png.len() as u64;
                    (Vec::new(), png, bytes)
                }
                _ => {
                    over.push(self.cannot(id)?);
                    continue;
                }
            };
            self.items.push(Item {
                id: id.clone(),
                name: self.lib.called(id),
                paths,
                picture,
                bytes,
                next: 0,
                kept: 0,
                whole: 0,
                tries: 0,
                told: None,
                took: Took::start_at(self.line.waited()),
            });
        }
        Ok(over)
    }

    /// Say what comes next, before what comes now is through.
    fn announce(&mut self) -> Result<Option<Moved>, SyncError> {
        if self.outs.is_empty() && self.sent.is_empty() {
            self.line.expect();
        }
        for i in 0..self.items.len() {
            while self.outs.len() < AHEAD && self.items[i].next < self.items[i].count() {
                let at = self.items[i].next;
                self.items[i].next += 1;
                let over = self.put(i, at)?;
                if over.is_some() {
                    return Ok(over);
                }
            }
        }
        Ok(None)
    }

    fn put(&mut self, i: usize, at: usize) -> Result<Option<Moved>, SyncError> {
        let (n, item) = (self.next, &mut self.items[i]);
        self.next += 1;
        let out = match item.paths.get(at) {
            Some(path) => Out::file(n, &item.id, Part::File(at as u32), path),
            None => Ok(Out::memory(n, &item.id, Part::Image, std::mem::take(&mut item.picture))),
        };
        let Ok(out) = out else {
            let id = item.id.clone();
            return self.cannot(&id).map(Some);
        };
        let word = Word::Put { n, id: item.name.clone(), part: out.part, total: out.total, tag: out.tag };
        self.line.word(&word).map_err(lost)?;
        self.outs.push_back(Announced { out, ready: false });
        Ok(None)
    }

    fn heard(&mut self, word: Word) -> Result<Option<Moved>, SyncError> {
        match word {
            Word::Have { n, from } => {
                if let Some(one) = self.outs.iter_mut().find(|o| o.out.n == n) {
                    if from > one.out.total || one.ready {
                        return Err(SyncError::Protocol);
                    }
                    one.ready = true;
                    if one.out.start_from(from).is_err() {
                        let id = one.out.id.clone();
                        return self.cannot(&id).map(Some);
                    }
                }
            }
            Word::Told { bytes } => {
                if !self.giver.flow.told(bytes, Instant::now(), live()) {
                    return Err(SyncError::Protocol);
                }
            }
            Word::Kept { n, storage } => {
                let Some((id, total)) = self.sent.remove(&n) else { return Ok(None) };
                let Some(i) = self.items.iter().position(|i| i.id == id) else { return Ok(None) };
                let item = &mut self.items[i];
                item.kept += 1;
                item.whole += total;
                item.took.files += 1;
                item.took.there += Duration::from_millis(storage);
                if item.kept == item.count() {
                    let note = item.took.on_lane("to the PC", self.line.waited());
                    self.items.remove(i);
                    return Ok(Some(Moved { id, now: Ok(Progress::Done), note: Some(note) }));
                }
            }
            Word::No { n, why } => {
                let announced = self.outs.iter().find(|o| o.out.n == n).map(|o| o.out.id.clone());
                let Some(id) = announced.or_else(|| self.sent.get(&n).map(|s| s.0.clone())) else { return Ok(None) };
                self.drop_item(&id);
                let now = match why {
                    Why::Gone => Ok(Progress::Gone),
                    Why::Cancelled => Ok(Progress::Cancelled),
                    why => Err(SyncError::Refused(why)),
                };
                return Ok(Some(Moved { id, now, note: None }));
            }
            _ => {}
        }
        Ok(None)
    }

    fn drop_item(&mut self, id: &str) {
        self.items.retain(|i| i.id != id);
        self.outs.retain(|o| o.out.id != id);
        self.sent.retain(|_, s| s.0 != id);
    }

    /// This phone cannot send the item (any more): the PC is told.
    fn cannot(&mut self, id: &str) -> Result<Moved, SyncError> {
        // Known from before, if it is gone from the history now.
        let name = self.items.iter().find(|i| i.id == id).map(|i| i.name.clone());
        let name = name.unwrap_or_else(|| self.lib.called(id));
        self.drop_item(id);
        self.line.word(&Word::Cannot { id: name }).map_err(lost)?;
        Ok(Moved { id: id.to_owned(), now: Ok(Progress::Gone), note: None })
    }

    fn progress(&mut self) -> Vec<Moved> {
        let mut going = Vec::new();
        for item in &mut self.items {
            let under_way = self.outs.iter().filter(|o| o.ready && o.out.id == item.id).map(|o| o.out.at).sum::<u64>();
            let sent = self.sent.values().filter(|s| s.0 == item.id).map(|s| s.1).sum::<u64>();
            let done = (item.whole + sent + under_way).saturating_sub(self.giver.flow.under_way()).max(item.whole);
            if item.told != Some(done) && done > 0 {
                item.told = Some(done);
                let now = Ok(Progress::Going { done, total: item.bytes });
                going.push(Moved { id: item.id.clone(), now, note: None });
            }
        }
        going
    }
}
