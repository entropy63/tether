//! The phone's side of sync: send what changed here, take what changed on the PC, and
//! move content piece by piece.
//!
//! All calls block on the network: call them off the UI thread. A broken connection
//! is an error; calling again later carries on where it stopped.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tether_clip::{content_hash, Arrived, Change, ChangeBody, Content, FileInfo, Limits, Merged, Policy, Store, Tab};
use tether_link::{LinkError, Session};

use crate::files;
use crate::hub::{publish_all, read_piece, whole};
use crate::wire::{self, Answer, Ask, Part, Reply, Request, Why};

const DAY_MS: u64 = 86_400_000;
const NO_WAIT: Duration = Duration::ZERO;

/// A way to the PC: the link's session, or a stand-in in tests.
pub trait Channel {
    /// Send one message and take the answer. `wait` is how long the PC may hold it.
    fn call(&mut self, body: Value, wait: Duration) -> Result<Value, LinkError>;
}

impl Channel for Session {
    fn call(&mut self, body: Value, wait: Duration) -> Result<Value, LinkError> {
        self.sync(body, wait)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SyncError {
    /// The connection failed: connect again.
    Link(LinkError),
    /// The PC said no.
    Refused(Why),
    /// The answer made no sense.
    Protocol,
    /// This device's history or disk failed.
    Store(std::io::ErrorKind),
}

impl From<std::io::Error> for SyncError {
    fn from(e: std::io::Error) -> Self {
        SyncError::Store(e.kind())
    }
}

/// What a round of [`Replica::sync`] brought.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Items that changed here.
    pub changed: usize,
    /// The newest copy now came from the PC: it may become the phone's clipboard.
    pub newest: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Default)]
pub struct News {
    /// Call [`Replica::sync`].
    pub changes: bool,
    /// Call [`Replica::upload_step`] for each until it is done.
    pub wanted: Vec<String>,
    /// Sent from the PC: after [`Replica::sync`], call
    /// [`Replica::download_again_step`] for each until it is done.
    pub offered: Vec<String>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Progress {
    Going {
        done: u64,
        total: u64,
    },
    Done,
    /// The person at the other end stopped it.
    Cancelled,
    /// The content is not there any more.
    Gone,
}

/// Where a transfer is. Lost with the app; the next step then asks where to go on.
#[derive(Default)]
struct Moving {
    file: u32,
    offset: u64,
    tag: u64,
    /// Bytes of the files already finished.
    done: u64,
    staged: Vec<PathBuf>,
    picture: Vec<u8>,
}

/// What a waiting call needs, apart from the [`Replica`] itself, so that it can sit
/// on its own thread and connection while the replica is used elsewhere.
pub struct Waiter {
    epoch: String,
    cursor: u64,
    takes_files: bool,
}

impl Waiter {
    /// Say that this app fetches what [`News::offered`] lists.
    pub fn taking_files(self) -> Self {
        Self { takes_files: true, ..self }
    }

    /// Wait up to `secs` for the PC to have something.
    pub fn wait(&self, link: &mut dyn Channel, secs: u32, now: &dyn Fn() -> u64) -> Result<News, SyncError> {
        let secs = secs.min(wire::MAX_WAIT_SECS);
        let ask = Ask::Wait { epoch: self.epoch.clone(), cursor: self.cursor, secs, takes_files: self.takes_files };
        match ask_on(link, rules_of(&self.epoch), ask, Duration::from_secs(u64::from(secs)), now)?.0 {
            Reply::News { changes, mut wanted, mut offered } => {
                wanted.retain(|id| wire::is_name(id));
                offered.retain(|id| wire::is_id(id));
                Ok(News { changes, wanted, offered })
            }
            _ => Err(SyncError::Protocol),
        }
    }
}

/// The rules agreed on with the PC whose epoch this is.
fn rules_of(epoch: &str) -> u32 {
    if epoch.starts_with(wire::STAMPED) {
        wire::BY_STAMP
    } else {
        wire::BY_TIME
    }
}

fn ask_on(link: &mut dyn Channel, rules: u32, ask: Ask, wait: Duration, now: Clock) -> Result<(Reply, u64), SyncError> {
    let request = Request { v: wire::VERSION, rules, now: now(), ask };
    let body = serde_json::to_value(request).map_err(|_| SyncError::Protocol)?;
    let answer = link.call(body, wait).map_err(SyncError::Link)?;
    let answer: Answer = serde_json::from_value(answer).map_err(|_| SyncError::Protocol)?;
    match answer.reply {
        Reply::No { why } => Err(SyncError::Refused(why)),
        reply => Ok((reply, answer.now)),
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    /// Of the PC, with [`wire::STAMPED`] in front when both go by stamps.
    epoch: String,
    /// What the PC had is known up to here.
    cursor: u64,
    /// Of this device's own history: the two below mean nothing for another one.
    #[serde(default)]
    own: String,
    /// The PC was told everything up to here, by this device's revisions...
    #[serde(default)]
    push: u64,
    /// ...but for these, which wait for Wi-Fi, or whose content got lost on its way.
    #[serde(default)]
    held: Vec<String>,
}

pub struct Replica {
    path: PathBuf,
    saved: Saved,
    moving: HashMap<String, Moving>,
    /// On mobile data: pictures wait, both ways.
    hold_pictures: bool,
    /// Items the person sent on purpose, which do not wait.
    asked: HashSet<String>,
}

type Clock<'a> = &'a dyn Fn() -> u64;
/// What a push came to: taken, still needed, renamed.
type Sent = (Vec<String>, Vec<wire::Need>, Vec<(String, String)>);

impl Replica {
    /// `path` is a small file for how far this phone has got.
    pub fn open(path: &Path) -> Self {
        let saved = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { path: path.to_owned(), saved, moving: HashMap::new(), hold_pictures: false, asked: HashSet::new() }
    }

    /// Forget the PC, as after pairing anew: everything is offered to the next one.
    pub fn forget(&mut self) -> std::io::Result<()> {
        self.saved = Saved::default();
        self.moving.clear();
        self.save()
    }

    /// Where data counts: a picture from the PC arrives as its preview, to be fetched
    /// with Transfer, and one copied on the phone is not sent until this is off.
    pub fn hold_pictures(&mut self, hold: bool) {
        self.hold_pictures = hold;
    }

    /// The person sent this one on purpose: it goes even while pictures wait.
    pub fn send_now(&mut self, id: &str) {
        self.asked.insert(id.to_owned());
    }

    fn save(&self) -> std::io::Result<()> {
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(&self.saved).map_err(std::io::Error::other)?)?;
        std::fs::rename(&tmp, &self.path)
    }

    fn ask(&self, link: &mut dyn Channel, ask: Ask, wait: Duration, now: Clock) -> Result<(Reply, u64), SyncError> {
        ask_on(link, rules_of(&self.saved.epoch), ask, wait, now)
    }

    fn stamped(&self) -> bool {
        rules_of(&self.saved.epoch) == wire::BY_STAMP
    }

    /// What the PC calls an item of this device.
    pub fn name_of(&self, store: &Store, id: &str) -> String {
        if self.stamped() {
            store.name_of(id)
        } else {
            id.to_owned()
        }
    }

    /// How far this phone has got, for waiting on another thread.
    pub fn waiter(&self) -> Waiter {
        Waiter { epoch: self.saved.epoch.clone(), cursor: self.saved.cursor, takes_files: false }
    }

    /// One full round: send, then receive.
    pub fn sync(
        &mut self,
        store: &mut Store,
        link: &mut dyn Channel,
        limits: &Limits,
        now: Clock,
    ) -> Result<Outcome, SyncError> {
        store.with_log(|store| self.round(store, link, limits, now))
    }

    fn round(
        &mut self,
        store: &mut Store,
        link: &mut dyn Channel,
        limits: &Limits,
        now: Clock,
    ) -> Result<Outcome, SyncError> {
        let known = if store.new_rules() { wire::BY_STAMP } else { wire::BY_TIME };
        let (epoch, rules, theirs) = match ask_on(link, known, Ask::Hello, NO_WAIT, now)? {
            (Reply::Hello { epoch, rules }, theirs) => (epoch, rules, theirs),
            _ => return Err(SyncError::Protocol),
        };
        if rules != rules_of(&epoch) || rules > known {
            return Err(SyncError::Protocol);
        }
        if let Some(plain) = epoch.strip_prefix(wire::STAMPED) {
            let ours = now();
            let on_pc = move |at| wire::shift(at, ours, theirs);
            if epoch != self.saved.epoch || self.saved.own != store.epoch() {
                // The first time by stamps, or another history on either side: compare
                // everything. One that was in step under the old rules knows better about
                // what has no stamp; any other PC has to be told of that too.
                store.settle(&on_pc, self.saved.epoch != plain)?;
                self.saved = Saved { epoch, own: store.epoch().to_owned(), ..Saved::default() };
                self.save()?;
            } else {
                store.settle(&on_pc, false)?;
            }
            self.push_stamped(store, link, now)?;
        } else {
            let own = store.epoch().to_owned();
            // A PC this phone has not synced with, or a history that started again or was put
            // back, there or here. An older Tether did not write down which one is here.
            let other_here = !self.saved.own.is_empty() && self.saved.own != own;
            if epoch != self.saved.epoch || other_here {
                store.send_all_again()?;
                self.saved = Saved { epoch, own, ..Saved::default() };
                self.save()?;
            } else if self.saved.own.is_empty() {
                self.saved.own = own;
                self.save()?;
            }
            self.push(store, link, now)?;
        }
        let waiting = self.saved.held.len();
        let outcome = self.pull(store, link, limits, now)?;
        if self.saved.held.len() > waiting {
            // The PC shows openly what is private here. It hears so at once: the next round may
            // be long in coming. That one tells it if this fails, and what came is here already.
            if let Err(e) = self.push_stamped(store, link, now) {
                log::info!("sync: what is private is told in the next round: {e:?}");
            }
        }
        if limits.max_bytes > 0 && store.stored_bytes() > limits.max_bytes {
            store.clean(limits, now())?;
        }
        Ok(outcome)
    }

    /// Tell the PC everything after the push cursor.
    fn push_stamped(&mut self, store: &mut Store, link: &mut dyn Channel, now: Clock) -> Result<(), SyncError> {
        let waited = self.saved.held.iter().map(|id| (0, id.clone())).collect::<Vec<_>>();
        let mut queue = waited.into_iter().chain(store.news_after(self.saved.push)).peekable();
        let mut upto = self.saved.push;
        while queue.peek().is_some() {
            let mut batch: Vec<(String, u64, Change)> = Vec::new();
            let mut bytes = 0;
            let mut held = self.saved.held.clone();
            while let Some((place, id)) = queue.peek().cloned() {
                if batch.len() == wire::PAGE_ITEMS {
                    break;
                }
                // `None`: gone since, nothing to tell, too big to go, or unreadable.
                let change = store.news(&id).ok().flatten();
                let change = change.and_then(|(rev, mut c)| wire::check_stamped(&mut c).then_some((rev, c)));
                let waits = self.hold_pictures
                    && !self.asked.contains(&id)
                    && change.as_ref().is_some_and(|(_, c)| matches!(c.body, Some(ChangeBody::Image { .. })));
                if let (Some((rev, change)), false) = (change, waits) {
                    let size = serde_json::to_vec(&change).map_or(0, |j| j.len());
                    if !batch.is_empty() && bytes + size > wire::PAGE_BYTES {
                        break;
                    }
                    bytes += size;
                    batch.push((id.clone(), rev, change));
                }
                held.retain(|h| *h != id);
                if waits {
                    held.push(id);
                }
                upto = upto.max(place);
                queue.next();
            }
            if !batch.is_empty() {
                let (done, lost) = self.deliver(store, link, &batch, now)?;
                let taken: Vec<(String, u64)> =
                    batch.iter().filter(|b| done.contains(&b.2.id)).map(|b| (b.0.clone(), b.1)).collect();
                store.sent(&taken)?;
                // Sent again in the next round, although the cursor goes on.
                held.extend(batch.iter().filter(|b| lost.contains(&b.2.id)).map(|b| b.0.clone()));
            }
            if (upto, &held) != (self.saved.push, &self.saved.held) {
                (self.saved.push, self.saved.held) = (upto, held);
                self.save()?;
            }
        }
        Ok(())
    }

    /// Send changes, with the content the PC asks for. Returns the names it has taken, and
    /// those whose content got lost there before it was stored: sync was switched off and on,
    /// or much else arrived at once.
    fn deliver(
        &self,
        store: &Store,
        link: &mut dyn Channel,
        batch: &[(String, u64, Change)],
        now: Clock,
    ) -> Result<(Vec<String>, Vec<String>), SyncError> {
        let mut lost = Vec::new();
        let (mut done, need, _) = self.send(link, batch.iter().map(|b| b.2.clone()).collect(), now)?;
        for need in need {
            let Some((id, _, change)) = batch.iter().find(|b| b.2.id == need.id) else { continue };
            let parts: Option<Vec<_>> = need.parts.iter().map(|p| Some((*p, whole(store, id, *p)?))).collect();
            // Gone meanwhile: the next round tells what became of it.
            let Some(parts) = parts else { continue };
            for (part, data) in parts {
                self.put_whole(link, &need.id, part, &data, now)?;
            }
            // One at a time, so that the PC holds one item's content at once.
            let taken = self.send(link, vec![change.clone()], now)?.0;
            if taken.is_empty() {
                lost.push(need.id);
            }
            done.extend(taken);
        }
        Ok((done, lost))
    }

    fn push(&mut self, store: &mut Store, link: &mut dyn Channel, now: Clock) -> Result<(), SyncError> {
        let mut queue = store.unsent().into_iter().peekable();
        while queue.peek().is_some() {
            let mut batch: Vec<(u64, Change)> = Vec::new();
            let mut bytes = 0;
            let mut never = Vec::new();
            while let Some((rev, id)) = queue.peek().cloned() {
                if batch.len() == wire::PAGE_ITEMS {
                    break;
                }
                let change = store.unsent_change(&id).ok().flatten();
                // Left unsent: it goes with the next round that may carry pictures.
                let waits = self.hold_pictures
                    && !self.asked.contains(&id)
                    && change.as_ref().is_some_and(|(_, c)| matches!(c.body, Some(ChangeBody::Image { .. })));
                if waits {
                    queue.next();
                    continue;
                }
                match change.and_then(|(_, mut change)| wire::check(&mut change).then_some(change)) {
                    Some(change) => {
                        let size = serde_json::to_vec(&change).map_or(0, |j| j.len());
                        if !batch.is_empty() && bytes + size > wire::PAGE_BYTES {
                            break;
                        }
                        bytes += size;
                        batch.push((rev, change));
                    }
                    // Too big to go, or unreadable: leave it on this phone.
                    None => never.push((id, rev)),
                }
                queue.next();
            }
            store.sent(&never)?;
            if batch.is_empty() {
                continue;
            }
            let changes: Vec<Change> = batch.iter().map(|b| b.1.clone()).collect();
            let (mut done, need, mut renamed) = self.send(link, changes, now)?;
            if !need.is_empty() {
                let mut again = Vec::new();
                for need in need {
                    let Some(change) = batch.iter().find(|b| b.1.id == need.id) else { continue };
                    let mut all = true;
                    for part in need.parts {
                        match whole(store, &need.id, part) {
                            Some(data) => self.put_whole(link, &need.id, part, &data, now)?,
                            None => all = false,
                        }
                    }
                    if all {
                        again.push(change.1.clone());
                    }
                    // One at a time, so that the PC holds one item's content at once.
                    if !again.is_empty() {
                        let (more, _, same) = self.send(link, std::mem::take(&mut again), now)?;
                        done.extend(more);
                        renamed.extend(same);
                    }
                }
            }
            let taken: Vec<(String, u64)> =
                batch.iter().filter(|b| done.contains(&b.1.id)).map(|b| (b.1.id.clone(), b.0)).collect();
            store.sent(&taken)?;
            for (from, to) in renamed {
                if batch.iter().any(|b| b.1.id == from) && wire::is_id(&to) {
                    store.rename(&from, &to, now())?;
                }
            }
        }
        Ok(())
    }

    fn send(&self, link: &mut dyn Channel, changes: Vec<Change>, now: Clock) -> Result<Sent, SyncError> {
        match self.ask(link, Ask::Push { changes }, NO_WAIT, now)?.0 {
            Reply::Pushed { done, need, renamed } => Ok((done, need, renamed)),
            _ => Err(SyncError::Protocol),
        }
    }

    fn put_whole(
        &self,
        link: &mut dyn Channel,
        id: &str,
        part: Part,
        data: &[u8],
        now: Clock,
    ) -> Result<(), SyncError> {
        let total = data.len() as u64;
        let mut offset = 0;
        // The PC may ask to go back once; more than that and something is wrong.
        let mut tries = data.len() / wire::CHUNK + 8;
        loop {
            let from = offset as usize;
            let piece = wire::encode(&data[from..data.len().min(from + wire::CHUNK)]);
            let ask = Ask::Put { id: id.to_owned(), part, offset, total, tag: 0, data: piece };
            offset = match self.ask(link, ask, NO_WAIT, now)?.0 {
                Reply::Have { offset } if offset <= total => offset,
                _ => return Err(SyncError::Protocol),
            };
            if offset == total {
                return Ok(());
            }
            tries = tries.checked_sub(1).ok_or(SyncError::Protocol)?;
        }
    }

    fn pull(
        &mut self,
        store: &mut Store,
        link: &mut dyn Channel,
        limits: &Limits,
        now: Clock,
    ) -> Result<Outcome, SyncError> {
        let top = |s: &Store| s.list(Tab::History, "", 0, 1).items.into_iter().next();
        let before = top(store).map(|i| i.id);
        let mut outcome = Outcome::default();
        let mut touched = Vec::new();
        loop {
            let ask = Ask::Pull { epoch: self.saved.epoch.clone(), cursor: self.saved.cursor };
            let (reply, theirs) = self.ask(link, ask, NO_WAIT, now)?;
            let Reply::Page { epoch, changes, cursor, more } = reply else { return Err(SyncError::Protocol) };
            if epoch != self.saved.epoch || (more && cursor <= self.saved.cursor) {
                return Err(SyncError::Protocol);
            }
            let stamped = self.stamped();
            // With nothing left to tell, what comes now is all the PC's own news.
            let told = stamped && store.news_after(self.saved.push).is_empty();
            let mut held = self.saved.held.clone();
            store.batch(|store| {
                for mut change in changes {
                    let fits = if stamped { wire::check_stamped(&mut change) } else { wire::check(&mut change) };
                    if !fits {
                        continue;
                    }
                    wire::shift_change(&mut change, theirs, now());
                    if stamped {
                        let open = !change.private && change.body.is_some();
                        let Some(id) = self.take(store, link, change, limits, now)? else { continue };
                        // Private is private on all: told, whatever else the PC knows.
                        let hidden = store.item(&id).is_some_and(|i| i.private);
                        if open && hidden && !held.contains(&id) {
                            held.push(id.clone());
                        }
                        touched.push(id);
                        continue;
                    }
                    if too_old(store, &change, limits, now()) {
                        continue;
                    }
                    let arrived = match self.arrival(store, link, &change, now) {
                        Ok(Some(arrived)) => arrived,
                        // Gone meanwhile: the PC will say so.
                        Ok(None) | Err(SyncError::Refused(Why::Gone)) => continue,
                        Err(e) => return Err(e),
                    };
                    let id = change.id.clone();
                    store.apply(change, arrived, Policy::Theirs, now())?;
                    touched.push(id);
                }
                Ok::<(), SyncError>(())
            })??;
            let push = if told { store.sync_rev() } else { self.saved.push };
            if !stamped || (cursor, push, &held) != (self.saved.cursor, self.saved.push, &self.saved.held) {
                (self.saved.cursor, self.saved.push, self.saved.held) = (cursor, push, held);
                self.save()?;
            }
            if !more {
                break;
            }
        }
        outcome.changed = touched.len();
        outcome.newest = top(store)
            .filter(|i| Some(&i.id) != before.as_ref() && touched.contains(&i.id))
            .filter(|i| !i.from_phone && !i.away && now().saturating_sub(i.copied_ms) <= DAY_MS)
            .map(|i| i.id);
        Ok(outcome)
    }

    /// Merge one change from the PC by its stamps. Returns the item's id if it changed.
    fn take(
        &self,
        store: &mut Store,
        link: &mut dyn Channel,
        change: Change,
        limits: &Limits,
        now: Clock,
    ) -> Result<Option<String>, SyncError> {
        // First without its content, which is fetched only if the change counts.
        let mut merged = store.merge(change.clone(), Arrived::Nothing, now())?;
        if merged == Merged::NeedContent && !too_old(store, &change, limits, now()) {
            let arrived = match self.arrival(store, link, &change, now) {
                Ok(Some(arrived)) => arrived,
                // Gone meanwhile: the PC will say so.
                Ok(None) | Err(SyncError::Refused(Why::Gone)) => return Ok(None),
                Err(e) => return Err(e),
            };
            merged = store.merge(change, arrived, now())?;
        }
        Ok(match merged {
            Merged::Changed { id } => Some(id),
            Merged::Same | Merged::NeedContent => None,
        })
    }

    /// Fetch what a change from the PC needs. `None`: it cannot be had.
    fn arrival(
        &self,
        store: &Store,
        link: &mut dyn Channel,
        change: &Change,
        now: Clock,
    ) -> Result<Option<Arrived>, SyncError> {
        let Some(body) = &change.body else { return Ok(Some(Arrived::Nothing)) };
        let id = &change.id;
        Ok(match body {
            _ if store.has(id) => Some(Arrived::Nothing),
            ChangeBody::Files { .. } => Some(Arrived::Away { thumb: Vec::new(), home: None }),
            ChangeBody::Text { hash, .. } | ChangeBody::Image { hash, .. } if store.find_hash(hash).is_some() => {
                Some(Arrived::Nothing)
            }
            ChangeBody::Text { hash, text, .. } => {
                let bytes = match text {
                    Some(t) => t.clone().into_bytes(),
                    None => self.get_whole(link, id, Part::Text, now)?,
                };
                wire::text(bytes).filter(|c| content_hash(c) == *hash).map(Arrived::Full)
            }
            ChangeBody::Image { hash, len, thumb, .. } => {
                let small = match thumb {
                    0 => Vec::new(),
                    _ => self.get_whole(link, id, Part::Thumb, now)?,
                };
                if *len > wire::AUTO_IMAGE || self.hold_pictures {
                    let thumb = if wire::is_thumb(&small) { small } else { Vec::new() };
                    Some(Arrived::Away { thumb, home: None })
                } else {
                    let png = self.get_whole(link, id, Part::Image, now)?;
                    wire::picture(png, small).filter(|c| content_hash(c) == *hash).map(Arrived::Full)
                }
            }
        })
    }

    fn get_whole(&self, link: &mut dyn Channel, id: &str, part: Part, now: Clock) -> Result<Vec<u8>, SyncError> {
        let mut out = Vec::new();
        loop {
            let (total, _, piece) = self.get_piece(link, id, part, out.len() as u64, now)?;
            out.extend_from_slice(&piece);
            if out.len() as u64 == total {
                return Ok(out);
            }
            if piece.is_empty() || out.len() as u64 > total {
                return Err(SyncError::Protocol);
            }
        }
    }

    fn get_piece(
        &self,
        link: &mut dyn Channel,
        id: &str,
        part: Part,
        offset: u64,
        now: Clock,
    ) -> Result<(u64, u64, Vec<u8>), SyncError> {
        let ask = Ask::Get { id: id.to_owned(), part, offset };
        let Reply::Data { total, tag, data } = self.ask(link, ask, NO_WAIT, now)?.0 else {
            return Err(SyncError::Protocol);
        };
        let piece = wire::decode(&data).ok_or(SyncError::Protocol)?;
        if total > part.limit() {
            return Err(SyncError::Protocol);
        }
        Ok((total, tag, piece))
    }

    /// Send the next piece of content the PC asked for. `id`: of the item here, or the name
    /// that the PC used.
    pub fn upload_step(
        &mut self,
        store: &Store,
        link: &mut dyn Channel,
        id: &str,
        now: Clock,
    ) -> Result<Progress, SyncError> {
        let Some(here) = store.by_name(id).filter(|here| store.is_shared(here)) else {
            self.stop_upload(link, id, id, now)?;
            return Ok(Progress::Gone);
        };
        let name = self.name_of(store, &here);
        let mut moving = self.moving.remove(id).unwrap_or_default();
        // A picture is read and decrypted once, not again for every piece of it.
        let mut files = None;
        if moving.picture.is_empty() {
            match store.content(&here).ok() {
                Some(Content::Files { paths, bytes }) => files = Some((paths, bytes)),
                Some(Content::Image { png, .. }) => moving.picture = png,
                Some(Content::Text { .. }) => return Ok(Progress::Gone),
                None => {
                    self.stop_upload(link, id, &name, now)?;
                    return Ok(Progress::Gone);
                }
            }
        }
        let (part, piece, total, tag, whole_total) = match &files {
            Some((paths, bytes)) => {
                let Some(path) = paths.get(moving.file as usize) else { return Ok(Progress::Done) };
                let Ok((total, tag, piece)) = read_piece(Path::new(path), moving.offset) else {
                    self.stop_upload(link, id, &name, now)?;
                    return Ok(Progress::Gone);
                };
                // The file changed under our hands: from the start again.
                if moving.tag != 0 && moving.tag != tag {
                    (moving.offset, moving.tag) = (0, tag);
                    self.moving.insert(id.to_owned(), moving);
                    return Ok(Progress::Going { done: 0, total: *bytes });
                }
                moving.tag = tag;
                // The first piece of a file only asks how much the PC has.
                (Part::File(moving.file), piece, total, tag, *bytes)
            }
            None => {
                let png = &moving.picture;
                let from = (moving.offset as usize).min(png.len());
                let piece = png[from..png.len().min(from + wire::CHUNK)].to_vec();
                (Part::Image, piece, png.len() as u64, 0, png.len() as u64)
            }
        };
        let ask = Ask::Put { id: name, part, offset: moving.offset, total, tag, data: wire::encode(&piece) };
        let have = match self.ask(link, ask, NO_WAIT, now) {
            Ok((Reply::Have { offset }, _)) if offset <= total => offset,
            Ok(_) => return Err(SyncError::Protocol),
            Err(SyncError::Refused(Why::Cancelled)) => return Ok(Progress::Cancelled),
            Err(SyncError::Refused(Why::Gone)) => return Ok(Progress::Gone),
            Err(e) => {
                self.moving.insert(id.to_owned(), moving);
                return Err(e);
            }
        };
        moving.offset = have;
        let done = moving.done + have;
        if have == total {
            let count = files.as_ref().map_or(1, |(paths, _)| paths.len());
            moving.done += total;
            (moving.file, moving.offset, moving.tag) = (moving.file + 1, 0, 0);
            if moving.file as usize >= count {
                return Ok(Progress::Done);
            }
        }
        self.moving.insert(id.to_owned(), moving);
        Ok(Progress::Going { done, total: whole_total })
    }

    fn stop_upload(&mut self, link: &mut dyn Channel, id: &str, name: &str, now: Clock) -> Result<(), SyncError> {
        self.moving.remove(id);
        self.ask(link, Ask::Cancel { id: name.to_owned() }, NO_WAIT, now)?;
        Ok(())
    }

    /// The person on the phone stopped sending what the PC asked for.
    pub fn cancel_upload(
        &mut self,
        store: &Store,
        link: &mut dyn Channel,
        id: &str,
        now: Clock,
    ) -> Result<(), SyncError> {
        let name = self.name_of(store, id);
        self.stop_upload(link, id, &name, now)
    }

    /// Stop fetching a file the PC sent, and tell the PC.
    pub fn refuse_offer(
        &mut self,
        link: &mut dyn Channel,
        id: &str,
        folder: &Path,
        now: Clock,
    ) -> Result<(), SyncError> {
        self.cancel_download(id, folder);
        self.ask(link, Ask::Cancel { id: id.to_owned() }, Duration::ZERO, now).map(|_| ())
    }

    /// Fetch the next piece of an item whose content is on the PC (Transfer on the
    /// phone). Files go into `folder` and get their names when all are complete.
    pub fn download_step(
        &mut self,
        store: &mut Store,
        link: &mut dyn Channel,
        id: &str,
        folder: &Path,
        now: Clock,
    ) -> Result<Progress, SyncError> {
        let Some(names) = store.away(id).filter(|_| wire::is_id(id)) else { return Ok(Progress::Done) };
        self.fetch_step(store, link, id, folder, names, now)
    }

    /// As [`Self::download_step`], also for files that arrived once and were since moved
    /// or deleted on this device: they are fetched again under their old names. The
    /// history is not changed by that.
    pub fn download_again_step(
        &mut self,
        store: &mut Store,
        link: &mut dyn Channel,
        id: &str,
        folder: &Path,
        now: Clock,
    ) -> Result<Progress, SyncError> {
        if !wire::is_id(id) || store.away(id).is_some() {
            return self.download_step(store, link, id, folder, now);
        }
        let Ok(Content::Files { paths, bytes }) = store.content(id) else { return Ok(Progress::Done) };
        // Only the size of all of them together is kept, which no single one exceeds.
        let names = paths
            .iter()
            .filter_map(|path| Path::new(path).file_name()?.to_str().map(str::to_owned))
            .map(|name| FileInfo { name, size: bytes })
            .collect::<Vec<_>>();
        if names.is_empty() || names.len() != paths.len() {
            return Ok(Progress::Done);
        }
        self.fetch_step(store, link, id, folder, names, now)
    }

    fn fetch_step(
        &mut self,
        store: &mut Store,
        link: &mut dyn Channel,
        id: &str,
        folder: &Path,
        names: Vec<FileInfo>,
        now: Clock,
    ) -> Result<Progress, SyncError> {
        let item = store.item(id).ok_or(SyncError::Store(std::io::ErrorKind::NotFound))?;
        let mut moving = self.moving.remove(id).unwrap_or_default();
        let part = if names.is_empty() { Part::Image } else { Part::File(moving.file) };
        let name = self.name_of(store, id);
        let (total, tag, piece) = match self.get_piece(link, &name, part, moving.offset, now) {
            Ok(got) => got,
            Err(SyncError::Refused(Why::Gone)) => {
                files::discard(folder, id);
                return Ok(Progress::Gone);
            }
            Err(SyncError::Refused(Why::Cancelled)) => {
                files::discard(folder, id);
                return Ok(Progress::Cancelled);
            }
            Err(e) => {
                self.moving.insert(id.to_owned(), moving);
                return Err(e);
            }
        };
        if moving.offset + piece.len() as u64 > total || (piece.is_empty() && total > moving.offset) {
            return Err(SyncError::Protocol);
        }
        if names.get(moving.file as usize).is_some_and(|f| total > f.size.saturating_add(wire::GROWTH)) {
            files::discard(folder, id);
            return Ok(Progress::Gone);
        }
        if names.is_empty() {
            moving.picture.extend_from_slice(&piece);
            moving.offset = moving.picture.len() as u64;
            if moving.offset == total {
                let picture =
                    wire::picture(moving.picture, Vec::new()).filter(|c| store.find_hash(&content_hash(c)) == Some(id));
                let Some(picture) = picture else { return Err(SyncError::Protocol) };
                store.fetched(id, picture)?;
                return Ok(Progress::Done);
            }
        } else {
            std::fs::create_dir_all(folder)?;
            let path = files::staged(folder, id, moving.file, tag);
            if tag != moving.tag {
                // First piece of this version: go on from what is already here.
                let here = files::staged_len(&path);
                moving.tag = tag;
                if here != moving.offset && here <= total {
                    moving.offset = here;
                    let done = moving.done + here;
                    self.moving.insert(id.to_owned(), moving);
                    return Ok(Progress::Going { done, total: item.file_bytes });
                }
                moving.offset = 0;
                if here > 0 {
                    self.moving.insert(id.to_owned(), moving);
                    return Ok(Progress::Going { done: 0, total: item.file_bytes });
                }
            }
            match files::append(&path, moving.offset, &piece) {
                Ok(end) => moving.offset = end,
                Err(e) => {
                    files::discard(folder, id);
                    return Err(e.into());
                }
            }
            if moving.offset == total {
                moving.done += total;
                moving.staged.push(path);
                (moving.file, moving.offset, moving.tag) = (moving.file + 1, 0, 0);
                if moving.file as usize >= names.len() {
                    let done = publish_all(folder, &moving.staged, &names, |content| store.fetched(id, content));
                    if let Err(e) = done {
                        files::discard(folder, id);
                        return Err(e.into());
                    }
                    return Ok(Progress::Done);
                }
            }
        }
        let done = moving.done + moving.offset;
        self.moving.insert(id.to_owned(), moving);
        Ok(Progress::Going { done, total: item.file_bytes })
    }

    /// The person stopped a download: what had arrived is removed.
    pub fn cancel_download(&mut self, id: &str, folder: &Path) {
        self.moving.remove(id);
        if wire::is_id(id) {
            files::discard(folder, id);
        }
    }
}

/// Cleaning would remove it again at once.
fn too_old(store: &Store, change: &Change, limits: &Limits, now: u64) -> bool {
    let days = u64::from(limits.days(change.kind));
    let saved = change.saved.is_some_and(|m| m.on);
    let at = change.history.filter(|m| m.on).map(|m| m.at);
    !store.has(&change.id) && !saved && days > 0 && at.is_some_and(|at| now.saturating_sub(at) > days * DAY_MS)
}
