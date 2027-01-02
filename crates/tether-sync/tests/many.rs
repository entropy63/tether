//! Several PCs, phones and tablets with one history: whatever is done, in whatever order it
//! is passed on and wherever it breaks, all end in the same history, nothing is lost,
//! nothing comes back, and then it is quiet.

mod common;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use common::*;
use tether_clip::{Device, Store, Tab};
use tether_sync::{Hub, Outcome, Replica, SyncError};

struct Node {
    path: PathBuf,
    device: Device,
    store: Arc<Mutex<Store>>,
    hub: Arc<Hub<PcLibrary>>,
    /// How wrong its clock is, in milliseconds.
    skew: i64,
}

impl Node {
    fn open(path: PathBuf, device: Device, skew: i64) -> Self {
        let mut store = open(path.clone(), device);
        store.hurry();
        let store = Arc::new(Mutex::new(store));
        let hub = Arc::new(Hub::new(PcLibrary(store.clone()), path.with_extension("downloads")));
        Self { path, device, store, hub, skew }
    }
}

struct Net {
    dir: tempfile::TempDir,
    time: Time,
    nodes: Vec<Node>,
    /// Links that still go by the old rules.
    old: Vec<(usize, usize)>,
}

impl Net {
    fn new(skews: &[(Device, i64)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let node = |(i, (device, skew)): (usize, &(Device, i64))| {
            Node::open(dir.path().join(format!("node-{i}")), *device, *skew)
        };
        let nodes = skews.iter().enumerate().map(node).collect();
        Self { nodes, dir, time: Time::default(), old: Vec::new() }
    }

    fn now(&self, node: usize) -> u64 {
        self.time.now().saturating_add_signed(self.nodes[node].skew)
    }

    fn sync_file(&self, from: usize, to: usize) -> PathBuf {
        self.dir.path().join(format!("sync-{from}-{to}.json"))
    }

    /// `from` asks, `to` answers; the link breaks after `left` messages. Returns the number
    /// of messages.
    fn talk(&self, from: usize, to: usize, left: Option<usize>, after: bool) -> (Result<Outcome, SyncError>, usize) {
        let mut link = Direct {
            who: key(from as u8 + 1),
            old: self.old.contains(&(from, to)),
            hub: self.nodes[to].hub.clone(),
            effects: Arc::default(),
            time: self.time.clone(),
            skew: self.nodes[to].skew,
            left,
            after,
            calls: 0,
        };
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
    fn cannot_say(&self, node: usize, id: &str, word: &str, tab: Tab) -> bool {
        let store = |n: usize| self.nodes[n].store.lock().unwrap();
        let unknown = |to: usize| store(to).change(id).unwrap().is_none();
        self.old.iter().any(|&(from, to)| from == node && unknown(to))
            && (0..self.nodes.len()).any(|n| n != node && previews(&store(n), tab).iter().any(|p| p == word))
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
    fn settle(&self, links: &[(usize, usize)], what: &str) {
        for _ in 0..3 * self.nodes.len() {
            if links.iter().map(|&(a, b)| self.talk(a, b, None, false).1).all(|calls| calls == 2) {
                for node in 1..self.nodes.len() {
                    assert_eq!(self.picture(0), self.picture(node), "{what}: 0 and {node}");
                }
                return;
            }
        }
        panic!("{what}: it does not come to rest");
    }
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

const WORDS: [&str; 6] = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta"];

/// What the person did last with a word in a tab, by the true time.
type Last = HashMap<(&'static str, bool), bool>;

fn act(net: &Net, random: &mut Random, node: usize, last: &mut Last) {
    let now = net.now(node);
    let mut store = net.nodes[node].store.lock().unwrap();
    let word = WORDS[random.below(WORDS.len())];
    match random.below(6) {
        0 | 1 => {
            store.add(text(word), now).unwrap();
            last.insert((word, true), true);
        }
        2 => {
            store.add_saved(&format!("title {}", random.below(100)), word, now).unwrap();
            last.insert((word, false), true);
        }
        n => {
            let tab = if random.chance(2) { Tab::History } else { Tab::Saved };
            let items = store.list(tab, "", 0, 100).items;
            let Some(item) = (!items.is_empty()).then(|| &items[random.below(items.len())]) else { return };
            let word = WORDS.into_iter().find(|w| *w == item.preview).unwrap();
            if n == 5 {
                if item.saved {
                    // Nothing was done.
                    return;
                }
                store.pin(&item.id, now).unwrap();
                last.insert((word, false), true);
            } else {
                store.remove(&item.id, tab, now).unwrap();
                last.insert((word, tab == Tab::History), false);
                if net.cannot_say(node, &item.id, word, tab) {
                    last.remove(&(word, tab == Tab::History));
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
    for seed in 1..=seeds() {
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
                    net.talk(from, to, None, false).0.unwrap();
                }
            }
            let links = if joined { all } else { &first[..] };
            net.time.pass(1 + random.below(5_000) as u64);
            let node = random.below(net.nodes.len());
            act(&net, &mut random, node, &mut last);

            if random.chance(3) {
                let (from, to) = links[random.below(links.len())];
                let left = random.chance(2).then(|| random.below(6));
                let _ = net.talk(from, to, left, random.chance(2));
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
                    store.add(text(WORDS[random.below(WORDS.len())]), now).unwrap();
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
            // Cleaned and kept-back things differ on purpose; all copied once more, they are alike.
            for word in WORDS {
                net.time.pass(10);
                net.nodes[0].store.lock().unwrap().add(text(word), net.now(0)).unwrap();
            }
            net.settle(links, &what);
            continue;
        }
        net.settle(links, &what);
        // With PCs that agree on the time, the last word is the person's.
        if !trouble.restore && skews[..pcs].iter().all(|s| s.1 == skews[0].1) {
            let store = net.nodes[0].store.lock().unwrap();
            for ((word, history), on) in &last {
                let tab = if *history { Tab::History } else { Tab::Saved };
                assert_eq!(previews(&store, tab).contains(&(*word).to_owned()), *on, "{what}: {word} in {tab:?}");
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
