//! The PC's list of paired phones: a small JSON file. It holds certificate
//! fingerprints, which are not secrets, so only its integrity matters.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use serde::{Deserialize, Serialize};

use crate::identity::Fingerprint;

pub const MAX_PHONES: usize = 8;
/// Characters in a name.
const MAX_NAME: usize = 40;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PairedPhone {
    pub fingerprint: Fingerprint,
    /// What this PC shows.
    pub name: String,
    /// Seconds since 1970.
    pub paired_at: u64,
    /// What the device calls itself, where that is not `name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<String>,
    /// Another device let this one in. `None`: the person at the PC did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_by: Option<AddedBy>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AddedBy {
    /// What that device was called then.
    pub name: String,
    /// That device first, then the one that had let it in, and so on. All of them stay named
    /// when one is removed: what a stolen phone added must be found through others too.
    pub chain: Vec<Fingerprint>,
}

/// Why a device did not get another name.
#[derive(Debug, PartialEq, Eq)]
pub enum NameNo {
    Unknown,
    /// Another device has this one.
    Taken(String),
    /// It has the name, but the disk refused it.
    Disk,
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

    /// How `phone` is written down as the one that let a device in. `None`: it is not paired.
    pub fn adder(&self, phone: Fingerprint) -> Option<AddedBy> {
        let by = self.phones.iter().find(|p| p.fingerprint == phone)?;
        let mut chain = vec![phone];
        for older in by.added_by.iter().flat_map(|a| &a.chain) {
            if !chain.contains(older) {
                chain.push(*older);
            }
        }
        Some(AddedBy { name: by.name.clone(), chain })
    }

    /// Every device that `phone` let in, or that one of those did, and so on.
    pub fn added_through(&self, phone: Fingerprint) -> Vec<&PairedPhone> {
        let through =
            |p: &&PairedPhone| p.fingerprint != phone && p.added_by.as_ref().is_some_and(|a| a.chain.contains(&phone));
        self.phones.iter().filter(through).collect()
    }

    /// The name of the device that let this one in: as it is called now, if it is still here.
    pub fn added_with(&self, phone: &PairedPhone) -> Option<String> {
        let by = phone.added_by.as_ref()?;
        let now = self.phones.iter().find(|p| by.chain.first() == Some(&p.fingerprint));
        Some(now.map_or_else(|| by.name.clone(), |p| p.name.clone()))
    }

    /// Whether the device that lets `phone` in is not paired, or not any more.
    fn is_let_in_by_nobody(&self, phone: &PairedPhone) -> bool {
        phone.added_by.as_ref().is_some_and(|a| !a.chain.first().is_some_and(|by| self.is_paired(*by)))
    }

    /// Whether every place is taken.
    pub fn is_full(&self) -> bool {
        self.phones.len() >= MAX_PHONES
    }

    /// Whether there is no room for `phone`. One that is paired already always fits.
    pub fn is_full_for(&self, phone: Fingerprint) -> bool {
        self.is_full() && !self.is_paired(phone)
    }

    /// Adds or renames. The phone is paired once this has written it; an error means that it
    /// is not, or not under the new name. That is so too when the list is full, and when the
    /// device that lets it in is not paired, also if it was removed meanwhile.
    pub fn add(store: &Mutex<Self>, phone: PairedPhone) -> io::Result<()> {
        let disk = lock(store).disk.clone();
        let _writing = lock(&disk.writing);
        let (phones, unsaved) = {
            let mut list = lock(store);
            if list.is_full_for(phone.fingerprint) {
                return Err(io::Error::other("the list is full"));
            }
            if list.is_let_in_by_nobody(&phone) {
                return Err(io::Error::other("not let in by a paired phone"));
            }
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
        if !wanted || list.is_let_in_by_nobody(&phone) {
            // The removal waits for its turn to write it out again.
            return Err(io::Error::other("removed meanwhile"));
        }
        // Not the list from before: another phone may have been removed.
        list.phones = list.with(&phone);
        Ok(())
    }

    /// Whether another device than this one has the name, in capitals or not.
    fn taken(&self, fp: Fingerprint, name: &str) -> bool {
        let name = name.to_lowercase();
        self.phones.iter().any(|p| p.fingerprint != fp && p.name.to_lowercase() == name)
    }

    /// `name`, or with a number behind it when another device has it.
    fn free_name(&self, fp: Fingerprint, name: &str) -> String {
        if !self.taken(fp, name) {
            return name.to_owned();
        }
        // More numbers than there can be devices.
        (2..=MAX_PHONES + 1)
            .map(|n| {
                let end = format!(" {n}");
                let start: String = name.chars().take(MAX_NAME - end.chars().count()).collect();
                start.trim_end().to_owned() + &end
            })
            .find(|n| !self.taken(fp, n))
            .unwrap_or_else(|| name.to_owned())
    }

    /// The name a device that is not paired yet would get instead of `name`.
    pub fn becomes(&self, fp: Fingerprint, name: &str) -> Option<String> {
        let free = self.free_name(fp, name);
        (!self.is_paired(fp) && free != name).then_some(free)
    }

    fn with(&self, phone: &PairedPhone) -> Vec<PairedPhone> {
        let mut phone = phone.clone();
        // A name that was given here stays when the device pairs again.
        let given = self.phones.iter().find(|p| p.fingerprint == phone.fingerprint && p.own.is_some());
        let shown = given.map_or_else(|| self.free_name(phone.fingerprint, &phone.name), |p| p.name.clone());
        let own = std::mem::replace(&mut phone.name, shown);
        phone.own = (own != phone.name).then_some(own);
        // One that was in already owes nothing to the phone whose code it used this time.
        if let Some(was) = self.phones.iter().find(|p| p.fingerprint == phone.fingerprint) {
            phone.added_by = phone.added_by.and_then(|_| was.added_by.clone());
        }
        let mut next = self.phones.clone();
        next.retain(|p| p.fingerprint != phone.fingerprint);
        next.push(phone);
        next
    }

    /// Give a device another name on this PC; an empty one gives it its own back.
    pub fn rename(store: &Mutex<Self>, fp: Fingerprint, name: &str) -> Result<(), NameNo> {
        {
            let mut list = lock(store);
            let at = list.phones.iter().position(|p| p.fingerprint == fp).ok_or(NameNo::Unknown)?;
            let own = list.phones[at].own.clone().unwrap_or_else(|| list.phones[at].name.clone());
            let mut name = clean_text(name, MAX_NAME, "");
            if name.is_empty() {
                name = list.free_name(fp, &own);
            } else if list.taken(fp, &name) {
                return Err(NameNo::Taken(name));
            }
            list.phones[at].own = (own != name).then_some(own);
            list.phones[at].name = name;
            list.unsaved = true;
        }
        Self::save(store).map_err(|_| NameNo::Disk)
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

/// Which device a window is for. A choice that is not paired any more does not count.
pub fn shown(
    phones: &[PairedPhone],
    chosen: Option<Fingerprint>,
    connected: impl Fn(Fingerprint) -> bool,
) -> Option<Fingerprint> {
    let ids = || phones.iter().map(|p| p.fingerprint);
    chosen.filter(|c| ids().any(|p| p == *c)).or_else(|| ids().find(|p| connected(*p))).or_else(|| ids().next())
}

/// A name from the phone is shown on the PC, so keep it short and printable.
pub fn clean_name(raw: &str) -> String {
    clean_text(raw, MAX_NAME, "Phone")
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
        PairedPhone {
            fingerprint: Fingerprint([n; 32]),
            name: format!("p{n}"),
            paired_at: n.into(),
            own: None,
            added_by: None,
        }
    }

    /// `n`, let in by `by`.
    fn let_in(s: &Mutex<PhoneStore>, by: u8, n: u8) -> io::Result<()> {
        let added_by = lock(s).adder(Fingerprint([by; 32]));
        assert!(added_by.is_some());
        PhoneStore::add(s, PairedPhone { added_by, ..phone(n) })
    }

    fn through(s: &Mutex<PhoneStore>, n: u8) -> Vec<String> {
        lock(s).added_through(Fingerprint([n; 32])).iter().map(|p| p.name.clone()).collect()
    }

    fn with(s: &Mutex<PhoneStore>, n: u8) -> Option<String> {
        let list = lock(s);
        let found = list.phones().iter().find(|p| p.fingerprint == Fingerprint([n; 32])).cloned();
        list.added_with(&found.unwrap())
    }

    #[test]
    fn what_a_phone_let_in_is_found_however_far_and_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phones.json");
        let s = Mutex::new(PhoneStore::load(&path));
        PhoneStore::add(&s, phone(1)).unwrap();
        PhoneStore::add(&s, phone(5)).unwrap();
        let_in(&s, 1, 2).unwrap();
        let_in(&s, 2, 3).unwrap();
        let_in(&s, 3, 4).unwrap();
        let s = Mutex::new(PhoneStore::load(&path));
        assert_eq!(through(&s, 1), ["p2", "p3", "p4"]);
        assert_eq!(through(&s, 3), ["p4"]);
        assert!(through(&s, 5).is_empty() && through(&s, 4).is_empty());
        assert_eq!((with(&s, 1), with(&s, 3).as_deref()), (None, Some("p2")));
        // One between them is removed alone: the first is still answerable for the rest.
        PhoneStore::remove(&s, Fingerprint([2; 32])).unwrap();
        assert_eq!(through(&s, 1), ["p3", "p4"]);
        assert_eq!(with(&s, 3).as_deref(), Some("p2"), "the name it had");
        PhoneStore::rename(&s, Fingerprint([3; 32]), "Tablet").unwrap();
        assert_eq!(with(&s, 4).as_deref(), Some("Tablet"));
    }

    #[test]
    fn pairing_again_does_not_change_who_let_it_in_unless_it_was_at_the_pc() {
        let dir = tempfile::tempdir().unwrap();
        let s = Mutex::new(PhoneStore::load(dir.path().join("phones.json")));
        PhoneStore::add(&s, phone(1)).unwrap();
        PhoneStore::add(&s, phone(2)).unwrap();
        let_in(&s, 1, 2).unwrap();
        assert_eq!(with(&s, 2), None, "the person at the PC had let it in");
        let_in(&s, 1, 3).unwrap();
        let_in(&s, 2, 3).unwrap();
        assert_eq!(with(&s, 3).as_deref(), Some("p1"));
        PhoneStore::add(&s, phone(3)).unwrap();
        assert_eq!(with(&s, 3), None);
    }

    #[test]
    fn a_removed_phone_lets_nobody_in() {
        let slow = Slow::with(&[1, 2]);
        let by = lock(&slow.store).adder(Fingerprint([1; 32]));
        let new = || PairedPhone { added_by: by.clone(), ..phone(3) };
        // Removed while the new one is being written.
        std::thread::scope(|s| {
            let adding = s.spawn(|| PhoneStore::add(&slow.store, new()));
            slow.begun();
            let removing = s.spawn(|| slow.remove(1));
            slow.gone(1);
            slow.end(true);
            assert!(adding.join().unwrap().is_err());
            slow.begun();
            slow.end(true);
            assert!(removing.join().unwrap().unwrap());
        });
        assert_eq!((slow.listed(), slow.on_disk()), (vec!["p2".into()], vec!["p2".into()]));
        // Or before: nothing is written at all.
        assert!(PhoneStore::add(&slow.store, new()).is_err());
        assert!(lock(&slow.begun).try_recv().is_err());
        assert_eq!(lock(&slow.store).adder(Fingerprint([1; 32])), None);
    }

    /// 0.15.0 reads the list with this.
    #[test]
    fn an_older_tether_reads_the_list_with_an_added_device() {
        #[derive(Deserialize)]
        struct Old {
            phones: Vec<OldPhone>,
        }
        #[derive(Deserialize)]
        struct OldPhone {
            fingerprint: Fingerprint,
            name: String,
            paired_at: u64,
            #[serde(default)]
            own: Option<String>,
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phones.json");
        let s = Mutex::new(PhoneStore::load(&path));
        PhoneStore::add(&s, phone(1)).unwrap();
        let_in(&s, 1, 2).unwrap();
        let old: Old = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let two = &old.phones[1];
        assert_eq!((two.fingerprint, two.name.as_str(), two.paired_at), (Fingerprint([2; 32]), "p2", 2));
        assert_eq!(two.own, None);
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

    #[test]
    fn a_ninth_is_refused_and_the_first_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phones.json");
        let s = Mutex::new(PhoneStore::load(&path));
        for n in 1..=8 {
            PhoneStore::add(&s, phone(n)).unwrap();
        }
        assert!(PhoneStore::add(&s, phone(9)).is_err());
        let again = PhoneStore::load(&path);
        assert!(again.is_paired(Fingerprint([1; 32])) && !again.is_paired(Fingerprint([9; 32])));
        // One of the eight can pair again, and a place that is free is given.
        PhoneStore::add(&s, phone(3)).unwrap();
        PhoneStore::remove(&s, Fingerprint([1; 32])).unwrap();
        PhoneStore::add(&s, phone(9)).unwrap();
        assert_eq!(lock(&s).phones().len(), 8);
    }

    fn named(n: u8, name: &str) -> PairedPhone {
        PairedPhone { name: name.into(), ..phone(n) }
    }

    #[test]
    fn a_second_device_of_the_same_name_gets_a_number() {
        let dir = tempfile::tempdir().unwrap();
        let s = Mutex::new(PhoneStore::load(dir.path().join("phones.json")));
        PhoneStore::add(&s, named(1, "Phone")).unwrap();
        assert_eq!(lock(&s).becomes(Fingerprint([2; 32]), "phone").as_deref(), Some("phone 2"));
        assert_eq!(lock(&s).becomes(Fingerprint([1; 32]), "Phone"), None, "the same one, pairing again");
        PhoneStore::add(&s, named(2, "Phone")).unwrap();
        PhoneStore::add(&s, named(3, "Phone")).unwrap();
        assert_eq!(names(&lock(&s)), ["Phone", "Phone 2", "Phone 3"]);
        // 40 characters at most, with the number.
        let long = "x".repeat(40);
        PhoneStore::add(&s, named(4, &long)).unwrap();
        PhoneStore::add(&s, named(5, &long)).unwrap();
        assert_eq!(names(&lock(&s))[4], format!("{} 2", "x".repeat(38)));
    }

    #[test]
    fn a_given_name_stays_when_the_device_pairs_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phones.json");
        let s = Mutex::new(PhoneStore::load(&path));
        let two = Fingerprint([2; 32]);
        PhoneStore::add(&s, named(1, "Phone")).unwrap();
        PhoneStore::add(&s, named(2, "Tablet")).unwrap();
        PhoneStore::rename(&s, two, "  Kitchen\n ").unwrap();
        assert_eq!(PhoneStore::rename(&s, two, "phone"), Err(NameNo::Taken("phone".into())));
        assert_eq!(PhoneStore::rename(&s, Fingerprint([9; 32]), "x"), Err(NameNo::Unknown));
        PhoneStore::add(&s, named(2, "Tablet")).unwrap();
        assert_eq!(names(&PhoneStore::load(&path)), ["Phone", "Kitchen"]);
        // Empty: its own name again.
        PhoneStore::rename(&s, two, " ").unwrap();
        assert_eq!(names(&PhoneStore::load(&path)), ["Phone", "Tablet"]);
        // Not renamed here: it goes with what the device says, as today.
        PhoneStore::add(&s, named(1, "New phone")).unwrap();
        assert_eq!(names(&PhoneStore::load(&path)), ["Tablet", "New phone"]);
    }

    #[test]
    fn a_list_from_before_names_is_read_and_written_as_it_was() {
        // As 0.14.0 writes it.
        let key = "01".repeat(32);
        let old = format!(
            "{{\n  \"phones\": [\n    {{\n      \"fingerprint\": \"{key}\",\n      \"name\": \"Phone\",\n      \"paired_at\": 1\n    }}\n  ]\n}}"
        );
        let list: File_ = serde_json::from_str(&old).unwrap();
        assert_eq!(serde_json::to_string_pretty(&list).unwrap(), old);
    }

    #[test]
    fn the_window_is_for_the_chosen_device_whoever_is_there() {
        let list = [phone(1), phone(2), phone(3)];
        let id = |n: u8| Fingerprint([n; 32]);
        let there = |on: &'static [u8]| move |fp: Fingerprint| on.contains(&fp.0[0]);
        assert_eq!(shown(&list, Some(id(3)), there(&[1])), Some(id(3)), "it does not jump");
        assert_eq!(shown(&list, None, there(&[2, 3])), Some(id(2)));
        assert_eq!(shown(&list, Some(id(9)), there(&[])), Some(id(1)), "the chosen one was removed");
        assert_eq!(shown(&[], Some(id(1)), there(&[])), None);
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
