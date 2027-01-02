//! The history itself: an index in memory over the encrypted log and blob files.
//!
//! Order of writing, so that a crash at any point loses nothing that was finished:
//! new blobs (flushed), then the record that points to them (flushed), and only then are
//! blobs that nothing points to any more deleted.

use crate::before::Kept;
use crate::crypto::{hex, random, random_id, Cipher, KEY_LEN};
use crate::record::{self, BlobRef, Body, Entry, Record, Stamps, SyncMeta, DIRTY_HISTORY, DIRTY_SAVED};
use crate::{
    before, disk, Added, Capture, Content, Device, Item, Kind, Limits, OpenError, OpenReport, Page, Place, PlaceKind,
    Protector, Tab,
};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use zeroize::Zeroizing;

const KEY_FILE: &str = "key.bin";
const KEY_TMP: &str = "key.tmp";
const LOG_FILE: &str = "log.bin";
const LOG_TMP: &str = "log.tmp";
/// Start of the name of a log that was copied aside because it was damaged.
const DAMAGED: &str = "log.damaged-";
const BLOB_DIR: &str = "blobs";

/// Text kept in a record and searched. Longer or rich text also gets a blob.
const HEAD_MAX: usize = 16 * 1024;
const PREVIEW_CHARS: usize = 300;
/// Text kept from a picture, for search. Less than a copied text: there can be many.
const SEEN_MAX: usize = 8 * 1024;
const DAY_MS: u64 = 86_400_000;
/// How long a deletion is remembered, so that a phone that was away learns of it.
const TOMBSTONE_MS: u64 = 365 * DAY_MS;
/// The log is rewritten once this much of it, and more than half, is out of date.
const STALE_MIN: usize = 1 << 20;
/// An interrupted save leaves a blob or two behind. With more unknown files than this,
/// something else happened and they are all kept.
const SWEEP_MAX: usize = 8;
/// 2040-01-01. A clock that says more is wrong, and nothing is removed for its age by it.
pub(crate) const LATEST_MS: u64 = 2_208_988_800_000;
/// The time of a mark that stands only here, where the others know of none.
const LONG_AGO_MS: u64 = 1;

/// What the index keeps of one item. Full text and paths stay on disk.
struct Meta {
    kind: Kind,
    private: bool,
    history: bool,
    saved: Option<(u64, u64)>,
    title: Option<String>,
    title_fold: String,
    created_ms: u64,
    copied_ms: u64,
    seq: u64,
    hash: String,
    /// Where the item's newest record is in the log.
    at: usize,
    len: usize,
    preview: String,
    /// Lower-cased start of the text, the file names, or the text read from a picture.
    search: String,
    /// A picture kept here whose text has not been read.
    unread: bool,
    width: u32,
    height: u32,
    file_count: u32,
    file_bytes: u64,
    blob: Option<BlobRef>,
    thumb: Option<BlobRef>,
    history_ms: u64,
    saved_ms: u64,
    sync: SyncMeta,
    stamps: Stamps,
    from_phone: bool,
    from: Option<Place>,
    away: bool,
    home: Option<String>,
}

impl Meta {
    fn new(e: Entry, at: usize, len: usize) -> Meta {
        let title_fold = e.title.as_deref().map(fold).unwrap_or_default();
        let mut m = Meta {
            kind: e.kind,
            private: e.private,
            history: e.history,
            saved: e.saved,
            title: e.title,
            title_fold,
            created_ms: e.created_ms,
            copied_ms: e.copied_ms,
            seq: e.seq,
            hash: e.hash,
            at,
            len,
            preview: String::new(),
            search: String::new(),
            unread: false,
            width: 0,
            height: 0,
            file_count: 0,
            file_bytes: 0,
            blob: None,
            thumb: None,
            history_ms: if e.history_ms == 0 && e.history { e.copied_ms } else { e.history_ms },
            saved_ms: if e.saved_ms == 0 { e.saved.map_or(0, |s| s.0) } else { e.saved_ms },
            sync: e.sync,
            stamps: e.stamps,
            from_phone: e.from_phone,
            from: e.from,
            away: false,
            home: None,
        };
        match e.body {
            Body::Text { head, blob } => {
                m.preview = one_line(&head);
                m.search = fold(&head);
                m.blob = blob;
            }
            Body::Image { width, height, png, thumb } => {
                (m.width, m.height) = (width, height);
                m.blob = Some(png);
                m.thumb = thumb;
                // A private picture is never read, and never found by what is in it.
                if !e.private {
                    m.unread = e.seen.is_none();
                    m.search = e.seen.as_deref().map(fold).unwrap_or_default();
                }
            }
            Body::Files { paths, bytes } => {
                let names: Vec<&str> = paths.iter().map(|p| file_name(p)).collect();
                m.preview = one_line(&names.join(", "));
                m.search = fold(head_of(&names.join("\n")));
                m.file_count = u32::try_from(paths.len()).unwrap_or(u32::MAX);
                m.file_bytes = bytes;
            }
            Body::Away { names, bytes, width, height, thumb, home } => {
                m.away = true;
                m.home = home;
                (m.width, m.height) = (width, height);
                m.thumb = thumb;
                let joined: Vec<&str> = names.iter().map(|n| n.0.as_str()).collect();
                m.preview = one_line(&joined.join(", "));
                m.search = fold(head_of(&joined.join("\n")));
                m.file_count = u32::try_from(names.len()).unwrap_or(u32::MAX);
                m.file_bytes = bytes;
            }
        }
        m
    }

    /// Bytes this item takes on disk.
    fn size(&self) -> u64 {
        let blobs: u64 = self.blob.iter().chain(&self.thumb).map(|b| b.len).sum();
        self.len as u64 + blobs
    }

    /// What a deletion of it remembers, so that the same is known when it comes again. Nothing
    /// for what was only ever here: the same text from another device has nothing to do with
    /// it. Nor for files: each copy of them is another one.
    fn hash_to_remember(&self) -> String {
        if self.sync.local || self.file_count > 0 {
            String::new()
        } else {
            self.hash.clone()
        }
    }

    fn blob_names(&self) -> impl Iterator<Item = &String> {
        self.blob.iter().chain(&self.thumb).map(|b| &b.name)
    }
}

/// What is remembered of a deleted item.
#[derive(Clone, Debug)]
struct Tomb {
    /// When it was deleted, for forgetting it later.
    ms: u64,
    history_ms: u64,
    saved_ms: u64,
    sync: SyncMeta,
    hash: String,
    stamps: Stamps,
    from: Option<Place>,
    from_phone: bool,
}

impl Tomb {
    fn record(&self, id: &str) -> Record {
        let Tomb { ms, history_ms, saved_ms, sync, ref hash, stamps, ref from, from_phone } = *self;
        let (hash, from) = (hash.clone(), from.clone());
        Record::Dead { id: id.to_owned(), ms, history_ms, saved_ms, sync, hash, stamps, from, from_phone }
    }
}

#[derive(Default)]
struct Index {
    items: HashMap<String, Meta>,
    /// Content hash to id, to know a repeat.
    hashes: HashMap<String, String>,
    /// Deleted ids.
    tombs: HashMap<String, Tomb>,
    /// Content hash to the id that was deleted with it.
    tomb_hashes: HashMap<String, String>,
    seq: u64,
    /// The highest revision seen.
    rev: u64,
    /// Bytes of the log taken by records that newer ones replaced.
    stale: usize,
    /// The log still holds content of a deleted item.
    purge: bool,
    /// Blob files that a record pointed to and a newer one does not.
    dropped: Vec<String>,
}

impl Index {
    fn apply(&mut self, at: usize, len: usize, record: Record) {
        match record {
            Record::Put(entry) => {
                let id = entry.id.clone();
                if let Some(tomb) = self.tombs.remove(&id) {
                    self.tomb_hashes.remove(&tomb.hash);
                }
                let new = Meta::new(*entry, at, len);
                self.rev = self.rev.max(sync::rev_of(&new));
                self.seq = self.seq.max(new.seq).max(new.saved.map_or(0, |s| s.1));
                if let Some(old) = self.items.get(&id) {
                    self.stale += old.len;
                    let kept: Vec<&String> = new.blob_names().collect();
                    self.dropped.extend(old.blob_names().filter(|n| !kept.contains(n)).cloned());
                    if old.hash != new.hash && self.hashes.get(&old.hash) == Some(&id) {
                        self.hashes.remove(&old.hash);
                    }
                }
                self.hashes.insert(new.hash.clone(), id.clone());
                self.items.insert(id, new);
            }
            Record::Dead { id, ms, history_ms, saved_ms, sync, mut hash, stamps, from, from_phone } => {
                self.rev = self.rev.max(sync.rev);
                if let Some(old) = self.items.remove(&id) {
                    self.stale += old.len;
                    self.purge = true;
                    self.dropped.extend(old.blob_names().cloned());
                    if self.hashes.get(&old.hash) == Some(&id) {
                        self.hashes.remove(&old.hash);
                    }
                }
                // A later record of the same deletion need not repeat the hash.
                if hash.is_empty() {
                    hash = self.tombs.get(&id).map(|t| t.hash.clone()).unwrap_or_default();
                }
                // Deleted more than once: the last one counts, in whatever order they are read.
                let newer = |t: &String| self.tombs.get(t).is_some_and(|t| t.sync.rev > sync.rev);
                if !hash.is_empty() && !self.tomb_hashes.get(&hash).is_some_and(newer) {
                    self.tomb_hashes.insert(hash.clone(), id.clone());
                }
                self.tombs.insert(id, Tomb { ms, history_ms, saved_ms, sync, hash, stamps, from, from_phone });
            }
        }
    }

    fn next_seq(&self) -> u64 {
        self.seq + 1
    }
}

/// The clipboard history in one folder. Only one `Store` may use a folder at a time.
pub struct Store {
    dir: PathBuf,
    cipher: Cipher,
    index: Index,
    /// Length of the good part of the log.
    end: usize,
    /// Flush to disk as it goes. Only tests that need speed switch it off.
    durable: bool,
    /// Inside [`Store::batch`]: the log is flushed at the end.
    deferred: bool,
    /// Inside [`Store::with_log`]: the log stays open, in `log` unless it is being replaced.
    /// On Windows a virus scanner reads a file that has changed when it is opened for reading,
    /// which costs more than hundreds of records.
    log_stays: bool,
    log: Option<File>,
    device: Device,
    /// Off: new copies stay on this device for good.
    sharing: bool,
    /// Changes when the history starts afresh under a new key.
    epoch: String,
    /// What the other devices show for this one. The phone does not know its own.
    name: String,
    kind: PlaceKind,
    /// The history as it was before the new rules of sync is kept, or there was none.
    new_rules: bool,
    /// That copy, until it is deleted.
    copied: Option<Kept>,
    /// What was there when that copy was put back, while it is kept.
    after: Vec<Kept>,
}

/// Never prints what is stored.
impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Store({} items)", self.len())
    }
}

impl Store {
    pub fn open(dir: &Path, protector: &dyn Protector) -> Result<(Store, OpenReport), OpenError> {
        let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        before::finish(dir, || Self::move_aside(dir, before::AFTER, now_ms))?;
        fs::create_dir_all(dir)?;
        let (cipher, epoch) = load_key(dir, protector)?;
        let log = dir.join(LOG_FILE);
        let mut damaged = 0;
        // Set when there is no log at all to copy aside.
        let mut lost = false;
        let data = match fs::read(&log) {
            Ok(data) => data,
            Err(e) if e.kind() == ErrorKind::NotFound => match unfinished_log(dir, &cipher)? {
                Some(data) => data,
                None => {
                    // Blobs without a log: the log was lost. Keep them, and say so.
                    if has_files(&dir.join(BLOB_DIR))? {
                        disk::write_new(&dir.join(damaged_name(0)), &[], true)?;
                        damaged += 1;
                        lost = true;
                    }
                    let data = record::header(&cipher)?;
                    disk::replace(&log, &dir.join(LOG_TMP), &data, true)?;
                    before::not_needed(dir);
                    data
                }
            },
            Err(e) => return Err(e.into()),
        };

        let version = record::header_version(&cipher, &data);
        if version.is_some_and(|v| v != record::VERSION) {
            return Err(OpenError::Io(ErrorKind::Unsupported));
        }
        let mut index = Index::default();
        let scan = record::scan(&cipher, &data, |at, len, r| index.apply(at, len, r));
        if version.is_none() {
            // Not one thing opens with this key: the wrong key, or a ruined file. Leave it.
            if scan.read == 0 && data.len() >= record::HEADER_LEN {
                return Err(OpenError::Locked);
            }
            damaged += 1;
        }
        damaged += scan.damaged;
        before::complete(dir, index.items.values().flat_map(Meta::blob_names));
        // Before the first thing is written.
        let new_rules = before::keep(dir, now_ms);

        let mut store = Store {
            dir: dir.to_path_buf(),
            cipher,
            index,
            end: scan.end,
            durable: true,
            deferred: false,
            log_stays: false,
            log: None,
            device: Device::default(),
            sharing: true,
            epoch,
            name: String::new(),
            kind: PlaceKind::default(),
            new_rules,
            copied: before::made(dir),
            after: before::after(dir),
        };
        if damaged > 0 {
            log::warn!("clipboard history: {damaged} records could not be read; a copy of the log is kept");
            if !lost {
                keep_copy(dir, &data)?;
                store.compact(&data, None)?;
            }
        } else {
            if scan.end < data.len() {
                // A half-written last record. Cut it off so that new ones follow cleanly.
                let f = OpenOptions::new().write(true).open(&log)?;
                f.set_len(scan.end as u64)?;
                f.sync_all()?;
            }
            // Left over from an interrupted rewrite.
            let _ = disk::remove_if_there(&dir.join(LOG_TMP));
        }
        store.tidy(None);
        if damaged == 0 {
            store.sweep();
        }
        Ok((store, OpenReport { damaged }))
    }

    /// For tests with thousands of writes: leave it to the system when they reach the disk.
    #[doc(hidden)]
    pub fn hurry(&mut self) {
        self.durable = false;
    }

    /// Whether sync may go by stamps. Not as long as there is no copy of what was before.
    pub fn new_rules(&self) -> bool {
        self.new_rules
    }

    /// When the copy from before the new rules of sync was made, while it is kept. Later, if
    /// the clock was wrong then: its two weeks count from here.
    pub fn copied(&self) -> Option<u64> {
        self.copied.as_ref().map(|copy| copy.since)
    }

    /// Delete that copy before its time: it still holds what was deleted since. There is no
    /// way back to it then.
    pub fn delete_copy(&mut self) -> io::Result<()> {
        before::delete(&self.dir)?;
        // Told of until nothing of it is left.
        self.copied = None;
        Ok(())
    }

    /// Put that copy in the place of the history the next time it is opened. What is there
    /// now is moved aside, and deleted by [`clean`](Self::clean) as long after that as the copy
    /// would have been.
    pub fn go_back(dir: &Path) -> io::Result<()> {
        before::go_back(dir)
    }

    /// The copy is still to take the place of the history in this folder.
    pub fn goes_back(dir: &Path) -> bool {
        before::goes_back(dir)
    }

    /// When the copy was last put back, while what was there until then is kept.
    pub fn after(&self) -> Option<u64> {
        self.after.last().map(|old| old.since)
    }

    /// Delete what was there when the copy was put back, before its time. Refused while it
    /// still has pictures that this history misses.
    pub fn delete_after(&mut self) -> io::Result<()> {
        if !self.after.is_empty() && before::misses_pictures(&self.dir) {
            return Err(ErrorKind::ResourceBusy.into());
        }
        self.drop_after(|_| true)
    }

    /// One that could not be deleted to its end is tried again at the next `clean`.
    fn drop_after(&mut self, which: impl Fn(&mut Kept) -> bool) -> io::Result<()> {
        let mut done = Ok(());
        self.after.retain_mut(|old| {
            if !which(old) {
                return true;
            }
            match fs::remove_dir_all(&old.dir) {
                Err(e) if e.kind() != ErrorKind::NotFound => {
                    done = Err(e);
                    true
                }
                _ => false,
            }
        });
        done
    }

    /// Move the whole folder aside (never delete), so that a new history can start.
    pub fn set_aside(dir: &Path, now_ms: u64) -> io::Result<()> {
        Self::move_aside(dir, ".aside-", now_ms)
    }

    fn move_aside(dir: &Path, ending: &str, now_ms: u64) -> io::Result<()> {
        match fs::symlink_metadata(dir) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            other => other?,
        };
        let name = dir.file_name().ok_or_else(|| io::Error::from(ErrorKind::InvalidInput))?;
        for n in 0..1000u32 {
            let mut aside = name.to_os_string();
            aside.push(format!("{ending}{now_ms}"));
            if n > 0 {
                aside.push(format!("-{n}"));
            }
            let target = dir.with_file_name(aside);
            if fs::symlink_metadata(&target).is_err() {
                return disk::rename(dir, &target);
            }
        }
        Err(ErrorKind::AlreadyExists.into())
    }

    /// Store a copy. The same content again moves to the top and keeps its id.
    pub fn add(&mut self, capture: Capture, now_ms: u64) -> io::Result<Added> {
        let Capture { content, private } = capture;
        let hash = content_hash(&content);
        let existing = self.index.hashes.get(&hash).cloned();
        let old = existing.as_ref().and_then(|id| self.index.items.get(id));
        let repeated = old.is_some();
        let existing_picture = existing.clone().filter(|_| old.is_some_and(|m| m.kind == Kind::Photo && !m.unread));
        let saved = old.and_then(|m| m.saved);
        // Deleted, and copied again before the others heard of it: that it is not in Saved
        // any more is still to be told.
        let gone = self.gone(&hash).filter(|_| !repeated);
        let saved_ms = old.map_or(gone.map_or(0, |t| t.saved_ms), |m| m.saved_ms);
        let gone_dirty = gone.map_or(0, |t| t.sync.dirty & DIRTY_SAVED);
        let title = old.and_then(|m| m.title.clone());
        let private = private || old.is_some_and(|m| m.private);
        let created_ms = old.map_or(now_ms, |m| m.created_ms);
        // Later than what is there, even if the clock went back.
        let copied_ms = old.map_or(now_ms, |m| now_ms.max(m.history_ms + 1));
        // With sync off, a repeat of something already shared moves it up here only: the other
        // device is not told, now or later. What is still to be told keeps its time.
        let quiet = !self.sharing && old.is_some_and(|m| !m.sync.local);
        // None at all counts as long ago: later than that is every mark that is told.
        let history_ms = old.filter(|_| quiet).map_or(copied_ms, |m| m.history_ms.max(LONG_AGO_MS));
        let mut stamps = self.stamps_of(existing.as_deref(), &hash);
        if !quiet {
            self.stamp_act(&mut stamps, DIRTY_HISTORY, now_ms);
        } else if old.is_some_and(|m| !m.history) {
            // Not in History for the others either, or only cleaned here: then it stands again
            // as they know it.
            stamps.own ^= DIRTY_HISTORY;
        }
        let dirty = old.map_or(gone_dirty, |m| m.sync.dirty) | if quiet { 0 } else { DIRTY_HISTORY };
        let local = !self.sharing && old.is_none_or(|m| m.sync.local);
        // That the others have to hide it too is told all the same.
        let kept = old.filter(|m| quiet && m.private == private).map(|m| m.sync.rev);
        let rev = match kept {
            Some(rev) => rev,
            None => self.next_rev(now_ms),
        };
        let sync = SyncMeta { rev, dirty, local };
        let id = match existing {
            Some(id) => id,
            None => random_id()?,
        };
        let entry = Entry {
            id: id.clone(),
            kind: content.kind(),
            private,
            history: true,
            saved,
            title,
            created_ms,
            copied_ms,
            seq: self.index.next_seq(),
            hash,
            body: Body::Text { head: String::new(), blob: None },
            history_ms,
            saved_ms,
            sync,
            from_phone: self.device == Device::Phone,
            // Read already: the same picture need not be read again.
            seen: match &existing_picture {
                Some(id) => self.read_entry(id).ok().and_then(|e| e.seen),
                None => None,
            },
            stamps,
            from: Some(self.here()),
            lies: None,
        };
        // A repeat writes its content afresh: newer formatting wins and a lost blob heals.
        self.put_new(entry, &content)?;
        self.tidy(Some(now_ms));
        Ok(Added { id, repeated })
    }

    /// The newest picture whose text is still to be read.
    pub fn next_unread(&self) -> Option<String> {
        let unread = self.index.items.iter().filter(|(_, m)| m.unread && !m.away);
        unread
            .max_by(|a, b| (a.1.copied_ms, a.1.seq, a.0).cmp(&(b.1.copied_ms, b.1.seq, b.0)))
            .map(|(id, _)| id.clone())
    }

    /// Keep what was read from a picture, so that search finds it. Empty when there was
    /// nothing to read, or it could not be read. It stays on this device: the item does
    /// not count as changed.
    pub fn set_seen(&mut self, id: &str, text: &str, now_ms: u64) -> io::Result<()> {
        if !self.index.items.get(id).is_some_and(|m| m.unread) {
            return Ok(());
        }
        let mut entry = self.read_entry(id)?;
        entry.seen = Some(cut(text, SEEN_MAX).to_owned());
        self.commit(vec![Record::Put(Box::new(entry))])?;
        self.tidy(Some(now_ms));
        Ok(())
    }

    /// Newest first (Saved tab: newest pin first). `query` is a case-insensitive substring
    /// of text, title, file names or the text in a picture; empty matches all.
    pub fn list(&self, tab: Tab, query: &str, offset: usize, limit: usize) -> Page {
        let query = fold(query);
        let mut hits: Vec<((u64, u64), &String, &Meta)> = self
            .index
            .items
            .iter()
            .filter_map(|(id, m)| {
                let order = match tab {
                    Tab::History => m.history.then_some((m.copied_ms, m.seq))?,
                    Tab::Saved => m.saved?,
                };
                let hit = query.is_empty() || m.search.contains(&query) || m.title_fold.contains(&query);
                hit.then_some((order, id, m))
            })
            .collect();
        hits.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        let total = hits.len();
        let items = hits.into_iter().skip(offset).take(limit).map(|(_, id, m)| self.to_item(id, m)).collect();
        Page { items, total }
    }

    pub fn item(&self, id: &str) -> Option<Item> {
        self.index.items.get(id).map(|m| self.to_item(id, m))
    }

    /// Everything needed to put the item back on the clipboard.
    pub fn content(&self, id: &str) -> io::Result<Content> {
        let entry = self.read_entry(id)?;
        Ok(match entry.body {
            Body::Text { head, blob: None } => Content::Text { text: head, html: None, rtf: None },
            Body::Text { blob: Some(blob), .. } => decode_text(&self.read_blob(id, "text", &blob)?)?,
            Body::Image { width, height, png, thumb } => Content::Image {
                png: self.read_blob(id, "png", &png)?,
                width,
                height,
                // The picture still pastes without its thumbnail.
                thumb: thumb.and_then(|t| self.read_blob(id, "thumb", &t).ok()).unwrap_or_default(),
            },
            Body::Files { paths, bytes } => Content::Files { paths, bytes },
            // Not here yet: Transfer fetches it.
            Body::Away { .. } => return Err(ErrorKind::NotFound.into()),
        })
    }

    /// Keep a text for good (the Saved tab). Only text items; others return Ok(false).
    pub fn pin(&mut self, id: &str, now_ms: u64) -> io::Result<bool> {
        match self.index.items.get(id) {
            Some(m) if m.kind == Kind::Text && m.saved.is_some() => return Ok(true),
            Some(m) if m.kind == Kind::Text => {}
            _ => return Ok(false),
        }
        let mut entry = self.read_entry(id)?;
        entry.saved = Some((now_ms, self.index.next_seq()));
        self.touch(&mut entry, DIRTY_SAVED, now_ms);
        self.commit(vec![Record::Put(Box::new(entry))])?;
        self.tidy(Some(now_ms));
        Ok(true)
    }

    /// A text typed in by the person, straight into Saved. If the same text is already
    /// stored, that item is pinned instead (and given the title, if there is one).
    pub fn add_saved(&mut self, title: &str, text: &str, now_ms: u64) -> io::Result<String> {
        if text.is_empty() {
            return Err(ErrorKind::InvalidInput.into());
        }
        let title = Some(title.trim()).filter(|t| !t.is_empty()).map(str::to_owned);
        let content = Content::Text { text: text.to_owned(), html: None, rtf: None };
        let hash = content_hash(&content);
        let saved = Some((now_ms, self.index.next_seq()));
        let id = if let Some(id) = self.index.hashes.get(&hash).cloned() {
            let mut entry = self.read_entry(&id)?;
            entry.saved = saved;
            entry.title = title.or(entry.title);
            self.touch(&mut entry, DIRTY_SAVED, now_ms);
            self.commit(vec![Record::Put(Box::new(entry))])?;
            id
        } else {
            let id = random_id()?;
            let mut stamps = self.stamps_of(None, &hash);
            // As in `add`. Where it was copied does not change by saving it again.
            let gone = self.gone(&hash).filter(|t| t.history_ms > 0 || t.stamps.history_stamp.is_some());
            let (history_ms, gone_dirty) = gone.map_or((0, 0), |t| (t.history_ms, t.sync.dirty & DIRTY_HISTORY));
            let maker = gone.map(|t| (t.from_phone, t.from.clone()));
            let (from_phone, from) = maker.unwrap_or((self.device == Device::Phone, Some(self.here())));
            self.stamp_act(&mut stamps, DIRTY_SAVED, now_ms);
            let entry = Entry {
                id: id.clone(),
                kind: Kind::Text,
                private: false,
                history: false,
                saved,
                title,
                created_ms: now_ms,
                copied_ms: now_ms,
                seq: self.index.next_seq(),
                hash,
                body: Body::Text { head: String::new(), blob: None },
                history_ms,
                saved_ms: now_ms,
                sync: SyncMeta { rev: self.next_rev(now_ms), dirty: DIRTY_SAVED | gone_dirty, local: !self.sharing },
                from_phone,
                seen: None,
                stamps,
                from,
                lies: None,
            };
            self.put_new(entry, &content)?;
            id
        };
        self.tidy(Some(now_ms));
        Ok(id)
    }

    /// The deletion of this content, if it is known.
    fn gone(&self, hash: &str) -> Option<&Tomb> {
        self.index.tomb_hashes.get(hash).and_then(|id| self.index.tombs.get(id))
    }

    /// History tab: take it out of history (a saved one stays in Saved).
    /// Saved tab: stop keeping it (it stays in history if it is there). Gone from both = deleted.
    /// An unknown id is not an error.
    pub fn remove(&mut self, id: &str, tab: Tab, now_ms: u64) -> io::Result<()> {
        let Some(m) = self.index.items.get(id) else { return Ok(()) };
        let (here, elsewhere) = match tab {
            Tab::History => (m.history, m.saved.is_some()),
            Tab::Saved => (m.saved.is_some(), m.history),
        };
        if !here {
            return Ok(());
        }
        let bit = match tab {
            Tab::History => DIRTY_HISTORY,
            Tab::Saved => DIRTY_SAVED,
        };
        let record = if elsewhere {
            let mut entry = self.read_entry(id)?;
            match tab {
                Tab::History => entry.history = false,
                Tab::Saved => {
                    entry.saved = None;
                    entry.title = None;
                }
            }
            self.touch(&mut entry, bit, now_ms);
            Record::Put(Box::new(entry))
        } else {
            let (mut history_ms, mut saved_ms) = (m.history_ms, m.saved_ms);
            let at = match tab {
                Tab::History => &mut history_ms,
                Tab::Saved => &mut saved_ms,
            };
            *at = now_ms.max(*at + 1);
            let (dirty, local) = (m.sync.dirty | bit, m.sync.local);
            let hash = m.hash_to_remember();
            let mut stamps = self.stamps_of(Some(id), &m.hash);
            self.stamp_act(&mut stamps, bit, now_ms);
            let (from, from_phone) = (m.from.clone(), m.from_phone);
            let sync = SyncMeta { rev: self.next_rev(now_ms), dirty, local };
            Record::Dead { id: id.to_owned(), ms: now_ms, history_ms, saved_ms, sync, hash, stamps, from, from_phone }
        };
        self.commit(vec![record])?;
        self.tidy(Some(now_ms));
        Ok(())
    }

    /// Age rules per kind, then the size limit (oldest first until it fits). Saved never go.
    /// Returns how many items left History.
    pub fn clean(&mut self, limits: &Limits, now_ms: u64) -> io::Result<usize> {
        // A clock set to a wrong year must not empty the history.
        let clock_ok = now_ms < LATEST_MS;
        let mut records = Vec::new();
        let mut removed = 0;
        let mut total = 0;
        let mut kept_for_good = 0;
        let mut candidates = Vec::new();
        for (id, m) in &self.index.items {
            let days = u64::from(limits.days(m.kind));
            let aged = clock_ok && m.history && days > 0 && now_ms.saturating_sub(m.copied_ms) > days * DAY_MS;
            if aged && m.saved.is_none() {
                records.push(cleaned(id, m, now_ms));
                removed += 1;
                continue;
            }
            total += m.size();
            if m.saved.is_some() {
                kept_for_good += m.size();
                if aged {
                    // It only leaves History. An unreadable record stays as it is.
                    match self.read_entry(id) {
                        Ok(mut entry) => {
                            entry.history = false;
                            entry.stamps.own |= DIRTY_HISTORY;
                            records.push(Record::Put(Box::new(entry)));
                            removed += 1;
                        }
                        Err(e) => log::warn!("clipboard history: a saved item could not be read: {}", e.kind()),
                    }
                }
            } else {
                candidates.push((m.size(), (m.copied_ms, m.seq), id, m));
            }
        }
        if limits.max_bytes > 0 && total > limits.max_bytes {
            // One that could never fit goes first, rather than emptying the history for it.
            candidates
                .sort_unstable_by_key(|&(size, age, ..)| (size.saturating_add(kept_for_good) <= limits.max_bytes, age));
            for (size, _, id, m) in candidates {
                if total <= limits.max_bytes {
                    break;
                }
                total -= size;
                records.push(cleaned(id, m, now_ms));
                removed += 1;
            }
        }
        if !records.is_empty() {
            self.commit(records)?;
        }
        self.drop_blobs();
        let over = self.copied.as_mut().is_some_and(|copy| copy.is_over(now_ms));
        let copy = if over { self.delete_copy() } else { before::sweep(&self.dir) };
        let needed = before::misses_pictures(&self.dir);
        for gone in [copy, self.drop_after(|old| !needed && old.is_over(now_ms))] {
            if let Err(e) = gone {
                log::warn!("clipboard history: an old copy was not deleted: {}", e.kind());
            }
        }
        let expired = clock_ok && self.index.tombs.values().any(|t| now_ms.saturating_sub(t.ms) > TOMBSTONE_MS);
        if self.index.purge || self.index.stale > 0 || expired {
            // The removals are already safe, so a failure here is not one of `clean`.
            if let Err(e) = self.rewrite(Some(now_ms)) {
                log::warn!("clipboard history: the log could not be rewritten: {}", e.kind());
            }
        }
        Ok(removed)
    }

    /// Live items.
    pub fn len(&self) -> usize {
        self.index.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index.items.is_empty()
    }

    /// What the size limit counts.
    pub fn stored_bytes(&self) -> u64 {
        self.index.items.values().map(Meta::size).sum()
    }

    fn to_item(&self, id: &str, m: &Meta) -> Item {
        Item {
            id: id.to_owned(),
            kind: m.kind,
            private: m.private,
            saved: m.saved.is_some(),
            title: m.title.clone(),
            created_ms: m.created_ms,
            copied_ms: m.copied_ms,
            size: m.size(),
            preview: m.preview.clone(),
            width: m.width,
            height: m.height,
            file_count: m.file_count,
            file_bytes: m.file_bytes,
            from_phone: m.from_phone,
            from: m.from.as_ref().filter(|p| p.id != self.device_id() && !p.name.is_empty()).cloned(),
            away: m.away,
            home: m.home.clone(),
            thumb: m.thumb.as_ref().and_then(|t| self.read_blob(id, "thumb", t).ok()).map(Arc::new),
        }
    }

    /// Write the content's blobs, then the record that points to them.
    fn put_new(&mut self, mut entry: Entry, content: &Content) -> io::Result<()> {
        let mut written = Vec::new();
        let done = self.write_body(&entry.id, content, &mut written).and_then(|body| {
            entry.body = body;
            self.commit(vec![Record::Put(Box::new(entry))])
        });
        if done.is_err() {
            for name in written {
                let _ = disk::remove_if_there(&self.dir.join(BLOB_DIR).join(name));
            }
        }
        done
    }

    fn write_body(&self, id: &str, content: &Content, written: &mut Vec<String>) -> io::Result<Body> {
        let mut blob = |role: &str, plain: &[u8]| -> io::Result<BlobRef> {
            let dir = self.dir.join(BLOB_DIR);
            fs::create_dir_all(&dir)?;
            let name = random_id()?;
            let sealed = self.cipher.seal(&blob_aad(id, role, &name), plain)?;
            disk::write_new(&dir.join(&name), &sealed, self.durable)?;
            written.push(name.clone());
            if self.durable {
                disk::sync_dir(&dir);
            }
            Ok(BlobRef { name, len: sealed.len() as u64 })
        };
        Ok(match content {
            Content::Text { text, html: None, rtf: None } if text.len() <= HEAD_MAX => {
                Body::Text { head: text.clone(), blob: None }
            }
            Content::Text { text, html, rtf } => Body::Text {
                head: head_of(text).to_owned(),
                blob: Some(blob("text", &encode_text(text, html.as_deref(), rtf.as_deref()))?),
            },
            Content::Image { png, width, height, thumb } => Body::Image {
                width: *width,
                height: *height,
                png: blob("png", png)?,
                thumb: if thumb.is_empty() { None } else { Some(blob("thumb", thumb)?) },
            },
            Content::Files { paths, bytes } => Body::Files { paths: paths.clone(), bytes: *bytes },
        })
    }

    fn read_blob(&self, id: &str, role: &str, blob: &BlobRef) -> io::Result<Vec<u8>> {
        if !is_blob_name(&blob.name) {
            return Err(ErrorKind::InvalidData.into());
        }
        let sealed = fs::read(self.dir.join(BLOB_DIR).join(&blob.name))?;
        self.cipher.open(&blob_aad(id, role, &blob.name), sealed)
    }

    fn read_entry(&self, id: &str) -> io::Result<Entry> {
        let m = self.index.items.get(id).ok_or_else(|| io::Error::from(ErrorKind::NotFound))?;
        let mut bytes = vec![0; m.len];
        let read = |mut f: &File, bytes: &mut [u8]| {
            f.seek(SeekFrom::Start(m.at as u64))?;
            f.read_exact(bytes)
        };
        match &self.log {
            Some(f) => read(f, &mut bytes)?,
            None => read(&File::open(self.dir.join(LOG_FILE))?, &mut bytes)?,
        }
        match record::read_frame(&self.cipher, &bytes) {
            Some((_, Record::Put(entry))) if entry.id == id => Ok(*entry),
            _ => Err(ErrorKind::InvalidData.into()),
        }
    }

    /// Append records in one write, then bring the index up to date. On failure neither
    /// the log nor the index changes.
    fn commit(&mut self, records: Vec<Record>) -> io::Result<()> {
        let mut bytes = Vec::new();
        let mut placed = Vec::with_capacity(records.len());
        for r in records {
            let frame = record::frame(&self.cipher, &r)?;
            placed.push((self.end + bytes.len(), frame.len(), r));
            bytes.extend(frame);
        }
        let f = match self.log.take() {
            Some(f) => f,
            None => open_log(&self.dir, self.log_stays)?,
        };
        let done = self.append(&f, &bytes);
        self.log = self.log_stays.then_some(f);
        done?;
        self.end += bytes.len();
        for (at, len, r) in placed {
            self.index.apply(at, len, r);
        }
        Ok(())
    }

    fn append(&self, mut f: &File, bytes: &[u8]) -> io::Result<()> {
        let end = self.end as u64;
        let on_disk = f.metadata()?.len();
        if on_disk < end {
            return Err(ErrorKind::InvalidData.into());
        }
        if on_disk > end {
            // What an earlier failed write left behind.
            f.set_len(end)?;
        }
        f.seek(SeekFrom::Start(end))?;
        let done =
            f.write_all(bytes).and_then(|()| if self.durable && !self.deferred { f.sync_data() } else { Ok(()) });
        if done.is_err() {
            let _ = f.set_len(end);
        }
        done
    }

    /// For work that reads or writes many records: the log is opened once for all of it. What
    /// is written, and when it is flushed, stays the same.
    pub fn with_log<T>(&mut self, work: impl FnOnce(&mut Store) -> T) -> T {
        let before = self.log_stays;
        self.log_stays = true;
        self.reopen_log();
        let out = work(self);
        self.log_stays = before;
        if !before {
            self.log = None;
        }
        out
    }

    /// Without it each record opens the log for itself, and says what is wrong.
    fn reopen_log(&mut self) {
        if self.log_stays && self.log.is_none() {
            self.log = open_log(&self.dir, true).ok();
        }
    }

    /// After a change: remove content that is gone, and keep the log from growing for ever.
    /// A failure here is tried again later; the change itself is already safe.
    fn tidy(&mut self, now_ms: Option<u64>) {
        self.drop_blobs();
        let stale = self.index.stale;
        if self.index.purge || (stale > STALE_MIN && stale > self.end.saturating_sub(stale)) {
            if let Err(e) = self.rewrite(now_ms) {
                log::warn!("clipboard history: the log could not be rewritten: {}", e.kind());
            }
        }
    }

    fn rewrite(&mut self, now_ms: Option<u64>) -> io::Result<()> {
        let data = fs::read(self.dir.join(LOG_FILE))?;
        self.compact(&data, now_ms)
    }

    /// Write a new log with only the newest record of each item and the tombstones (those
    /// too old are left out when the time is known), and put it in place of the old one.
    /// `data` is the old log, which the index points into.
    fn compact(&mut self, data: &[u8], now_ms: Option<u64>) -> io::Result<()> {
        let mut out = record::header(&self.cipher)?;
        let mut live: Vec<(&String, &mut Meta)> = self.index.items.iter_mut().collect();
        live.sort_unstable_by_key(|(_, m)| m.at);
        let mut places = Vec::with_capacity(live.len());
        for (_, m) in &live {
            let record = data
                .get(m.at..m.at + m.len)
                .filter(|r| record::is_whole_frame(r))
                .ok_or_else(|| io::Error::from(ErrorKind::InvalidData))?;
            places.push(out.len());
            out.extend_from_slice(record);
        }
        let expired = |ms: u64| now_ms.is_some_and(|now| now < LATEST_MS && now.saturating_sub(ms) > TOMBSTONE_MS);
        for (id, tomb) in self.index.tombs.iter().filter(|(_, t)| !expired(t.ms)) {
            out.extend(record::frame(&self.cipher, &tomb.record(id))?);
        }
        // Windows does not replace a file that is open.
        self.log = None;
        let replaced = disk::replace(&self.dir.join(LOG_FILE), &self.dir.join(LOG_TMP), &out, self.durable);
        if self.log_stays {
            self.log = open_log(&self.dir, true).ok();
        }
        replaced?;
        for ((_, m), at) in live.into_iter().zip(places) {
            m.at = at;
        }
        self.index.tombs.retain(|_, t| !expired(t.ms));
        let tombs = &self.index.tombs;
        self.index.tomb_hashes.retain(|_, id| tombs.contains_key(id));
        self.index.stale = 0;
        self.index.purge = false;
        self.end = out.len();
        Ok(())
    }

    /// Delete blob files that records have let go of. One that will not go is tried again.
    fn drop_blobs(&mut self) {
        if self.index.dropped.is_empty() {
            return;
        }
        let live: HashSet<&String> = self.index.items.values().flat_map(Meta::blob_names).collect();
        let dir = self.dir.join(BLOB_DIR);
        let mut dropped = std::mem::take(&mut self.index.dropped);
        dropped.retain(|name| {
            !live.contains(name) && is_blob_name(name) && disk::remove_if_there(&dir.join(name)).is_err()
        });
        self.index.dropped = dropped;
    }

    /// Delete blobs that no record ever pointed to, as an interrupted save leaves them.
    /// Only when nothing suggests that records have been lost.
    fn sweep(&self) {
        if self.index.items.is_empty() && self.index.tombs.is_empty() {
            return;
        }
        if damaged_copies(&self.dir).map_or(true, |copies| !copies.is_empty()) {
            return;
        }
        let live: HashSet<&String> = self.index.items.values().flat_map(Meta::blob_names).collect();
        let Ok(files) = fs::read_dir(self.dir.join(BLOB_DIR)) else { return };
        let unknown: Vec<PathBuf> = files
            .filter_map(Result::ok)
            .filter(|f| f.file_name().into_string().is_ok_and(|n| is_blob_name(&n) && !live.contains(&n)))
            .map(|f| f.path())
            .collect();
        if unknown.len() <= SWEEP_MAX {
            for path in unknown {
                let _ = disk::remove_if_there(&path);
            }
        }
    }
}

/// Never `create`: a log without its header would be of no use.
fn open_log(dir: &Path, read: bool) -> io::Result<File> {
    OpenOptions::new().read(read).write(true).open(dir.join(LOG_FILE))
}

/// The deletion left by cleaning: it stays on this device, and keeps the times of
/// the last real change, so that only a later one brings the item back.
fn cleaned(id: &str, m: &Meta, now_ms: u64) -> Record {
    let sync = SyncMeta { rev: m.sync.rev, dirty: 0, local: true };
    let (history_ms, saved_ms) = (m.history_ms, m.saved_ms);
    let hash = m.hash_to_remember();
    let mut stamps = if m.sync.local { Stamps::default() } else { m.stamps };
    if !m.sync.local {
        stamps.own |= DIRTY_HISTORY;
    }
    let (from, from_phone) = (m.from.clone(), m.from_phone);
    Record::Dead { id: id.to_owned(), ms: now_ms, history_ms, saved_ms, sync, hash, stamps, from, from_phone }
}

/// Unseal the data key, or make one if there is no history at all.
fn load_key(dir: &Path, protector: &dyn Protector) -> Result<(Cipher, String), OpenError> {
    let path = dir.join(KEY_FILE);
    match fs::read(&path) {
        Ok(sealed) => {
            let plain = Zeroizing::new(protector.unprotect(&sealed).map_err(|_| OpenError::Locked)?);
            let key: &[u8; KEY_LEN] = plain.as_slice().try_into().map_err(|_| OpenError::Locked)?;
            Ok((Cipher::new(key), epoch_of(key, &before::generation(dir))))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {
            if has_history(dir)? {
                return Err(OpenError::Locked);
            }
            let key = Zeroizing::new(random::<KEY_LEN>()?);
            let failed = |_| OpenError::Io(ErrorKind::Other);
            let sealed = protector.protect(&*key).map_err(failed)?;
            // Make sure it comes back before anything depends on it.
            if Zeroizing::new(protector.unprotect(&sealed).map_err(failed)?).as_slice() != key.as_slice() {
                return Err(OpenError::Io(ErrorKind::Other));
            }
            disk::replace(&path, &dir.join(KEY_TMP), &sealed, true)?;
            Ok((Cipher::new(&key), epoch_of(&key, &[])))
        }
        Err(e) => Err(e.into()),
    }
}

/// `generation` is empty but for a history that was put back from a copy.
fn epoch_of(key: &[u8; KEY_LEN], generation: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(b"tether-epoch");
    h.update(key);
    h.update(generation);
    hex(&h.finalize()[..16])
}

fn has_history(dir: &Path) -> io::Result<bool> {
    for entry in fs::read_dir(dir)? {
        if entry?.file_name().to_string_lossy().starts_with("log.") {
            return Ok(true);
        }
    }
    has_files(&dir.join(BLOB_DIR))
}

fn has_files(dir: &Path) -> io::Result<bool> {
    match fs::read_dir(dir) {
        Ok(mut entries) => Ok(entries.next().is_some()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// A new log that was written but never got its name (`log.bin` is missing). One with
/// anything in it, or with an intact header, is taken into use and read like any log.
fn unfinished_log(dir: &Path, cipher: &Cipher) -> io::Result<Option<Vec<u8>>> {
    let tmp = dir.join(LOG_TMP);
    let data = match fs::read(&tmp) {
        Ok(data) => data,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if data.len() <= record::HEADER_LEN && record::header_version(cipher, &data).is_none() {
        return Ok(None);
    }
    disk::rename(&tmp, &dir.join(LOG_FILE))?;
    Ok(Some(data))
}

fn damaged_name(n: u32) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    format!("{DAMAGED}{now}-{n}")
}

fn damaged_copies(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with(DAMAGED) {
            found.push(entry.path());
        }
    }
    Ok(found)
}

/// Copy a damaged log aside, unless the very same bytes are already kept.
fn keep_copy(dir: &Path, data: &[u8]) -> io::Result<()> {
    for copy in damaged_copies(dir)? {
        if fs::metadata(&copy)?.len() == data.len() as u64 && fs::read(&copy)? == data {
            return Ok(());
        }
    }
    let mut n = 0;
    loop {
        match disk::write_new(&dir.join(damaged_name(n)), data, true) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists && n < 1000 => n += 1,
            done => break done?,
        }
    }
    disk::sync_dir(dir);
    Ok(())
}

fn is_blob_name(name: &str) -> bool {
    name.len() == 32 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Ties a blob to its item, its purpose and its file name.
fn blob_aad(id: &str, role: &str, name: &str) -> Vec<u8> {
    ["tether-clip blob", id, role, name].join("\0").into_bytes()
}

/// Same kind and bytes, same hash. For text only the plain text counts.
pub fn content_hash(content: &Content) -> String {
    let mut h = Sha256::new();
    match content {
        Content::Text { text, .. } => {
            h.update(b"t");
            h.update(text.as_bytes());
        }
        Content::Image { png, .. } => {
            h.update(b"i");
            h.update(png);
        }
        Content::Files { paths, .. } => {
            h.update(b"f");
            for p in paths {
                h.update((p.len() as u64).to_le_bytes());
                h.update(p.as_bytes());
            }
        }
    }
    hex(&h.finalize())
}

/// Plain text, HTML and RTF in one piece: each a presence byte, a length and the bytes.
fn encode_text(text: &str, html: Option<&[u8]>, rtf: Option<&[u8]>) -> Zeroizing<Vec<u8>> {
    let parts = [Some(text.as_bytes()), html, rtf];
    let size = parts.iter().map(|p| 9 + p.map_or(0, <[u8]>::len)).sum();
    let mut out = Zeroizing::new(Vec::with_capacity(size));
    for part in parts {
        out.push(u8::from(part.is_some()));
        let part = part.unwrap_or_default();
        out.extend_from_slice(&(part.len() as u64).to_le_bytes());
        out.extend_from_slice(part);
    }
    out
}

fn decode_text(mut data: &[u8]) -> io::Result<Content> {
    let bad = || io::Error::from(ErrorKind::InvalidData);
    let mut part = || -> io::Result<Option<Vec<u8>>> {
        let (head, rest) = data.split_first_chunk::<9>().ok_or_else(bad)?;
        let len = usize::try_from(u64::from_le_bytes(head[1..].try_into().map_err(|_| bad())?)).map_err(|_| bad())?;
        let (bytes, rest) = rest.split_at_checked(len).ok_or_else(bad)?;
        data = rest;
        Ok((head[0] == 1).then(|| bytes.to_vec()))
    };
    let text = String::from_utf8(part()?.ok_or_else(bad)?).map_err(|_| bad())?;
    Ok(Content::Text { text, html: part()?, rtf: part()? })
}

/// At most the first `HEAD_MAX` bytes, cut between characters.
fn head_of(text: &str) -> &str {
    cut(text, HEAD_MAX)
}

/// The start of a text, no longer than `max` bytes.
fn cut(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Lower case, for search.
fn fold(text: &str) -> String {
    if text.is_ascii() {
        text.to_ascii_lowercase()
    } else {
        text.chars().flat_map(char::to_lowercase).collect()
    }
}

/// The start of `text` on one line.
fn one_line(text: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    let mut gap = false;
    for c in text.chars() {
        if c.is_whitespace() || c.is_control() {
            gap = count > 0;
            continue;
        }
        if count + usize::from(gap) >= PREVIEW_CHARS {
            break;
        }
        if gap {
            out.push(' ');
            count += 1;
            gap = false;
        }
        out.push(c);
        count += 1;
    }
    out.shrink_to_fit();
    out
}

/// The last part of a Windows or Unix path.
fn file_name(path: &str) -> &str {
    let name = path.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or_default();
    if name.is_empty() {
        path
    } else {
        name
    }
}

mod merge;
mod sync;

#[cfg(test)]
mod tests;
