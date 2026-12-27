//! The PC's list of paired phones: a small JSON file. It holds certificate
//! fingerprints, which are not secrets, so only its integrity matters.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use serde::{Deserialize, Serialize};

use crate::identity::Fingerprint;

pub const MAX_PHONES: usize = 8;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PairedPhone {
    pub fingerprint: Fingerprint,
    pub name: String,
    /// Seconds since 1970.
    pub paired_at: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct File_ {
    #[serde(default)]
    phones: Vec<PairedPhone>,
}

/// The list is asked for with every message of every phone, so nobody holds its lock while
/// the disk works: a change is made in the list, and [`PhoneStore::save`] writes it after.
pub struct PhoneStore {
    phones: Vec<PairedPhone>,
    /// The list has changed since it was last written.
    unsaved: bool,
    /// The phone that counts as paired once it is written, unless it is removed before.
    adding: Option<Fingerprint>,
    disk: Arc<Disk>,
}

struct Disk {
    path: PathBuf,
    /// Held for a whole write, and taken before the list, never after it.
    writing: Mutex<()>,
    on_write: OnceLock<OnWrite>,
}

type OnWrite = Box<dyn Fn() -> io::Result<()> + Send + Sync>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl PhoneStore {
    /// A missing or damaged file means no phone is paired: it fails closed.
    pub fn load(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let phones = fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<File_>(&b).ok())
            .map(|f| f.phones)
            .unwrap_or_default();
        let disk = Disk { path, writing: Mutex::new(()), on_write: OnceLock::new() };
        Self { phones, unsaved: false, adding: None, disk: Arc::new(disk) }
    }

    /// For tests: called before each write, which fails if this does.
    #[doc(hidden)]
    pub fn on_write(&self, f: impl Fn() -> io::Result<()> + Send + Sync + 'static) {
        let _ = self.disk.on_write.set(Box::new(f));
    }

    pub fn phones(&self) -> &[PairedPhone] {
        &self.phones
    }

    pub fn is_paired(&self, fp: Fingerprint) -> bool {
        self.phones.iter().any(|p| p.fingerprint == fp)
    }

    /// Adds or renames. The oldest goes when the list is full. The phone is paired once
    /// this has written it; an error means that it is not, or not under the new name.
    pub fn add(store: &Mutex<Self>, phone: PairedPhone) -> io::Result<()> {
        let disk = lock(store).disk.clone();
        let _writing = lock(&disk.writing);
        let (phones, unsaved) = {
            let mut list = lock(store);
            list.adding = Some(phone.fingerprint);
            (list.with(&phone), std::mem::take(&mut list.unsaved))
        };
        let written = disk.write(phones);
        let mut list = lock(store);
        let wanted = list.adding.take().is_some();
        if let Err(e) = written {
            // An older change that this would have written with it.
            list.unsaved |= unsaved;
            return Err(e);
        }
        if !wanted {
            // The removal waits for its turn to write it out again.
            return Err(io::Error::other("removed meanwhile"));
        }
        // Not the list from before: another phone may have been removed.
        list.phones = list.with(&phone);
        Ok(())
    }

    fn with(&self, phone: &PairedPhone) -> Vec<PairedPhone> {
        let mut next = self.phones.clone();
        next.retain(|p| p.fingerprint != phone.fingerprint);
        next.push(phone.clone());
        if next.len() > MAX_PHONES {
            next.remove(0);
        }
        next
    }

    /// Returns whether it was there. It is forgotten even if the disk refuses.
    pub fn remove(store: &Mutex<Self>, fp: Fingerprint) -> io::Result<bool> {
        let was = lock(store).forget(fp);
        if was {
            Self::save(store)?;
        }
        Ok(was)
    }

    /// Takes it off the list at once, and returns whether it was there. The caller goes on
    /// to [`PhoneStore::save`].
    pub(crate) fn forget(&mut self, fp: Fingerprint) -> bool {
        let before = self.phones.len();
        self.phones.retain(|p| p.fingerprint != fp);
        let adding = self.adding.take_if(|a| *a == fp).is_some();
        let was = adding || self.phones.len() < before;
        self.unsaved |= was;
        was
    }

    /// Returns when the list as it is now is on the disk, after a write under way.
    pub fn save(store: &Mutex<Self>) -> io::Result<()> {
        let disk = lock(store).disk.clone();
        let _writing = lock(&disk.writing);
        // Looked at only now, so each write has every change before it.
        let phones = {
            let mut list = lock(store);
            if !std::mem::take(&mut list.unsaved) {
                return Ok(());
            }
            list.phones.clone()
        };
        // Still to do if it fails: the next change writes it too, and so does closing.
        disk.write(phones).inspect_err(|_| lock(store).unsaved = true)
    }
}

impl Disk {
    fn write(&self, phones: Vec<PairedPhone>) -> io::Result<()> {
        if let Some(f) = self.on_write.get() {
            f()?;
        }
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("tmp");
        let json = serde_json::to_vec_pretty(&File_ { phones }).map_err(io::Error::other)?;
        {
            let mut f = File::create(&tmp)?;
            f.write_all(&json)?;
            f.sync_all()?;
        }
        fs::rename(&tmp, &self.path)
    }
}

/// A name from the phone is shown on the PC, so keep it short and printable.
pub fn clean_name(raw: &str) -> String {
    clean_text(raw, 40, "Phone")
}

/// Text from the other side made fit to show: one line, nothing that reorders it,
/// at most `max` characters.
pub(crate) fn clean_text(raw: &str, max: usize, if_empty: &str) -> String {
    let name: String = raw
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(max)
        .collect();
    let name = name.trim();
    if name.is_empty() {
        if_empty.to_string()
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    fn phone(n: u8) -> PairedPhone {
        PairedPhone { fingerprint: Fingerprint([n; 32]), name: format!("p{n}"), paired_at: n.into() }
    }

    #[test]
    fn add_remove_and_reload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phones.json");
        let s = Mutex::new(PhoneStore::load(&path));
        PhoneStore::add(&s, phone(1)).unwrap();
        PhoneStore::add(&s, phone(2)).unwrap();
        assert!(PhoneStore::load(&path).is_paired(Fingerprint([1; 32])));
        assert!(PhoneStore::remove(&s, Fingerprint([1; 32])).unwrap());
        assert!(!PhoneStore::remove(&s, Fingerprint([1; 32])).unwrap());
        assert!(!PhoneStore::load(&path).is_paired(Fingerprint([1; 32])));
    }

    fn names(list: &PhoneStore) -> Vec<String> {
        list.phones().iter().map(|p| p.name.clone()).collect()
    }

    /// Lists on a disk where a write takes until the test sends its outcome.
    struct Slow {
        _dir: tempfile::TempDir,
        path: PathBuf,
        store: Mutex<PhoneStore>,
        begun: Mutex<mpsc::Receiver<()>>,
        end: mpsc::Sender<bool>,
    }

    impl Slow {
        fn with(phones: &[u8]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("phones.json");
            let store = Mutex::new(PhoneStore::load(&path));
            for n in phones {
                PhoneStore::add(&store, phone(*n)).unwrap();
            }
            let ((begin, begun), (end, ended)) = (mpsc::channel(), mpsc::channel());
            let ended = Mutex::new(ended);
            lock(&store).on_write(move || {
                begin.send(()).unwrap();
                match lock(&ended).recv_timeout(Duration::from_secs(10)) {
                    Ok(true) => Ok(()),
                    _ => Err(io::ErrorKind::StorageFull.into()),
                }
            });
            Self { _dir: dir, path, store, begun: Mutex::new(begun), end }
        }
        fn begun(&self) {
            lock(&self.begun).recv_timeout(Duration::from_secs(10)).unwrap();
        }
        fn end(&self, well: bool) {
            self.end.send(well).unwrap();
        }
        fn remove(&self, n: u8) -> io::Result<bool> {
            PhoneStore::remove(&self.store, Fingerprint([n; 32]))
        }
        fn gone(&self, n: u8) {
            while lock(&self.store).is_paired(Fingerprint([n; 32])) {
                std::thread::yield_now();
            }
        }
        fn listed(&self) -> Vec<String> {
            names(&lock(&self.store))
        }
        fn on_disk(&self) -> Vec<String> {
            names(&PhoneStore::load(&self.path))
        }
    }

    #[test]
    fn a_change_during_a_write_is_written_after_it() {
        let slow = Slow::with(&[1, 2, 3, 4]);
        std::thread::scope(|s| {
            let one = s.spawn(|| slow.remove(1));
            slow.begun();
            let two = s.spawn(|| slow.remove(2));
            let three = s.spawn(|| slow.remove(3));
            slow.gone(2);
            slow.gone(3);
            assert_eq!(slow.on_disk().len(), 4);
            slow.end(true);
            assert!(one.join().unwrap().unwrap());
            // One write is enough for both, and neither is done before it.
            slow.begun();
            assert_eq!(slow.on_disk(), ["p2", "p3", "p4"]);
            assert!(!two.is_finished() && !three.is_finished());
            slow.end(true);
            assert!(two.join().unwrap().unwrap() && three.join().unwrap().unwrap());
        });
        assert_eq!((slow.listed(), slow.on_disk()), (vec!["p4".into()], vec!["p4".into()]));
        assert!(lock(&slow.begun).try_recv().is_err());
    }

    #[test]
    fn a_phone_removed_while_another_is_added_does_not_come_back() {
        let slow = Slow::with(&[1, 2]);
        std::thread::scope(|s| {
            let adding = s.spawn(|| PhoneStore::add(&slow.store, phone(3)));
            slow.begun();
            let removing = s.spawn(|| slow.remove(1));
            slow.gone(1);
            assert_eq!(slow.listed(), ["p2"], "the new one counts when it is written");
            slow.end(true);
            adding.join().unwrap().unwrap();
            slow.begun();
            assert_eq!(slow.listed(), ["p2", "p3"]);
            slow.end(true);
            assert!(removing.join().unwrap().unwrap());
        });
        assert_eq!(slow.on_disk(), ["p2", "p3"]);
    }

    #[test]
    fn a_phone_removed_while_it_is_added_is_not_paired() {
        // Paired before, or not yet.
        for before in [vec![1, 2], vec![2]] {
            let slow = Slow::with(&before);
            std::thread::scope(|s| {
                let adding = s.spawn(|| PhoneStore::add(&slow.store, phone(1)));
                slow.begun();
                let removing = s.spawn(|| slow.remove(1));
                while lock(&slow.store).adding.is_some() {
                    std::thread::yield_now();
                }
                slow.end(true);
                assert!(adding.join().unwrap().is_err(), "it must not hear that it is paired");
                slow.begun();
                slow.end(true);
                assert!(removing.join().unwrap().unwrap());
            });
            assert_eq!((slow.listed(), slow.on_disk()), (vec!["p2".into()], vec!["p2".into()]));
        }
    }

    #[test]
    fn what_the_disk_refused_is_said_and_written_with_the_next() {
        let slow = Slow::with(&[1, 2, 3]);
        // Its outcomes are known before it is asked.
        slow.end(false);
        assert_eq!(slow.remove(1).unwrap_err().kind(), io::ErrorKind::StorageFull);
        assert_eq!((slow.listed().len(), slow.on_disk().len()), (2, 3), "it is out all the same");
        slow.end(false);
        assert!(PhoneStore::add(&slow.store, phone(4)).is_err());
        assert_eq!(slow.listed(), ["p2", "p3"], "a phone that is not on the disk is not paired");
        slow.end(false);
        assert!(PhoneStore::save(&slow.store).is_err());
        slow.end(true);
        PhoneStore::save(&slow.store).unwrap();
        assert_eq!(slow.on_disk(), ["p2", "p3"]);
        // Nothing is left to write.
        PhoneStore::save(&slow.store).unwrap();
        assert_eq!(lock(&slow.begun).try_iter().count(), 4);
    }

    /// Closing Tether does this.
    #[test]
    fn saving_waits_for_a_write_under_way() {
        let slow = Slow::with(&[1, 2]);
        std::thread::scope(|s| {
            s.spawn(|| slow.remove(1));
            slow.begun();
            let closing = s.spawn(|| PhoneStore::save(&slow.store));
            std::thread::sleep(Duration::from_millis(100));
            assert!(!closing.is_finished());
            slow.end(true);
            closing.join().unwrap().unwrap();
            assert_eq!(slow.on_disk(), ["p2"]);
        });
    }

    #[test]
    fn many_at_once_leave_the_same_on_the_disk_as_in_the_list() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phones.json");
        let store = Mutex::new(PhoneStore::load(&path));
        std::thread::scope(|s| {
            for n in 1..=6 {
                let store = &store;
                s.spawn(move || {
                    for _ in 0..8 {
                        PhoneStore::add(store, phone(n)).unwrap();
                        assert!(lock(store).is_paired(Fingerprint([n; 32])));
                        if n % 2 == 0 {
                            assert!(PhoneStore::remove(store, Fingerprint([n; 32])).unwrap());
                            assert!(!lock(store).is_paired(Fingerprint([n; 32])));
                        }
                    }
                });
            }
        });
        let list = lock(&store);
        assert_eq!(PhoneStore::load(&path).phones(), list.phones());
        assert_eq!(list.phones().len(), 3);
    }

    #[test]
    fn a_damaged_file_means_nobody_is_paired() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phones.json");
        fs::write(&path, "nonsense").unwrap();
        assert!(PhoneStore::load(&path).phones().is_empty());
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  My\u{202e}\n S23 "), "My S23");
        assert_eq!(clean_name(""), "Phone");
        assert_eq!(clean_name(&"x".repeat(100)).len(), 40);
    }
}
