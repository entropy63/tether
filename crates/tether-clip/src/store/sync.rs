//! The part of the history that sync uses: what changed, what is still to be sent,
//! and merging what arrives. The rules are in docs/sync-protocol.md.
//!
//! Each item has two things that can change on their own: whether it is in History
//! and whether it is in Saved, each with the time of its last change. The later
//! change wins. An item that is in neither is deleted, and the two times stay behind.

use super::*;
use crate::{Applied, Arrived, Change, ChangeBody, FileInfo, Mark, Policy};

/// Texts up to this size travel inside the change itself.
const INLINE_TEXT: u64 = 8 * 1024;

/// What is stored now about an id.
#[derive(Clone, Copy, Default)]
struct Held {
    history: Mark,
    saved: Mark,
    dirty: u8,
}

/// Records of 0.2.0 have no revision: the time of the copy stands in for it.
pub(super) fn rev_of(m: &Meta) -> u64 {
    if m.sync.rev == 0 {
        m.copied_ms.max(1)
    } else {
        m.sync.rev
    }
}

fn is_id(id: &str) -> bool {
    is_blob_name(id)
}

impl Store {
    /// New copies are marked as made on `device`.
    pub fn set_device(&mut self, device: Device) {
        self.device = device;
    }

    /// While off, new copies are marked to stay on this device for good.
    pub fn set_sharing(&mut self, on: bool) {
        self.sharing = on;
    }

    /// Changes only when the history started afresh: revisions seen before mean nothing then.
    pub fn epoch(&self) -> &str {
        &self.epoch
    }

    /// The highest revision given out.
    pub fn sync_rev(&self) -> u64 {
        self.index.rev
    }

    /// Later than every earlier one, also across restarts and deleted records.
    pub(super) fn next_rev(&mut self, now_ms: u64) -> u64 {
        self.index.rev = now_ms.max(self.sync_rev() + 1);
        self.index.rev
    }

    /// Mark a change made here by the person.
    pub(super) fn touch(&mut self, entry: &mut Entry, bit: u8, now_ms: u64) {
        entry.stamps = self.stamps_of(Some(&entry.id), &entry.hash);
        self.stamp_act(&mut entry.stamps, bit, now_ms);
        let at = if bit == DIRTY_HISTORY { &mut entry.history_ms } else { &mut entry.saved_ms };
        // Records of 0.2.0: take the time they imply.
        let before = match bit {
            DIRTY_HISTORY if *at == 0 => entry.copied_ms,
            DIRTY_SAVED if *at == 0 => entry.saved.map_or(0, |s| s.0),
            _ => *at,
        };
        *at = now_ms.max(before + 1);
        entry.sync.dirty |= bit;
        entry.sync.rev = self.next_rev(now_ms);
    }

    /// Ids of everything, deletions included, that changed after `cursor`, oldest
    /// change first. Things that stay on this device are left out.
    pub fn changes_after(&self, cursor: u64) -> Vec<(u64, String)> {
        let live = self.index.items.iter().filter(|(_, m)| !m.sync.local).map(|(id, m)| (rev_of(m), id));
        let gone = self.index.tombs.iter().filter(|(_, t)| !t.sync.local).map(|(id, t)| (t.sync.rev, id));
        let mut out: Vec<(u64, String)> =
            live.chain(gone).filter(|(rev, _)| *rev > cursor).map(|(rev, id)| (rev, id.clone())).collect();
        out.sort_unstable();
        out
    }

    /// Ids of what was changed here and not yet taken by the other side, oldest first.
    pub fn unsent(&self) -> Vec<(u64, String)> {
        let live = self.index.items.iter().filter(|(_, m)| m.sync.dirty != 0 && !m.sync.local);
        let gone = self.index.tombs.iter().filter(|(_, t)| t.sync.dirty != 0 && !t.sync.local);
        let mut out: Vec<(u64, String)> =
            live.map(|(id, m)| (rev_of(m), id.clone())).chain(gone.map(|(id, t)| (t.sync.rev, id.clone()))).collect();
        out.sort_unstable();
        out
    }

    /// The whole state of an item or deletion, with its revision.
    pub fn change(&self, id: &str) -> io::Result<Option<(u64, Change)>> {
        self.build_change(id, DIRTY_HISTORY | DIRTY_SAVED)
    }

    /// Only what was changed here, for sending.
    pub fn unsent_change(&self, id: &str) -> io::Result<Option<(u64, Change)>> {
        let dirty = match (self.index.items.get(id), self.index.tombs.get(id)) {
            (Some(m), _) => m.sync.dirty,
            (None, Some(t)) => t.sync.dirty,
            (None, None) => 0,
        };
        if dirty == 0 {
            return Ok(None);
        }
        self.build_change(id, dirty)
    }

    fn build_change(&self, id: &str, marks: u8) -> io::Result<Option<(u64, Change)>> {
        let own = match (self.index.items.get(id), self.index.tombs.get(id)) {
            (Some(m), _) => m.stamps.own,
            (None, Some(t)) => t.stamps.own,
            (None, None) => 0,
        };
        let mark = |bit: u8, on, at| {
            let on = merge::told(own & bit != 0, on, at).filter(|_| marks & bit != 0)?;
            Some(Mark { on, at, stamp: None })
        };
        let history = |on, at| mark(DIRTY_HISTORY, on, at);
        let saved = |on, at| mark(DIRTY_SAVED, on, at);
        let Some(m) = self.index.items.get(id) else {
            return Ok(self.index.tombs.get(id).map(|t| {
                let change = Change {
                    id: id.to_owned(),
                    kind: Kind::Text,
                    private: false,
                    created: 0,
                    history: history(false, t.history_ms),
                    saved: saved(false, t.saved_ms),
                    title: None,
                    from_phone: false,
                    from: None,
                    home: None,
                    hash: None,
                    body: None,
                };
                (t.sync.rev, change)
            }));
        };
        let change = Change {
            id: id.to_owned(),
            kind: m.kind,
            private: m.private,
            created: m.created_ms,
            history: history(m.history, m.history_ms),
            saved: saved(m.saved.is_some(), m.saved_ms),
            // Saved here with sync off, its title is not told either.
            title: m.title.clone().filter(|_| own & DIRTY_SAVED == 0),
            from_phone: m.from_phone,
            from: None,
            home: None,
            hash: None,
            body: Some(self.change_body(id, self.read_entry(id)?)?),
        };
        Ok(Some((rev_of(m), change)))
    }

    pub(super) fn change_body(&self, id: &str, entry: Entry) -> io::Result<ChangeBody> {
        let len = |b: &BlobRef| b.len.saturating_sub(crate::crypto::OVERHEAD as u64);
        Ok(match entry.body {
            Body::Text { head, blob: None } => ChangeBody::Text {
                hash: entry.hash,
                len: head.len() as u64,
                text: (head.len() as u64 <= INLINE_TEXT).then_some(head),
            },
            Body::Text { .. } => {
                let Content::Text { text, .. } = self.content(id)? else { return Err(ErrorKind::InvalidData.into()) };
                let len = text.len() as u64;
                ChangeBody::Text { hash: entry.hash, len, text: (len <= INLINE_TEXT).then_some(text) }
            }
            Body::Image { width, height, png, thumb } => ChangeBody::Image {
                hash: entry.hash,
                len: len(&png),
                width,
                height,
                thumb: thumb.as_ref().map_or(0, |t| len(t) as u32),
            },
            Body::Files { paths, bytes } => {
                let one = paths.len() == 1;
                let files = paths
                    .iter()
                    .map(|p| FileInfo {
                        name: file_name(p).to_owned(),
                        size: if one { bytes } else { fs::metadata(p).map_or(0, |m| m.len()) },
                    })
                    .collect();
                ChangeBody::Files { files }
            }
            Body::Away { names, bytes, width, height, thumb, .. } if names.is_empty() => ChangeBody::Image {
                hash: entry.hash,
                len: bytes,
                width,
                height,
                thumb: thumb.as_ref().map_or(0, |t| len(t) as u32),
            },
            Body::Away { names, .. } => {
                ChangeBody::Files { files: names.into_iter().map(|(name, size)| FileInfo { name, size }).collect() }
            }
        })
    }

    /// The other side has taken these. One changed again since keeps its mark.
    pub fn sent(&mut self, done: &[(String, u64)]) -> io::Result<()> {
        let mut records = Vec::new();
        for (id, rev) in done {
            if let Some(m) = self.index.items.get(id) {
                if rev_of(m) == *rev && m.sync.dirty != 0 {
                    let mut entry = self.read_entry(id)?;
                    entry.sync.dirty = 0;
                    records.push(Record::Put(Box::new(entry)));
                }
            } else if let Some(t) = self.index.tombs.get(id) {
                if t.sync.rev == *rev && t.sync.dirty != 0 {
                    let mut tomb = t.clone();
                    tomb.sync.dirty = 0;
                    records.push(tomb.record(id));
                }
            }
        }
        if !records.is_empty() {
            self.commit(records)?;
            self.tidy(None);
        }
        Ok(())
    }

    /// Everything shared counts as unsent again: for a newly paired or emptied PC.
    pub fn send_all_again(&mut self) -> io::Result<()> {
        let ids: Vec<String> =
            self.index.items.iter().filter(|(_, m)| !m.sync.local).map(|(id, _)| id.clone()).collect();
        let mut records = Vec::new();
        for id in ids {
            let m = &self.index.items[&id];
            let mut dirty = 0;
            if m.history || m.history_ms > 0 {
                dirty |= DIRTY_HISTORY;
            }
            if m.saved.is_some() || m.saved_ms > 0 {
                dirty |= DIRTY_SAVED;
            }
            let (history_ms, saved_ms) = (m.history_ms, m.saved_ms);
            let mut entry = self.read_entry(&id)?;
            (entry.history_ms, entry.saved_ms) = (history_ms, saved_ms);
            entry.sync.dirty = dirty;
            records.push(Record::Put(Box::new(entry)));
        }
        if !records.is_empty() {
            self.commit(records)?;
            self.tidy(None);
        }
        Ok(())
    }

    /// Whether the item is here and may go to the other device.
    pub fn is_shared(&self, id: &str) -> bool {
        self.index.items.get(id).is_some_and(|m| !m.sync.local)
    }

    /// Whether an item with this id is here (deletions do not count).
    pub fn has(&self, id: &str) -> bool {
        self.index.items.contains_key(id)
    }

    /// The item holding the content with this hash.
    pub fn find_hash(&self, hash: &str) -> Option<&str> {
        self.index.hashes.get(hash).map(String::as_str)
    }

    /// The names and sizes of an item whose files are on the other device; empty for
    /// a picture that is there. `None` if the content is here.
    pub fn away(&self, id: &str) -> Option<Vec<FileInfo>> {
        match self.read_entry(id).ok()?.body {
            Body::Away { names, .. } => Some(names.into_iter().map(|(name, size)| FileInfo { name, size }).collect()),
            _ => None,
        }
    }

    /// The small preview of a picture.
    pub fn thumb(&self, id: &str) -> Option<Vec<u8>> {
        let t = self.index.items.get(id)?.thumb.as_ref()?;
        self.read_blob(id, "thumb", t).ok()
    }

    /// The content of an item that was on the other device has arrived.
    pub fn fetched(&mut self, id: &str, mut content: Content) -> io::Result<()> {
        let mut entry = self.read_entry(id)?;
        if !matches!(entry.body, Body::Away { .. }) {
            return Ok(());
        }
        if let Content::Image { thumb, .. } = &mut content {
            if thumb.is_empty() {
                *thumb = self.thumb(id).unwrap_or_default();
            }
        }
        entry.hash = content_hash(&content);
        self.put_new(entry, &content)?;
        self.tidy(None);
        Ok(())
    }

    /// Run several changes and flush the log once at the end. Content files are still
    /// flushed as they are written.
    pub fn batch<T>(&mut self, work: impl FnOnce(&mut Store) -> T) -> io::Result<T> {
        self.with_log(|store| {
            let before = store.deferred;
            store.deferred = true;
            let out = work(store);
            store.deferred = before;
            if store.durable && !before {
                match &store.log {
                    Some(log) => log.sync_data()?,
                    None => open_log(&store.dir, false)?.sync_data()?,
                }
            }
            Ok(out)
        })
    }

    fn held(&self, id: &str) -> Held {
        if let Some(m) = self.index.items.get(id) {
            Held {
                history: Mark { on: m.history, at: m.history_ms, stamp: None },
                saved: Mark { on: m.saved.is_some(), at: m.saved_ms, stamp: None },
                dirty: m.sync.dirty,
            }
        } else if let Some(t) = self.index.tombs.get(id) {
            Held {
                history: Mark { on: false, at: t.history_ms, stamp: None },
                saved: Mark { on: false, at: t.saved_ms, stamp: None },
                dirty: t.sync.dirty,
            }
        } else {
            Held::default()
        }
    }

    /// Merge one arriving item or deletion by the rules from before there were stamps: with
    /// an older Tether on the other side. Its times are already on this device's clock.
    /// Under [`Policy::Newer`] the item gets a new revision even when nothing changed, so
    /// that the sender is told how it stands.
    pub fn apply(&mut self, change: Change, arrived: Arrived, policy: Policy, now_ms: u64) -> io::Result<Applied> {
        if !is_id(&change.id) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let hash = match &change.body {
            Some(ChangeBody::Text { hash, .. } | ChangeBody::Image { hash, .. }) => Some(hash.clone()),
            _ => None,
        };
        // A deletion says no content. Of something that was copied here again under another
        // id since, it is known by what was deleted.
        let deleted = || self.index.tombs.get(&change.id).map(|t| t.hash.clone()).filter(|h| !h.is_empty());
        let content = hash.clone().or_else(|| deleted().filter(|_| policy == Policy::Newer));
        let elsewhere = content.as_ref().filter(|_| !self.index.items.contains_key(&change.id));
        let twin = elsewhere.and_then(|h| self.index.hashes.get(h)).cloned();
        // Copied here with sync off: the other side does not know of it. It knows at most what
        // was deleted here before, and nothing done with this copy since counts for it.
        let here = twin.clone().unwrap_or_else(|| change.id.clone());
        let own_copy = self.index.items.get(&here).filter(|m| m.sync.local).map(|m| {
            let before = self.index.tomb_hashes.get(&m.hash).cloned();
            (self.held(&here), before.unwrap_or_else(|| change.id.clone()))
        });
        let mut target = match (twin, policy) {
            (Some(other), _) if own_copy.is_some() => other,
            (Some(other), Policy::Newer) => other,
            (Some(other), Policy::Theirs) => {
                // The PC knows this content under `change.id`: take that name.
                self.rename(&other, &change.id, now_ms)?;
                change.id.clone()
            }
            // The same content, deleted under another id: the times decide whether
            // this copy is older than that deletion.
            (None, Policy::Newer) => {
                elsewhere.and_then(|h| self.index.tomb_hashes.get(h)).unwrap_or(&change.id).clone()
            }
            (None, Policy::Theirs) => change.id.clone(),
        };

        let held = match &own_copy {
            Some((_, before)) if *before == target => Held::default(),
            Some((_, before)) => self.held(before),
            None => self.held(&target),
        };
        let takes = |new: Option<Mark>, old: Mark, bit: u8| {
            let new = new.map(|m| Mark { on: m.on, at: m.at.min(now_ms), stamp: None })?;
            let wins = match policy {
                Policy::Newer => new.at > old.at,
                Policy::Theirs => held.dirty & bit == 0,
            };
            wins.then_some(new)
        };
        let mut new_history = takes(change.history, held.history, DIRTY_HISTORY);
        let mut new_saved = takes(change.saved, held.saved, DIRTY_SAVED);
        let mut history = new_history.unwrap_or(held.history);
        let mut saved = new_saved.unwrap_or(held.saved);
        // An older phone knows no stamps: the PC makes one for what it takes from it. What
        // an older PC says has none until that PC has learnt to make them.
        let mut stamps = match &own_copy {
            Some((_, before)) if *before == target => Stamps::default(),
            Some((_, before)) => self.stamps_of(Some(before), ""),
            None => self.stamps_of(Some(&target), hash.as_deref().unwrap_or_default()),
        };
        for (new, bit) in [(new_history, DIRTY_HISTORY), (new_saved, DIRTY_SAVED)] {
            match (new, policy) {
                (Some(new), Policy::Newer) => self.stamp_act(&mut stamps, bit, new.at),
                (Some(_), Policy::Theirs) => stamps.forget(bit),
                (None, _) => {}
            }
        }
        // What this side still has to send; the PC sends by revision instead.
        let dirty = match policy {
            Policy::Newer => 0,
            Policy::Theirs => held.dirty,
        };
        // Where that copy is it stays, and nobody is told that it is there.
        let mut stays = 0;
        if let Some((own, before)) = own_copy {
            if !history.on && !saved.on {
                // Nothing for that copy: only the deletion before it changes.
                target = if before == target { return Ok(Applied::Done { id: target }) } else { before };
            } else {
                // Only cleaned here before: for the others it is still in History.
                let cleaned = self.index.tombs.get(&before).is_some_and(|t| t.sync.local || t.stamps.own != 0);
                for (own, mark, new, bit) in [
                    (own.history, &mut history, &mut new_history, DIRTY_HISTORY),
                    (own.saved, &mut saved, &mut new_saved, DIRTY_SAVED),
                ] {
                    if own.on && !mark.on {
                        stays |= bit;
                        *mark = Mark { on: true, at: mark.at.max(LONG_AGO_MS), stamp: None };
                        if !(cleaned && bit == DIRTY_HISTORY && new.is_none()) {
                            stamps.own |= bit;
                        }
                        *new = None;
                    }
                }
                stamps.pending &= !stays;
                if policy == Policy::Theirs {
                    self.rename(&target, &change.id, now_ms)?;
                    target = change.id.clone();
                }
            }
        }
        let dirty = dirty & !stays;
        let done = Applied::Done { id: target.clone() };
        let exists = self.index.items.contains_key(&target);

        if !history.on && !saved.on {
            let known = exists || self.index.tombs.contains_key(&target);
            let same = history == held.history && saved == held.saved && !exists;
            if policy == Policy::Theirs && (!known || same) {
                return Ok(done);
            }
            let sync = SyncMeta { rev: self.next_rev(now_ms), dirty, local: false };
            let hash = self.index.items.get(&target).map(Meta::hash_to_remember);
            let hash = hash.or_else(|| self.index.tombs.get(&target).map(|t| t.hash.clone())).unwrap_or_default();
            let (history_ms, saved_ms) = (history.at, saved.at);
            let (from, from_phone) = self.maker_of(&target).unwrap_or_default();
            let record =
                Record::Dead { id: target, ms: now_ms, history_ms, saved_ms, sync, hash, stamps, from, from_phone };
            self.commit(vec![record])?;
            self.tidy(Some(now_ms));
            return Ok(done);
        }

        let title = change.title.clone().filter(|t| !t.is_empty());
        if exists {
            let was_away = self.index.items.get(&target).is_some_and(|m| m.away);
            let mut entry = self.read_entry(&target)?;
            let state = |e: &Entry| (e.history, e.saved.is_some(), e.history_ms, e.saved_ms, e.private, e.from_phone);
            let before = state(&entry);
            let old_title = entry.title.clone();
            entry.stamps = stamps;
            entry.history = history.on;
            entry.history_ms = history.at;
            if policy == Policy::Theirs && held.dirty & DIRTY_HISTORY == 0 {
                entry.from_phone = change.from_phone;
            }
            if new_history.is_some_and(|m| m.on && m.at != held.history.at) {
                entry.copied_ms = history.at;
                entry.from_phone = change.from_phone;
                entry.from = change.from.clone();
                entry.seq = self.index.next_seq();
            }
            if let Some(mark) = new_saved {
                if mark.on != entry.saved.is_some() || mark.at != held.saved.at {
                    entry.saved = mark.on.then(|| (mark.at, self.index.next_seq()));
                }
                entry.title = title.filter(|_| mark.on);
            }
            entry.saved_ms = saved.at;
            entry.private |= change.private;
            if change.created > 0 {
                entry.created_ms = entry.created_ms.min(change.created);
            }
            let after = state(&entry);
            let heals = was_away && matches!(arrived, Arrived::Full(_));
            if policy == Policy::Theirs && before == after && old_title == entry.title && !heals {
                return Ok(done);
            }
            entry.sync = SyncMeta { rev: self.next_rev(now_ms), dirty, local: false };
            match arrived {
                Arrived::Full(content) if was_away => {
                    entry.hash = content_hash(&content);
                    self.put_new(entry, &content)?;
                }
                _ => self.commit(vec![Record::Put(Box::new(entry))])?,
            }
            self.tidy(Some(now_ms));
            return Ok(done);
        }

        if matches!(arrived, Arrived::Nothing) {
            return Ok(Applied::NeedContent { id: target });
        }
        let copied = if history.on { history.at } else { change.created.min(now_ms) };
        // Deleted, and only saved again: it is still copied where it was.
        let known = self.maker_of(&target).filter(|_| policy == Policy::Newer && !new_history.is_some_and(|m| m.on));
        let (from, from_phone) = known.unwrap_or((change.from.clone(), change.from_phone));
        let mut entry = Entry {
            id: target.clone(),
            kind: change.kind,
            private: change.private,
            history: history.on,
            saved: saved.on.then(|| (saved.at, self.index.next_seq())),
            title: title.filter(|_| saved.on),
            created_ms: if change.created > 0 { change.created.min(now_ms) } else { copied },
            copied_ms: copied,
            seq: self.index.next_seq(),
            hash: String::new(),
            body: Body::Text { head: String::new(), blob: None },
            history_ms: history.at,
            saved_ms: saved.at,
            sync: SyncMeta { rev: self.next_rev(now_ms), dirty, local: false },
            from_phone,
            seen: None,
            stamps,
            lies: change.from.clone(),
            from,
        };
        match arrived {
            Arrived::Full(content) => {
                entry.kind = content.kind();
                entry.hash = content_hash(&content);
                self.put_new(entry, &content)?;
            }
            Arrived::Away { thumb, home } => self.put_away(entry, change.body, &thumb, home)?,
            Arrived::Nothing => {}
        }
        self.tidy(Some(now_ms));
        Ok(done)
    }

    pub(super) fn put_away(
        &mut self,
        mut entry: Entry,
        body: Option<ChangeBody>,
        thumb: &[u8],
        home: Option<String>,
    ) -> io::Result<()> {
        let (names, bytes, width, height) = match body {
            Some(ChangeBody::Files { files }) => {
                entry.hash = format!("r{}", entry.id);
                let bytes = files.iter().fold(0u64, |sum, f| sum.saturating_add(f.size));
                (files.into_iter().map(|f| (f.name, f.size)).collect(), bytes, 0, 0)
            }
            Some(ChangeBody::Image { hash, len, width, height, .. }) => {
                entry.kind = Kind::Photo;
                entry.hash = hash;
                (Vec::new(), len, width, height)
            }
            _ => return Err(ErrorKind::InvalidInput.into()),
        };
        let mut written = None;
        let done = (|| {
            if !thumb.is_empty() {
                let dir = self.dir.join(BLOB_DIR);
                fs::create_dir_all(&dir)?;
                let name = random_id()?;
                let sealed = self.cipher.seal(&blob_aad(&entry.id, "thumb", &name), thumb)?;
                disk::write_new(&dir.join(&name), &sealed, self.durable)?;
                written = Some(BlobRef { name, len: sealed.len() as u64 });
            }
            entry.body = Body::Away { names, bytes, width, height, thumb: written.clone(), home };
            self.commit(vec![Record::Put(Box::new(entry))])
        })();
        if done.is_err() {
            if let Some(blob) = written {
                let _ = disk::remove_if_there(&self.dir.join(BLOB_DIR).join(blob.name));
            }
        }
        done
    }

    /// Give the item `from` the id `to`, keeping everything else: the PC holds this
    /// content under `to`. Something already stored under `to` is replaced.
    pub fn rename(&mut self, from: &str, to: &str, now_ms: u64) -> io::Result<()> {
        if from == to || !is_id(to) {
            return Ok(());
        }
        let Some(m) = self.index.items.get(from) else { return Ok(()) };
        let (history_ms, saved_ms) = (m.history_ms, m.saved_ms);
        let gone = Record::Dead {
            id: from.to_owned(),
            ms: now_ms,
            history_ms,
            saved_ms,
            sync: SyncMeta { rev: m.sync.rev, dirty: 0, local: true },
            hash: String::new(),
            stamps: Stamps::default(),
            from: None,
            from_phone: false,
        };
        // Content files are tied to the id, so they are written again. A picture that
        // is not here just goes: the arriving item replaces it.
        if !m.away {
            let content = self.content(from)?;
            let mut entry = self.read_entry(from)?;
            entry.id = to.to_owned();
            (entry.history_ms, entry.saved_ms) = (history_ms, saved_ms);
            self.put_new(entry, &content)?;
        }
        self.commit(vec![gone])?;
        self.tidy(Some(now_ms));
        Ok(())
    }
}
