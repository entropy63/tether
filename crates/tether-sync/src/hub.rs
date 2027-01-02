//! The PC's side of sync. The PC decides how changes merge; the phone only asks.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{File, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;
use tether_clip::{
    content_hash, Applied, Arrived, Change, ChangeBody, Content, Limits, Merged, Place, PlaceKind, Policy, Store, Tab,
};
use tether_link::client::Closer;
use tether_link::Fingerprint;

use crate::files;
use crate::lane::Took;
use crate::wire::{self, Answer, Ask, Need, Part, Reply, Request, Why};

mod lane;

const DAY_MS: u64 = 86_400_000;
/// Content being received is held in memory; more than this and it starts over.
const BUFFERS_MAX: usize = 100 * 1024 * 1024;
/// A phone copy older than this does not become the PC's clipboard.
const FRESH_MS: u64 = DAY_MS;

/// The history as the app holds it.
pub trait Library: Send + Sync {
    /// Run `work` on the history. `false` when there is none to work on.
    fn with_store(&self, work: &mut dyn FnMut(&mut Store)) -> bool;
    fn limits(&self) -> Limits;
    /// What the person calls this paired device. Asked before the history is locked.
    fn name_of(&self, _who: Fingerprint) -> String {
        String::new()
    }
    /// What the PC calls an item of this phone: see [`crate::Replica::name_of`]. Not for a PC.
    fn called(&self, id: &str) -> String {
        id.to_owned()
    }
}

/// What a message led to, for the app to act on.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Effects {
    /// The history changed.
    pub changed: bool,
    /// The newest copy now came from the phone: it may become the PC's clipboard.
    pub newest: Option<String>,
    /// A transfer moved on, finished or failed.
    pub transfers: bool,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TransferState {
    /// Asked for; the phone has not started.
    Waiting,
    Moving,
    Failed,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub done: u64,
    pub total: u64,
    pub state: TransferState,
}

/// How far a file the person pressed "Send" for has got.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Sending {
    /// The phone has not started.
    Waiting,
    Moving,
    /// The phone has the whole file.
    Done,
    /// Stopped on the PC or on the phone.
    Cancelled,
    /// The file cannot be read here any more.
    Failed,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sent {
    pub done: u64,
    pub total: u64,
    pub state: Sending,
}

/// Items named in one [`Reply::News`], of each kind.
const NEWS: usize = 100;

/// A phone that has not asked for a piece this long is told again.
const OFFER_AGAIN: Duration = Duration::from_secs(30);

struct Offer {
    sent: Sent,
    told: Option<Instant>,
    asked: Option<Instant>,
    /// Since its first piece, when it goes piece by piece.
    took: Option<Took>,
}

impl Offer {
    fn open(&self) -> bool {
        matches!(self.sent.state, Sending::Waiting | Sending::Moving)
    }

    fn due(&self) -> bool {
        let quiet = |at: Option<Instant>| at.is_none_or(|at| at.elapsed() >= OFFER_AGAIN);
        self.open() && quiet(self.told) && quiet(self.asked)
    }
}

/// What one device has said about itself.
#[derive(Default)]
struct Device {
    /// Its last wait said whether it fetches what is offered. `None`: not heard since the start.
    takes_files: Option<bool>,
    /// How many of its waits are held now, and when it last said anything.
    waiting: u32,
    seen: Option<Instant>,
}

/// A device heard this recently is there: apps pause for 2 s between two waits.
const PRESENT: Duration = Duration::from_secs(10);

impl Device {
    fn present(&self) -> bool {
        self.waiting > 0 || self.seen.is_some_and(|at| at.elapsed() < PRESENT)
    }
}

#[derive(Default)]
struct Want {
    total: u64,
    /// For each file: the staged path and how much of it is here, and whether that is all.
    files: BTreeMap<u32, (PathBuf, u64, bool)>,
    failed: bool,
    /// All of it is here and is being given its name.
    finishing: bool,
    /// Since its first piece, when it comes piece by piece.
    took: Option<Took>,
    /// Who has the content: known from the item, or the first that began to send it.
    home: Option<Fingerprint>,
    /// Whom it can be asked of, and who has said that it cannot send it.
    paired: Vec<Fingerprint>,
    refused: Vec<Fingerprint>,
}

impl Want {
    /// Whether the content is to come from `who`.
    fn takes(&self, who: Fingerprint) -> bool {
        !self.refused.contains(&who) && self.home.is_none_or(|h| h == who || self.refused.contains(&h))
    }

    /// `who` cannot send it. `true`: nobody is left to ask.
    fn refuse(&mut self, who: Fingerprint, devices: &HashMap<Fingerprint, Device>) -> bool {
        self.refused.push(who);
        // When its home says no, most likely nobody has it: one that is away is not waited for.
        let there = |p: &Fingerprint| self.home.is_none() || devices.get(p).is_some_and(Device::present);
        !self.paired.iter().any(|p| !self.refused.contains(p) && there(p))
    }
}

type PartKey = (String, Part);
type Parts = HashMap<PartKey, Vec<u8>>;

/// Keep what is held in memory under `max` bytes: all but the part being filled is
/// dropped, and sent again from the start when the phone comes to it.
fn make_room(parts: &mut Parts, keep: &PartKey, max: usize) {
    if parts.values().map(Vec::len).sum::<usize>() > max {
        parts.retain(|key, _| key == keep);
    }
}

#[derive(Default)]
struct State {
    off: bool,
    /// Content on its way to the PC.
    parts: Parts,
    /// The content last sent to the phone, so that each piece does not read it again.
    serving: Option<(PartKey, Arc<Vec<u8>>)>,
    wanted: BTreeMap<String, Want>,
    /// By the device that is to fetch it, and the item.
    offers: HashMap<(Fingerprint, String), Offer>,
    devices: HashMap<Fingerprint, Device>,
    /// The connections for files, one for each device and way: see [`Hub::lane`].
    lanes: HashMap<(Fingerprint, bool), Closer>,
    /// Goes up with everything a waiting phone should look at.
    news: u64,
}

pub struct Hub<L> {
    lib: L,
    /// Where transferred files go.
    folder: PathBuf,
    state: Mutex<State>,
    news: Condvar,
    lane_over: Condvar,
}

fn no(why: Why) -> Reply {
    Reply::No { why }
}

impl<L: Library> Hub<L> {
    pub fn new(lib: L, folder: PathBuf) -> Self {
        files::discard_old(&folder);
        Self { lib, folder, state: Mutex::default(), news: Condvar::new(), lane_over: Condvar::new() }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn store<R>(&self, work: impl FnOnce(&mut Store) -> R) -> Option<R> {
        let mut work = Some(work);
        let mut out = None;
        self.lib.with_store(&mut |store| {
            if let Some(work) = work.take() {
                out = Some(work(store));
            }
        });
        out
    }

    fn wake(&self, state: &mut State) {
        state.news += 1;
        self.news.notify_all();
    }

    /// Call after every change to the history made on the PC.
    pub fn changed(&self) {
        let mut state = self.state();
        self.wake(&mut state);
    }

    /// The "Sync with phone" switch. Turning it off stops every transfer.
    pub fn set_on(&self, on: bool) {
        let mut state = self.state();
        state.off = !on;
        if !on {
            state.parts.clear();
            state.serving = None;
            state.offers.clear();
            for id in std::mem::take(&mut state.wanted).into_keys() {
                files::discard(&self.folder, &id);
            }
        }
        self.wake(&mut state);
    }

    /// Transfer was pressed: ask the device that has this item's content, or all that are
    /// `paired` if that is not known. `false`: nobody can be asked.
    pub fn want(&self, id: &str, paired: &[Fingerprint]) -> bool {
        let item = self.store(|s| s.item(id).filter(|i| i.away)).flatten();
        let Some(item) = item.filter(|_| !paired.is_empty()) else { return false };
        let home = item.home.as_deref().and_then(Fingerprint::from_hex).filter(|h| paired.contains(h));
        let mut state = self.state();
        if state.off {
            return false;
        }
        let want = state.wanted.entry(id.to_owned()).or_default();
        (want.total, want.failed, want.home) = (item.file_bytes, false, home);
        (want.paired, want.refused) = (paired.to_vec(), Vec::new());
        self.wake(&mut state);
        true
    }

    /// "Send a file": have the device `to` fetch this one-file item, now or when it is back.
    /// `false` when its app cannot do that (it then shows the item with a Transfer button).
    pub fn offer(&self, to: Fingerprint, id: &str) -> bool {
        let total = self.store(|s| s.item(id).filter(|i| i.file_count == 1).map(|i| i.file_bytes)).flatten();
        let Some(total) = total else { return false };
        let mut state = self.state();
        if state.off || state.devices.get(&to).is_some_and(|d| d.takes_files == Some(false)) {
            return false;
        }
        let sent = Sent { done: 0, total, state: Sending::Waiting };
        state.offers.insert((to, id.to_owned()), Offer { sent, told: None, asked: None, took: None });
        self.wake(&mut state);
        true
    }

    /// The person at the PC stopped a send to this device.
    pub fn withdraw(&self, to: Fingerprint, id: &str) {
        let mut state = self.state();
        if let Some(offer) = state.offers.get_mut(&(to, id.to_owned())).filter(|o| o.open()) {
            offer.sent.state = Sending::Cancelled;
        }
        self.wake(&mut state);
    }

    /// How a send to this device is going.
    pub fn sending(&self, to: Fingerprint, id: &str) -> Option<Sent> {
        self.state().offers.get(&(to, id.to_owned())).map(|o| o.sent)
    }

    /// The device was removed: nothing waits for it any more.
    pub fn forget(&self, who: Fingerprint) {
        let mut state = self.state();
        state.devices.remove(&who);
        state.offers.retain(|(to, _), _| *to != who);
        let State { wanted, parts, .. } = &mut *state;
        for (id, want) in wanted {
            want.paired.retain(|p| *p != who);
            if want.home == Some(who) || want.paired.iter().all(|p| want.refused.contains(p)) {
                want.failed = true;
                self.drop_what_came(id, want, parts);
            }
        }
        self.wake(&mut state);
    }

    /// Half of a content is of no use when nobody sends the rest.
    fn drop_what_came(&self, id: &str, want: &mut Want, parts: &mut Parts) {
        want.files.clear();
        parts.remove(&(id.to_owned(), Part::Image));
        files::discard(&self.folder, id);
    }

    /// The person stopped a transfer. What had arrived is removed.
    pub fn cancel(&self, id: &str) {
        let mut state = self.state();
        state.wanted.remove(id);
        state.parts.remove(&(id.to_owned(), Part::Image));
        if wire::is_id(id) {
            files::discard(&self.folder, id);
        }
        self.wake(&mut state);
    }

    /// The transfers asked for on the PC.
    pub fn transfers(&self) -> Vec<(String, Transfer)> {
        let state = self.state();
        state
            .wanted
            .iter()
            .map(|(id, w)| {
                let picture = state.parts.get(&(id.clone(), Part::Image)).map_or(0, |p| p.len() as u64);
                let done = picture + w.files.values().map(|f| f.1).sum::<u64>();
                let moving = if done > 0 { TransferState::Moving } else { TransferState::Waiting };
                let now = if w.failed { TransferState::Failed } else { moving };
                (id.clone(), Transfer { done, total: w.total, state: now })
            })
            .collect()
    }

    /// Answer one message from the paired device `who`. May block while it asks to wait.
    pub fn handle(&self, who: Fingerprint, body: Value, clock: impl Fn() -> u64) -> (Value, Effects) {
        let mut effects = Effects::default();
        let reply = match serde_json::from_value::<Request>(body) {
            Err(_) => no(Why::Bad),
            Ok(request) if request.v != wire::VERSION => no(Why::Version),
            Ok(Request { now, ask, rules, .. }) => {
                let stamped = rules >= wire::BY_STAMP && self.store(|s| s.new_rules()).unwrap_or(false);
                self.answer(who, stamped, ask, now, &clock, &mut effects)
            }
        };
        let answer = Answer { now: clock(), reply };
        (serde_json::to_value(answer).unwrap_or(Value::Null), effects)
    }

    /// The id here of an item that a partner calls `name`. One that is not here (yet) keeps
    /// the name: only what is on its way in memory is ever filed under it.
    fn id_of(&self, stamped: bool, name: String) -> String {
        match stamped {
            true => self.store(|s| s.by_name(&name)).flatten().unwrap_or(name),
            false => name,
        }
    }

    fn answer(
        &self,
        who: Fingerprint,
        stamped: bool,
        ask: Ask,
        theirs: u64,
        clock: &impl Fn() -> u64,
        effects: &mut Effects,
    ) -> Reply {
        self.state().devices.entry(who).or_default().seen = Some(Instant::now());
        if let Ask::Wait { epoch, cursor, secs, takes_files } = ask {
            {
                let mut state = self.state();
                state.devices.entry(who).or_default().takes_files = Some(takes_files);
                if !takes_files {
                    // Offered before this app was heard: it has the item with a Transfer button.
                    let before = state.offers.len();
                    state.offers.retain(|(to, _), o| *to != who || !o.open());
                    effects.transfers |= state.offers.len() < before;
                }
            }
            return self.wait(who, stamped, &epoch, cursor, secs);
        }
        if self.state().off {
            return no(Why::Off);
        }
        match ask {
            Ask::Hello => {
                let rules = if stamped { wire::BY_STAMP } else { wire::BY_TIME };
                self.store(|s| Reply::Hello { epoch: epoch_of(s, stamped), rules }).unwrap_or(no(Why::Off))
            }
            Ask::Push { changes } if stamped => self.push_stamped(who, changes, theirs, clock(), effects),
            Ask::Push { changes } => self.push(who, changes, theirs, clock(), effects),
            Ask::Pull { epoch, cursor } => self.pull(stamped, &epoch, cursor),
            Ask::Get { id, part, offset } => self.serve(who, &self.id_of(stamped, id), part, offset, effects),
            Ask::Put { id, part, offset, total, tag, data } => {
                self.put(who, &self.id_of(stamped, id), part, offset, total, tag, &data, effects)
            }
            Ask::Cancel { id: name } => {
                let id = self.id_of(stamped, name.clone());
                let mut state = self.state();
                if let Some(offer) = state.offers.get_mut(&(who, id.clone())).filter(|o| o.open()) {
                    offer.sent.state = Sending::Cancelled;
                    effects.transfers = true;
                }
                effects.transfers |= self.cannot(who, &id, &mut state);
                Reply::Pushed { done: vec![name], need: Vec::new(), renamed: Vec::new() }
            }
            Ask::Wait { .. } => no(Why::Bad),
        }
    }

    /// `who` cannot or will not send this item. `true`: that changes something.
    fn cannot(&self, who: Fingerprint, id: &str, state: &mut State) -> bool {
        let State { wanted, devices, parts, .. } = state;
        // From another than the one that is asked it counts for nothing.
        let Some(want) = wanted.get_mut(id).filter(|w| !w.finishing && w.takes(who)) else { return false };
        want.failed |= want.refuse(who, devices);
        self.drop_what_came(id, want, parts);
        // Another one may be asked now.
        self.wake(state);
        true
    }

    fn wait(&self, who: Fingerprint, stamped: bool, epoch: &str, cursor: u64, secs: u32) -> Reply {
        self.state().devices.entry(who).or_default().waiting += 1;
        let reply = self.news_for(who, stamped, epoch, cursor, secs);
        // Not there any more: it was removed meanwhile.
        if let Some(device) = self.state().devices.get_mut(&who) {
            device.waiting = device.waiting.saturating_sub(1);
            device.seen = Some(Instant::now());
        }
        reply
    }

    fn news_for(&self, who: Fingerprint, stamped: bool, epoch: &str, cursor: u64, secs: u32) -> Reply {
        let until = Instant::now() + Duration::from_secs(u64::from(secs.min(wire::MAX_WAIT_SECS)));
        loop {
            let (seen, off, wanted, due) = {
                let state = self.state();
                let asked = state.wanted.iter().filter(|(_, w)| !w.failed && !w.finishing && w.takes(who));
                let wanted: Vec<String> = asked.map(|(id, _)| id.clone()).take(NEWS).collect();
                let mine = state.offers.iter().filter(|((to, _), o)| *to == who && o.due());
                let due: Vec<String> = mine.map(|((_, id), _)| id.clone()).take(NEWS).collect();
                (state.news, state.off, wanted, due)
            };
            if !off {
                let asked = self.store(|s| {
                    let changes = epoch_of(s, stamped) != epoch || !news_after(s, stamped, cursor).is_empty();
                    let name = |id: &String| if stamped { s.name_of(id) } else { id.clone() };
                    (changes, wanted.iter().map(name).collect::<Vec<_>>())
                });
                let Some((changes, wanted)) = asked else { return no(Why::Off) };
                if changes || !wanted.is_empty() || !due.is_empty() {
                    let mut state = self.state();
                    for id in &due {
                        if let Some(offer) = state.offers.get_mut(&(who, id.clone())) {
                            offer.told = Some(Instant::now());
                        }
                    }
                    return Reply::News { changes, wanted, offered: due };
                }
            }
            let mut state = self.state();
            while state.news == seen {
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    let nothing = Reply::News { changes: false, wanted: Vec::new(), offered: Vec::new() };
                    return if off { no(Why::Off) } else { nothing };
                }
                state = self.news.wait_timeout(state, left).unwrap_or_else(|p| p.into_inner()).0;
            }
        }
    }

    /// From a partner that goes by stamps. Nothing is renamed and nobody decides: both sides
    /// come to the same by themselves.
    fn push_stamped(
        &self,
        who: Fingerprint,
        changes: Vec<Change>,
        theirs: u64,
        now: u64,
        effects: &mut Effects,
    ) -> Reply {
        let name = self.lib.name_of(who);
        self.push_by(changes, now, effects, |store, mut change, parts, limits| {
            if !wire::check_stamped(&mut change) {
                log::warn!("sync: a change from the phone broke the rules");
                return Ok(Pushed::Dropped);
            }
            wire::shift_change(&mut change, theirs, now);
            for place in [&mut change.from, &mut change.home].into_iter().flatten().filter(|p| p.name.is_empty()) {
                place.name.clone_from(&name);
            }
            // First without its content, which is asked for only if the change counts.
            let mut merged = store.merge(change.clone(), Arrived::Nothing, now)?;
            if merged == Merged::NeedContent {
                let arrived = match arrival(store, who, &change, parts, limits, now) {
                    Arrival::Ready(arrived) => arrived,
                    Arrival::Need(wanted) => return Ok(Pushed::Need(wanted)),
                    Arrival::Refused => return Ok(Pushed::Dropped),
                };
                merged = store.merge(change, arrived, now)?;
            }
            Ok(match merged {
                Merged::Changed { id } => Pushed::Changed(id),
                Merged::Same | Merged::NeedContent => Pushed::Dropped,
            })
        })
    }

    /// From a phone that does not know stamps.
    fn push(&self, who: Fingerprint, changes: Vec<Change>, theirs: u64, now: u64, effects: &mut Effects) -> Reply {
        // It says nothing about itself, so its key stands in for the id of its history.
        let id = u64::from_str_radix(&who.to_hex()[..16], 16).unwrap_or(0);
        let caller = Place { id, name: self.lib.name_of(who), kind: PlaceKind::Other };
        self.push_by(changes, now, effects, |store, mut change, parts, limits| {
            if !wire::check(&mut change) {
                log::warn!("sync: a change from the phone broke the rules");
                return Ok(Pushed::Dropped);
            }
            wire::shift_change(&mut change, theirs, now);
            change.from = change.from_phone.then(|| caller.clone());
            let arrived = match arrival(store, who, &change, parts, limits, now) {
                Arrival::Ready(arrived) => arrived,
                Arrival::Need(wanted) => return Ok(Pushed::Need(wanted)),
                Arrival::Refused => return Ok(Pushed::Dropped),
            };
            Ok(match store.apply(change, arrived, Policy::Newer, now)? {
                Applied::Done { id } => Pushed::Changed(id),
                Applied::NeedContent { .. } => Pushed::Dropped,
            })
        })
    }

    fn push_by(
        &self,
        changes: Vec<Change>,
        now: u64,
        effects: &mut Effects,
        take: impl Fn(&mut Store, Change, &Parts, &Limits) -> std::io::Result<Pushed>,
    ) -> Reply {
        if changes.len() > wire::PAGE_ITEMS {
            return no(Why::Bad);
        }
        let limits = self.lib.limits();
        // Only what belongs to these changes: another device may be telling something too.
        let mut parts: Parts = {
            let mut state = self.state();
            let mine: HashSet<&str> = changes.iter().map(|c| c.id.as_str()).collect();
            let keys: Vec<PartKey> = state.parts.keys().filter(|k| mine.contains(k.0.as_str())).cloned().collect();
            keys.into_iter().filter_map(|key| state.parts.remove_entry(&key)).collect()
        };
        let merged = self.store(|store| {
            let top = |s: &Store| s.list(Tab::History, "", 0, 1).items.into_iter().next();
            let before = top(store).map(|i| i.id);
            let mut done = Vec::new();
            let mut need = Vec::new();
            let mut touched = Vec::new();
            let mut renamed = Vec::new();
            let mut failed = false;
            let flushed = store.batch(|store| {
                for change in changes {
                    let sent = change.id.clone();
                    match take(store, change, &parts, &limits) {
                        Ok(Pushed::Need(wanted)) => need.push(Need { id: sent, parts: wanted }),
                        Ok(taken) => {
                            if let Pushed::Changed(id) = taken {
                                // Of no use to a partner that goes by names.
                                if id != sent {
                                    renamed.push((sent.clone(), id.clone()));
                                }
                                touched.push(id);
                            }
                            parts.retain(|(id, _), _| id != &sent);
                            done.push(sent);
                        }
                        Err(e) => {
                            log::error!("sync: a change was not saved: {}", e.kind());
                            failed = true;
                            break;
                        }
                    }
                }
            });
            if let Err(e) = flushed {
                log::error!("sync: the history was not flushed: {}", e.kind());
                failed = true;
            }
            // Age limits are applied on the hour; the size limit at once. (Cleaning
            // rewrites the log, too much to do for every page of a first sync.)
            if limits.max_bytes > 0 && store.stored_bytes() > limits.max_bytes {
                if let Err(e) = store.clean(&limits, now) {
                    log::warn!("sync: history not cleaned: {}", e.kind());
                }
            }
            let newest = top(store)
                .filter(|i| Some(&i.id) != before.as_ref() && touched.contains(&i.id))
                .filter(|i| i.from_phone && !i.away && now.saturating_sub(i.copied_ms) <= FRESH_MS)
                .map(|i| i.id);
            (done, need, renamed, !touched.is_empty(), newest, failed)
        });
        {
            let mut state = self.state();
            state.parts.extend(parts);
            if merged.as_ref().is_some_and(|m| m.3) {
                self.wake(&mut state);
            }
        }
        let Some((done, need, renamed, changed, newest, failed)) = merged else { return no(Why::Off) };
        effects.changed |= changed;
        effects.newest = newest;
        if failed {
            return no(Why::Full);
        }
        Reply::Pushed { done, need, renamed }
    }

    fn pull(&self, stamped: bool, epoch: &str, cursor: u64) -> Reply {
        let page = |store: &mut Store| {
            let ours = epoch_of(store, stamped);
            let cursor = if epoch != ours || cursor > store.sync_rev() { 0 } else { cursor };
            let list = news_after(store, stamped, cursor);
            let mut changes: Vec<(u64, Change)> = Vec::new();
            let mut bytes = 0;
            let mut upto = cursor;
            let mut more = false;
            for (rev, id) in list {
                let (found, check): (_, fn(&mut Change) -> bool) = match stamped {
                    true => (store.news(&id), wire::check_stamped),
                    false => (store.change(&id), wire::check),
                };
                let change = match found {
                    Ok(found) => found.and_then(|(_, mut change)| check(&mut change).then_some(change)),
                    Err(e) => {
                        log::warn!("sync: an item could not be read: {}", e.kind());
                        None
                    }
                };
                if let Some(change) = change {
                    let size = serde_json::to_vec(&change).map_or(0, |j| j.len());
                    let full = changes.len() == wire::PAGE_ITEMS || bytes + size > wire::PAGE_BYTES;
                    if full && !changes.is_empty() {
                        // Never cut between two changes of the same revision.
                        if rev == upto && changes.first().is_some_and(|c| c.0 < rev) {
                            changes.retain(|c| c.0 < rev);
                            upto = changes.last().map_or(cursor, |c| c.0);
                        }
                        more = true;
                        break;
                    }
                    bytes += size;
                    changes.push((rev, change));
                }
                upto = rev;
            }
            let changes = changes.into_iter().map(|c| c.1).collect();
            Reply::Page { epoch: ours, changes, cursor: upto, more }
        };
        self.store(|store| store.with_log(page)).unwrap_or(no(Why::Off))
    }

    /// [`Self::get`], keeping count of a file that was sent from here.
    fn serve(&self, who: Fingerprint, id: &str, part: Part, offset: u64, effects: &mut Effects) -> Reply {
        let key = (who, id.to_owned());
        let offered = part == Part::File(0) && self.state().offers.contains_key(&key);
        if !offered {
            return self.get(id, part, offset);
        }
        if self.state().offers.get(&key).is_some_and(|o| o.sent.state == Sending::Cancelled) {
            // Said once: a later Transfer on the phone works again.
            self.state().offers.remove(&key);
            return no(Why::Cancelled);
        }
        let reply = self.get(id, part, offset);
        if let Some(offer) = self.state().offers.get_mut(&key).filter(|o| o.open()) {
            offer.asked = Some(Instant::now());
            match &reply {
                Reply::Data { total, data, .. } => {
                    let end = offset + wire::decode(data).map_or(0, |d| d.len() as u64);
                    offer.sent = Sent { done: end, total: *total, state: Sending::Moving };
                    let took = offer.took.get_or_insert_with(Took::start);
                    took.bytes += end - offset;
                    if end >= *total {
                        offer.sent.state = Sending::Done;
                        log::info!("{}", took.in_pieces("to a phone"));
                    }
                }
                _ => offer.sent.state = Sending::Failed,
            }
            effects.transfers = true;
        }
        reply
    }

    fn get(&self, id: &str, part: Part, offset: u64) -> Reply {
        if !wire::is_name(id) {
            return no(Why::Bad);
        }
        if let Part::File(n) = part {
            let path = self.store(|s| file_path(s, id, n)).flatten();
            return match path.map(|p| read_piece(&p, offset)) {
                Some(Ok((total, tag, piece))) => Reply::Data { total, tag, data: wire::encode(&piece) },
                _ => no(Why::Gone),
            };
        }
        let key = (id.to_owned(), part);
        let held = self.state().serving.as_ref().filter(|s| s.0 == key && offset > 0).map(|s| s.1.clone());
        let data = match held {
            Some(data) => data,
            None => {
                let Some(data) = self.store(|s| whole(s, id, part)).flatten() else { return no(Why::Gone) };
                let data = Arc::new(data);
                self.state().serving = Some((key, data.clone()));
                data
            }
        };
        let total = data.len() as u64;
        if offset > total {
            return no(Why::Bad);
        }
        let from = offset as usize;
        let to = data.len().min(from + wire::CHUNK);
        if to == data.len() {
            self.state().serving = None;
        }
        Reply::Data { total, tag: 0, data: wire::encode(&data[from..to]) }
    }

    #[allow(clippy::too_many_arguments)]
    fn put(
        &self,
        who: Fingerprint,
        id: &str,
        part: Part,
        offset: u64,
        total: u64,
        tag: u64,
        data: &str,
        effects: &mut Effects,
    ) -> Reply {
        let piece = wire::decode(data);
        let Some(piece) = piece.filter(|p| {
            wire::is_name(id) && total <= part.limit() && offset.checked_add(p.len() as u64).is_some_and(|e| e <= total)
        }) else {
            return no(Why::Bad);
        };
        if let Part::File(n) = part {
            return self.put_file(who, id, n, offset, total, tag, &piece, effects);
        }
        let key = (id.to_owned(), part);
        let complete = {
            let mut state = self.state();
            if let Some(want) = state.wanted.get_mut(id).filter(|_| part == Part::Image) {
                if !want.takes(who) {
                    return no(Why::Cancelled);
                }
                want.home = Some(who);
            }
            if offset == 0 {
                state.parts.remove(&key);
                let held: usize = state.parts.values().map(Vec::len).sum();
                if held as u64 + total > BUFFERS_MAX as u64 {
                    state.parts.clear();
                }
                state.parts.insert(key.clone(), Vec::new());
            }
            let buffer = state.parts.entry(key.clone()).or_default();
            if buffer.len() as u64 != offset {
                return Reply::Have { offset: buffer.len() as u64 };
            }
            buffer.extend_from_slice(&piece);
            let now = buffer.len() as u64;
            // Checked with every piece: many parts may be started while all are small.
            make_room(&mut state.parts, &key, BUFFERS_MAX);
            effects.transfers |= state.wanted.contains_key(id);
            (now, part == Part::Image && now == total && state.wanted.contains_key(id))
        };
        let (held, finishes_transfer) = complete;
        if finishes_transfer {
            let png = self.state().parts.remove(&key).unwrap_or_default();
            let stored = self.store(|s| {
                let hash = wire::picture(png.clone(), Vec::new()).map(|c| content_hash(&c));
                let same = hash.is_some_and(|h| s.find_hash(&h) == Some(id));
                let picture = wire::picture(png, Vec::new()).filter(|_| same)?;
                Some(s.fetched(id, picture).is_ok())
            });
            let mut state = self.state();
            match stored.flatten() {
                Some(true) => {
                    state.wanted.remove(id);
                    effects.changed = true;
                }
                _ => {
                    if let Some(w) = state.wanted.get_mut(id) {
                        w.failed = true;
                    }
                    return no(Why::Bad);
                }
            }
        }
        Reply::Have { offset: held }
    }

    #[allow(clippy::too_many_arguments)]
    fn put_file(
        &self,
        who: Fingerprint,
        id: &str,
        n: u32,
        offset: u64,
        total: u64,
        tag: u64,
        piece: &[u8],
        effects: &mut Effects,
    ) -> Reply {
        let Some(names) = self.store(|s| s.away(id)).flatten() else { return no(Why::Gone) };
        let mut state = self.state();
        let Some(want) = state.wanted.get_mut(id).filter(|w| !w.failed && !w.finishing && w.takes(who)) else {
            return no(Why::Cancelled);
        };
        want.home = Some(who);
        let Some(announced) = names.get(n as usize).map(|f| f.size) else { return no(Why::Bad) };
        if total > announced.saturating_add(wire::GROWTH) {
            want.failed = true;
            want.files.clear();
            files::discard(&self.folder, id);
            effects.transfers = true;
            return no(Why::Gone);
        }
        let path = files::staged(&self.folder, id, n, tag);
        if let Some(old) = want.files.get(&n).filter(|f| f.0 != path) {
            // The source changed since: start this one again.
            let _ = std::fs::remove_file(&old.0);
        }
        let mut here = files::staged_len(&path);
        let mut result = Ok(());
        if here == offset {
            result = std::fs::create_dir_all(&self.folder)
                .and_then(|()| files::append(&path, offset, piece))
                .map(|end| here = end);
        }
        effects.transfers = true;
        if result.is_ok() {
            let whole = here == total && path.is_file();
            want.files.insert(n, (path, here, whole));
            want.took.get_or_insert_with(Took::start).bytes += piece.len() as u64;
            if want.files.len() == names.len() && want.files.values().all(|f| f.2) {
                let staged: Vec<PathBuf> = want.files.values().map(|f| f.0.clone()).collect();
                drop(state);
                result = self.finish(id, &staged, &names);
                state = self.state();
                if result.is_ok() {
                    if let Some(took) = state.wanted.remove(id).and_then(|w| w.took) {
                        log::info!("{}", took.in_pieces("from a phone"));
                    }
                    effects.changed = true;
                }
            }
        }
        match result {
            Ok(()) => Reply::Have { offset: here },
            Err(e) => {
                log::error!("sync: a file was not saved: {}", e.kind());
                files::discard(&self.folder, id);
                if let Some(want) = state.wanted.get_mut(id) {
                    want.failed = true;
                    want.files.clear();
                }
                no(Why::Full)
            }
        }
    }

    /// Every file is here: give them their names, then tell the history.
    fn finish(&self, id: &str, staged: &[PathBuf], names: &[tether_clip::FileInfo]) -> std::io::Result<()> {
        publish_all(&self.folder, staged, names, |content| {
            self.store(|s| s.fetched(id, content)).unwrap_or_else(|| Err(std::io::ErrorKind::NotFound.into()))
        })
    }
}

/// Name every staged file and hand the list to `keep`. On a failure nothing stays.
pub(crate) fn publish_all(
    folder: &Path,
    staged: &[PathBuf],
    names: &[tether_clip::FileInfo],
    keep: impl FnOnce(Content) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut paths = Vec::new();
    let mut bytes = 0;
    let done = staged
        .iter()
        .zip(names)
        .try_for_each(|(part, file)| {
            let size = files::staged_len(part);
            let path = files::publish(folder, part, &file.name)?;
            bytes += size;
            paths.push(path);
            Ok(())
        })
        .and_then(|()| {
            let text = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            keep(Content::Files { paths: text, bytes })
        });
    if done.is_err() {
        for path in paths {
            let _ = std::fs::remove_file(path);
        }
    }
    done
}

/// The whole of a text, picture or preview of a shared item.
pub(crate) fn whole(store: &Store, id: &str, part: Part) -> Option<Vec<u8>> {
    if !store.is_shared(id) {
        return None;
    }
    match (part, part == Part::Thumb) {
        (_, true) => store.thumb(id),
        (Part::Text, _) => match store.content(id).ok()? {
            Content::Text { text, .. } => Some(text.into_bytes()),
            _ => None,
        },
        (Part::Image, _) => match store.content(id).ok()? {
            Content::Image { png, .. } => Some(png),
            _ => None,
        },
        _ => None,
    }
}

/// Where the n-th file of a shared item is. Only paths the history holds are ever read.
pub(crate) fn file_path(store: &Store, id: &str, n: u32) -> Option<PathBuf> {
    if !store.is_shared(id) {
        return None;
    }
    match store.content(id).ok()? {
        Content::Files { paths, .. } => paths.get(n as usize).map(PathBuf::from),
        _ => None,
    }
}

/// The piece of a file at `offset`, with the size and a tag of this version of it.
pub(crate) fn read_piece(path: &Path, offset: u64) -> std::io::Result<(u64, u64, Vec<u8>)> {
    let data = std::fs::metadata(path)?;
    if !data.is_file() || data.len() > wire::MAX_FILE {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let tag = version(&data);
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut piece = Vec::with_capacity(wire::CHUNK);
    file.take(wire::CHUNK as u64).read_to_end(&mut piece)?;
    Ok((data.len(), tag, piece))
}

/// A number that changes when the file does.
pub(crate) fn version(data: &Metadata) -> u64 {
    let changed = data.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
    (changed as u64).rotate_left(20) ^ data.len()
}

/// What became of a pushed change.
enum Pushed {
    /// The item, under its id here, may be different now.
    Changed(String),
    /// Known, older than what is here, or not to be had.
    Dropped,
    Need(Vec<Part>),
}

fn epoch_of(store: &Store, stamped: bool) -> String {
    format!("{}{}", if stamped { wire::STAMPED } else { "" }, store.epoch())
}

fn news_after(store: &Store, stamped: bool, cursor: u64) -> Vec<(u64, String)> {
    if stamped {
        store.news_after(cursor)
    } else {
        store.changes_after(cursor)
    }
}

enum Arrival {
    Ready(Arrived),
    Need(Vec<Part>),
    /// Not to be stored: too old, or its content is not what it says.
    Refused,
}

/// What a pushed change brings, or what is still missing.
fn arrival(
    store: &Store,
    who: Fingerprint,
    change: &Change,
    parts: &HashMap<(String, Part), Vec<u8>>,
    limits: &Limits,
    now: u64,
) -> Arrival {
    let ready = |a| Arrival::Ready(a);
    let Some(body) = &change.body else { return ready(Arrived::Nothing) };
    let hash = match body {
        ChangeBody::Text { hash, .. } | ChangeBody::Image { hash, .. } => Some(hash.as_str()),
        ChangeBody::Files { .. } => None,
    };
    if store.has(&change.id) || hash.is_some_and(|h| store.find_hash(h).is_some()) {
        return ready(Arrived::Nothing);
    }
    // Cleaning would remove it at once.
    let days = u64::from(limits.days(change.kind));
    let saved = change.saved.is_some_and(|m| m.on);
    let at = change.history.filter(|m| m.on).map(|m| m.at);
    if !saved && days > 0 && at.is_some_and(|at| now.saturating_sub(at) > days * DAY_MS) {
        return Arrival::Refused;
    }
    let away = |thumb| ready(Arrived::Away { thumb, home: Some(who.to_hex()) });
    let held = |part, len: u64| parts.get(&(change.id.clone(), part)).filter(|p| p.len() as u64 == len);
    let content = match body {
        ChangeBody::Files { .. } => return away(Vec::new()),
        ChangeBody::Text { text: Some(text), .. } => wire::text(text.clone().into_bytes()),
        ChangeBody::Text { len, .. } => match held(Part::Text, *len) {
            Some(bytes) => wire::text(bytes.clone()),
            None => return Arrival::Need(vec![Part::Text]),
        },
        ChangeBody::Image { len, thumb, .. } => {
            let small = held(Part::Thumb, u64::from(*thumb)).filter(|t| wire::is_thumb(t)).cloned();
            let small_missing = *thumb > 0 && held(Part::Thumb, u64::from(*thumb)).is_none();
            if *len > wire::AUTO_IMAGE {
                return match small_missing {
                    true => Arrival::Need(vec![Part::Thumb]),
                    false => away(small.unwrap_or_default()),
                };
            }
            match held(Part::Image, *len) {
                Some(png) if !small_missing => wire::picture(png.clone(), small.unwrap_or_default()),
                _ => {
                    let mut need = vec![Part::Image];
                    if *thumb > 0 {
                        need.push(Part::Thumb);
                    }
                    return Arrival::Need(need);
                }
            }
        }
    };
    match content {
        Some(content) if hash == Some(content_hash(&content).as_str()) => ready(Arrived::Full(content)),
        _ => {
            log::warn!("sync: content from the phone did not match");
            Arrival::Refused
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_started_small_cannot_grow_past_the_limit_together() {
        let key = |id: &str| (id.to_owned(), Part::Image);
        let mut parts: Parts = [(key("a"), vec![0; 40]), (key("b"), vec![0; 40])].into();
        make_room(&mut parts, &key("b"), 100);
        assert_eq!(parts.len(), 2);
        parts.get_mut(&key("b")).unwrap().extend([0; 40]);
        make_room(&mut parts, &key("b"), 100);
        assert_eq!(parts.keys().collect::<Vec<_>>(), [&key("b")]);
        assert_eq!(parts[&key("b")].len(), 80);
    }
}
