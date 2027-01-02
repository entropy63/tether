//! The phone fetches files from the PC.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tether_clip::{content_hash, Content, FileInfo, Store};
use tether_link::files::{Came, FileLine, SILENCE};
use tether_link::LinkError;

use super::{lost, millis, In, Moved, Sink, Taker, Took, Word, AHEAD, TRIES};
use crate::files;
use crate::hub::{publish_all, Library};
use crate::replica::{Progress, SyncError};
use crate::wire::{self, Part, Why};

/// An item to be fetched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub id: String,
    /// Its own folder, where its files get their names when all are here.
    pub folder: PathBuf,
    /// Also if it was here once: see [`crate::Replica::download_again_step`].
    pub again: bool,
}

struct Item {
    id: String,
    /// What the PC calls it.
    name: String,
    folder: PathBuf,
    /// Empty: a picture.
    names: Vec<FileInfo>,
    /// Of all files together, as the PC said.
    bytes: u64,
    /// The next file to ask for.
    next: usize,
    staged: Vec<Option<PathBuf>>,
    /// Bytes of the files that are whole.
    whole: u64,
    tries: u32,
    naming: bool,
    told: Option<u64>,
    took: Took,
}

impl Item {
    fn count(&self) -> usize {
        self.names.len().max(1)
    }
}

/// One file that was asked for; `file` from the moment the PC says that it comes.
struct Coming {
    id: String,
    at: usize,
    file: Option<In>,
}

/// An item that is whole, to be given its names beside the connection.
struct Job {
    id: String,
    folder: PathBuf,
    names: Vec<FileInfo>,
    staged: Vec<PathBuf>,
    picture: Option<Vec<u8>>,
}

struct Named {
    id: String,
    done: io::Result<()>,
    took: Duration,
}

/// A connection on which the phone fetches files. Keep calling [`FetchLane::step`] while there
/// is something to fetch. What had arrived stays in its folder when this is dropped, and the
/// next one goes on from there.
pub struct FetchLane {
    line: FileLine,
    lib: Arc<dyn Library>,
    taker: Taker,
    next: u32,
    items: Vec<Item>,
    coming: HashMap<u32, Coming>,
    jobs: Option<Sender<Job>>,
    named: Option<Receiver<Named>>,
    namer: Option<JoinHandle<()>>,
}

/// The next connection must not find files that are just being given their names.
impl Drop for FetchLane {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(namer) = self.namer.take() {
            let _ = namer.join();
        }
    }
}

fn run(lib: &dyn Library, job: Job) -> Named {
    let started = Instant::now();
    let Job { id, folder, names, staged, picture } = job;
    let keep = |content: Content| -> io::Result<()> {
        let mut content = Some(content);
        let mut done = Err(io::ErrorKind::NotFound.into());
        lib.with_store(&mut |store| {
            if let Some(content) = content.take() {
                done = store.fetched(&id, content);
            }
        });
        done
    };
    let done = match picture {
        Some(png) => match wire::picture(png, Vec::new()) {
            Some(picture) if knows(lib, &id, &picture) => keep(picture),
            _ => Err(io::ErrorKind::InvalidData.into()),
        },
        None => publish_all(&folder, &staged, &names, keep),
    };
    // Also an older version of one that changed meanwhile.
    files::discard(&folder, &id);
    Named { id, done, took: started.elapsed() }
}

fn knows(lib: &dyn Library, id: &str, picture: &Content) -> bool {
    let (hash, mut same) = (content_hash(picture), false);
    lib.with_store(&mut |store| same = store.find_hash(&hash) == Some(id));
    same
}

/// The names of what an item is to bring, and how much. `None`: nothing is to be fetched.
fn names_of(store: &Store, wanted: &Wanted) -> Option<(Vec<FileInfo>, u64)> {
    let item = store.item(&wanted.id).filter(|_| wire::is_id(&wanted.id))?;
    if let Some(names) = store.away(&wanted.id) {
        return Some((names, if item.file_count == 0 { 0 } else { item.file_bytes }));
    }
    if !wanted.again {
        return None;
    }
    let Ok(Content::Files { paths, bytes }) = store.content(&wanted.id) else { return None };
    // Only the size of all of them together is kept, which no single one exceeds.
    let named = |path: &String| Some(FileInfo { name: Path::new(path).file_name()?.to_str()?.to_owned(), size: bytes });
    let names = paths.iter().map(named).collect::<Option<Vec<_>>>()?;
    (!names.is_empty()).then_some((names, bytes))
}

impl FetchLane {
    pub fn new(line: FileLine, lib: Arc<dyn Library>) -> Self {
        Self {
            line,
            lib,
            taker: Taker::new(),
            next: 1,
            items: Vec::new(),
            coming: HashMap::new(),
            jobs: None,
            named: None,
            namer: None,
        }
    }

    /// Fetch for at most about `most`, and say what has become of the items. It returns as soon
    /// as one is over, which must not be among `wanted` the next time. One that is no longer
    /// among them is given up, with what had arrived of it. An error is the connection's: make a new one.
    pub fn step(&mut self, wanted: &[Wanted], most: Duration) -> Result<Vec<Moved>, SyncError> {
        let until = Instant::now() + most;
        let mut over = self.look(wanted)?;
        loop {
            while let Some(named) = self.named.as_ref().and_then(|n| n.try_recv().ok()) {
                over.extend(self.finished(named)?);
            }
            self.ask()?;
            let left = until.saturating_duration_since(Instant::now());
            if !over.is_empty() || left.is_zero() || self.items.is_empty() {
                break;
            }
            if self.coming.is_empty() {
                // Only names are still to be given.
                self.line.flush().map_err(lost)?;
                if let Some(named) = self.named.as_ref().and_then(|n| n.recv_timeout(left).ok()) {
                    over.extend(self.finished(named)?);
                }
                continue;
            }
            match self.line.next(left).map_err(lost)? {
                Some(Came::Word(word)) => over.extend(self.heard(word)?),
                Some(Came::Data { n, len }) => over.extend(self.data(n, len)?),
                None if self.line.quiet() > SILENCE => return Err(SyncError::Link(LinkError::Unreachable)),
                None => {}
            }
        }
        self.line.flush().map_err(lost)?;
        over.extend(self.progress());
        Ok(over)
    }

    /// Begin what is new among `wanted`, and give up what is not among them any more.
    fn look(&mut self, wanted: &[Wanted]) -> Result<Vec<Moved>, SyncError> {
        let still: HashSet<&str> = wanted.iter().map(|w| w.id.as_str()).collect();
        let gone: Vec<String> =
            self.items.iter().filter(|i| !i.naming && !still.contains(i.id.as_str())).map(|i| i.id.clone()).collect();
        for id in gone {
            self.over(&id, Ok(Progress::Cancelled))?;
        }
        let mut over = Vec::new();
        for wanted in wanted {
            if self.items.iter().any(|i| i.id == wanted.id) {
                continue;
            }
            let mut found = None;
            self.lib.with_store(&mut |store| found = names_of(store, wanted));
            let Some((names, bytes)) = found else {
                over.push(Moved { id: wanted.id.clone(), now: Ok(Progress::Done), note: None });
                continue;
            };
            let staged = vec![None; names.len().max(1)];
            self.items.push(Item {
                id: wanted.id.clone(),
                name: self.lib.called(&wanted.id),
                folder: wanted.folder.clone(),
                names,
                bytes,
                next: 0,
                staged,
                whole: 0,
                tries: 0,
                naming: false,
                told: None,
                took: Took::start_at(self.line.waited()),
            });
        }
        Ok(over)
    }

    /// Ask for the next files, before the ones asked for are here.
    fn ask(&mut self) -> Result<(), SyncError> {
        if self.coming.is_empty() {
            self.line.expect();
        }
        for i in 0..self.items.len() {
            while self.coming.len() < AHEAD && self.items[i].next < self.items[i].count() {
                let at = self.items[i].next;
                self.items[i].next += 1;
                self.ask_for(i, at)?;
            }
        }
        Ok(())
    }

    fn ask_for(&mut self, i: usize, at: usize) -> Result<(), SyncError> {
        let item = &self.items[i];
        let part = if item.names.is_empty() { Part::Image } else { Part::File(at as u32) };
        let here = files::find_staged(&item.folder, &item.id, at as u32).filter(|_| part != Part::Image);
        let (tag, offset) = here.unwrap_or((0, 0));
        let (n, id) = (self.next, item.id.clone());
        let word = Word::Get { n, id: item.name.clone(), part, offset, tag };
        self.next += 1;
        self.line.word(&word).map_err(lost)?;
        self.coming.insert(n, Coming { id, at, file: None });
        Ok(())
    }

    fn heard(&mut self, word: Word) -> Result<Option<Moved>, SyncError> {
        match word {
            Word::Head { n, total, tag, from } => self.head(n, total, tag, from),
            Word::End { n, same, storage } => self.ended(n, same, Duration::from_millis(storage)),
            Word::No { n, why } => {
                let Some(one) = self.coming.remove(&n) else { return Ok(None) };
                let now = match why {
                    Why::Gone => Ok(Progress::Gone),
                    Why::Cancelled => Ok(Progress::Cancelled),
                    why => Err(SyncError::Refused(why)),
                };
                self.over(&one.id, now).map(Some)
            }
            _ => Ok(None),
        }
    }

    fn head(&mut self, n: u32, total: u64, tag: u64, from: u64) -> Result<Option<Moved>, SyncError> {
        let Some(one) = self.coming.get_mut(&n) else { return Ok(None) };
        let Some(item) = self.items.iter().find(|i| i.id == one.id) else { return Ok(None) };
        let id = item.id.clone();
        let limit = if item.names.is_empty() { Part::Image } else { Part::File(0) }.limit();
        if total > limit || from > total {
            return Err(SyncError::Protocol);
        }
        let Some(announced) = item.names.get(one.at).map(|f| f.size) else {
            let sink = Sink::Memory(Vec::with_capacity(total as usize));
            one.file = Some(In { sink, total, at: 0, storage: Duration::ZERO });
            return Ok(None);
        };
        if total > announced.saturating_add(wire::GROWTH) {
            return self.over(&id, Ok(Progress::Gone)).map(Some);
        }
        if from == 0 {
            // Another version, or one that was whole already and is empty.
            let _ = std::fs::remove_file(files::staged(&item.folder, &id, one.at as u32, tag));
        }
        match files::open_staged(&item.folder, &id, one.at as u32, tag, total) {
            Ok((file, path, at)) if at == from => {
                one.file = Some(In { sink: Sink::File(file, path), total, at, storage: Duration::ZERO });
                Ok(None)
            }
            Ok(_) => Err(SyncError::Protocol),
            Err(e) => self.over(&id, Err(e.into())).map(Some),
        }
    }

    fn data(&mut self, n: u32, len: usize) -> Result<Option<Moved>, SyncError> {
        self.taker.take(&mut self.line, len).map_err(lost)?;
        let mut over = None;
        if let Some(one) = self.coming.get_mut(&n) {
            let file = one.file.as_mut().ok_or(SyncError::Protocol)?;
            match file.add(&self.taker.piece[..len]) {
                Ok(()) => {
                    if let Some(item) = self.items.iter_mut().find(|i| i.id == one.id) {
                        item.took.bytes += len as u64;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::InvalidData => return Err(SyncError::Protocol),
                Err(e) => {
                    let id = one.id.clone();
                    over = Some(self.over(&id, Err(e.into()))?);
                }
            }
        }
        self.taker.tell(&mut self.line).map_err(lost)?;
        Ok(over)
    }

    fn ended(&mut self, n: u32, same: bool, there: Duration) -> Result<Option<Moved>, SyncError> {
        let Some(Coming { id, at, file }) = self.coming.remove(&n) else { return Ok(None) };
        let file = file.ok_or(SyncError::Protocol)?;
        let Some(i) = self.items.iter().position(|i| i.id == id) else { return Ok(None) };
        if !same {
            if let Sink::File(_, path) = &file.sink {
                let _ = std::fs::remove_file(path);
            }
            self.items[i].tries += 1;
            if self.items[i].tries >= TRIES {
                return self.over(&id, Ok(Progress::Gone)).map(Some);
            }
            return self.ask_for(i, at).map(|()| None);
        }
        if file.at != file.total {
            return Err(SyncError::Protocol);
        }
        self.line.word(&Word::Kept { n, storage: millis(file.storage) }).map_err(lost)?;
        let item = &mut self.items[i];
        item.whole += file.total;
        item.took.files += 1;
        item.took.storage += file.storage;
        item.took.there += there;
        let picture = match file.sink {
            Sink::Memory(png) => Some(png),
            Sink::File(file, path) => {
                // Closed before it is renamed.
                drop(file);
                item.staged[at] = Some(path);
                None
            }
        };
        if picture.is_none() && item.staged.iter().any(Option::is_none) {
            return Ok(None);
        }
        item.naming = true;
        let staged = item.staged.iter().flatten().cloned().collect();
        let job = Job { id, folder: item.folder.clone(), names: item.names.clone(), staged, picture };
        self.give_names(job)?;
        Ok(None)
    }

    /// On a thread of its own: making sure that a file is on the disk takes a moment, and the
    /// next one must not wait for it. It ends with this.
    fn give_names(&mut self, job: Job) -> Result<(), SyncError> {
        if self.jobs.is_none() {
            let (jobs, todo) = mpsc::channel::<Job>();
            let (say, named) = mpsc::channel();
            let lib = self.lib.clone();
            let namer = std::thread::Builder::new()
                .name("tether-names".into())
                .spawn(move || todo.into_iter().for_each(|job| drop(say.send(run(lib.as_ref(), job)))))?;
            self.namer = Some(namer);
            (self.jobs, self.named) = (Some(jobs), Some(named));
        }
        let gone = || SyncError::Store(io::ErrorKind::BrokenPipe);
        self.jobs.as_ref().ok_or_else(gone)?.send(job).map_err(|_| gone())
    }

    fn finished(&mut self, named: Named) -> Result<Option<Moved>, SyncError> {
        let Some(i) = self.items.iter().position(|i| i.id == named.id) else { return Ok(None) };
        let mut item = self.items.remove(i);
        item.took.storage += named.took;
        let (now, note) = match named.done {
            Ok(()) => {
                let word = Word::Arrived { id: item.name, storage: millis(named.took) };
                self.line.word(&word).map_err(lost)?;
                (Ok(Progress::Done), Some(item.took.on_lane("from the PC", self.line.waited())))
            }
            Err(e) => (Err(e.into()), None),
        };
        Ok(Some(Moved { id: named.id, now, note }))
    }

    /// Stop an item here and at the PC.
    fn end(&mut self, id: &str, why: Why) -> Result<(), SyncError> {
        let ends: Vec<u32> = self.coming.iter().filter(|(_, one)| one.id == id).map(|(n, _)| *n).collect();
        for n in ends {
            self.coming.remove(&n);
            self.line.word(&Word::No { n, why }).map_err(lost)?;
        }
        self.items.retain(|i| i.id != id);
        Ok(())
    }

    /// An item has ended before it was whole. What had arrived stays only when it is of use.
    fn over(&mut self, id: &str, now: Result<Progress, SyncError>) -> Result<Moved, SyncError> {
        let folder = self.items.iter().find(|i| i.id == id).map(|i| i.folder.clone());
        self.end(id, Why::Cancelled)?;
        if let Some(folder) = folder.filter(|_| !matches!(now, Err(SyncError::Refused(_)))) {
            files::discard(&folder, id);
        }
        Ok(Moved { id: id.to_owned(), now, note: None })
    }

    /// How far the items are that have moved since this was last said.
    fn progress(&mut self) -> Vec<Moved> {
        let mut going = Vec::new();
        for item in &mut self.items {
            let under_way = self.coming.values().filter(|c| c.id == item.id).filter_map(|c| c.file.as_ref());
            let done = item.whole + under_way.map(|f| f.at).sum::<u64>();
            if item.told != Some(done) && done > 0 {
                item.told = Some(done);
                let now = Ok(Progress::Going { done, total: item.bytes });
                going.push(Moved { id: item.id.clone(), now, note: None });
            }
        }
        going
    }
}
