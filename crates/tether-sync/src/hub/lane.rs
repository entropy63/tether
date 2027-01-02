//! The PC's end of a connection for files. Only what is shared is sent, and only what a person
//! at the PC asked for is taken, as when it goes piece by piece.

use std::collections::{HashMap, VecDeque};
use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};

use tether_clip::{content_hash, Content, FileInfo};
use tether_link::files::{live, Came, FileLine, SILENCE};
use tether_link::Fingerprint;

use super::{file_path, whole, Effects, Hub, Library, Sending, Sent};
use crate::files;
use crate::lane::{millis, Giver, In, Out, Sink, Taker, Took, Word, AHEAD, TICK};
use crate::wire::{self, Part, Why};

/// A phone with nothing to ask keeps its connection no longer.
const IDLE: Duration = Duration::from_secs(90);
/// A new connection waits this long for the one before it to let go of its files.
const LET_GO: Duration = Duration::from_secs(15);

/// What the PC does with what happens, from any thread.
pub type Tell<'a> = &'a (dyn Fn(Effects) + Sync);

/// A phone's wish.
struct Get {
    n: u32,
    id: String,
    part: Part,
    offset: u64,
    tag: u64,
}

/// A whole item that has arrived, to be given its names beside the connection: making sure
/// that a file is on the disk takes a moment, and the next one must not wait for it.
struct Arrived {
    id: String,
    what: What,
    took: Took,
    waited: Duration,
}

enum What {
    Files(Vec<PathBuf>, Vec<FileInfo>),
    Picture(Vec<u8>),
}

fn moved() -> Effects {
    Effects { transfers: true, ..Effects::default() }
}

/// The one connection of its kind for a device, until this is dropped.
struct Mine<'a, L: Library>(&'a Hub<L>, (Fingerprint, bool));

impl<L: Library> Drop for Mine<'_, L> {
    fn drop(&mut self) {
        self.0.state().lanes.remove(&self.1);
        self.0.lane_over.notify_all();
    }
}

impl<L: Library> Hub<L> {
    /// Serve a connection for files from the paired phone `who` (`up`) or to it, until it ends.
    pub fn lane(&self, who: Fingerprint, up: bool, line: &mut FileLine, tell: Tell) -> io::Result<()> {
        let _mine = self.enter((who, up), line)?;
        if !up {
            return self.give(who, line, tell);
        }
        std::thread::scope(|scope| {
            let (names, arrived) = mpsc::channel::<Arrived>();
            scope.spawn(move || arrived.into_iter().for_each(|item| self.name(item, tell)));
            self.take(who, line, tell, &names)
        })
    }

    /// The newest counts, as the one before it may be on a network that is gone. It is ended
    /// first: two must never write to one file.
    fn enter(&self, key: (Fingerprint, bool), line: &FileLine) -> io::Result<Mine<'_, L>> {
        let closer = line.closer()?;
        let until = Instant::now() + LET_GO;
        let mut state = self.state();
        while let Some(old) = state.lanes.get(&key) {
            old.close();
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            state = self.lane_over.wait_timeout(state, left).unwrap_or_else(|p| p.into_inner()).0;
        }
        state.lanes.insert(key, closer);
        Ok(Mine(self, key))
    }

    /// A partner that goes by stamps says the name of an item, an older one the id: one is
    /// never taken for the other, so this connection need not know which partner it has.
    fn id_here(&self, name: String) -> String {
        self.id_of(true, name)
    }

    // To the phone.

    fn give(&self, who: Fingerprint, line: &mut FileLine, tell: Tell) -> io::Result<()> {
        let mut giver = Giver::new();
        let mut asks: VecDeque<Get> = VecDeque::new();
        let mut now: Option<Out> = None;
        // Sent, and the phone has not said that it has them: the item and the length.
        let mut sent: HashMap<u32, (String, Part, u64)> = HashMap::new();
        let mut took: HashMap<String, Took> = HashMap::new();
        let mut looked = Instant::now();
        loop {
            let wait = match (giver.flow.room(), now.is_some() || !asks.is_empty()) {
                (true, true) => Duration::ZERO,
                (true, false) => IDLE,
                (false, _) => TICK,
            };
            match line.next(wait)? {
                Some(Came::Data { .. }) => return Err(ErrorKind::InvalidData.into()),
                Some(Came::Word(word)) => {
                    match word {
                        Word::Get { n, id, part, offset, tag } => {
                            if asks.len() > AHEAD {
                                return Err(ErrorKind::InvalidData.into());
                            }
                            asks.push_back(Get { n, id: self.id_here(id), part, offset, tag });
                        }
                        Word::Told { bytes } => {
                            if !giver.flow.told(bytes, Instant::now(), live()) {
                                return Err(ErrorKind::InvalidData.into());
                            }
                        }
                        Word::Kept { n, storage } => {
                            if let Some((id, part, total)) = sent.remove(&n) {
                                if let Some(took) = took.get_mut(&id) {
                                    took.there += Duration::from_millis(storage);
                                }
                                self.offer_is(who, &id, part, Sent { done: total, total, state: Sending::Done }, tell);
                            }
                        }
                        Word::Arrived { id, storage } => {
                            if let Some(mut took) = took.remove(&self.id_here(id)) {
                                took.there += Duration::from_millis(storage);
                                log::info!("{}", took.on_lane("to a phone", line.waited()));
                            }
                        }
                        Word::No { n, .. } => {
                            now = now.filter(|out| out.n != n);
                            asks.retain(|ask| ask.n != n);
                            sent.remove(&n);
                        }
                        _ => {}
                    }
                    continue;
                }
                None if wait == IDLE => return Ok(()),
                None => {}
            }
            if let Some(out) = &now {
                let tick = looked.elapsed() >= TICK;
                // Before each piece, so that a stop is one at once; the history only now and then.
                let why = if tick { self.stopped(who, out) } else { self.refused(who, &out.id, out.part) };
                if let Some(why) = why {
                    line.word(&Word::No { n: out.n, why })?;
                    took.remove(&out.id);
                    now = None;
                } else if tick {
                    looked = Instant::now();
                    let done = out.at.saturating_sub(giver.flow.under_way());
                    let going = Sent { done, total: out.total, state: Sending::Moving };
                    self.offer_is(who, &out.id, out.part, going, tell);
                }
            }
            if !giver.flow.room() {
                if line.quiet() > SILENCE {
                    return Err(ErrorKind::TimedOut.into());
                }
                continue;
            }
            if now.is_none() {
                let Some(ask) = asks.pop_front() else { continue };
                match self.open(who, &ask) {
                    Ok(out) => {
                        line.word(&Word::Head { n: out.n, total: out.total, tag: out.tag, from: out.at })?;
                        let took = took.entry(out.id.clone()).or_insert_with(|| Took::start_at(line.waited()));
                        took.bytes += out.total - out.at;
                        took.files += 1;
                        now = Some(out);
                    }
                    Err(why) => {
                        line.word(&Word::No { n: ask.n, why })?;
                        if why == Why::Gone {
                            let failed = Sent { done: 0, total: 0, state: Sending::Failed };
                            self.offer_is(who, &ask.id, ask.part, failed, tell);
                        }
                        continue;
                    }
                }
            }
            let Some(out) = &mut now else { continue };
            if let Some(end) = giver.go_on(line, out)? {
                if let Some(took) = took.get_mut(&out.id) {
                    took.storage += end.storage;
                }
                if end.same {
                    sent.insert(out.n, (std::mem::take(&mut out.id), out.part, out.total));
                }
                now = None;
            }
        }
    }

    /// Only files and pictures that the history holds, and shares, are ever opened.
    fn open(&self, who: Fingerprint, ask: &Get) -> Result<Out, Why> {
        if !wire::is_name(&ask.id) {
            return Err(Why::Bad);
        }
        if let Some(why) = self.refused(who, &ask.id, ask.part) {
            return Err(why);
        }
        let mut out = match ask.part {
            Part::File(n) => {
                let path = self.store(|s| file_path(s, &ask.id, n)).flatten().ok_or(Why::Gone)?;
                Out::file(ask.n, &ask.id, ask.part, &path).map_err(|_| Why::Gone)?
            }
            Part::Image => {
                let png = self.store(|s| whole(s, &ask.id, Part::Image)).flatten().ok_or(Why::Gone)?;
                Out::memory(ask.n, &ask.id, ask.part, png)
            }
            _ => return Err(Why::Bad),
        };
        if ask.tag == out.tag && ask.offset <= out.total {
            out.start_from(ask.offset).map_err(|_| Why::Gone)?;
        }
        Ok(out)
    }

    /// The switch, or the person at the PC, says no.
    fn refused(&self, who: Fingerprint, id: &str, part: Part) -> Option<Why> {
        let mut state = self.state();
        if state.off {
            return Some(Why::Off);
        }
        let key = (who, id.to_owned());
        let offer = state.offers.get(&key).filter(|_| part == Part::File(0))?;
        if offer.sent.state != Sending::Cancelled {
            return None;
        }
        // Said once: a later Transfer on the phone works again.
        state.offers.remove(&key);
        Some(Why::Cancelled)
    }

    fn stopped(&self, who: Fingerprint, out: &Out) -> Option<Why> {
        let shared = self.store(|s| s.is_shared(&out.id)).unwrap_or(false);
        self.refused(who, &out.id, out.part).or((!shared).then_some(Why::Gone))
    }

    fn offer_is(&self, who: Fingerprint, id: &str, part: Part, sent: Sent, tell: Tell) {
        if part != Part::File(0) {
            return;
        }
        let known = {
            let mut state = self.state();
            let offer = state.offers.get_mut(&(who, id.to_owned())).filter(|o| o.open());
            offer.map(|offer| {
                offer.asked = Some(Instant::now());
                let total = if sent.state == Sending::Failed { offer.sent.total } else { sent.total };
                offer.sent = Sent { total, ..sent };
            })
        };
        if known.is_some() {
            tell(moved());
        }
    }

    // From the phone.

    fn take(&self, who: Fingerprint, line: &mut FileLine, tell: Tell, names: &Sender<Arrived>) -> io::Result<()> {
        struct Coming {
            id: String,
            part: Part,
            file: In,
        }
        let mut taker = Taker::new();
        let mut coming: HashMap<u32, Coming> = HashMap::new();
        let mut told = Instant::now();
        loop {
            match line.next(IDLE)? {
                None => return Ok(()),
                Some(Came::Data { n, len }) => {
                    taker.take(line, len)?;
                    if let Some(one) = coming.get_mut(&n) {
                        let took = one.file.add(&taker.piece[..len]);
                        // Wrong of the phone, and no fault of the disk.
                        if took.as_ref().is_err_and(|e| e.kind() == ErrorKind::InvalidData) {
                            return took;
                        }
                        let on = match took {
                            Ok(()) => self.came(who, &one.id, one.part, &one.file, len),
                            Err(e) => Err(self.full(&one.id, &e, tell)),
                        };
                        if let Err(why) = on {
                            coming.remove(&n);
                            line.word(&Word::No { n, why })?;
                        } else if told.elapsed() >= TICK {
                            told = Instant::now();
                            tell(moved());
                        }
                    }
                    taker.tell(line)?;
                }
                Some(Came::Word(Word::Put { n, id, part, total, tag })) => {
                    if coming.len() > AHEAD || coming.contains_key(&n) {
                        return Err(ErrorKind::InvalidData.into());
                    }
                    let id = self.id_here(id);
                    match self.expect(who, &id, part, total, tag, line.waited(), tell) {
                        Ok(file) => {
                            line.word(&Word::Have { n, from: file.at })?;
                            coming.insert(n, Coming { id, part, file });
                        }
                        Err(why) => line.word(&Word::No { n, why })?,
                    }
                }
                Some(Came::Word(Word::End { n, same, storage })) => {
                    let Some(one) = coming.remove(&n) else { continue };
                    if !same {
                        // It comes again under another number.
                        self.forget_part(&one.id, one.part, &one.file);
                        continue;
                    }
                    if one.file.at != one.file.total {
                        return Err(ErrorKind::InvalidData.into());
                    }
                    line.word(&Word::Kept { n, storage: millis(one.file.storage) })?;
                    let there = Duration::from_millis(storage);
                    if let Some(item) = self.complete(&one.id, one.part, one.file, there, line.waited()) {
                        let _ = names.send(item);
                    }
                }
                Some(Came::Word(Word::Cannot { id })) => {
                    let id = self.id_here(id);
                    coming.retain(|_, one| one.id != id);
                    let changed = {
                        let mut state = self.state();
                        self.cannot(who, &id, &mut state)
                    };
                    if changed {
                        tell(moved());
                    }
                }
                Some(Came::Word(Word::No { n, .. })) => {
                    coming.remove(&n);
                }
                Some(Came::Word(_)) => {}
            }
        }
    }

    /// Get ready for a file that the phone has announced.
    #[allow(clippy::too_many_arguments)]
    fn expect(
        &self,
        who: Fingerprint,
        id: &str,
        part: Part,
        total: u64,
        tag: u64,
        waited: Duration,
        tell: Tell,
    ) -> Result<In, Why> {
        if !wire::is_name(id) || total > part.limit() {
            return Err(Why::Bad);
        }
        let names = self.store(|s| s.away(id)).flatten().ok_or(Why::Gone)?;
        let mut state = self.state();
        if state.off {
            return Err(Why::Off);
        }
        let want = state.wanted.get_mut(id).filter(|w| !w.failed && !w.finishing && w.takes(who));
        let want = want.ok_or(Why::Cancelled)?;
        want.home = Some(who);
        want.took.get_or_insert_with(|| Took::start_at(waited));
        let n = match part {
            Part::Image if names.is_empty() => {
                let sink = Sink::Memory(Vec::with_capacity(total as usize));
                want.files.insert(0, (PathBuf::new(), 0, false));
                return Ok(In { sink, total, at: 0, storage: Duration::ZERO });
            }
            Part::File(n) => n,
            _ => return Err(Why::Bad),
        };
        let announced = names.get(n as usize).map(|f| f.size).ok_or(Why::Bad)?;
        if total > announced.saturating_add(wire::GROWTH) {
            want.failed = true;
            want.files.clear();
            files::discard(&self.folder, id);
            drop(state);
            tell(moved());
            return Err(Why::Gone);
        }
        let path = files::staged(&self.folder, id, n, tag);
        if let Some(old) = want.files.get(&n).filter(|f| f.0 != path) {
            // The source changed since: start this one again.
            let _ = std::fs::remove_file(&old.0);
        }
        match files::open_staged(&self.folder, id, n, tag, total) {
            Ok((file, path, at)) => {
                want.files.insert(n, (path.clone(), at, false));
                Ok(In { sink: Sink::File(file, path), total, at, storage: Duration::ZERO })
            }
            Err(e) => {
                drop(state);
                Err(self.full(id, &e, tell))
            }
        }
    }

    /// Another piece is written. An error: it is not wanted any more.
    fn came(&self, who: Fingerprint, id: &str, part: Part, file: &In, len: usize) -> Result<(), Why> {
        let mut state = self.state();
        if state.off {
            return Err(Why::Off);
        }
        let want = state.wanted.get_mut(id).filter(|w| !w.failed && w.takes(who)).ok_or(Why::Cancelled)?;
        let n = if let Part::File(n) = part { n } else { 0 };
        let here = want.files.get_mut(&n).ok_or(Why::Cancelled)?;
        here.1 = file.at;
        if let Some(took) = &mut want.took {
            took.bytes += len as u64;
        }
        Ok(())
    }

    fn forget_part(&self, id: &str, part: Part, file: &In) {
        if let Sink::File(_, path) = &file.sink {
            let _ = std::fs::remove_file(path);
        }
        let n = if let Part::File(n) = part { n } else { 0 };
        if let Some(want) = self.state().wanted.get_mut(id) {
            want.files.remove(&n);
        }
    }

    /// The disk did not take it.
    fn full(&self, id: &str, e: &io::Error, tell: Tell) -> Why {
        log::error!("sync: a file was not saved: {}", e.kind());
        if let Some(want) = self.state().wanted.get_mut(id) {
            want.failed = true;
            want.files.clear();
        }
        files::discard(&self.folder, id);
        tell(moved());
        Why::Full
    }

    /// One file is whole. `Some`: and so is the item.
    fn complete(&self, id: &str, part: Part, file: In, there: Duration, waited: Duration) -> Option<Arrived> {
        let names = self.store(|s| s.away(id)).flatten()?;
        let mut state = self.state();
        let want = state.wanted.get_mut(id).filter(|w| !w.failed && !w.finishing)?;
        if let Some(took) = &mut want.took {
            took.files += 1;
            took.storage += file.storage;
            took.there += there;
        }
        let n = if let Part::File(n) = part { n } else { 0 };
        want.files.get_mut(&n)?.2 = true;
        let what = match file.sink {
            Sink::Memory(png) => What::Picture(png),
            Sink::File(file, _) => {
                // Closed before it is renamed.
                drop(file);
                if want.files.len() != names.len() || !want.files.values().all(|f| f.2) {
                    return None;
                }
                What::Files(want.files.values().map(|f| f.0.clone()).collect(), names)
            }
        };
        want.finishing = true;
        let took = want.took.take().unwrap_or_else(Took::start);
        Some(Arrived { id: id.to_owned(), what, took, waited })
    }

    /// Give a whole item its names and tell the history.
    fn name(&self, item: Arrived, tell: Tell) {
        let Arrived { id, what, mut took, waited } = item;
        let started = Instant::now();
        let done = match what {
            What::Files(staged, names) => self.finish(&id, &staged, &names),
            What::Picture(png) => self.keep_picture(&id, png),
        };
        took.storage += started.elapsed();
        let mut state = self.state();
        let effects = match done {
            Ok(()) => {
                state.wanted.remove(&id);
                log::info!("{}", took.on_lane("from a phone", waited));
                Effects { changed: true, transfers: true, ..Effects::default() }
            }
            Err(e) => {
                log::error!("sync: a file was not saved: {}", e.kind());
                if let Some(want) = state.wanted.get_mut(&id) {
                    (want.failed, want.finishing) = (true, false);
                    want.files.clear();
                }
                files::discard(&self.folder, &id);
                moved()
            }
        };
        drop(state);
        tell(effects);
    }

    fn keep_picture(&self, id: &str, png: Vec<u8>) -> io::Result<()> {
        let bad = || io::Error::from(ErrorKind::InvalidData);
        let picture: Content = wire::picture(png, Vec::new()).ok_or_else(bad)?;
        let hash = content_hash(&picture);
        self.store(|s| match s.find_hash(&hash) == Some(id) {
            true => s.fetched(id, picture),
            false => Err(bad()),
        })
        .unwrap_or_else(|| Err(ErrorKind::NotFound.into()))
    }
}
