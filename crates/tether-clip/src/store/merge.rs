//! One list on any number of devices. Every act of a person on a mark (in History, in
//! Saved) gets a stamp, and everywhere the act with the larger stamp stands. A stamp is
//! never changed on its way, so passing things on comes to an end by itself, in whatever
//! order and however often they arrive. The rules are in docs/sync-protocol.md.

use super::sync::rev_of;
use super::*;
use crate::{Arrived, Change, ChangeBody, Mark, Merged, PlaceKind, Stamp};

fn is_hash(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// What is stored now about a mark.
#[derive(Clone, Copy, Default)]
struct Held {
    on: bool,
    at: u64,
    stamp: Option<Stamp>,
    /// Changed here, and nobody can have heard of it: it has no stamp yet.
    unsaid: bool,
    /// Stands differently here than the stamp says.
    own: bool,
}

impl Held {
    /// Whether what arrived takes the place of this. The larger stamp wins. The same stamp
    /// is the same act; should two acts ever share one, the one that keeps more wins, so
    /// that every device chooses alike.
    fn gives_way(&self, new: &Mark, new_title: &str, title: &str) -> bool {
        let Some(stamp) = new.stamp else { return false };
        if self.unsaid {
            return false;
        }
        match self.stamp {
            None => true,
            Some(held) if held != stamp => stamp > held,
            Some(_) if self.own => false,
            Some(_) => (new.on, if new.on { new_title } else { "" }) > (self.on, if self.on { title } else { "" }),
        }
    }
}

/// How a mark stands for the others, if they are told of it. `own`: it stands differently
/// only here. What was cleaned here is no deletion, so nothing is told. What was copied again
/// with sync off was taken out before, and that they have to know.
pub(super) fn told(own: bool, on: bool, at: u64) -> Option<bool> {
    match (own, on) {
        (false, _) => Some(on),
        (true, true) if at > LONG_AGO_MS => Some(false),
        (true, _) => None,
    }
}

impl Store {
    /// This history on this device, in stamps. Another one once it starts afresh.
    pub fn device_id(&self) -> u64 {
        u64::from_str_radix(&self.epoch[..16], 16).unwrap_or(1).max(1)
    }

    /// What other devices show as the place of a copy made here. The name may be empty.
    pub fn set_here(&mut self, name: &str, kind: PlaceKind) {
        (self.name, self.kind) = (name.to_owned(), kind);
    }

    pub(super) fn here(&self) -> Place {
        Place { id: self.device_id(), name: self.name.clone(), kind: self.kind }
    }

    /// On the PC a mark without a stamp counts by its time: the PC had decided it when
    /// there were none. A phone's says nothing, as the PC knows it better.
    fn counted(&self, stamp: Option<Stamp>, at: u64) -> Option<Stamp> {
        let old = (self.device == Device::Pc && at > 0).then_some(Stamp { count: at, device: 0 });
        stamp.or(old)
    }

    /// The stamps of the item `id`, or of what was deleted with this content.
    pub(super) fn stamps_of(&self, id: Option<&str>, hash: &str) -> Stamps {
        let counted = |s: Stamps, history_ms, saved_ms| Stamps {
            history_stamp: self.counted(s.history_stamp, history_ms),
            saved_stamp: self.counted(s.saved_stamp, saved_ms),
            ..s
        };
        let tomb = |id: &str| self.index.tombs.get(id).map(|t| counted(t.stamps, t.history_ms, t.saved_ms));
        let item = id.and_then(|id| self.index.items.get(id));
        let deleted = self.index.tomb_hashes.get(hash).filter(|t| Some(t.as_str()) != id).and_then(|t| tomb(t));
        match item {
            Some(m) => {
                let mut stamps = counted(m.stamps, m.history_ms, m.saved_ms);
                // Copied again after a deletion: what was never touched since is as it was then.
                for bit in [DIRTY_HISTORY, DIRTY_SAVED] {
                    if stamps.get(bit).is_none() && (stamps.pending | m.sync.dirty) & bit == 0 {
                        *stamps.slot(bit) = deleted.and_then(|d| d.get(bit));
                    }
                }
                stamps
            }
            None => {
                let gone = id.and_then(tomb).or(deleted).unwrap_or_default();
                Stamps { own: 0, ..gone }
            }
        }
    }

    /// Where the item, or what was deleted, was last copied.
    pub(super) fn maker_of(&self, id: &str) -> Option<(Option<Place>, bool)> {
        let item = self.index.items.get(id).map(|m| (m.from.clone(), m.from_phone));
        item.or_else(|| self.index.tombs.get(id).map(|t| (t.from.clone(), t.from_phone)))
    }

    /// The person changed this mark: its stamp must be larger than the one it replaces.
    /// The PC makes it at once. A phone keeps the old one until [`Store::settle`].
    pub(super) fn stamp_act(&self, stamps: &mut Stamps, bit: u8, at_ms: u64) {
        stamps.own &= !bit;
        match self.device {
            Device::Pc => {
                let old = stamps.get(bit).map_or(0, |s| s.count);
                stamps.take(bit, Some(Stamp { count: at_ms.max(old + 1), device: self.device_id() }));
            }
            Device::Phone => stamps.pending |= bit,
        }
    }

    /// Give every act made here its stamp, now that the PC's clock is known: `on_pc` puts a
    /// time of this device on it. Written down before anything is sent, so that an act has
    /// one stamp however often it is sent. With `all`, for a PC that has none of this
    /// history, also what is from before there were stamps gets one.
    pub fn settle(&mut self, on_pc: &dyn Fn(u64) -> u64, all: bool) -> io::Result<()> {
        if self.device == Device::Pc {
            // Its marks count from the moment they are made, and others may know them.
            return Ok(());
        }
        let device = self.device_id();
        let stamped = |stamps: Stamps, sync: SyncMeta, history_ms: u64, saved_ms: u64| {
            let mut new = stamps;
            for (bit, at) in [(DIRTY_HISTORY, history_ms), (DIRTY_SAVED, saved_ms)] {
                let old = stamps.get(bit);
                if stamps.pending & bit != 0 || (old.is_none() && sync.dirty & bit != 0 && at > 0) {
                    let count = on_pc(at).max(old.map_or(0, |s| s.count) + 1);
                    *new.slot(bit) = Some(Stamp { count, device });
                    new.pending &= !bit;
                } else if all && old.is_none() && at > 0 {
                    *new.slot(bit) = Some(Stamp { count: on_pc(at), device: 0 });
                }
            }
            (new != stamps).then_some(new)
        };
        let mut items: Vec<(String, Stamps)> = self
            .index
            .items
            .iter()
            .filter(|(_, m)| !m.sync.local)
            .filter_map(|(id, m)| Some((id.clone(), stamped(m.stamps, m.sync, m.history_ms, m.saved_ms)?)))
            .collect();
        let mut tombs: Vec<(String, Stamps)> = self
            .index
            .tombs
            .iter()
            .filter(|(_, t)| !t.sync.local || t.stamps.own != 0)
            .filter_map(|(id, t)| Some((id.clone(), stamped(t.stamps, t.sync, t.history_ms, t.saved_ms)?)))
            .collect();
        items.sort_by_key(|(id, _)| rev_of(&self.index.items[id]));
        tombs.sort_by_key(|(id, _)| self.index.tombs[id].sync.rev);
        let mut records = Vec::with_capacity(items.len() + tombs.len());
        // A new revision each: a PC that was passed over because there was no stamp hears of it.
        for (id, stamps) in items {
            // One that cannot be read stays as it is.
            let Ok(mut entry) = self.read_entry(&id) else { continue };
            let m = &self.index.items[&id];
            (entry.history_ms, entry.saved_ms, entry.stamps) = (m.history_ms, m.saved_ms, stamps);
            entry.sync.rev = self.next_rev(0);
            records.push(Record::Put(Box::new(entry)));
        }
        for (id, stamps) in tombs {
            let mut tomb = self.index.tombs[&id].clone();
            tomb.stamps = stamps;
            tomb.sync.rev = self.next_rev(0);
            records.push(tomb.record(&id));
        }
        if !records.is_empty() {
            self.commit(records)?;
            self.tidy(None);
        }
        Ok(())
    }

    /// What all devices call this item: the hash of a text or picture, else its id. Never
    /// for logs or file names, as a short text can be guessed from it.
    pub fn name_of(&self, id: &str) -> String {
        match self.index.items.get(id) {
            Some(m) if m.file_count == 0 && is_hash(&m.hash) => m.hash.clone(),
            _ => id.to_owned(),
        }
    }

    /// The id here of the item with this name.
    pub fn by_name(&self, name: &str) -> Option<String> {
        let id = if is_hash(name) { self.index.hashes.get(name)? } else { name };
        self.index.items.contains_key(id).then(|| id.to_owned())
    }

    /// The id here of the item or deletion that a change is about.
    fn find(&self, change: &Change) -> Option<String> {
        let hash = match &change.body {
            Some(ChangeBody::Text { hash, .. } | ChangeBody::Image { hash, .. }) => Some(hash),
            Some(ChangeBody::Files { .. }) => None,
            None => change.hash.as_ref(),
        };
        // What is here under this id is meant, whatever else has the same content. An older
        // Tether also remembered the paths of deleted files: those are another item each time.
        let live = self.index.items.contains_key(&change.id);
        if live || (hash.is_none() && self.index.tombs.contains_key(&change.id)) {
            return Some(change.id.clone());
        }
        let hash = hash?;
        let no_file = |id: &&String| self.index.items.get(*id).is_some_and(|m| m.file_count == 0);
        let by_hash = self.index.hashes.get(hash).filter(no_file).or_else(|| self.index.tomb_hashes.get(hash));
        by_hash.cloned().or_else(|| self.index.tombs.contains_key(&change.id).then(|| change.id.clone()))
    }

    /// Ids of everything there is to tell that changed after `cursor`, oldest change first.
    pub fn news_after(&self, cursor: u64) -> Vec<(u64, String)> {
        let live = self.index.items.iter().filter(|(_, m)| !m.sync.local).map(|(id, m)| (rev_of(m), id));
        // Of a cleaned item only what was done in Saved is told. A deletion that was undone
        // by a new copy is part of what is told of that one: if that one is told at all, and
        // by its content. Files go by their id, which is another one each time.
        let covered = |t: &Tomb| {
            let twin = self.index.hashes.get(&t.hash).and_then(|id| self.index.items.get(id));
            twin.is_some_and(|m| !m.sync.local && m.file_count == 0)
        };
        let gone = self.index.tombs.iter().filter(|(_, t)| !t.sync.local || t.stamps.own != 0);
        let gone = gone.filter(|(_, t)| !covered(t)).map(|(id, t)| (t.sync.rev, id));
        let mut out: Vec<(u64, String)> =
            live.chain(gone).filter(|(rev, _)| *rev > cursor).map(|(rev, id)| (rev, id.clone())).collect();
        out.sort_unstable();
        out
    }

    /// An item or deletion as it goes to another device, with its revision. `None`: there is
    /// nothing to tell.
    pub fn news(&self, id: &str) -> io::Result<Option<(u64, Change)>> {
        let mark = |stamps: &Stamps, bit: u8, on: bool, at: u64| {
            let on = told(stamps.own & bit != 0, on, at)?;
            stamps.get(bit).filter(|_| stamps.pending & bit == 0).map(|stamp| Mark { on, at, stamp: Some(stamp) })
        };
        let Some(m) = self.index.items.get(id) else {
            return Ok(self.index.tombs.get(id).and_then(|t| {
                let stamps = Stamps { own: t.stamps.own, ..self.stamps_of(Some(id), &t.hash) };
                let history = mark(&stamps, DIRTY_HISTORY, false, t.history_ms);
                let saved = mark(&stamps, DIRTY_SAVED, false, t.saved_ms);
                history.or(saved)?;
                let change = Change {
                    id: id.to_owned(),
                    kind: Kind::Text,
                    private: false,
                    created: 0,
                    history,
                    saved,
                    title: None,
                    from_phone: t.from_phone,
                    from: t.from.clone(),
                    home: None,
                    hash: Some(t.hash.clone()).filter(|h| is_hash(h)),
                    body: None,
                };
                Some((t.sync.rev, change))
            }));
        };
        let stamps = self.stamps_of(Some(id), &m.hash);
        let history = mark(&stamps, DIRTY_HISTORY, m.history, m.history_ms);
        let saved = mark(&stamps, DIRTY_SAVED, m.saved.is_some(), m.saved_ms);
        if history.or(saved).is_none() {
            return Ok(None);
        }
        let entry = self.read_entry(id)?;
        let home = match &entry.body {
            Body::Away { .. } => entry.lies.clone(),
            Body::Files { .. } => Some(self.here()),
            Body::Text { .. } | Body::Image { .. } => None,
        };
        let change = Change {
            id: self.name_of(id),
            kind: m.kind,
            private: m.private,
            created: m.created_ms,
            history,
            saved,
            title: m.title.clone().filter(|_| saved.is_some_and(|m| m.on)),
            from_phone: m.from_phone,
            from: m.from.clone(),
            home,
            hash: None,
            body: Some(self.change_body(id, entry)?),
        };
        Ok(Some((rev_of(m), change)))
    }

    /// Merge one arriving item or deletion by its stamps. Its times are already on this
    /// device's clock. An item that does not change gets no new revision, so nobody hears
    /// of it again.
    pub fn merge(&mut self, change: Change, arrived: Arrived, now_ms: u64) -> io::Result<Merged> {
        let target = self.find(&change);
        // Copied here while sync was off: the others do not know of it. What they know is at
        // most what was deleted here before, and a deletion of theirs is not of this copy.
        let own_copy = target.as_ref().and_then(|id| self.index.items.get(id)).filter(|m| m.sync.local);
        let before = own_copy.and_then(|m| self.index.tomb_hashes.get(&m.hash)).cloned();
        let target = if own_copy.is_some() && change.is_deletion() { before.clone() } else { target };
        let id = match target {
            Some(id) => id,
            None if is_blob_name(&change.id) => change.id.clone(),
            None => random_id()?,
        };
        let live = self.index.items.get(&id);
        let tomb = self.index.tombs.get(&id).filter(|_| live.is_none());
        let private_here = live.is_some_and(|m| m.sync.local);
        let hash = live.map(Meta::hash_to_remember).or_else(|| tomb.map(|t| t.hash.clone()));
        let hash = hash.or_else(|| change.hash.clone()).unwrap_or_default();
        let mut stamps = match &before {
            Some(before) if private_here => self.stamps_of(Some(before), ""),
            None if private_here => Stamps::default(),
            _ => self.stamps_of(Some(&id), &hash),
        };
        let before = before.and_then(|id| self.index.tombs.get(&id));
        // That one was only cleaned here: for the others it is still in History.
        let only_cleaned = before.is_some_and(|t| t.sync.local || t.stamps.own & DIRTY_HISTORY != 0);
        let before = before.map_or((0, 0), |t| (t.history_ms, t.saved_ms));
        if let Some(t) = tomb {
            stamps.own = t.stamps.own | if t.sync.local { DIRTY_HISTORY } else { 0 };
        }
        let dirty = live.map(|m| m.sync.dirty).or(tomb.map(|t| t.sync.dirty)).unwrap_or(0);
        let held = |bit: u8, on: bool, at: u64| Held {
            on,
            at,
            stamp: stamps.get(bit),
            unsaid: !private_here && (stamps.pending & bit != 0 || (stamps.get(bit).is_none() && dirty & bit != 0)),
            own: stamps.own & bit != 0,
        };
        let (mut held_history, mut held_saved) = match (live, tomb) {
            (Some(m), _) => {
                (held(DIRTY_HISTORY, m.history, m.history_ms), held(DIRTY_SAVED, m.saved.is_some(), m.saved_ms))
            }
            (None, Some(t)) => (held(DIRTY_HISTORY, false, t.history_ms), held(DIRTY_SAVED, false, t.saved_ms)),
            (None, None) => Default::default(),
        };
        let title = change.title.clone().filter(|t| !t.is_empty());
        let old_title = live.and_then(|m| m.title.as_deref()).unwrap_or_default();
        let new_history = change.history.filter(|m| held_history.gives_way(m, "", ""));
        let new_saved =
            change.saved.filter(|m| held_saved.gives_way(m, title.as_deref().unwrap_or_default(), old_title));
        // Where that copy is, it stays, and nobody is told that it is there.
        let mut stays = 0;
        for (held, new, before, bit) in [
            (&mut held_history, new_history, before.0, DIRTY_HISTORY),
            (&mut held_saved, new_saved, before.1, DIRTY_SAVED),
        ] {
            if private_here && held.on && !new.is_some_and(|m| m.on) {
                stays |= bit;
                held.at = new.map_or(before, |m| m.at).max(LONG_AGO_MS);
            }
        }
        let hides = change.private && live.is_some_and(|m| !m.private);
        if new_history.is_none() && new_saved.is_none() && !hides {
            return Ok(Merged::Same);
        }

        let mut dirty = dirty;
        for (new, bit) in [(new_history, DIRTY_HISTORY), (new_saved, DIRTY_SAVED)] {
            if let Some(new) = new {
                stamps.take(bit, new.stamp);
                dirty &= !bit;
            }
        }
        stamps.own |= if only_cleaned && new_history.is_none() { stays & !DIRTY_HISTORY } else { stays };
        dirty &= !stays;
        let new_history = new_history.filter(|_| stays & DIRTY_HISTORY == 0);
        let new_saved = new_saved.filter(|_| stays & DIRTY_SAVED == 0);
        let history = new_history.map_or((held_history.on, held_history.at), |m| (m.on, m.at));
        let saved = new_saved.map_or((held_saved.on, held_saved.at), |m| (m.on, m.at));
        let exists = live.is_some();
        // Where it was copied belongs to the copy, or to the saving if it was never copied.
        let copy_wins = new_history.is_some() || (new_saved.is_some() && stamps.history_stamp.is_none());
        let (from, from_phone) = match self.maker_of(&id).filter(|_| !copy_wins) {
            Some(maker) => maker,
            None => (change.from.clone(), change.from_phone),
        };
        if !history.0 && !saved.0 {
            // Cleaned here, and only something about Saved has come.
            let local = stamps.own & DIRTY_HISTORY != 0;
            let sync = SyncMeta { rev: self.next_rev(now_ms), dirty, local };
            let (history_ms, saved_ms) = (history.1, saved.1);
            let record =
                Record::Dead { id: id.clone(), ms: now_ms, history_ms, saved_ms, sync, hash, stamps, from, from_phone };
            self.commit(vec![record])?;
            self.tidy(Some(now_ms));
            return Ok(Merged::Changed { id });
        }
        if !exists && matches!(arrived, Arrived::Nothing) {
            return Ok(Merged::NeedContent);
        }

        let mut entry = if exists {
            self.read_entry(&id)?
        } else {
            let copied = if history.0 { history.1 } else { change.created.min(now_ms) };
            Entry {
                id: id.clone(),
                kind: change.kind,
                private: change.private,
                history: false,
                saved: None,
                title: None,
                created_ms: if change.created > 0 { change.created.min(now_ms) } else { copied },
                copied_ms: copied,
                seq: 0,
                hash: String::new(),
                body: Body::Text { head: String::new(), blob: None },
                history_ms: 0,
                saved_ms: 0,
                sync: SyncMeta::default(),
                from_phone,
                seen: None,
                stamps,
                from: None,
                lies: change.home.clone(),
            }
        };
        if new_history.is_some_and(|m| m.on) {
            entry.copied_ms = history.1;
        }
        (entry.from, entry.from_phone) = (from, from_phone);
        if entry.seq == 0 || new_history.is_some_and(|m| m.on) {
            entry.seq = self.index.next_seq();
        }
        if new_saved.is_some() {
            entry.saved = saved.0.then(|| (saved.1, self.index.next_seq()));
            entry.title = title.filter(|_| saved.0);
        }
        (entry.history, entry.history_ms, entry.saved_ms) = (history.0, history.1, saved.1);
        entry.private |= change.private;
        entry.stamps = stamps;
        entry.sync = SyncMeta { rev: self.next_rev(now_ms), dirty, local: false };
        match arrived {
            Arrived::Full(content) if !exists => {
                entry.kind = content.kind();
                entry.hash = content_hash(&content);
                self.put_new(entry, &content)?;
            }
            Arrived::Away { thumb, home } if !exists => self.put_away(entry, change.body, &thumb, home)?,
            _ => self.commit(vec![Record::Put(Box::new(entry))])?,
        }
        self.tidy(Some(now_ms));
        Ok(Merged::Changed { id })
    }
}
