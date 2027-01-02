//! Several PCs, phones and tablets with one history: whatever is done, in whatever order it
//! is passed on and wherever it breaks, all end in the same history, nothing is lost,
//! nothing comes back, and then it is quiet.

mod common;

use std::collections::{BTreeSet, HashMap};
use std::panic::catch_unwind;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use common::*;
use serde_json::Value;
use tether_clip::{content_hash, Capture, Device, Limits, Mark, Store, Tab};
use tether_link::{Fingerprint, LinkError};
use tether_sync::{Channel, Hub, Library, Outcome, Replica, SyncError};

/// Something that happens while a message waits for the history.
type Event = Box<dyn FnOnce() + Send>;

#[derive(Clone)]
struct History {
    store: Arc<Mutex<Store>>,
    /// Before the history is asked for so many times more.
    event: Arc<Mutex<Option<(usize, Event)>>>,
}

impl Library for History {
    fn with_store(&self, work: &mut dyn FnMut(&mut Store)) -> bool {
        let event = {
            let mut event = self.event.lock().unwrap();
            if let Some((left @ 1.., _)) = event.as_mut() {
                *left -= 1;
                None
            } else {
                event.take()
            }
        };
        if let Some((_, event)) = event {
            event();
        }
        work(&mut self.store.lock().unwrap());
        true
    }

    fn limits(&self) -> Limits {
        LIMITS
    }

    fn name_of(&self, who: Fingerprint) -> String {
        format!("Device {}", who.0[0])
    }
}

struct Node {
    path: PathBuf,
    device: Device,
    store: Arc<Mutex<Store>>,
    library: History,
    hub: Arc<Hub<History>>,
    /// How wrong its clock is, in milliseconds.
    skew: i64,
}

impl Node {
    fn open(path: PathBuf, device: Device, skew: i64) -> Self {
        let mut store = open(path.clone(), device);
        store.hurry();
        let store = Arc::new(Mutex::new(store));
        let library = History { store: store.clone(), event: Arc::default() };
        let hub = Arc::new(Hub::new(library.clone(), path.with_extension("downloads")));
        Self { path, device, store, library, hub, skew }
    }
}

/// What happens to a round on its way.
#[derive(Clone, Copy, Default)]
struct Mishap {
    /// The link breaks after so many messages...
    left: Option<usize>,
    /// ...and the last one arrived, but not its answer.
    after: bool,
    /// At this message sync is switched off and on again on the other side.
    off: Option<usize>,
    /// At this message another device has a round of its own with the same one. Ours arrives
    /// when that one asks for the history for the n-th time.
    other: Option<(usize, usize, usize)>,
}

/// One round over a link.
struct Line<'a> {
    net: &'a Net,
    from: usize,
    to: usize,
    mishap: Mishap,
    calls: usize,
}

impl Line<'_> {
    /// Not called before the history of the other side is free.
    fn arrives(&self, body: Value) -> impl FnOnce() -> Value + Send + 'static {
        let node = &self.net.nodes[self.to];
        let (hub, time, skew, who) = (node.hub.clone(), self.net.time.clone(), node.skew, key(self.from as u8 + 1));
        move || hub.handle(who, body, move || time.now().saturating_add_signed(skew)).0
    }

    fn during_the_round_of(&self, other: usize, asks: usize, body: Value) -> Value {
        let library = &self.net.nodes[self.to].library;
        let (arrives, reply) = (self.arrives(body), Arc::new(Mutex::new(None)));
        let slot = reply.clone();
        let event = move || *slot.lock().unwrap() = Some(arrives());
        *library.event.lock().unwrap() = Some((asks, Box::new(event)));
        let _ = self.net.talk(other, self.to, Mishap::default());
        // That round was over before.
        let late = library.event.lock().unwrap().take();
        if let Some((_, event)) = late {
            event();
        }
        let reply = reply.lock().unwrap().take();
        reply.unwrap()
    }
}

impl Channel for Line<'_> {
    fn call(&mut self, mut body: Value, _: Duration) -> Result<Value, LinkError> {
        if self.net.old.contains(&(self.from, self.to)) {
            // What an older Tether does not say.
            body.as_object_mut().unwrap().remove("rules");
        }
        let at = self.calls;
        let breaks = self.mishap.left == Some(at);
        if breaks && !self.mishap.after {
            return Err(LinkError::Unreachable);
        }
        if self.mishap.off == Some(at) {
            let hub = &self.net.nodes[self.to].hub;
            hub.set_on(false);
            hub.set_on(true);
        }
        let reply = match self.mishap.other.filter(|o| o.1 == at) {
            Some((other, _, asks)) => self.during_the_round_of(other, asks, body),
            None => self.arrives(body)(),
        };
        self.calls += 1;
        if breaks {
            return Err(LinkError::Unreachable);
        }
        Ok(reply)
    }
}

struct Net {
    dir: tempfile::TempDir,
    time: Time,
    nodes: Vec<Node>,
    /// Links that still go by the old rules.
    old: Vec<(usize, usize)>,
    /// What one device cleaned before it passed it on is not known to the others.
    cleans: bool,
}

impl Net {
    fn new(skews: &[(Device, i64)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let node = |(i, (device, skew)): (usize, &(Device, i64))| {
            Node::open(dir.path().join(format!("node-{i}")), *device, *skew)
        };
        let nodes = skews.iter().enumerate().map(node).collect();
        Self { nodes, dir, time: Time::default(), old: Vec::new(), cleans: false }
    }

    fn now(&self, node: usize) -> u64 {
        self.time.now().saturating_add_signed(self.nodes[node].skew)
    }

    fn sync_file(&self, from: usize, to: usize) -> PathBuf {
        self.dir.path().join(format!("sync-{from}-{to}.json"))
    }

    /// `from` asks, `to` answers. Returns the number of messages.
    fn talk(&self, from: usize, to: usize, mishap: Mishap) -> (Result<Outcome, SyncError>, usize) {
        let mut link = Line { net: self, from, to, mishap, calls: 0 };
        // Read from the file each time, as after a start.
        let mut replica = Replica::open(&self.sync_file(from, to));
        let mut store = self.nodes[from].store.lock().unwrap();
        let now = || self.now(from);
        let out = replica.sync(&mut store, &mut link, &LIMITS, &now);
        (out, link.calls)
    }

    /// By the old rules a deletion names an id and not what was deleted. Of a copy that was
    /// never sent the other side does not know the id: it keeps the same text that a person
    /// copied elsewhere. All still end alike, only it is there. Nothing can be done about it
    /// on the other side, and it ends with the update.
    fn cannot_say(&self, node: usize, id: &str, name: &str, tab: Tab) -> bool {
        let store = |n: usize| self.nodes[n].store.lock().unwrap();
        let unknown = |to: usize| store(to).change(id).unwrap().is_none();
        self.old.iter().any(|&(from, to)| from == node && unknown(to))
            && (0..self.nodes.len()).any(|n| n != node && names(&store(n), tab).contains(name))
    }

    fn restart(&mut self, node: usize) {
        let Node { path, device, skew, .. } = &self.nodes[node];
        let (path, device, skew) = (path.clone(), *device, *skew);
        // Both let go of the files first.
        self.nodes[node] = Node::open(self.dir.path().join("nothing"), device, skew);
        self.nodes[node] = Node::open(path, device, skew);
    }

    fn picture(&self, node: usize) -> Vec<String> {
        picture_of(&self.nodes[node].store.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Pass on until nothing changes; fails if that does not end.
    fn come_to_rest(&self, links: &[(usize, usize)], what: &str) {
        for _ in 0..3 * self.nodes.len() {
            if links.iter().map(|&(a, b)| self.talk(a, b, Mishap::default()).1).all(|calls| calls == 2) {
                return;
            }
        }
        panic!("{what}: it does not come to rest");
    }

    /// Without `makers` it is of no matter whether something was copied on a phone.
    fn settle(&self, links: &[(usize, usize)], what: &str, makers: bool) {
        self.come_to_rest(links, what);
        let picture = |node: usize| -> Vec<String> {
            let lines = self.picture(node).into_iter();
            lines.map(|l| if makers { l } else { l.replace(" from_phone=true", " from_phone=false") }).collect()
        };
        for node in 1..self.nodes.len() {
            assert_eq!(picture(0), picture(node), "{what}: 0 and {node}");
        }
    }

    /// Whether a thing is in a tab of this device. `None`: it differs there on purpose, as it
    /// was copied with sync off or cleaned.
    fn stands(&self, node: usize, name: &str, tab: Tab) -> Option<bool> {
        let store = self.nodes[node].store.lock().unwrap();
        let on = names(&store, tab).contains(name);
        let id = store.by_name(name).unwrap_or_else(|| name.to_owned());
        if on && !store.is_shared(&id) {
            return None;
        }
        let known = store.change(&id).unwrap().is_some();
        let told = store.news(&id).unwrap().and_then(|(_, c)| if tab == Tab::History { c.history } else { c.saved });
        match told {
            Some(Mark { on: told, .. }) => {
                assert!(on || !told, "told to be in {tab:?}, and is not");
                // Taken out, which is told, and copied again with sync off, which is not.
                (on == told).then_some(on)
            }
            // Never in that tab, or not told.
            None => (!on && !known && !self.cleans).then_some(false),
        }
    }

    /// Like [`Net::settle`], but for what differs on purpose.
    fn settle_all_but_own(&self, links: &[(usize, usize)], what: &str, last: &Last) {
        self.come_to_rest(links, what);
        for tab in [Tab::History, Tab::Saved] {
            let all: BTreeSet<String> = self.nodes.iter().flat_map(|n| names(&n.store.lock().unwrap(), tab)).collect();
            for name in all {
                let stands: Vec<_> = (0..self.nodes.len()).map(|n| self.stands(n, &name, tab)).collect();
                // Copied last, and cleaned there before anyone heard of it: a device that had
                // deleted it before cannot get it any more.
                let lost = self.cleans && stands.contains(&None) && last.get(&(name.clone(), true)) == Some(&true);
                let lost = lost && tab == Tab::History;
                let differ = |a: Option<bool>, b: Option<bool>| a.is_some_and(|a| b == Some(!a));
                let linked = links.iter().any(|&(a, b)| differ(stands[a], stands[b]));
                let apart = stands.contains(&Some(true)) && stands.contains(&Some(false));
                assert!(!linked && (!apart || lost), "{what}: {} in {tab:?}: {stands:?}", self.called(&name));
            }
        }
        self.looks_alike(what);
    }

    /// What is told shows alike wherever it is: private, and its title. What was only copied
    /// with sync off never leaves its device.
    fn looks_alike(&self, what: &str) {
        for tab in [Tab::History, Tab::Saved] {
            let mut seen: HashMap<String, (usize, bool, Option<String>)> = HashMap::new();
            for (n, node) in self.nodes.iter().enumerate() {
                let store = node.store.lock().unwrap();
                for item in store.list(tab, "", 0, 100_000).items {
                    let own = item.preview.strip_prefix(ONLY).is_some_and(|p| !p.starts_with(&format!("{n},")));
                    assert!(!own, "{what}: {} came to {n}", item.preview);
                    let told = store.news(&item.id).unwrap().filter(|_| store.is_shared(&item.id));
                    let mark = told.and_then(|(_, c)| if tab == Tab::History { c.history } else { c.saved });
                    if mark.is_some_and(|m| m.on) {
                        let title = item.title.filter(|_| tab == Tab::Saved);
                        let (first, private, old) = seen
                            .entry(store.name_of(&item.id))
                            .or_insert_with(|| (n, item.private, title.clone()))
                            .clone();
                        let (here, there) = ((item.private, title), (private, old));
                        assert_eq!(there, here, "{what}: {:?} in {tab:?} on {first} and {n}", item.preview);
                    }
                }
            }
        }
    }

    /// For a person: what has this name.
    fn called(&self, name: &str) -> String {
        let shown = |n: &Node| {
            let store = n.store.lock().unwrap();
            store.by_name(name).and_then(|id| store.item(&id)).map(|i| format!("{:?} {:?}", i.kind, i.preview))
        };
        self.nodes.iter().find_map(shown).unwrap_or_else(|| name.chars().take(8).collect())
    }
}

/// What all devices call the things in a tab.
fn names(store: &Store, tab: Tab) -> BTreeSet<String> {
    store.list(tab, "", 0, 100_000).items.iter().map(|i| store.name_of(&i.id)).collect()
}

struct Random(u64);

impl Random {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
    fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 0
    }
}

/// The start of a text that is only copied with sync off. The number of the device follows.
const ONLY: &str = "only on ";
const WORDS: [&str; 6] = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta"];

/// One of the words, a text or picture whose content goes after its change, or a file: one of
/// its own, or one with the same path on all devices.
fn thing(net: &Net, n: usize, node: usize) -> Capture {
    match n {
        0 => files(&[write(net.dir.path(), &format!("of-{node}.pdf"), b"abc")]),
        1 => files(&[write(net.dir.path(), "same.pdf", b"abcd")]),
        2 => text(&"long ".repeat(3_000)),
        3 | 4 => image(5_000, n as u8),
        n => text(WORDS[n - 5]),
    }
}

const THINGS: usize = WORDS.len() + 5;
const FILES: std::ops::Range<usize> = 0..2;

/// What the person did last with a thing in a tab, by the true time.
type Last = HashMap<(String, bool), bool>;

fn copy(store: &mut Store, what: Capture, now: u64, last: &mut Last) {
    let own = store.find_hash(&content_hash(&what.content)).is_some_and(|id| !store.is_shared(id));
    let id = store.add(what, now).unwrap().id;
    last.insert((store.name_of(&id), true), true);
    if own && store.item(&id).unwrap().saved {
        // What stayed here until now is told as it is.
        last.insert((store.name_of(&id), false), true);
    }
}

fn act(net: &Net, random: &mut Random, node: usize, last: &mut Last) {
    let now = net.now(node);
    let mut store = net.nodes[node].store.lock().unwrap();
    match random.below(6) {
        0 | 1 => {
            let what = Capture { private: random.chance(5), ..thing(net, random.below(THINGS), node) };
            copy(&mut store, what, now, last);
        }
        2 => {
            let word = WORDS[random.below(WORDS.len())];
            let id = store.add_saved(&format!("title {}", random.below(100)), word, now).unwrap();
            // Saved, what was copied with sync off still stays here.
            if store.is_shared(&id) {
                last.insert((store.name_of(&id), false), true);
            }
        }
        n => {
            let tab = if random.chance(2) { Tab::History } else { Tab::Saved };
            let items = store.list(tab, "", 0, 100).items;
            let Some(item) = (!items.is_empty()).then(|| &items[random.below(items.len())]) else { return };
            // What is only here is of no matter to the others.
            let (name, shared) = (store.name_of(&item.id), store.is_shared(&item.id));
            if n == 5 {
                if item.saved {
                    // Nothing was done.
                    return;
                }
                // Only texts can be kept.
                if store.pin(&item.id, now).unwrap() && shared {
                    last.insert((name, false), true);
                }
            } else {
                store.remove(&item.id, tab, now).unwrap();
                let cannot_say = net.cannot_say(node, &item.id, &name, tab);
                let of_this = (name, tab == Tab::History);
                if cannot_say {
                    last.remove(&of_this);
                } else if shared {
                    last.insert(of_this, false);
                }
            }
        }
    }
    drop(store);
    net.nodes[node].hub.changed();
}

/// What else may happen on the way.
#[derive(Clone, Copy, Default)]
struct Trouble {
    /// Everything starts under the old rules, and each link is updated at some moment.
    update: bool,
    /// Sync files are lost, and devices start again.
    lost: bool,
    /// Histories are put back from a copy, or start empty.
    restore: bool,
    /// Things are copied while sync is off, and old ones are cleaned.
    clean: bool,
    /// Sync is switched off, things are copied, and it is switched on.
    off: bool,
    /// Every clock is wrong in its own way.
    clocks: bool,
    /// The second PC, with a history of its own, is joined half way.
    joins: bool,
}

fn seeds() -> u64 {
    // More can be asked for: TETHER_SEEDS=2000 cargo test --release
    std::env::var("TETHER_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(8)
}

fn run(name: &str, pcs: usize, phones: usize, links: &[(usize, usize)], trouble: Trouble) {
    // All are run, so that one can see how rare a fault is.
    let fails = |seed: &u64| catch_unwind(|| one_run(name, pcs, phones, links, trouble, *seed)).is_err();
    let failed: Vec<u64> = (1..=seeds()).filter(fails).collect();
    assert!(failed.is_empty(), "{name}: {} of {} runs fail: {failed:?}", failed.len(), seeds());
}

fn one_run(name: &str, pcs: usize, phones: usize, links: &[(usize, usize)], trouble: Trouble, seed: u64) {
    let what = format!("{name}, seed {seed}");
    let mut random = Random::new(seed);
    let wrong = [0, 5_000_000, -5_000_000, 400 * DAY as i64, -20 * DAY as i64];
    let skews: Vec<(Device, i64)> = (0..pcs + phones)
        .map(|i| {
            let skew = if trouble.clocks { wrong[random.below(wrong.len())] } else { 0 };
            (if i < pcs { Device::Pc } else { Device::Phone }, skew)
        })
        .collect();
    let mut net = Net::new(&skews);
    if trouble.update {
        net.old = links.to_vec();
    }
    net.cleans = trouble.clean;
    let mut last = Last::new();
    let mut copies: Vec<(usize, PathBuf)> = Vec::new();
    let all = links;
    let first: Vec<_> = links.iter().copied().filter(|&(a, b)| a != 1 && b != 1).collect();
    for step in 0..120 {
        let joined = !trouble.joins || step >= 60;
        if trouble.joins && step == 60 {
            // The rule for joining: first one whole round with the PC that is there.
            net.old.clear();
            for &(from, to) in &first {
                net.talk(from, to, Mishap::default()).0.unwrap();
            }
        }
        let links = if joined { all } else { &first[..] };
        net.time.pass(1 + random.below(5_000) as u64);
        let node = random.below(net.nodes.len());
        act(&net, &mut random, node, &mut last);

        if random.chance(3) {
            let (from, to) = links[random.below(links.len())];
            let others: Vec<usize> = links.iter().filter(|l| l.1 == to && l.0 != from).map(|l| l.0).collect();
            let mishap = Mishap {
                left: random.chance(2).then(|| random.below(6)),
                after: random.chance(2),
                off: random.chance(6).then(|| random.below(8)),
                other: random.chance(2).then(|| (others[random.below(others.len())], random.below(8), random.below(6))),
            };
            let _ = net.talk(from, to, mishap);
        }
        if trouble.off && random.chance(10) {
            net.nodes[node].hub.set_on(false);
            let mut store = net.nodes[node].store.lock().unwrap();
            store.set_sharing(false);
            store.add(text(&format!("{ONLY}{node}, {step}")), net.now(node)).unwrap();
            for _ in 0..1 + random.below(2) {
                let what = Capture { private: random.chance(5), ..thing(&net, random.below(THINGS), node) };
                store.add(what, net.now(node)).unwrap();
            }
            store.set_sharing(true);
            drop(store);
            net.nodes[node].hub.set_on(true);
        }
        if trouble.update && random.chance(40) {
            net.old.pop();
        }
        if trouble.lost && random.chance(20) {
            let (from, to) = links[random.below(links.len())];
            let _ = std::fs::remove_file(net.sync_file(from, to));
            net.restart(node);
        }
        if trouble.clean && random.chance(10) {
            let now = net.now(node);
            let mut store = net.nodes[node].store.lock().unwrap();
            if random.chance(2) {
                store.set_sharing(false);
                store.add(thing(&net, random.below(THINGS), node), now).unwrap();
                store.set_sharing(true);
            } else {
                store.clean(&LIMITS, now + 31 * DAY).unwrap();
            }
        }
        if trouble.restore && random.chance(30) {
            let copy = net.dir.path().join(format!("copy-{step}"));
            copy_folder(&net.nodes[node].path, &copy);
            std::fs::write(copy.join("copied"), format!("{} {step} whole", net.now(node))).unwrap();
            copies.push((node, copy));
        }
        if trouble.restore && random.chance(40) {
            if let Some((node, copy)) = copies.pop() {
                let Node { path, device, skew, .. } = &net.nodes[node];
                let (path, device, skew) = (path.clone(), *device, *skew);
                net.nodes[node] = Node::open(net.dir.path().join("nothing"), device, skew);
                std::fs::remove_dir_all(&path).unwrap();
                std::fs::rename(copy, &path).unwrap();
                net.nodes[node] = Node::open(path, device, skew);
            }
        }
    }
    net.old.clear();
    if trouble.clean {
        net.come_to_rest(links, &what);
        // Cleaned and kept-back things differ on purpose; all copied once more, they are
        // alike. A file is another one then.
        for n in (0..THINGS).filter(|n| !FILES.contains(n)) {
            net.time.pass(10);
            let mut store = net.nodes[0].store.lock().unwrap();
            copy(&mut store, thing(&net, n, 0), net.now(0), &mut last);
        }
        net.settle_all_but_own(links, &what, &last);
    } else if trouble.off {
        net.settle_all_but_own(links, &what, &last);
    } else {
        // Two PCs whose clocks differ, if only by minutes, took the same old mark for their
        // own, each from another device: nobody knows any more which was right.
        let makers = !(trouble.joins && trouble.clocks);
        net.settle(links, &what, makers);
    }
    // With PCs that agree on the time, the last word is the person's.
    if !trouble.restore && skews[..pcs].iter().all(|s| s.1 == skews[0].1) {
        for ((name, history), on) in &last {
            let tab = if *history { Tab::History } else { Tab::Saved };
            for node in 0..net.nodes.len() {
                let stands = net.stands(node, name, tab);
                // With sync always on nothing differs on purpose. What was cleaned somewhere
                // may be missing, but nothing that was deleted may be left.
                let on_purpose = stands.is_none() || (trouble.clean && *on);
                assert!(
                    stands == Some(*on) || ((trouble.off || trouble.clean) && on_purpose),
                    "{what}: {} in {tab:?} on {node}: {stands:?}, not {on}",
                    net.called(name)
                );
            }
        }
    }
}

/// One PC, a phone and a tablet: what this step is released for.
const STAR: [(usize, usize); 2] = [(1, 0), (2, 0)];
/// Two PCs linked to each other, a phone and a tablet linked to both.
const RING: [(usize, usize); 6] = [(2, 0), (3, 0), (2, 1), (3, 1), (0, 1), (1, 0)];
/// Two PCs that only the phone and the tablet know.
const CARRIED: [(usize, usize); 4] = [(2, 0), (3, 0), (2, 1), (3, 1)];

#[test]
fn one_pc_a_phone_and_a_tablet() {
    run("star", 1, 2, &STAR, Trouble::default());
    run("star, clocks", 1, 2, &STAR, Trouble { clocks: true, ..Trouble::default() });
}

#[test]
fn sync_is_switched_off_and_on() {
    let off = Trouble { off: true, ..Trouble::default() };
    run("star, off", 1, 2, &STAR, off);
    run("star, off, all", 1, 2, &STAR, Trouble { update: true, lost: true, clocks: true, ..off });
    run("ring, off", 2, 2, &RING, off);
}

#[test]
fn one_pc_through_the_update() {
    run("star, update", 1, 2, &STAR, Trouble { update: true, ..Trouble::default() });
    run("star, update, clocks", 1, 2, &STAR, Trouble { update: true, clocks: true, lost: true, ..Trouble::default() });
}

#[test]
fn one_pc_with_everything_going_wrong() {
    let all = Trouble { lost: true, restore: true, clocks: true, ..Trouble::default() };
    run("star, all", 1, 2, &STAR, all);
    run("star, cleaning", 1, 2, &STAR, Trouble { clean: true, clocks: true, ..Trouble::default() });
}

#[test]
fn two_pcs_that_only_phones_connect() {
    run("carried", 2, 2, &CARRIED, Trouble::default());
    run("carried, all", 2, 2, &CARRIED, Trouble { lost: true, restore: true, clocks: true, ..Trouble::default() });
}

#[test]
fn a_second_pc_joins_later() {
    run("joins", 2, 2, &RING, Trouble { joins: true, update: true, ..Trouble::default() });
    let all = Trouble { joins: true, update: true, lost: true, clocks: true, ..Trouble::default() };
    run("joins, clocks", 2, 2, &RING, all);
}

#[test]
fn two_pcs_linked_to_each_other_too() {
    run("ring", 2, 2, &RING, Trouble::default());
    run("ring, all", 2, 2, &RING, Trouble { lost: true, restore: true, clocks: true, ..Trouble::default() });
}
