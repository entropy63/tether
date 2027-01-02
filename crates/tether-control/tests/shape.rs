//! The monitor in the phone's shape, and every way back. The second Tether process is a
//! real one, and is really killed; the screens are pretend ones, in a file that all the
//! processes share. No call here reaches Windows' screens.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tether_control::shape::{
    guard, leave, Display, Filled, Layout, Lease, Left, Leftover, Look, Mode, Monitor, Options, Placed, Refused,
    Shaper, Size, Sizes, Told, Waits, Wish,
};
use tether_link::screen::{PcSize, PhoneShape, ScreenAsk, ScreenNo, ScreenSource, ShapeNow};
use tether_link::Handler;

const PHONE: PhoneShape = PhoneShape { width: 3088, height: 1440, upright: false };
const MAIN: (i32, i32) = (0, 0);
const LEFT: (i32, i32) = (-2560, 0);
const SIZE: PcSize = PcSize { width: 1920, height: 1080 };

fn monitor(key: &str, x: i32, height: i32) -> Monitor {
    let region = [0, 0, 2560, height];
    Monitor {
        key: key.into(),
        x,
        y: 0,
        width: 2560,
        height,
        signal: (2560, 1440),
        rate: 240_000,
        region,
        able: true,
        ..Monitor::default()
    }
}

/// What the pretend PC is like.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct World {
    now: Layout,
    saved: Layout,
    /// The sizes the driver offers beside each monitor's own.
    listed: Vec<Size>,
    /// Those the driver takes and Windows never lists.
    unlisted: bool,
    /// Those someone else has added and Windows does not take.
    foreign: Vec<Size>,
    /// The scales and the HDR. Another size takes another scale and ends the HDR.
    looks: Vec<Look>,
    /// Windows refuses to change a scale.
    keeps_scale: bool,
    /// The driver takes no sizes for any monitor, or does not get as far as adding one.
    takes_none: bool,
    fails_early: bool,
    driver: u64,
    /// A game owns the screen.
    full_screen: bool,
    /// A program without borders is as large as the screen.
    window: bool,
    windows: Vec<Placed>,
    /// Windows refuses this many changes.
    refuses: u32,
    /// The second process: adding a size never ends.
    hangs: bool,
    /// A size cannot be taken away.
    keeps: bool,
    /// Someone changes another monitor while a size is being added.
    moves_on_add: bool,
    /// Adding a size makes the driver switch the main monitor to this one.
    switches_on_add: Option<(i32, i32)>,
    /// And then it never answers.
    hangs_after: bool,
    /// The driver switches the main monitor to this one when a size is taken away.
    switches_on_remove: Option<(i32, i32)>,
    /// Windows makes the change to the phone's shape and never answers the second process.
    hangs_on_set: bool,
    /// With another size Windows chooses other rates and other ways to draw a picture as well.
    /// Only what it has saved brings a rate back.
    drifts: bool,
    /// Whatever is done, the left monitor gets another rate and keeps it.
    stuck_rate: bool,
    /// Windows does not tell what it has saved.
    untold: bool,
    /// The main monitor's own size is drawn a little beside its place from now on.
    beside: bool,
    /// What the driver changes when a size is added or taken away Windows saves as well.
    saves: bool,
    /// Windows refuses every change by Tether's own process.
    refuses_tether: bool,
    /// Whatever is asked of Windows, the main monitor gets this size.
    lands_on: Option<(i32, i32)>,
    /// So many milliseconds does a change take the second process.
    slow: u64,
    /// The sizes Windows lists for every monitor.
    modes: Vec<Mode>,
    /// Windows takes none of those sizes.
    sizes_refused: bool,
    /// Windows refuses to change the HDR, or makes the left monitor the main one with whatever
    /// is asked of it.
    keeps_hdr: bool,
    other_main: bool,
    /// The second process reads the looks so many times more, and stands still before the next one
    /// until this is `None` again.
    reads: Option<u32>,
    /// It does stand still there.
    stands: bool,
    /// Who did what.
    done: Vec<String>,
}

/// The pretend screens, as seen by one process.
struct Pretend {
    dir: PathBuf,
    who: &'static str,
}

/// `work` on a file, again for as long as something else has it open: a virus scanner or a
/// backup has a look at files that are new. That is no fault of a screen.
fn open<T>(work: impl Fn() -> std::io::Result<T>) -> std::io::Result<T> {
    let start = Instant::now();
    loop {
        match work() {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && start.elapsed() < Duration::from_secs(30) => {
                std::thread::sleep(Duration::from_millis(5));
            }
            done => return done,
        }
    }
}

impl Pretend {
    fn world<T>(&self, use_it: impl FnOnce(&mut World) -> T) -> T {
        // Windows lets go of the lock of a process that was killed, and what it had half
        // written is not looked at.
        let lock = open(|| std::fs::File::create(self.dir.join("lock")));
        let lock = lock.and_then(|lock| lock.lock().map(|()| lock));
        if lock.is_err() && self.who == "second" {
            // The test is over, and its PC with it.
            std::process::exit(0);
        }
        let _lock = lock.unwrap();
        let (file, next) = (self.dir.join("world.json"), self.dir.join("next.json"));
        let was = open(|| std::fs::read(&file)).unwrap();
        let mut world: World = serde_json::from_slice(&was).unwrap();
        let answer = use_it(&mut world);
        let is = serde_json::to_vec(&world).unwrap();
        // Most only look, and a busy disk can take seconds for a write.
        if is != was {
            open(|| std::fs::write(&next, &is)).unwrap();
            open(|| std::fs::rename(&next, &file)).unwrap();
        }
        answer
    }
    fn change(&self, what: &str, to: impl FnOnce(&World) -> Layout) -> Result<(), i32> {
        if self.who == "second" {
            std::thread::sleep(Duration::from_millis(self.world(|w| w.slow)));
        }
        self.world(|w| {
            if w.refuses > 0 {
                w.refuses -= 1;
                return Err(5);
            }
            if w.refuses_tether && self.who == "tether" {
                return Err(5);
            }
            let mut to = to(w);
            if w.drifts && what.contains("1194") {
                for m in &mut to {
                    (m.rate, m.scaling) = (60_000, 4);
                }
            }
            if w.beside && to[1].height == 1440 {
                to[1].region = [2, 2, 2558, 1438];
            }
            if w.stuck_rate {
                to[0].rate = 59_000;
            }
            if w.other_main {
                (to[0].x, to[1].x) = (0, 2560);
            }
            for (was, is) in w.now.iter().zip(&to).filter(|(was, is)| (was.width, was.height) != (is.width, is.height))
            {
                if let Some(look) = w.looks.iter_mut().find(|l| l.key == was.key && is.key == was.key) {
                    (look.percent, look.hdr) = (Some(100), look.hdr.map(|_| false));
                }
            }
            w.now = to;
            w.done.push(format!("{}: {what}", self.who));
            // Windows moves up what no longer fits.
            let lowest = w.now.iter().map(|m| m.y + m.height).min().unwrap();
            for window in &mut w.windows {
                let over = (window.place[3] - lowest).max(0);
                window.place[1] -= over;
                window.place[3] -= over;
            }
            Ok(())
        })
    }
}

fn takes(world: &World, layout: &Layout) -> bool {
    layout.len() == world.now.len()
        && layout.iter().any(|m| (m.x, m.y) == (0, 0))
        && layout.iter().all(|m| {
            let size = Size { key: m.key.clone(), width: m.width, height: m.height };
            let is = |o: &Mode| (o.width, o.height) == (m.width, m.height);
            (m.width, m.height) == m.signal
                || world.listed.contains(&size)
                || (world.modes.iter().any(is) && !world.sizes_refused)
        })
}

impl Display for Pretend {
    fn now(&self) -> Option<Layout> {
        Some(self.world(|w| w.now.clone()))
    }
    fn saved(&self) -> Option<Layout> {
        self.world(|w| (!w.untold).then(|| w.saved.clone()))
    }
    fn takes(&self, layout: &Layout) -> bool {
        self.world(|w| takes(w, layout))
    }
    fn set(&self, layout: &Layout, saved: bool) -> Result<(), i32> {
        if !self.takes(layout) {
            return Err(31);
        }
        let sizes: Vec<String> = layout.iter().map(|m| format!("{} {}x{}", m.key, m.width, m.height)).collect();
        self.change(&format!("{}{}", sizes.join(", "), if saved { ", saved" } else { "" }), |w| {
            let mut now = layout.clone();
            if let Some((width, height)) = w.lands_on {
                (now[1].width, now[1].height) = (width, height);
            }
            now
        })?;
        if saved {
            self.world(|w| w.saved = layout.clone());
        }
        while self.who == "second" && self.world(|w| w.hangs_on_set) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }
    fn set_saved(&self) -> Result<(), i32> {
        self.change("what is saved", |w| w.saved.clone())
    }
    fn looks(&self) -> Vec<Look> {
        if self.who == "second" && self.world(|w| w.reads.is_some()) {
            while self.world(|w| {
                w.stands = w.reads == Some(0);
                w.stands
            }) {
                std::thread::sleep(Duration::from_millis(5));
            }
            self.world(|w| w.reads = w.reads.map(|left| left - 1));
        }
        self.world(|w| w.looks.iter().filter(|l| w.now.iter().any(|m| m.key == l.key)).cloned().collect())
    }
    fn set_percent(&self, key: &str, percent: u16) -> bool {
        self.world(|w| {
            let may = !w.keeps_scale;
            if let Some(look) = w.looks.iter_mut().find(|l| l.key == key && may) {
                look.percent = Some(percent);
            }
            may
        })
    }
    fn set_hdr(&self, key: &str, on: bool) -> bool {
        self.world(|w| {
            let may = !w.keeps_hdr;
            w.looks.iter_mut().find(|l| l.key == key && may).map(|l| l.hdr = Some(on)).is_some()
        })
    }
    fn driver(&self) -> u64 {
        self.world(|w| w.driver)
    }
    fn modes(&self, _key: &str) -> Vec<Mode> {
        self.world(|w| w.modes.clone())
    }
    fn own_size(&self, _key: &str) -> Option<(i32, i32)> {
        Some((2560, 1440))
    }
    fn name(&self, key: &str) -> Option<String> {
        Some(format!("The {key} one"))
    }
    fn full_screen(&self) -> Filled {
        self.world(|w| match (w.full_screen, w.window) {
            (true, _) => Filled::Owned,
            (_, true) => Filled::Window,
            _ => Filled::No,
        })
    }
    fn windows(&self) -> Vec<Placed> {
        self.world(|w| w.windows.clone())
    }
    fn move_window(&self, to: &Placed) {
        self.world(|w| {
            for window in w.windows.iter_mut().filter(|o| o.window == to.window) {
                *window = *to;
            }
        });
    }
}

impl Sizes for Pretend {
    fn listed(&self, size: &Size) -> Result<bool, Refused> {
        self.world(|w| match (w.takes_none, w.fails_early) {
            (false, false) => Ok(w.foreign.contains(size) || w.listed.contains(size)),
            (never, _) => Err(Refused { why: "not here".into(), reached: false, never }),
        })
    }
    fn add(&self, size: &Size) -> Result<(), Refused> {
        while self.world(|w| w.hangs) {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.world(|w| {
            w.done.push(format!("{}: add {}x{}", self.who, size.width, size.height));
            if !w.unlisted {
                w.listed.push(size.clone());
            }
            if w.moves_on_add {
                w.now[0].rate = 60_000;
            }
            if let Some((width, height)) = w.switches_on_add {
                w.now[1] = Monitor { width, height, ..w.now[1].clone() };
                if w.saves {
                    w.saved = w.now.clone();
                }
            }
        });
        while self.world(|w| w.hangs_after) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }
    fn remove(&self, size: &Size) -> bool {
        self.world(|w| {
            w.done.push(format!("{}: remove {}x{}", self.who, size.width, size.height));
            if !w.keeps {
                w.listed.retain(|s| s != size);
            }
            if let Some((width, height)) = w.switches_on_remove {
                w.now[1] = Monitor { width, height, ..w.now[1].clone() };
                w.looks[1].percent = Some(100);
                if w.saves {
                    w.saved = w.now.clone();
                }
            }
            !w.listed.contains(size)
        })
    }
}

/// This test program again, as another process of the pretend PC.
fn process(role: &str, dir: &Path) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["another_process", "--exact", "--nocapture", "--test-threads=1"]);
    command.env("SHAPE_ROLE", role).env("SHAPE_DIR", dir);
    command
}

/// No test by itself: what [`process`] starts.
#[test]
fn another_process() {
    let (Ok(role), Some(dir)) = (std::env::var("SHAPE_ROLE"), std::env::var_os("SHAPE_DIR")) else { return };
    let dir = PathBuf::from(dir);
    // Whatever goes wrong in a test, nothing of it stays.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(60));
        std::process::exit(3);
    });
    if role == "guard" {
        // Windows lets go of it when this process has ended, however it does: see [`alive`].
        let lives = std::fs::File::create(lives(&dir, std::process::id())).unwrap();
        lives.lock().unwrap();
        open(|| std::fs::write(dir.join("guard"), std::process::id().to_string())).unwrap();
        let screens = Pretend { dir, who: "second" };
        let short = Duration::from_millis(40);
        let waits = Waits { listed: Duration::from_millis(200), settle: short, retry: short };
        std::process::exit(guard(&screens, &screens, std::io::stdin(), std::io::stdout(), waits));
    }
    // Tether itself, holding a monitor until it is killed.
    let shaper = shaper(&dir, "tether", options(Arc::new(Instant::now)), |_| {});
    let size = role == "tether with a size";
    let over = (role == "tether for the gamepad").then_some(true);
    let shape = if role == "tether for a standing tablet" { STANDS } else { PHONE };
    let (now, lease) = shaper.ask(MAIN, if size { Wish::Size(SIZE) } else { shape.into() }, over);
    let is = if size || over.is_some() { ShapeNow::Matched } else { ShapeNow::Trial };
    assert_eq!((now, lease.is_some()), (is, true));
    println!("held");
    std::io::stdout().flush().unwrap();
    std::thread::sleep(Duration::from_secs(60));
}

fn options(clock: Arc<dyn Fn() -> Instant + Send + Sync>) -> Options {
    let retry = Duration::from_millis(40);
    Options { step: Duration::from_millis(5), retry, pause: Duration::ZERO, clock, ..Options::default() }
}

fn shaper(dir: &Path, who: &'static str, options: Options, told: impl Fn(Told) + Send + Sync + 'static) -> Shaper {
    let screens = Arc::new(Pretend { dir: dir.into(), who });
    let (for_guard, launches) = (dir.to_path_buf(), dir.join("launches"));
    let launch = move || {
        open(|| std::fs::OpenOptions::new().create(true).append(true).open(&launches))?.write_all(b"x")?;
        Ok(process("guard", &for_guard))
    };
    Shaper::new(screens, launch, told, dir.join("shape.json"), options)
}

struct Rig {
    dir: tempfile::TempDir,
    screens: Pretend,
    shaper: Shaper,
    now: Arc<Mutex<Instant>>,
    /// Whether a thread has looked at the pretend clock since it last moved.
    looked: Arc<AtomicBool>,
    /// What the bar at the PC was told.
    bar: Arc<Mutex<Vec<Told>>>,
}

fn rig() -> Rig {
    rig_with(|_| {})
}

fn rig_with(change: impl FnOnce(&mut World)) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    // By key, as the screens tell them.
    let now = vec![monitor("left", -2560, 1440), monitor("main", 0, 1440)];
    let mut world = World {
        saved: now.clone(),
        now,
        listed: vec![],
        unlisted: false,
        foreign: vec![],
        looks: vec![
            Look { key: "left".into(), percent: Some(150), hdr: None },
            Look { key: "main".into(), percent: Some(125), hdr: Some(true) },
        ],
        keeps_scale: false,
        takes_none: false,
        fails_early: false,
        driver: 1,
        full_screen: false,
        window: false,
        windows: vec![],
        refuses: 0,
        hangs: false,
        keeps: false,
        moves_on_add: false,
        switches_on_add: None,
        hangs_after: false,
        switches_on_remove: None,
        hangs_on_set: false,
        drifts: false,
        stuck_rate: false,
        untold: false,
        beside: false,
        saves: false,
        refuses_tether: false,
        lands_on: None,
        slow: 0,
        modes: vec![],
        sizes_refused: false,
        keeps_hdr: false,
        other_main: false,
        reads: None,
        stands: false,
        done: vec![],
    };
    change(&mut world);
    std::fs::write(dir.path().join("world.json"), serde_json::to_vec(&world).unwrap()).unwrap();
    let (now, looked) = (Arc::new(Mutex::new(Instant::now())), Arc::default());
    let bar = Arc::new(Mutex::new(vec![]));
    let told = bar.clone();
    let shaper = shaper(dir.path(), "tether", options(clock(&now, &looked)), move |how| {
        told.lock().unwrap().push(how);
    });
    let screens = Pretend { dir: dir.path().into(), who: "person" };
    Rig { dir, screens, shaper, now, looked, bar }
}

/// The pretend clock, for a shaper.
fn clock(now: &Arc<Mutex<Instant>>, looked: &Arc<AtomicBool>) -> Arc<dyn Fn() -> Instant + Send + Sync> {
    let (now, looked) = (now.clone(), looked.clone());
    Arc::new(move || {
        let now = now.lock().unwrap();
        looked.store(true, Ordering::SeqCst);
        *now
    })
}

/// The size is there and was kept before, as from the second time on.
fn kept_rig() -> Rig {
    let rig = rig();
    drop(rig.want());
    assert!(rig.shaper.keep(true));
    rig.pass(3_000);
    rig.until_back();
    rig.screens.world(|w| w.done.clear());
    rig
}

impl Rig {
    fn bar(&self) -> Told {
        self.bar.lock().unwrap().last().copied().unwrap_or(Told::Own)
    }
    /// Nothing is left running, whatever the screens are like.
    fn until_quiet(&self) {
        self.until("quiet", || self.shaper.runs() == (false, 0));
    }
    fn want(&self) -> Lease {
        let (now, lease) = self.shaper.want(MAIN, PHONE);
        assert!(matches!(now, ShapeNow::Matched | ShapeNow::Trial), "{now:?}");
        lease.unwrap()
    }
    fn size(&self, key: &str) -> (i32, i32) {
        self.screens.world(|w| w.now.iter().find(|m| m.key == key).map(|m| (m.width, m.height)).unwrap())
    }
    fn matched(&self) -> bool {
        self.size("main") == (2560, 1194)
    }
    fn done(&self) -> Vec<String> {
        self.screens.world(|w| w.done.clone())
    }
    fn clock(&self) -> Arc<dyn Fn() -> Instant + Send + Sync> {
        clock(&self.now, &self.looked)
    }
    /// Time on the pretend clock; the thread that looks at it is given a moment.
    fn pass(&self, millis: u64) {
        self.pass_for(&self.shaper, millis);
    }
    /// The same for another one with this clock. What it was time to try once more has been tried
    /// when this returns, however busy the PC is: whatever a test does next would meet it halfway.
    fn pass_for(&self, shaper: &Shaper, millis: u64) {
        {
            let mut now = self.now.lock().unwrap();
            self.looked.store(false, Ordering::SeqCst);
            *now += Duration::from_millis(millis);
        }
        std::thread::sleep(Duration::from_millis(60));
        self.until("looked at the clock", || self.looked.load(Ordering::SeqCst) || !shaper.asks().1);
        // Whoever tries has the state from that look until the next time is set.
        shaper.runs();
    }
    /// Hours pass until nothing is tried again any more. How many.
    fn until_given_up(&self, shaper: &Shaper) -> u32 {
        for hours in 1..200 {
            self.pass_for(shaper, 3_600_000);
            if !shaper.asks().1 {
                return hours;
            }
        }
        panic!("still tried: {:?}", self.done());
    }
    fn until(&self, what: &str, is: impl Fn() -> bool) {
        let start = Instant::now();
        while !is() {
            assert!(start.elapsed() < Duration::from_secs(40), "not {what}: {:?}", self.done());
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    /// Windows is done with the change, and what is chosen from now on is a person's.
    fn until_noted(&self) {
        self.until("noted", || !self.record().contains("\"settled_looks\":[]"));
    }
    /// Back, and nothing is left running.
    fn until_back(&self) {
        self.until("back", || !self.matched());
        self.until("quiet", || self.shaper.runs() == (false, 0));
        assert_eq!(self.bar(), Told::Own, "the bar offers it no more");
        self.until("the second process gone", || !self.alive(self.guard()));
        assert!(!self.record().contains("\"before\""), "nothing left to put back is noted");
    }
    fn guard(&self) -> u32 {
        std::fs::read_to_string(self.dir.path().join("guard")).unwrap().parse().unwrap()
    }
    /// Whether that second process is there. Not asked by its number alone: a busy PC soon gives
    /// that to another process.
    fn alive(&self, process: u32) -> bool {
        open(|| std::fs::File::open(lives(self.dir.path(), process)))
            .is_ok_and(|lives| matches!(lives.try_lock(), Err(std::fs::TryLockError::WouldBlock)))
    }
    fn launches(&self) -> usize {
        std::fs::read(self.dir.path().join("launches")).map_or(0, |b| b.len())
    }
    fn record(&self) -> String {
        loop {
            match std::fs::read_to_string(self.dir.path().join("shape.json")) {
                Ok(note) => return note.split_whitespace().collect(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return String::new(),
                // A virus scanner may have it just then.
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }
}

fn kill(process: u32) {
    let mut command = if cfg!(windows) {
        let mut c = Command::new("taskkill");
        c.args(["/F", "/PID", &process.to_string()]);
        c
    } else {
        let mut c = Command::new("kill");
        c.args(["-9", &process.to_string()]);
        c
    };
    assert!(command.stdout(Stdio::null()).status().unwrap().success());
}

/// The file that a second process has locked for as long as it lives.
fn lives(dir: &Path, process: u32) -> PathBuf {
    dir.join(format!("lives-{process}"))
}

/// Much less than the second process is waited for when it says nothing (`Options::answer`), and
/// enough for a busy PC.
const AT_ONCE: Duration = Duration::from_secs(8);

#[test]
fn the_monitor_takes_the_shape_before_the_picture_and_goes_back_three_seconds_after_it() {
    let rig = kept_rig();
    let (now, lease) = rig.shaper.want(MAIN, PHONE);
    assert_eq!(now, ShapeNow::Matched);
    assert!(rig.matched(), "it is done when the answer comes");
    assert_eq!(rig.size("left"), (2560, 1440));
    assert_eq!(rig.bar(), Told::Shaped);
    let lease = lease.unwrap();
    assert_eq!(lease.shape(), Some(ShapeNow::Matched));
    rig.pass(3_600_000);
    assert!(rig.matched(), "it stays for as long as the phone watches");
    drop(lease);
    rig.pass(2_900);
    assert!(rig.matched());
    rig.pass(100);
    rig.until_back();
    assert_eq!(rig.done(), ["second: left 2560x1440, main 2560x1194", "second: what is saved"]);
}

#[test]
fn a_new_quality_or_a_turn_of_the_phone_does_not_flicker() {
    let rig = kept_rig();
    let first = rig.want();
    drop(first);
    rig.pass(2_000);
    let second = rig.want();
    rig.pass(10_000);
    assert!(rig.matched());
    // The next one may come before the last one is over, and the phone may be held upright.
    let upright = PhoneShape { width: 1440, height: 3088, upright: false };
    let third = rig.shaper.want(MAIN, upright).1.unwrap();
    drop(second);
    rig.pass(10_000);
    assert!(rig.matched());
    assert_eq!(rig.done().len(), 1, "changed once");
    drop(third);
    rig.pass(3_000);
    rig.until_back();
}

#[test]
fn another_screen_puts_the_first_one_back() {
    let rig = kept_rig();
    let main = rig.want();
    let (now, left) = rig.shaper.want(LEFT, PHONE);
    assert_eq!(now, ShapeNow::Trial, "each monitor is tried by itself");
    assert_eq!((rig.size("main"), rig.size("left")), ((2560, 1440), (2560, 1194)));
    // The first viewing is over later and has no say in it any more.
    assert_eq!(main.shape(), None);
    drop(main);
    rig.pass(5_000);
    assert_eq!(rig.size("left"), (2560, 1194));
    drop(left);
    rig.pass(3_000);
    rig.until("back", || rig.size("left") == (2560, 1440));
}

#[test]
fn a_shape_that_is_new_goes_back_after_fifteen_seconds_unless_it_is_kept() {
    let rig = rig();
    let (now, lease) = rig.shaper.want(MAIN, PHONE);
    let lease = lease.unwrap();
    assert_eq!(now, ShapeNow::Trial);
    rig.pass(14_900);
    assert!(rig.matched());
    // Another quality meanwhile does not begin it again.
    let (now, second) = rig.shaper.want(MAIN, PHONE);
    assert_eq!(now, ShapeNow::Trial);
    rig.pass(100);
    rig.until_back();
    assert_eq!((lease.shape(), second.unwrap().shape()), (None, None));
    assert!(!rig.shaper.keep(true), "too late");

    // Nobody has said that it looks right: it is not in the driver's list either.
    assert!(rig.screens.world(|w| w.listed.is_empty()) && !rig.shaper.has_sizes());
    let (now, lease) = rig.shaper.want(MAIN, PHONE);
    assert_eq!(now, ShapeNow::Trial);
    assert!(rig.shaper.keep(true));
    assert_eq!(lease.as_ref().unwrap().shape(), Some(ShapeNow::Matched));
    rig.pass(100_000);
    assert!(rig.matched());
    drop(lease);
    rig.pass(3_000);
    rig.until_back();
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Matched);
    assert_eq!(rig.done().iter().filter(|d| d.contains("add")).count(), 2);
}

#[test]
fn back_on_the_phone_or_on_the_bar_is_at_once() {
    let rig = rig();
    let lease = rig.want();
    assert!(rig.shaper.keep(false));
    assert!(!rig.matched());
    rig.until_back();
    drop(lease);
    let lease = rig.want();
    rig.shaper.back();
    assert!(!rig.matched());
    assert_eq!(lease.shape(), None);
    rig.until_back();
    // With nothing to put back, nothing happens.
    let done = rig.done();
    rig.shaper.back();
    drop(lease);
    assert_eq!((rig.done(), rig.launches()), (done, 2));
}

#[test]
fn a_size_dropped_by_the_driver_is_added_again_and_on_trial() {
    let rig = kept_rig();
    rig.screens.world(|w| w.listed.clear());
    let (now, _lease) = rig.shaper.want(MAIN, PHONE);
    assert_eq!(now, ShapeNow::Trial);
    assert_eq!(rig.done()[0], "second: add 2560x1194");
}

fn tether_that_holds(rig: &Rig) -> Child {
    let tether = tether_as("tether", rig);
    assert!(rig.matched());
    tether
}

fn tether_as(role: &str, rig: &Rig) -> Child {
    let mut tether = process(role, rig.dir.path()).stdout(Stdio::piped()).spawn().unwrap();
    let out = tether.stdout.take().unwrap();
    let lines = std::io::BufRead::lines(std::io::BufReader::new(out));
    assert!(lines.map_while(Result::ok).any(|l| l.ends_with("held")));
    tether
}

#[test]
fn if_tether_is_killed_the_second_process_puts_it_back_at_once() {
    let rig = rig();
    let mut tether = tether_that_holds(&rig);
    let guard = rig.guard();
    tether.kill().unwrap();
    tether.wait().unwrap();
    let from = Instant::now();
    rig.until("back", || !rig.matched());
    assert!(from.elapsed() < AT_ONCE, "{:?}", from.elapsed());
    rig.until("the second process gone", || !rig.alive(guard));
    assert_eq!(rig.done().last().unwrap(), "second: what is saved");
}

#[test]
fn if_the_second_process_is_killed_tether_puts_it_back_at_once() {
    let rig = kept_rig();
    let lease = rig.want();
    kill(rig.guard());
    let from = Instant::now();
    rig.until("back", || !rig.matched());
    assert!(from.elapsed() < AT_ONCE, "{:?}", from.elapsed());
    rig.until_back();
    assert_eq!(rig.done().last().unwrap(), "tether: what is saved");
    assert_eq!(lease.shape(), None);
    // And the next time works as before.
    drop(lease);
    let _lease = rig.want();
    assert!(rig.matched());
}

#[test]
fn if_both_are_killed_tethers_next_start_puts_it_back() {
    both_are_killed(false);
}

/// The other one was quick enough to try once, and Windows refused.
#[test]
fn if_both_are_killed_after_a_try_the_next_start_does_the_same() {
    both_are_killed(true);
}

fn both_are_killed(tried: bool) {
    let rig = rig();
    let mut tether = tether_that_holds(&rig);
    // One of them always outlives the other for a moment: it cannot do anything in it.
    rig.screens.world(|w| w.refuses = u32::MAX);
    kill(rig.guard());
    if tried {
        rig.until("tried", || rig.record().contains("\"begun\":true"));
    }
    tether.kill().unwrap();
    tether.wait().unwrap();
    rig.screens.world(|w| w.refuses = 0);
    std::thread::sleep(Duration::from_millis(300));
    assert!(rig.matched(), "nobody is left to put it back");
    assert!(rig.record().contains("\"before\""));
    let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
    assert!(!rig.matched());
    assert_eq!(rig.done().last().unwrap(), "next: what is saved");
    assert_eq!(next.runs(), (false, 0));
    assert!(!rig.record().contains("\"before\""));
}

/// The note of a monitor that is held, as both processes leave it when they are killed.
fn left_behind(rig: &Rig) {
    let lease = rig.want();
    let note = rig.record();
    assert!(note.contains("\"before\""));
    std::mem::forget(lease);
    rig.shaper.back();
    std::fs::write(rig.dir.path().join("shape.json"), note).unwrap();
}

#[test]
fn a_note_left_behind_puts_the_monitor_back_only_if_it_still_has_that_shape() {
    let rig = kept_rig();
    left_behind(&rig);
    rig.screens.world(|w| {
        w.now[1] = monitor("main", 0, 1194);
        w.done.clear();
    });
    shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
    assert_eq!((rig.matched(), rig.done()), (false, vec!["next: what is saved".to_string()]));

    // After a restart of the PC the monitor is normal by itself.
    left_behind(&rig);
    rig.screens.world(|w| w.done.clear());
    shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
    assert!(rig.done().is_empty(), "{:?}", rig.done());
    assert!(!rig.record().contains("\"before\""));
}

#[test]
fn a_monitor_changed_at_the_pc_stays_as_it_was_set() {
    let rig = kept_rig();
    let lease = rig.want();
    rig.screens.world(|w| {
        w.now[1] = Monitor { width: 1920, height: 1080, ..monitor("main", 0, 1440) };
        w.saved = w.now.clone();
    });
    // The picture comes in another size: that is when Tether looks.
    lease.look();
    assert_eq!(lease.shape(), None);
    rig.until_back();
    assert_eq!(rig.size("main"), (1920, 1080));
    // Nobody looked: it is seen when it would go back.
    rig.screens.world(|w| {
        w.now = vec![monitor("left", -2560, 1440), monitor("main", 0, 1440)];
        w.saved = w.now.clone();
    });
    drop(lease);
    let lease = rig.want();
    rig.screens.world(|w| {
        w.now[1] = Monitor { width: 1920, height: 1080, ..monitor("main", 0, 1440) };
        w.saved = w.now.clone();
    });
    drop(lease);
    rig.pass(3_000);
    rig.until_back();
    assert_eq!(rig.size("main"), (1920, 1080));
}

#[test]
fn looking_changes_nothing_while_the_monitor_is_as_tether_set_it() {
    let rig = kept_rig();
    let lease = rig.want();
    lease.look();
    assert_eq!(lease.shape(), Some(ShapeNow::Matched));
    assert!(rig.matched());
}

#[test]
fn what_someone_changed_on_another_monitor_stays_and_windows_does_not_keep_the_shape() {
    let rig = kept_rig();
    let lease = rig.want();
    // In Windows' settings: they save everything as it is, the phone's shape with it.
    rig.screens.world(|w| {
        w.now[0] = Monitor { rate: 60_000, ..monitor("left", -2560, 1440) };
        w.saved = w.now.clone();
    });
    drop(lease);
    rig.pass(3_000);
    rig.until_back();
    let both = vec![Monitor { rate: 60_000, ..monitor("left", -2560, 1440) }, monitor("main", 0, 1440)];
    rig.screens.world(|w| assert_eq!((&w.now, &w.saved), (&both, &both)));
}

#[test]
fn an_unplugged_monitor_is_let_go() {
    let rig = kept_rig();
    let lease = rig.want();
    rig.screens.world(|w| w.now = vec![Monitor { key: "left".into(), ..monitor("left", 0, 1440) }]);
    lease.look();
    assert_eq!(lease.shape(), None);
    rig.until("quiet", || rig.shaper.runs() == (false, 0));
    assert_eq!(rig.done().len(), 1, "nothing was put back: {:?}", rig.done());
}

/// The main monitor is switched off, and Windows does not see it any more.
fn unplug(rig: &Rig) {
    rig.screens.world(|w| {
        w.now = vec![monitor("left", 0, 1440)];
        w.saved = w.now.clone();
    });
}

/// It is there again as Windows has it saved, with the scale and the HDR it was left with.
fn plug_in(rig: &Rig) {
    rig.screens.world(|w| {
        w.now = vec![monitor("left", -2560, 1440), monitor("main", 0, 1440)];
        w.saved = w.now.clone();
    });
}

/// I3: with the size went the scale and the HDR, and only the size comes back by itself.
#[test]
fn a_monitor_that_was_away_at_the_end_gets_its_scale_and_hdr_when_it_is_there_again() {
    let away = |rig: &Rig| {
        let before = all_of_it(rig);
        let lease = rig.resize(SIZE);
        rig.until_noted();
        unplug(rig);
        lease.look();
        drop(lease);
        rig.until_quiet();
        assert_eq!((rig.bar(), rig.shaper.waits()), (Told::Own, true), "there is nothing to be done about it now");
        before
    };
    // Windows says that the screens changed: first for something else.
    let rig = sized_rig(|_| {});
    let before = away(&rig);
    rig.shaper.look_again();
    assert!(rig.shaper.waits());
    plug_in(&rig);
    assert_ne!(all_of_it(&rig), before);
    rig.shaper.look_again();
    rig.until("back", || all_of_it(&rig) == before);
    rig.until_back();
    assert!(!rig.shaper.waits());
    assert_eq!(rig.done().len(), 1, "no screen was changed for it: {:?}", rig.done());
    // Or nobody heard of it: the next viewing sees it, and one of another screen before does not
    // lose it.
    let before = away(&rig);
    let other = rig.shaper.want(MAIN, SIZE).1.unwrap();
    assert_eq!(rig.size("left"), (1920, 1080));
    drop(other);
    rig.pass(3_000);
    rig.until("back", || rig.size("left") == (2560, 1440));
    rig.until_quiet();
    plug_in(&rig);
    drop(rig.resize(SIZE));
    rig.pass(3_000);
    rig.until_own();
    assert_eq!(all_of_it(&rig), before);
    // Or it is there at the next start only.
    let before = away(&rig);
    plug_in(&rig);
    let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
    rig.until("back", || all_of_it(&rig) == before);
    rig.until("quiet", || next.runs() == (false, 0));
    assert!(!rig.record().contains("\"before\""));
    // N3: what was chosen since stays, and a game is not disturbed.
    let rig = sized_rig(|_| {});
    away(&rig);
    plug_in(&rig);
    rig.screens.world(|w| (w.full_screen, w.looks[1].percent, w.looks[1].hdr) = (true, Some(175), Some(false)));
    let is = all_of_it(&rig);
    rig.shaper.look_again();
    assert_eq!((all_of_it(&rig), rig.shaper.waits(), rig.bar()), (is, true, Told::Own));
    rig.screens.world(|w| w.full_screen = false);
    rig.shaper.look_again();
    rig.until_back();
    let main = rig.screens.world(|w| w.looks[1].clone());
    assert_eq!((main.percent, main.hdr), (Some(175), Some(true)));
}

/// I3: the same when Tether is gone and the second process finds no monitor.
#[test]
fn a_monitor_that_was_away_when_tether_was_killed_is_settled_at_the_next_start() {
    let rig = sized_rig(|_| {});
    let before = all_of_it(&rig);
    let mut tether = process("tether with a size", rig.dir.path()).stdout(Stdio::piped()).spawn().unwrap();
    let lines = std::io::BufRead::lines(std::io::BufReader::new(tether.stdout.take().unwrap()));
    assert!(lines.map_while(Result::ok).any(|l| l.ends_with("held")));
    rig.until_noted();
    unplug(&rig);
    let guard = rig.guard();
    tether.kill().unwrap();
    tether.wait().unwrap();
    rig.until("the second process gone", || !rig.alive(guard));
    // Off at this start as well.
    let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
    rig.until("quiet", || next.runs() == (false, 0));
    assert!(next.waits());
    plug_in(&rig);
    let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
    rig.until("back", || all_of_it(&rig) == before);
    rig.until("quiet", || next.runs() == (false, 0));
    assert!(!next.waits() && !rig.record().contains("\"before\""));
}

#[test]
fn a_game_in_full_screen_is_left_alone() {
    let rig = rig_with(|w| w.full_screen = true);
    let (now, lease) = rig.shaper.want(MAIN, PHONE);
    assert_eq!((now, lease.is_none()), (ShapeNow::Busy, true));
    assert_eq!((rig.done().len(), rig.launches(), rig.shaper.has_sizes()), (0, 0, false));
}

#[test]
fn a_size_windows_does_not_list_is_taken_away_again() {
    let rig = rig_with(|w| w.unlisted = true);
    let (now, lease) = rig.shaper.want(MAIN, PHONE);
    assert_eq!((now, lease.is_none()), (ShapeNow::Failed, true));
    assert_eq!(rig.done(), ["second: add 2560x1194", "second: remove 2560x1194"]);
    assert!(!rig.shaper.has_sizes());
    rig.until("quiet", || rig.shaper.runs() == (false, 0));
}

#[test]
fn a_size_that_was_added_for_nothing_and_stays_is_not_forgotten() {
    let rig = rig_with(|w| (w.moves_on_add, w.keeps) = (true, true));
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    assert!(rig.shaper.has_sizes(), "it can still be taken away: {:?}", rig.done());
    // The same, where taking it away works.
    let rig = rig_with(|w| w.moves_on_add = true);
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    assert_eq!(rig.done(), ["second: add 2560x1194", "second: what is saved", "second: remove 2560x1194"]);
    assert!(!rig.shaper.has_sizes() && rig.screens.world(|w| w.listed.is_empty()));
}

#[test]
fn a_driver_that_does_not_answer_is_given_up() {
    let rig = rig_with(|w| w.hangs = true);
    let clock: Arc<dyn Fn() -> Instant + Send + Sync> = Arc::new(Instant::now);
    let impatient = Options { answer: Duration::from_secs(8), ..options(clock) };
    let shaper = shaper(rig.dir.path(), "tether", impatient, |_| {});
    assert_eq!(shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    rig.until("the second process gone", || !rig.alive(rig.guard()));
    // It may have been added all the same: another process takes it away, and until that has
    // worked it is noted.
    rig.until("taken away", || rig.done() == ["second: remove 2560x1194"] && !shaper.has_sizes());
    rig.screens.world(|w| w.keeps = true);
    assert_eq!(shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    rig.screens.world(|w| w.hangs = false);
    rig.until("quiet", || shaper.runs() == (false, 0));
}

#[test]
fn if_windows_refuses_the_change_nothing_is_held() {
    let rig = kept_rig();
    rig.screens.world(|w| w.refuses = 1);
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    rig.until_back();
}

#[test]
fn if_windows_refuses_to_go_back_it_is_tried_until_it_works() {
    let rig = kept_rig();
    let lease = rig.want();
    rig.screens.world(|w| w.refuses = 7);
    drop(lease);
    rig.pass(3_000);
    rig.until_back();
    // The same without the second process.
    let _lease = rig.want();
    rig.screens.world(|w| w.refuses = 7);
    kill(rig.guard());
    rig.until_back();
}

#[test]
fn windows_go_back_where_they_were_unless_someone_moved_them() {
    let low = |window| Placed { window, process: 7, place: [100, 900, 900, 1400] };
    let high = Placed { window: 3, process: 7, place: [0, 0, 500, 500] };
    let rig = rig_with(|w| w.windows = vec![low(1), low(2), high]);
    let lease = rig.want();
    rig.until("they are at rest", || rig.screens.world(|w| w.windows[0].place) == [100, 694, 900, 1194]);
    // The second process has a look when they are.
    rig.until_noted();
    let mine = [0, 0, 800, 500];
    rig.screens.world(|w| w.windows[1].place = mine);
    rig.shaper.keep(false);
    drop(lease);
    rig.until_back();
    rig.screens.world(|w| assert_eq!(w.windows, [low(1), Placed { place: mine, ..low(2) }, high]));
}

#[test]
fn a_monitor_that_has_the_shape_or_cannot_take_it_is_not_touched() {
    let rig = rig();
    let same = PhoneShape { width: 1920, height: 1080, upright: false };
    let (now, lease) = rig.shaper.want(MAIN, same);
    assert_eq!((now, lease.is_none()), (ShapeNow::Matched, true));
    assert_eq!(rig.shaper.want((5, 5), PHONE).0, ShapeNow::Failed);
    assert_eq!(rig.shaper.want(MAIN, PhoneShape { width: 100, height: 100, upright: false }).0, ShapeNow::Failed);
    rig.screens.world(|w| w.now[1].able = false);
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    assert_eq!((rig.done().len(), rig.launches()), (0, 0));
}

#[test]
fn forgetting_takes_away_only_what_tether_added() {
    let by_hand = Size { key: "left".into(), width: 2560, height: 1194 };
    let rig = rig_with(|w| w.listed = vec![by_hand.clone()]);
    drop(rig.shaper.want(LEFT, PHONE));
    assert!(!rig.shaper.has_sizes());
    let _lease = rig.want();
    assert!(rig.shaper.keep(true) && rig.shaper.has_sizes());
    // Also while it is in use: back first.
    assert!(rig.shaper.forget());
    rig.until_back();
    assert_eq!(rig.screens.world(|w| w.listed.clone()), [by_hand]);
    assert!(!rig.shaper.has_sizes());
    // Everyone is on trial again.
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Trial);
    // One that cannot be taken away is not forgotten.
    rig.screens.world(|w| w.keeps = true);
    assert!(!rig.shaper.forget() && rig.shaper.has_sizes());
}

/// I1.
#[test]
fn a_monitor_that_adding_a_size_has_changed_goes_back() {
    let rig = rig_with(|w| w.switches_on_add = Some((1280, 720)));
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    rig.until("as before", || rig.screens.world(|w| w.now == w.saved));
}

#[test]
fn a_driver_that_changes_the_monitor_and_hangs_does_not_keep_it() {
    let rig = rig_with(|w| (w.switches_on_add, w.hangs_after) = (Some((1280, 720)), true));
    let clock: Arc<dyn Fn() -> Instant + Send + Sync> = Arc::new(Instant::now);
    let impatient = Options { answer: Duration::from_secs(8), ..options(clock) };
    let shaper = shaper(rig.dir.path(), "tether", impatient, |_| {});
    assert_eq!(shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    rig.until("as before", || rig.screens.world(|w| w.now == w.saved));
}

#[test]
fn a_driver_that_changes_the_monitor_when_a_size_goes_does_not_keep_it() {
    let rig = rig_with(|w| w.switches_on_remove = Some((1280, 720)));
    let before = all_of_it(&rig);
    // Nobody keeps it, so the size goes right after the monitor is back.
    let _lease = rig.want();
    assert!(rig.shaper.keep(false));
    rig.until_quiet();
    assert!(rig.done().iter().any(|d| d.contains("remove")));
    assert_eq!(all_of_it(&rig), before, "{:?}", rig.done());
    // "Forget phone shapes".
    let lease = rig.want();
    assert!(rig.shaper.keep(true));
    drop(lease);
    rig.pass(3_000);
    rig.until_back();
    assert!(rig.shaper.forget());
    assert_eq!(all_of_it(&rig), before, "{:?}", rig.done());
    // One too many: the oldest makes room first.
    for width in [2000, 2100, 2200, 2300, 2400] {
        let lease = rig.shaper.want(MAIN, PhoneShape { width, height: 1000, upright: false }).1.unwrap();
        assert!(rig.shaper.keep(true));
        drop(lease);
        rig.pass(3_000);
        rig.until_back();
        assert_eq!(all_of_it(&rig), before, "{:?}", rig.done());
    }
    // The size was for nothing.
    rig.screens.world(|w| w.unlisted = true);
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    rig.until_quiet();
    assert_eq!(all_of_it(&rig), before, "{:?}", rig.done());
}

#[test]
fn a_change_that_never_ends_is_put_back_by_tether() {
    let rig = rig_with(|w| w.hangs_on_set = true);
    let before = all_of_it(&rig);
    let clock: Arc<dyn Fn() -> Instant + Send + Sync> = Arc::new(Instant::now);
    let impatient = Options { answer: Duration::from_secs(8), ..options(clock) };
    let shaper = shaper(rig.dir.path(), "tether", impatient, |_| {});
    assert_eq!(shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    rig.until("quiet", || shaper.runs() == (false, 0));
    assert_eq!(all_of_it(&rig), before, "{:?}", rig.done());
    assert!(rig.done().iter().any(|d| d.contains("1194")) && !shaper.has_sizes());
    assert!(!rig.record().contains("\"before\""));
}

/// I2.
#[test]
fn a_monitor_that_lands_on_another_size_goes_back() {
    let rig = rig_with(|w| w.lands_on = Some((1280, 720)));
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    rig.until("as before", || rig.screens.world(|w| w.now == w.saved));
}

/// I3.
#[test]
fn a_change_for_a_while_does_not_make_tether_let_go() {
    let rig = kept_rig();
    let lease = rig.want();
    let ours = rig.screens.world(|w| w.now.clone());
    rig.screens.world(|w| w.now[1] = Monitor { width: 1920, height: 1080, ..monitor("main", 0, 1440) });
    lease.look();
    drop(lease);
    rig.pass(3_000);
    rig.screens.world(|w| w.now = ours);
    rig.until_back();
}

/// Everything Windows can have changed, as the person at the PC would see it.
fn all_of_it(rig: &Rig) -> (Layout, Layout, Vec<Look>, Vec<Placed>) {
    rig.screens.world(|w| (w.now.clone(), w.saved.clone(), w.looks.clone(), w.windows.clone()))
}

/// For a while, by another program: Windows does not save it.
fn for_a_while(rig: &Rig) -> Layout {
    // Not while Windows is still busy with Tether's own change.
    rig.until_noted();
    rig.screens.world(|w| {
        // Windows has a scale of its own for that size.
        w.looks[1].percent = Some(110);
        let own =
            Monitor { width: 1920, height: 1080, signal: (1920, 1080), region: [0, 0, 1920, 1080], ..w.now[1].clone() };
        std::mem::replace(&mut w.now, vec![monitor("left", -2560, 1440), own])
    })
}

/// The owner's rule: when the preview is closed, all of Windows' display settings are as they
/// were. For each way it can be closed: how, what the pretend clock does, and who undid it.
#[test]
fn however_the_preview_is_closed_everything_is_as_before() {
    type Close = fn(&Rig, Lease);
    let ways: [(&str, u64, Close); 9] = [
        // The back gesture, X, the small preview, Fit, the app swiped away, the phone locked
        // and a call all end the viewing on the phone: see MatchPhoneTest there.
        ("the viewing ends", 3_000, |_, lease| drop(lease)),
        ("another screen is chosen that has the phone's shape already", 0, |rig, lease| {
            assert_eq!(
                rig.shaper.want(LEFT, PhoneShape { width: 1920, height: 1080, upright: false }).0,
                ShapeNow::Matched
            );
            drop(lease);
        }),
        ("another screen is chosen", 0, |rig, lease| {
            let other = rig.shaper.want(LEFT, PHONE).1;
            assert!(!rig.matched());
            rig.shaper.keep(false);
            drop((lease, other));
        }),
        ("Back at the trial", 0, |rig, _lease| assert!(rig.shaper.keep(false))),
        ("nobody answers the trial", 15_000, |_, lease| std::mem::forget(lease)),
        ("Put the screen back at the PC, or the switch", 0, |rig, _lease| rig.shaper.back()),
        ("Tether is closed", 0, |rig, lease| {
            rig.shaper.close();
            std::mem::forget(lease);
        }),
        ("the second process is killed", 0, |rig, _lease| {
            kill(rig.guard());
            rig.until("back", || !rig.matched());
        }),
        ("Forget phone shapes", 0, |rig, _lease| assert!(rig.shaper.forget())),
    ];
    for (way, after, close) in ways {
        let window = Placed { window: 1, process: 7, place: [100, 900, 900, 1400] };
        let rig = rig_with(|w| w.windows = vec![window]);
        let before = all_of_it(&rig);
        let lease = rig.want();
        assert_ne!(rig.screens.world(|w| w.looks.clone()), before.2, "Windows has chosen others");
        assert_ne!(rig.screens.world(|w| w.windows.clone()), before.3);
        // Until Tether has seen what Windows made of it.
        rig.until_noted();
        close(&rig, lease);
        if after > 0 {
            rig.pass(after - 100);
            assert!(rig.matched(), "{way}: too early");
            rig.pass(100);
        }
        rig.until(way, || all_of_it(&rig) == before);
        rig.until_back();
        assert_eq!(all_of_it(&rig), before, "{way}");
    }
    // And Tether itself is killed.
    let rig = rig();
    let before = all_of_it(&rig);
    let mut tether = tether_that_holds(&rig);
    tether.kill().unwrap();
    tether.wait().unwrap();
    rig.until("as before", || all_of_it(&rig) == before);
}

#[test]
fn rates_and_scalings_that_changed_with_the_size_come_back() {
    let rig = rig_with(|w| w.drifts = true);
    let before = all_of_it(&rig);
    let lease = rig.want();
    assert!(rig.screens.world(|w| w.now.iter().all(|m| (m.rate, m.scaling) == (60_000, 4))));
    drop(lease);
    rig.pass(3_000);
    rig.until_back();
    assert_eq!(all_of_it(&rig), before, "{:?}", rig.done());
}

/// How often the screens were changed, whoever did it.
fn changes(rig: &Rig) -> usize {
    rig.done().iter().filter(|d| !d.contains(": add") && !d.contains(": remove")).count()
}

/// N1: Tether cannot set a rate, and Windows tells the scalings of its two lists differently.
#[test]
fn a_rate_that_never_returns_holds_up_nothing_else() {
    let window = Placed { window: 1, process: 7, place: [100, 900, 900, 1400] };
    let rig = rig_with(|w| {
        (w.stuck_rate, w.windows) = (true, vec![window]);
        w.now.iter_mut().for_each(|m| m.scaling = 1);
        (w.saved[0].scaling, w.saved[1].scaling) = (4, 3);
    });
    let before = all_of_it(&rig);
    let lease = rig.want();
    assert!(rig.shaper.keep(true));
    rig.until_noted();
    drop(lease);
    let from = changes(&rig);
    rig.pass(3_000);
    rig.until_back();
    let after = all_of_it(&rig);
    assert_eq!((after.2, after.3), (before.2, before.3), "scale, HDR and windows");
    assert_eq!((rig.size("main"), rig.size("left")), ((2560, 1440), (2560, 1440)));
    let screens = rig.done();
    assert!(changes(&rig) - from <= 3, "{screens:?}");
    assert!(!rig.bar.lock().unwrap().contains(&Told::Stuck));
    // Nor does it hold up the next viewing.
    drop(rig.want());
}

#[test]
fn what_windows_does_not_tell_is_not_called_back() {
    let rig = kept_rig();
    let before = all_of_it(&rig);
    let lease = rig.want();
    rig.screens.world(|w| w.untold = true);
    let from = changes(&rig);
    drop(lease);
    rig.pass(3_000);
    rig.until_quiet();
    assert_eq!((all_of_it(&rig), rig.bar()), (before.clone(), Told::Stuck));
    assert_eq!(changes(&rig) - from, 1, "{:?}", rig.done());
    assert!(rig.record().contains("\"before\""));
    rig.screens.world(|w| w.untold = false);
    rig.shaper.back();
    rig.until_quiet();
    assert_eq!((all_of_it(&rig), rig.bar()), (before, Told::Own));
    assert!(!rig.record().contains("\"before\""));
}

#[test]
fn a_picture_that_is_drawn_beside_its_place_holds_up_nothing_else_and_is_said() {
    let rig = kept_rig();
    let before = all_of_it(&rig);
    let lease = rig.want();
    rig.until_noted();
    rig.screens.world(|w| w.beside = true);
    let from = changes(&rig);
    drop(lease);
    rig.pass(3_000);
    rig.until_quiet();
    assert_eq!(all_of_it(&rig).2, before.2, "scale and HDR are back");
    assert_eq!((rig.size("main"), rig.bar()), ((2560, 1440), Told::Stuck));
    assert!(changes(&rig) - from <= 3, "{:?}", rig.done());
}

/// Whatever Windows does with what it is told, it is not told again and again.
#[test]
fn the_screens_are_changed_three_times_at_most_for_one_ending() {
    let rig = kept_rig();
    let lease = rig.want();
    // What Windows has saved is no help either.
    rig.screens.world(|w| (w.lands_on, w.saved[1].region) = (Some((1280, 720)), [1, 1, 2, 2]));
    drop(lease);
    let from = changes(&rig);
    rig.pass(3_000);
    rig.until("given up", || rig.shaper.runs() == (false, 0));
    assert!((1..=3).contains(&(changes(&rig) - from)), "{:?}", rig.done());
}

/// N2: the reviewer's own order.
#[test]
fn what_windows_has_saved_is_looked_at_before_it_is_called_back() {
    let rig = kept_rig();
    let lease = rig.want();
    rig.until_noted();
    // Something is applied in Windows' settings: they save the phone's shape with it.
    rig.screens.world(|w| {
        w.now[0].rate = 60_000;
        w.saved = w.now.clone();
    });
    // A game has the monitor at its own size, and "Put the screen back" is pressed.
    rig.screens.world(|w| (w.now[1], w.full_screen) = (monitor("main", 0, 1440), true));
    rig.shaper.back();
    drop(lease);
    rig.until_back();
    // The game ends, and Windows returns to what it has saved.
    rig.screens.world(|w| (w.now, w.full_screen) = (w.saved.clone(), false));
    let both = vec![Monitor { rate: 60_000, ..monitor("left", -2560, 1440) }, monitor("main", 0, 1440)];
    assert_eq!(rig.screens.world(|w| w.now.clone()), both);
}

/// N2: the note stays until it is written.
#[test]
fn while_the_phones_shape_is_still_saved_it_is_not_called_back() {
    let rig = kept_rig();
    let lease = rig.want();
    rig.screens.world(|w| w.saved = w.now.clone());
    rig.screens.world(|w| (w.now[1], w.full_screen, w.refuses) = (monitor("main", 0, 1440), true, u32::MAX));
    rig.shaper.back();
    drop(lease);
    assert_eq!(rig.bar(), Told::Stuck);
    assert!(rig.record().contains("\"before\""));
    rig.screens.world(|w| w.refuses = 0);
    rig.until_back();
    assert_eq!(rig.screens.world(|w| w.saved[1].height), 1440);
}

/// N2: the driver changes the screens for a size, and Windows saves that.
#[test]
fn what_the_driver_has_windows_save_is_put_right_too() {
    for (add, remove) in [(true, false), (false, true)] {
        let rig = rig_with(|w| {
            w.saves = true;
            w.switches_on_add = add.then_some((1280, 720));
            w.switches_on_remove = remove.then_some((1280, 720));
        });
        let before = all_of_it(&rig);
        let (_, lease) = rig.shaper.want(MAIN, PHONE);
        rig.shaper.keep(false);
        drop(lease);
        rig.until_quiet();
        assert_eq!(all_of_it(&rig), before, "{:?}", rig.done());
    }
}

/// m1.
#[test]
fn a_neighbour_that_is_not_as_saved_is_not_called_right() {
    let rig = kept_rig();
    let before = all_of_it(&rig);
    let lease = rig.want();
    rig.screens.world(|w| {
        w.now = vec![Monitor { y: 200, rate: 60_000, ..monitor("left", -2560, 1440) }, monitor("main", 0, 1440)];
    });
    drop(lease);
    rig.pass(3_000);
    rig.until_back();
    assert_eq!(all_of_it(&rig).0, before.0);
}

/// m2.
#[test]
fn a_size_stays_in_the_list_until_everything_is_back() {
    let rig = rig();
    let before = all_of_it(&rig);
    let _lease = rig.want();
    rig.screens.world(|w| w.keeps_scale = true);
    assert!(rig.shaper.keep(false));
    rig.until_quiet();
    assert!(!rig.done().iter().any(|d| d.contains("remove")) && rig.shaper.has_sizes());
    rig.screens.world(|w| w.keeps_scale = false);
    rig.shaper.back();
    rig.until_back();
    assert_eq!(all_of_it(&rig), before);
    assert!(!rig.shaper.has_sizes(), "and then it goes: nobody has kept it");
}

/// m3.
#[test]
fn a_scale_chosen_after_both_had_ended_is_not_undone_at_the_next_start() {
    for (is, becomes) in [(175, 175), (100, 125)] {
        let rig = kept_rig();
        let lease = rig.want();
        rig.until_noted();
        let note = rig.record();
        std::mem::forget(lease);
        rig.shaper.back();
        rig.until_back();
        std::fs::write(rig.dir.path().join("shape.json"), note).unwrap();
        rig.screens.world(|w| w.looks[1].percent = Some(is));
        let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
        rig.until("quiet", || next.runs() == (false, 0));
        assert_eq!(rig.screens.world(|w| w.looks[1].percent), Some(becomes), "{is}: {}", rig.record());
    }
}

/// A virus scanner or a backup has the note open for itself as Tether starts.
#[cfg(windows)]
#[test]
fn a_note_that_cannot_be_read_at_once_is_not_lost() {
    use std::os::windows::fs::OpenOptionsExt;
    let rig = kept_rig();
    let before = all_of_it(&rig);
    let lease = rig.want();
    rig.until_noted();
    let (note, shaped) = (rig.record(), rig.screens.world(|w| (w.now.clone(), w.looks.clone())));
    drop(lease);
    rig.shaper.back();
    rig.until_back();
    let path = rig.dir.path().join("shape.json");
    std::fs::write(&path, note).unwrap();
    rig.screens.world(|w| (w.now, w.looks) = shaped);
    let mut alone = std::fs::OpenOptions::new();
    let held = alone.read(true).share_mode(0).open(&path).unwrap();
    let free = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        drop(held);
    });
    let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
    rig.until("quiet", || next.runs() == (false, 0));
    free.join().unwrap();
    assert_eq!(all_of_it(&rig), before);
}

/// m4.
#[test]
fn closing_tether_hands_on_what_it_could_not_put_back_itself() {
    let rig = kept_rig();
    let _lease = rig.want();
    rig.screens.world(|w| w.refuses_tether = true);
    kill(rig.guard());
    rig.until("noticed", || rig.bar() == Told::Stuck);
    assert!(rig.matched());
    rig.shaper.close();
    rig.until("back", || !rig.matched());
    assert_eq!(rig.done().last().unwrap(), "second: what is saved");
}

/// I5: nothing is held, whether anything ever was or not.
#[test]
fn closing_tether_starts_nothing_when_nothing_is_held() {
    let rig = rig();
    rig.shaper.close();
    assert_eq!(rig.launches(), 0);
    let rig = kept_rig();
    rig.shaper.close();
    assert_eq!(rig.launches(), 1);
}

#[test]
fn closing_tether_does_not_wait_for_the_driver() {
    let rig = rig_with(|w| w.hangs = true);
    let wants = rig.shaper.clone();
    let asking = std::thread::spawn(move || wants.want(MAIN, PHONE).0);
    rig.until("adding", || rig.record().contains("\"adding\":true"));
    let from = Instant::now();
    rig.shaper.close();
    assert!(from.elapsed() < Duration::from_secs(3), "{:?}", from.elapsed());
    rig.screens.world(|w| w.hangs = false);
    asking.join().unwrap();
}

/// m5.
#[test]
fn another_monitors_size_for_a_while_is_not_saved_for_good() {
    let rig = kept_rig();
    let lease = rig.want();
    rig.screens.world(|w| w.saved = w.now.clone());
    let theirs = Monitor {
        width: 1280,
        height: 720,
        signal: (1280, 720),
        region: [0, 0, 1280, 720],
        ..monitor("left", -1280, 1440)
    };
    rig.screens.world(|w| w.now[0] = theirs.clone());
    drop(lease);
    rig.pass(3_000);
    rig.until_back();
    let own = vec![monitor("left", -2560, 1440), monitor("main", 0, 1440)];
    assert_eq!(rig.screens.world(|w| w.saved.clone()), own);
    assert_eq!(rig.size("left"), (1280, 720), "and it goes on for that long");
}

#[test]
fn a_scale_the_person_changed_meanwhile_stays() {
    let rig = kept_rig();
    let lease = rig.want();
    rig.until_noted();
    rig.screens.world(|w| w.looks[1].percent = Some(175));
    drop(lease);
    rig.pass(3_000);
    rig.until_back();
    let main = Look { key: "main".into(), percent: Some(175), hdr: Some(true) };
    assert_eq!(rig.screens.world(|w| w.looks[1].clone()), main);
}

/// I2: a scale the phone chose for the size it chose goes with that size.
#[test]
fn a_scale_chosen_on_the_phone_goes_back_with_the_size() {
    let set = |rig: &Rig, percent| {
        assert!(rig.shaper.scaled(MAIN, percent));
        rig.screens.world(|w| w.looks[1].percent = Some(percent));
    };
    let settled = |rig: &Rig| rig.until_noted();
    // Before Windows is done with the change, after it, and once more; and gone back by itself.
    for (early, late) in [(Some(175), vec![]), (None, vec![175]), (Some(150), vec![175, 100]), (None, vec![175, 200])] {
        for wish in [Wish::Size(SIZE), PHONE.into()] {
            let rig = sized_rig(|_| {});
            let before = all_of_it(&rig);
            assert_eq!(rig.shaper.viewing(MAIN), None);
            let lease = rig.shaper.want(MAIN, wish).1.unwrap();
            assert!(rig.shaper.viewing(MAIN).is_some() && rig.shaper.viewing(LEFT).is_none());
            if let Some(percent) = early {
                set(&rig, percent);
            }
            settled(&rig);
            late.iter().for_each(|percent| set(&rig, *percent));
            drop(lease);
            rig.pass(3_000);
            rig.until_own();
            assert_eq!(all_of_it(&rig), before, "{early:?} {late:?}");
            assert_eq!(rig.shaper.viewing(MAIN), None);
        }
    }
    // Chosen at the PC, before or after the phone's: that stays.
    for first in [false, true] {
        let rig = sized_rig(|_| {});
        let lease = rig.resize(SIZE);
        settled(&rig);
        if first {
            rig.screens.world(|w| w.looks[1].percent = Some(110));
        }
        set(&rig, 175);
        if !first {
            rig.screens.world(|w| w.looks[1].percent = Some(110));
        }
        drop(lease);
        rig.pass(3_000);
        rig.until_own();
        assert_eq!(rig.screens.world(|w| w.looks[1].percent), Some(110));
    }
    // Whoever puts it back, the scale is the phone's.
    let rig = sized_rig(|_| {});
    let before = all_of_it(&rig);
    let _lease = rig.resize(SIZE);
    settled(&rig);
    set(&rig, 175);
    let note = rig.record();
    kill(rig.guard());
    rig.until_own();
    assert_eq!(all_of_it(&rig), before);
    // Also when both had ended and Windows had put the size back by itself.
    std::fs::write(rig.dir.path().join("shape.json"), note).unwrap();
    rig.screens.world(|w| w.looks[1].percent = Some(175));
    let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
    rig.until("quiet", || next.runs() == (false, 0));
    assert_eq!(rig.screens.world(|w| w.looks[1].percent), Some(125));
}

#[test]
fn what_cannot_be_put_back_is_said_and_can_be_tried_again() {
    let rig = kept_rig();
    let before = all_of_it(&rig);
    let lease = rig.want();
    rig.screens.world(|w| w.keeps_scale = true);
    drop(lease);
    rig.pass(3_000);
    rig.until_quiet();
    assert_eq!(rig.size("main"), (2560, 1440), "all that can be is back");
    assert_eq!(rig.bar(), Told::Stuck);
    assert!(rig.record().contains("\"before\""), "the next start of Tether tries it as well");
    let done = rig.done().len();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(rig.done().len(), done, "it does not flicker for ever");
    rig.screens.world(|w| w.keeps_scale = false);
    rig.shaper.back();
    rig.until_back();
    assert_eq!(all_of_it(&rig), before);
}

/// Another program had changed the size before the phone came.
#[test]
fn while_another_program_has_the_screen_the_phones_shape_does_not_begin() {
    let rig = rig();
    let ours = for_a_while(&rig);
    let theirs = all_of_it(&rig);
    let (now, lease) = rig.shaper.want(MAIN, PHONE);
    assert_eq!((now, lease.is_none()), (ShapeNow::Borrowed, true));
    assert_eq!((rig.launches(), rig.done().len(), rig.record()), (0, 0, String::new()));
    assert_eq!(all_of_it(&rig), theirs);
    // It is over: from now on it works, and that size never comes back.
    rig.screens.world(|w| w.now = ours);
    drop(rig.want());
    rig.pass(3_000);
    rig.until_back();
    assert_eq!(rig.size("main"), (2560, 1440));
}

/// It changes the size while the phone watches, and goes back to what it found.
#[test]
fn what_another_program_changes_for_a_while_is_waited_out() {
    let rig = kept_rig();
    let before = all_of_it(&rig);
    let lease = rig.want();
    let ours = for_a_while(&rig);
    let theirs = rig.screens.world(|w| w.now.clone());
    lease.look();
    assert_eq!(lease.shape(), Some(ShapeNow::Borrowed));
    assert_eq!(rig.bar(), Told::Stuck, "it can be put back by hand");
    drop(lease);
    rig.pass(3_000);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(rig.screens.world(|w| w.now.clone()), theirs, "and until then nothing is touched");
    assert_eq!(rig.done().len(), 1);
    assert!(rig.record().contains("\"before\"") && rig.alive(rig.guard()));
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Borrowed);
    rig.screens.world(|w| w.now = ours);
    rig.until_back();
    assert_eq!(all_of_it(&rig), before);
}

/// The same, and it is Windows' saved state that comes back.
#[test]
fn if_the_other_program_ends_and_windows_has_put_the_size_back_that_stays() {
    let rig = kept_rig();
    let before = all_of_it(&rig);
    let lease = rig.want();
    for_a_while(&rig);
    lease.look();
    drop(lease);
    rig.screens.world(|w| w.now = w.saved.clone());
    rig.until_back();
    assert_eq!(all_of_it(&rig), before);
    assert_eq!(rig.done().len(), 1, "nothing had to be set: {:?}", rig.done());
}

#[test]
fn a_person_can_have_the_screen_back_from_another_program() {
    let rig = kept_rig();
    let before = all_of_it(&rig);
    let lease = rig.want();
    for_a_while(&rig);
    lease.look();
    rig.shaper.back();
    rig.until_back();
    assert_eq!(all_of_it(&rig), before);
    // Also when both processes were gone meanwhile and Tether does it by itself.
    let lease = rig.want();
    for_a_while(&rig);
    kill(rig.guard());
    rig.until("noticed", || rig.bar() == Told::Stuck);
    assert_eq!(rig.size("main"), (1920, 1080));
    rig.shaper.back();
    rig.until_back();
    drop(lease);
    assert_eq!(all_of_it(&rig), before);
}

#[test]
fn a_game_that_has_its_own_size_is_left_alone_until_it_ends() {
    let rig = kept_rig();
    let lease = rig.want();
    let ours = for_a_while(&rig);
    rig.screens.world(|w| w.full_screen = true);
    lease.look();
    assert_eq!(lease.shape(), Some(ShapeNow::Busy));
    assert_eq!(rig.bar(), Told::Shaped, "nothing new is put in front of the game");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(rig.size("main"), (1920, 1080));
    // Tether may be closed meanwhile: the second process stays for as long as it takes.
    rig.shaper.close();
    assert!(rig.alive(rig.guard()) && rig.size("main") == (1920, 1080));
    rig.screens.world(|w| (w.full_screen, w.now) = (false, ours));
    rig.until_back();
}

#[test]
fn a_monitor_that_takes_no_sizes_is_asked_once_and_nothing_is_noted_as_left() {
    let rig = rig_with(|w| w.takes_none = true);
    assert!(rig.shaper.possible());
    for _ in 0..2 {
        assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    }
    assert_eq!((rig.launches(), rig.done().len(), rig.shaper.has_sizes()), (1, 0, false));
    assert!(rig.shaper.possible(), "the other one was not asked");
    assert_eq!(rig.shaper.want(LEFT, PHONE).0, ShapeNow::Failed);
    assert!(!rig.shaper.possible());
    // Another driver may.
    rig.screens.world(|w| (w.driver, w.takes_none) = (2, false));
    assert!(rig.shaper.possible());
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Trial);
}

#[test]
fn a_driver_that_fails_before_it_adds_is_asked_again_and_nothing_is_noted_as_left() {
    let rig = rig_with(|w| w.fails_early = true);
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    assert!(!rig.shaper.has_sizes() && rig.done().is_empty() && rig.shaper.possible());
    rig.screens.world(|w| w.fails_early = false);
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Trial);
}

#[test]
fn a_size_someone_else_has_added_is_never_tethers_to_remove() {
    let theirs = Size { key: "main".into(), width: 2560, height: 1194 };
    let rig = rig_with(|w| w.foreign = vec![theirs]);
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    assert!(!rig.shaper.has_sizes() && rig.shaper.forget() && rig.done().is_empty(), "{:?}", rig.done());
}

#[test]
fn no_more_than_four_sizes_are_added_for_a_monitor_and_the_oldest_goes_first() {
    let rig = rig();
    let phone = |width| PhoneShape { width, height: 1000, upright: false };
    let keep = |width| {
        let lease = rig.shaper.want(MAIN, phone(width)).1.unwrap();
        rig.shaper.keep(true);
        drop(lease);
        rig.pass(3_000);
        rig.until_quiet();
    };
    let listed = || {
        let mut all = rig.screens.world(|w| w.listed.iter().map(|s| s.height).collect::<Vec<_>>());
        all.sort_unstable();
        all
    };
    for width in [2000, 2100, 2200, 2300] {
        keep(width);
    }
    assert_eq!(listed(), [1114, 1164, 1220, 1280]);
    // The first one is used again, so the second is the oldest now.
    keep(2000);
    keep(2400);
    assert_eq!(listed(), [1066, 1114, 1164, 1280]);
    // Another monitor has its own four.
    drop(rig.shaper.want(LEFT, phone(2500)));
    assert_eq!(listed().len(), 5);
}

#[test]
fn the_phones_shape_chosen_by_hand_in_windows_settings_stays() {
    // Someone has added the size, and Windows lists it.
    let size = Size { key: "main".into(), width: 2560, height: 1194 };
    let rig = rig_with(|w| w.listed = vec![size]);
    let lease = rig.want();
    rig.screens.world(|w| w.saved = w.now.clone());
    drop(lease);
    rig.pass(3_000);
    rig.until("let go", || rig.shaper.runs() == (false, 0) && !rig.record().contains("\"before\""));
    assert!(rig.matched());
    assert!(rig.done().len() == 1 && rig.bar() == Told::Own, "{:?}", rig.done());
}

#[test]
fn if_both_are_killed_while_a_size_is_added_the_next_start_undoes_it() {
    let rig = rig_with(|w| (w.switches_on_add, w.hangs_after) = (Some((1280, 720)), true));
    let before = rig.screens.world(|w| w.saved.clone());
    let mut tether = process("tether", rig.dir.path()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    rig.until("changed by it", || rig.size("main") == (1280, 720));
    tether.kill().unwrap();
    tether.wait().unwrap();
    kill(rig.guard());
    assert!(rig.record().contains("\"before\""), "noted before the driver was asked");
    let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
    rig.until("quiet", || next.runs() == (false, 0));
    assert_eq!(rig.screens.world(|w| (w.now.clone(), w.listed.len())), (before, 0));
    assert!(!next.has_sizes() && !rig.record().contains("\"before\""));
}

#[test]
fn uninstalling_leaves_nothing_of_it() {
    let rig = rig_with(|w| w.listed = vec![Size { key: "main".into(), width: 1920, height: 1200 }]);
    let note = rig.dir.path().join("shape.json");
    leave(&rig.screens, &rig.screens, &note, &|| false);
    assert!(rig.done().is_empty() && !note.exists(), "nothing was ever added");
    let before = all_of_it(&rig);
    let mut tether = tether_that_holds(&rig);
    rig.screens.world(|w| w.refuses = u32::MAX);
    kill(rig.guard());
    tether.kill().unwrap();
    tether.wait().unwrap();
    rig.screens.world(|w| w.refuses = 0);
    // With no time left nothing is begun that could not be looked at afterwards.
    leave(&rig.screens, &rig.screens, &note, &|| true);
    assert_eq!((all_of_it(&rig), rig.screens.world(|w| w.listed.len())), (before.clone(), 2));
    leave(&rig.screens, &rig.screens, &note, &|| false);
    assert_eq!(all_of_it(&rig), before);
    assert_eq!(rig.screens.world(|w| w.listed.len()), 1, "only what Tether had added is gone");
    assert!(!rig.record().contains("2560"), "{}", rig.record());
}

/// I3: a monitor that is there again gets its scale from the uninstaller too.
#[test]
fn uninstalling_settles_a_monitor_that_was_away() {
    let rig = sized_rig(|_| {});
    let before = all_of_it(&rig);
    let lease = rig.resize(SIZE);
    rig.until_noted();
    unplug(&rig);
    lease.look();
    rig.until_quiet();
    plug_in(&rig);
    leave(&rig.screens, &rig.screens, &rig.dir.path().join("shape.json"), &|| false);
    assert_eq!(all_of_it(&rig), before);
    assert!(!rig.record().contains("\"before\""));
}

#[test]
fn the_phone_hears_how_long_the_trial_still_is() {
    let rig = rig();
    let lease = rig.want();
    assert_eq!(lease.trial_left(), Some(15));
    rig.pass(4_500);
    assert_eq!(lease.trial_left(), Some(10));
    rig.shaper.keep(true);
    assert_eq!(lease.trial_left(), None);
}

#[test]
fn nothing_runs_while_no_monitor_has_a_phones_shape() {
    let rig = rig();
    assert_eq!((rig.shaper.runs(), rig.launches()), ((false, 0), 0), "nothing before");
    assert!(!rig.shaper.has_sizes() && rig.shaper.forget());
    rig.shaper.back();
    assert_eq!((rig.shaper.runs(), rig.launches()), ((false, 0), 0), "asking for nothing starts nothing");
    let lease = rig.want();
    assert!(rig.shaper.keep(true));
    // Kept and watched: only the thread that hears of the second process's end, asleep.
    rig.until("one thread", || rig.shaper.runs() == (true, 1));
    drop(lease);
    rig.pass(3_000);
    rig.until_back();
    assert_eq!((rig.shaper.runs(), rig.launches()), ((false, 0), 1), "nothing after");
}

/// Off for a look that Windows does not take back: the note is left over, and the bar stands.
fn given_up(rig: &Rig) {
    let lease = rig.want();
    rig.until_noted();
    rig.screens.world(|w| w.keeps_scale = true);
    drop(lease);
    rig.pass(3_000);
    rig.until_quiet();
    assert_eq!((rig.size("main"), rig.bar()), ((2560, 1440), Told::Stuck));
    rig.screens.world(|w| w.keeps_scale = false);
}

/// The same with a note from before the shape was reached: something of it never comes back.
fn given_up_before_it_was_on(rig: &Rig) {
    rig.screens.world(|w| (w.lands_on, w.keeps_scale) = (Some((1280, 720)), true));
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    rig.until_quiet();
    rig.screens.world(|w| (w.lands_on, w.keeps_scale) = (None, false));
    assert_eq!(rig.bar(), Told::Stuck);
    assert!(rig.record().contains("\"on\":false"), "{}", rig.record());
}

/// What the owner sets in Windows' settings, with everything in it.
fn owner_sets(rig: &Rig) -> (Layout, Layout, Vec<Look>, Vec<Placed>) {
    rig.screens.world(|w| {
        w.now[0] = Monitor { y: 200, rate: 60_000, ..monitor("left", -2560, 1440) };
        w.now[1] = Monitor { width: 1920, height: 1080, rate: 120_000, ..monitor("main", 0, 1440) };
        w.saved = w.now.clone();
        w.looks[0].percent = Some(200);
        (w.looks[1].percent, w.looks[1].hdr) = (Some(175), Some(false));
        w.done.clear();
    });
    all_of_it(rig)
}

/// N3: the reviewer's own order, for both kinds of note.
#[test]
fn what_the_owner_has_set_since_is_not_overwritten_by_a_note_that_is_left_over() {
    for leave in [given_up as fn(&Rig), given_up_before_it_was_on] {
        // At the next start of Tether.
        let rig = kept_rig();
        leave(&rig);
        let theirs = owner_sets(&rig);
        let bar = Arc::new(Mutex::new(Told::Stuck));
        let told = bar.clone();
        let next =
            shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), move |how| *told.lock().unwrap() = how);
        rig.until("quiet", || next.runs() == (false, 0));
        assert_eq!(all_of_it(&rig), theirs, "{:?}", rig.done());
        assert!(!rig.record().contains("\"before\""), "the note goes");
        assert_eq!(*bar.lock().unwrap(), Told::Own, "and the bar");
        // And at the next viewing, which changes only what it goes back from.
        let rig = kept_rig();
        leave(&rig);
        let theirs = owner_sets(&rig);
        let lease = rig.shaper.want(MAIN, PHONE).1.unwrap();
        rig.shaper.keep(true);
        assert_eq!(rig.size("main"), (1920, 896));
        drop(lease);
        rig.pass(3_000);
        rig.until("as they set it", || all_of_it(&rig) == theirs);
        rig.until_quiet();
        assert_eq!(all_of_it(&rig), theirs, "{:?}", rig.done());
    }
}

/// N3: only a rate, or only the looks, were chosen.
#[test]
fn a_rate_or_a_look_chosen_since_stays_as_well() {
    let rig = kept_rig();
    given_up(&rig);
    rig.screens.world(|w| {
        w.now[1].rate = 120_000;
        w.saved = w.now.clone();
    });
    let theirs = all_of_it(&rig);
    let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
    rig.until("quiet", || next.runs() == (false, 0));
    assert_eq!(all_of_it(&rig), theirs, "{:?}", rig.done());

    let rig = kept_rig();
    given_up(&rig);
    let before = all_of_it(&rig);
    rig.screens.world(|w| (w.looks[1].percent, w.looks[1].hdr) = (Some(175), Some(false)));
    let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
    rig.until("quiet", || next.runs() == (false, 0));
    let main = Look { key: "main".into(), percent: Some(175), hdr: Some(false) };
    assert_eq!(all_of_it(&rig), (before.0, before.1, vec![before.2[0].clone(), main], before.3));
    assert!(!rig.record().contains("\"before\""));
}

/// N3: HDR turned on after both processes had ended is not turned off again.
#[test]
fn hdr_chosen_after_both_had_ended_is_not_undone_at_the_next_start() {
    let rig = rig_with(|w| w.looks[1].hdr = Some(false));
    let lease = rig.want();
    rig.until_noted();
    let note = rig.record();
    std::mem::forget(lease);
    rig.shaper.back();
    rig.until_back();
    std::fs::write(rig.dir.path().join("shape.json"), note).unwrap();
    rig.screens.world(|w| w.looks[1].hdr = Some(true));
    let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
    rig.until("quiet", || next.runs() == (false, 0));
    assert_eq!(rig.screens.world(|w| w.looks[1].hdr), Some(true));
}

/// N3: the second process has put everything back alone, so there is nothing left to do.
#[test]
fn what_the_second_process_finished_alone_is_not_done_again_at_the_next_start() {
    // Tether was closed, and left it the rest.
    let rig = kept_rig();
    let _lease = rig.want();
    rig.screens.world(|w| w.refuses_tether = true);
    kill(rig.guard());
    rig.until("noticed", || rig.bar() == Told::Stuck);
    rig.shaper.close();
    rig.until("the note gone", || !rig.record().contains("\"before\""));
    assert!(!rig.matched());

    // Tether was killed.
    let rig = self::rig();
    let mut tether = tether_that_holds(&rig);
    let guard = rig.guard();
    tether.kill().unwrap();
    tether.wait().unwrap();
    rig.until("the second process gone", || !rig.alive(guard));
    assert!(!rig.record().contains("\"before\""), "{}", rig.record());
    // Exactly what Windows had for the other size, but chosen by the owner now.
    rig.screens.world(|w| (w.looks[1].percent, w.looks[1].hdr) = (Some(100), Some(false)));
    let theirs = all_of_it(&rig);
    let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
    rig.until("quiet", || next.runs() == (false, 0));
    assert_eq!(all_of_it(&rig), theirs);
}

/// N3: both ended while a size was being added, and Windows has saved something else by now.
/// It may have been the driver or the owner: it stays, and is said.
#[test]
fn what_cannot_be_told_apart_stays_and_is_said() {
    let rig = rig_with(|w| w.hangs = true);
    let mut tether = process("tether", rig.dir.path()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    rig.until("noted", || rig.record().contains("\"adding\":true"));
    let before = all_of_it(&rig);
    tether.kill().unwrap();
    tether.wait().unwrap();
    kill(rig.guard());
    rig.screens.world(|w| w.hangs = false);
    let theirs = owner_sets(&rig);
    let bar = Arc::new(Mutex::new(Told::Own));
    let told = bar.clone();
    let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), move |how| *told.lock().unwrap() = how);
    rig.until("quiet", || next.runs() == (false, 0));
    assert_eq!((all_of_it(&rig), *bar.lock().unwrap()), (theirs, Told::Stuck));
    // Whoever presses it wants it as it was.
    next.back();
    rig.until("quiet", || next.runs() == (false, 0));
    assert_eq!((all_of_it(&rig), *bar.lock().unwrap()), (before, Told::Own));
}

/// Whoever leaves it as it is hears no more of it.
#[test]
fn what_is_not_back_can_be_left_as_it_is() {
    let rig = kept_rig();
    given_up(&rig);
    let is = all_of_it(&rig);
    rig.shaper.leave_it();
    assert_eq!((all_of_it(&rig), rig.bar()), (is, Told::Own));
    assert!(!rig.record().contains("\"before\""));
}

/// m11: a driver that refuses may blink the screen all the same, so it is asked less and less often.
#[test]
fn a_change_that_windows_refuses_is_tried_at_longer_and_longer_intervals() {
    let rig = kept_rig();
    let before = all_of_it(&rig);
    let lease = rig.want();
    rig.screens.world(|w| w.refuses = u32::MAX);
    let refused = || u32::MAX - rig.screens.world(|w| w.refuses);
    drop(lease);
    rig.pass(3_000);
    rig.until("tried", || rig.bar() == Told::Stuck);
    let once = refused();
    std::thread::sleep(Duration::from_millis(1_500));
    // After 40 ms, 80, 160, 320 and 640; always after 40 it would be 25 times.
    let times = refused() / once - 1;
    assert!(times <= 6, "{times}");
    rig.until("tried again", || refused() > once);
    // A person who asks need not wait that long.
    rig.screens.world(|w| w.refuses = 0);
    rig.shaper.back();
    rig.until_back();
    assert_eq!(all_of_it(&rig), before);
}

/// M2: also while Tether, or its second process, is still trying.
#[test]
fn whoever_leaves_it_as_it_is_need_not_wait_for_the_tries() {
    // Tether itself, whose second process was killed.
    let rig = kept_rig();
    let _lease = rig.want();
    rig.screens.world(|w| w.refuses = u32::MAX);
    kill(rig.guard());
    rig.until("noticed", || rig.bar() == Told::Stuck);
    let is = all_of_it(&rig);
    rig.shaper.leave_it();
    assert_eq!(rig.bar(), Told::Own, "at once");
    rig.until_quiet();
    assert_eq!((all_of_it(&rig), rig.bar()), (is, Told::Own));
    assert!(!rig.record().contains("\"before\""));
    assert!(rig.shaper.has_sizes(), "the size may be in use");
    // The second process, for which Windows refuses it.
    let rig = kept_rig();
    let lease = rig.want();
    rig.screens.world(|w| w.refuses = u32::MAX);
    drop(lease);
    rig.pass(3_000);
    rig.until("tried", || rig.bar() == Told::Stuck);
    let is = all_of_it(&rig);
    rig.shaper.leave_it();
    assert_eq!(rig.bar(), Told::Own);
    rig.until_quiet();
    rig.until("the second process gone", || !rig.alive(rig.guard()));
    assert_eq!((all_of_it(&rig), rig.bar()), (is, Told::Own));
    assert!(!rig.record().contains("\"before\"") && rig.shaper.has_sizes());
    // While a phone still has the screen there is nothing to leave.
    let rig = kept_rig();
    let lease = rig.want();
    rig.shaper.leave_it();
    assert!(rig.matched() && lease.shape().is_some());
}

/// m9: a monitor that needs longer than the quick tries.
#[test]
fn what_is_not_back_is_tried_again_now_and_then() {
    let rig = kept_rig();
    let before = all_of_it(&rig);
    let lease = rig.want();
    rig.screens.world(|w| w.beside = true);
    drop(lease);
    rig.pass(3_000);
    rig.until_quiet();
    assert_eq!(rig.bar(), Told::Stuck);
    let from = changes(&rig);
    rig.pass(29_000);
    assert_eq!(changes(&rig), from, "not yet");
    rig.pass(1_000);
    rig.until("tried", || changes(&rig) > from);
    // Whoever tries has the state until the next time is set.
    rig.shaper.runs();
    rig.pass(30_000);
    assert_eq!(changes(&rig), from + 1, "one change at a time, and the next one later: {:?}", rig.done());
    rig.screens.world(|w| w.beside = false);
    rig.pass(30_000);
    rig.until("right", || rig.bar() == Told::Own);
    rig.until_back();
    assert_eq!(all_of_it(&rig), before);
    // Nobody is waiting for anything any more.
    let done = rig.done();
    rig.pass(3_600_000);
    assert_eq!(rig.done(), done);
}

/// I1: every try may blink the monitor.
#[test]
fn what_is_not_back_is_tried_five_times_more_and_then_only_said() {
    let rig = kept_rig();
    let lease = rig.want();
    rig.screens.world(|w| w.beside = true);
    drop(lease);
    rig.pass(3_000);
    rig.until_quiet();
    let from = changes(&rig);
    for _ in 0..9 {
        rig.pass(3_600_000);
        rig.shaper.runs();
    }
    assert_eq!(changes(&rig), from + 5, "{:?}", rig.done());
    assert_eq!(rig.bar(), Told::Stuck, "the bar and its button stay");
    assert!(rig.record().contains("\"before\""), "and the next start");
    rig.screens.world(|w| w.beside = false);
    rig.shaper.back();
    rig.until_back();
}

/// I1: a scale is missing, and long after that a game or a remote desktop sets a size for a while.
#[test]
fn what_another_program_sets_later_is_not_ended_by_what_is_left_over() {
    for game in [false, true] {
        let rig = kept_rig();
        let before = all_of_it(&rig);
        given_up(&rig);
        for_a_while(&rig);
        rig.screens.world(|w| w.full_screen = game);
        let theirs = (all_of_it(&rig), rig.done());
        for _ in 0..2 {
            rig.pass(60_000);
            rig.shaper.runs();
        }
        assert_eq!((all_of_it(&rig), rig.done()), theirs, "time passes");
        let why = if game { ShapeNow::Busy } else { ShapeNow::Borrowed };
        let (now, lease) = rig.shaper.want(MAIN, PHONE);
        assert_eq!((now, lease.is_none()), (why, true));
        assert_eq!((all_of_it(&rig), rig.done()), theirs, "a new viewing");
        assert_eq!(rig.bar(), Told::Stuck);
        // It is over, and only then is the rest put back.
        rig.screens.world(|w| (w.full_screen, w.now, w.looks[1].percent) = (false, w.saved.clone(), Some(100)));
        rig.pass(600_000);
        rig.until("back", || all_of_it(&rig) == before);
        rig.until_back();
    }
    // A person who asks has it back at once, whatever else is going on.
    let rig = kept_rig();
    let before = all_of_it(&rig);
    given_up(&rig);
    for_a_while(&rig);
    rig.shaper.back();
    rig.until_back();
    assert_eq!(all_of_it(&rig), before);
}

/// A game may also use the size as it is.
#[test]
fn nothing_is_put_back_while_something_is_in_full_screen() {
    let rig = kept_rig();
    let before = all_of_it(&rig);
    given_up(&rig);
    rig.screens.world(|w| w.full_screen = true);
    let is = (all_of_it(&rig), rig.done());
    rig.pass(60_000);
    rig.shaper.runs();
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Busy);
    assert_eq!((all_of_it(&rig), rig.done()), is);
    // Tether may be started anew meanwhile.
    let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!((all_of_it(&rig), rig.done()), is);
    rig.screens.world(|w| w.full_screen = false);
    rig.until("back", || all_of_it(&rig) == before);
    rig.until("quiet", || next.runs() == (false, 0));
}

/// Tether lives on when the PC only sleeps, and so does the preview.
#[test]
fn before_the_pc_sleeps_or_is_turned_off_the_screen_goes_back() {
    // On trial, kept, and one of Windows' sizes.
    for (rig, wish) in [(rig(), Wish::Phone(PHONE)), (kept_rig(), PHONE.into()), (sized_rig(|_| {}), SIZE.into())] {
        let before = all_of_it(&rig);
        let lease = rig.shaper.want(MAIN, wish).1.unwrap();
        assert_ne!(all_of_it(&rig), before);
        rig.shaper.before_power();
        assert_eq!(all_of_it(&rig), before, "before it returns");
        assert_eq!(rig.shaper.viewing(MAIN), None);
        drop(lease);
        rig.until_own();
        // And it can be had again after that.
        assert!(rig.shaper.want(MAIN, wish).1.is_some());
        rig.shaper.back();
        rig.until_own();
    }
    // Nothing is held: nothing is started either.
    let rig = kept_rig();
    let launches = rig.launches();
    rig.shaper.before_power();
    assert_eq!(rig.launches(), launches);
    // A game is not disturbed: a PC that sleeps goes on with it afterwards.
    let _lease = rig.want();
    rig.screens.world(|w| w.full_screen = true);
    rig.shaper.before_power();
    assert!(rig.matched());
    rig.screens.world(|w| w.full_screen = false);
    rig.until_back();
}

#[test]
fn a_screen_that_takes_long_does_not_keep_the_pc_from_sleeping() {
    let rig = sized_rig(|_| {});
    let before = all_of_it(&rig);
    let (pc, app) = joined(&rig, 15_000);
    app.watch(&pc, MAIN);
    rig.screens.world(|w| w.slow = 6_000);
    let from = Instant::now();
    pc.run(&tether_link::Command::Sleep).unwrap();
    rig.until("asleep", || pc.machine().done() == ["sleep"]);
    let (after, still) = (from.elapsed(), all_of_it(&rig) != before);
    assert!(after < Duration::from_secs(6) && still, "{after:?}");
    // It goes on by itself, and Tether hears of it.
    rig.until("back", || all_of_it(&rig) == before);
    rig.until_own();
    rig.screens.world(|w| w.slow = 0);
    app.watch(&pc, MAIN);
}

/// Claude and the phone ask for it at any time.
#[test]
fn who_has_the_screen_is_told_while_it_changes() {
    let rig = kept_rig();
    let first = rig.want();
    rig.screens.world(|w| w.slow = 1_500);
    std::thread::scope(|s| {
        s.spawn(|| rig.shaper.back());
        std::thread::sleep(Duration::from_millis(200));
        let from = Instant::now();
        assert!(rig.shaper.viewing(MAIN).is_some());
        assert!(from.elapsed() < Duration::from_millis(500), "{:?}", from.elapsed());
    });
    drop(first);
}

/// m10.
#[test]
fn closing_tether_does_not_wait_for_a_screen_that_takes_long() {
    let rig = kept_rig();
    let before = all_of_it(&rig);
    let lease = rig.want();
    rig.screens.world(|w| w.slow = 4_000);
    let from = Instant::now();
    rig.shaper.close();
    assert!(from.elapsed() < Duration::from_millis(2_900), "{:?}", from.elapsed());
    std::mem::forget(lease);
    rig.until("back", || all_of_it(&rig) == before);
}

/// m12: Windows tells no place of a saved picture, and a picture between black strips stays one.
#[test]
fn a_picture_between_black_strips_is_not_saved_stretched() {
    let size = Size { key: "main".into(), width: 1920, height: 1200 };
    let strips = Monitor { width: 1920, height: 1200, region: [128, 0, 2432, 1440], ..monitor("main", 0, 1440) };
    let with_strips = |change: fn(&mut World)| {
        rig_with(|w| {
            w.listed = vec![size.clone()];
            (w.now[1], w.saved[1]) = (strips.clone(), Monitor { region: [0, 0, 2560, 1440], ..strips.clone() });
            change(w);
        })
    };
    // The driver has Windows save another size: what was saved before is all there is to go by.
    let rig = with_strips(|w| (w.saves, w.switches_on_add) = (true, Some((1280, 720))));
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    rig.until_quiet();
    assert_eq!(rig.screens.world(|w| (w.now[1].clone(), w.saved[1].clone())), (strips.clone(), strips.clone()));

    let rig = with_strips(|_| {});
    let lease = rig.want();
    assert!(rig.shaper.keep(true));
    // Something else is applied in Windows' settings, and the phone's shape is saved with it.
    rig.screens.world(|w| {
        w.now[0].rate = 60_000;
        w.saved = w.now.clone();
        w.saved[1].region = [0, 0, 2560, 1440];
    });
    drop(lease);
    rig.pass(3_000);
    rig.until("back", || rig.size("main") == (1920, 1200));
    rig.until_quiet();
    assert_eq!(rig.screens.world(|w| (w.now[1].clone(), w.saved[1].clone())), (strips.clone(), strips));
    assert_eq!(rig.screens.world(|w| (w.now[0].rate, w.saved[0].rate)), (60_000, 60_000));
}

// The other thing a phone can ask for: one of the sizes Windows lists, as long as the preview is
// open, small or in full screen.

fn mode(width: i32, height: i32, rate: u32) -> Mode {
    Mode { width, height, rate }
}

fn sized_rig(change: impl FnOnce(&mut World)) -> Rig {
    rig_with(|w| {
        w.modes = vec![
            mode(3840, 2160, 60),
            mode(3840, 2160, 120),
            mode(3840, 2160, 360),
            mode(2560, 1440, 240),
            mode(1920, 1200, 60),
            mode(1920, 1080, 240),
            mode(1920, 1080, 60),
            mode(1280, 720, 60),
        ];
        change(w);
    })
}

impl Rig {
    fn resize(&self, size: PcSize) -> Lease {
        let (now, lease) = self.shaper.want(MAIN, size);
        assert_eq!(now, ShapeNow::Matched);
        assert_eq!(self.size("main"), (size.width as i32, size.height as i32));
        assert_eq!(self.bar(), Told::Sized(size.width as i32, size.height as i32));
        lease.unwrap()
    }
    /// The main monitor as it is and as it is saved.
    fn main(&self) -> (Monitor, Monitor) {
        self.screens.world(|w| (w.now[1].clone(), w.saved[1].clone()))
    }
    fn until_own(&self) {
        self.until("back", || self.size("main") == (2560, 1440));
        self.until_back();
    }
}

#[test]
fn the_sizes_windows_lists_are_named_each_once_the_biggest_first() {
    let rig = sized_rig(|w| {
        w.modes.extend([mode(1024, 768, 75), mode(1024, 768, 85), mode(800, 600, 60), mode(1280, 600, 60)]);
        w.modes.push(mode(1600, 900, 300));
    });
    let told = |at| {
        let list = rig.shaper.sizes(at);
        assert_eq!(list.why, None);
        list.sizes.iter().map(|s| (s.width, s.height, s.rate, s.saved, s.own)).collect::<Vec<_>>()
    };
    let all = [
        (2560, 1440, 240, true, true),
        (1920, 1200, 60, false, false),
        (1920, 1080, 240, false, false),
        (1280, 720, 60, false, false),
        (1024, 768, 85, false, false),
    ];
    assert_eq!(told(MAIN), all, "none above the rate or the signal in use, and none that is too small");
    // The same while the phone has the monitor in another size.
    let lease = rig.resize(SIZE);
    assert_eq!(told(MAIN), all);
    drop(lease);
    rig.pass(3_000);
    rig.until_own();
    // Saved with another size than its own.
    rig.screens.world(|w| {
        w.now[1] = Monitor { width: 1920, height: 1080, ..monitor("main", 0, 1440) };
        w.saved = w.now.clone();
    });
    let marked = told(MAIN).iter().filter(|s| s.3 || s.4).map(|s| (s.0, s.3, s.4)).collect::<Vec<_>>();
    assert_eq!(marked, [(2560, false, true), (1920, true, false)]);
    // Nothing was changed by looking, and no process started for it.
    assert_eq!(rig.launches(), 1);
    // One that Tether added for a phone's shape is none of Windows'.
    let rig = sized_rig(|_| {});
    drop(rig.want());
    rig.screens.world(|w| w.modes.push(mode(2560, 1194, 240)));
    assert!(!rig.shaper.sizes(MAIN).sizes.iter().any(|s| s.height == 1194));
}

#[test]
fn no_more_sizes_are_named_than_fit_a_phone_and_the_marked_ones_are_among_them() {
    let rig = sized_rig(|w| {
        w.modes.extend((0..40).map(|i| mode(2000 + 10 * i, 1300, 60)));
        w.now[1] = Monitor { width: 1280, height: 720, ..monitor("main", 0, 1440) };
        w.saved = w.now.clone();
    });
    let sizes = rig.shaper.sizes(MAIN).sizes;
    assert_eq!(sizes.len(), 24);
    assert!(sizes.iter().any(|s| s.saved && s.width == 1280) && sizes.iter().any(|s| s.own && s.width == 2560));
    assert!(sizes.windows(2).all(|two| two[0].width * two[0].height >= two[1].width * two[1].height));
}

#[test]
fn screens_that_show_the_same_or_are_turned_have_no_sizes() {
    let rig = sized_rig(|w| (w.now[0].x, w.saved[0].x) = (0, 0));
    let before = all_of_it(&rig);
    let list = rig.shaper.sizes(MAIN);
    assert_eq!((list.sizes.len(), list.why), (0, Some(ShapeNow::Duplicated)));
    assert_eq!(rig.shaper.want(MAIN, SIZE).0, ShapeNow::Duplicated);
    assert_eq!(all_of_it(&rig), before);
    let rig = sized_rig(|w| (w.now[1].rotation, w.saved[1].rotation) = (2, 2));
    assert_eq!(rig.shaper.sizes(MAIN).why, Some(ShapeNow::Turned));
    assert_eq!(rig.shaper.want(MAIN, SIZE).0, ShapeNow::Turned);
    assert_eq!(rig.shaper.sizes((5, 5)).why, Some(ShapeNow::Failed));
    assert_eq!(rig.launches(), 0);
}

/// For each way the preview can be closed.
#[test]
fn however_the_preview_is_closed_a_size_goes_back_as_well() {
    type Close = fn(&Rig, Lease);
    let ways: [(&str, u64, Close); 8] = [
        ("the viewing ends, or the link is lost", 3_000, |_, lease| drop(lease)),
        ("As in Windows is chosen", 0, |rig, lease| {
            // The next viewing asks for nothing, and this one has ended.
            drop(lease);
            rig.pass(3_000);
        }),
        ("the size there was is chosen", 0, |rig, lease| {
            assert_eq!(rig.shaper.want(MAIN, PcSize { width: 2560, height: 1440 }).0, ShapeNow::Matched);
            drop(lease);
        }),
        ("another screen is chosen", 0, |rig, lease| {
            let other = rig.shaper.want(LEFT, SIZE).1;
            assert_eq!((rig.size("main"), rig.size("left")), ((2560, 1440), (1920, 1080)));
            drop((lease, other));
            rig.pass(3_000);
        }),
        ("the phone's shape is wanted, and then nothing", 0, |rig, lease| {
            let shape = rig.want();
            drop(lease);
            assert!(rig.matched());
            assert_eq!(rig.bar(), Told::Shaped);
            assert!(rig.shaper.keep(false));
            drop(shape);
        }),
        ("Put the screen back at the PC, or the switch", 0, |rig, _lease| rig.shaper.back()),
        ("Tether is closed", 0, |rig, lease| {
            rig.shaper.close();
            std::mem::forget(lease);
        }),
        ("the second process is killed", 0, |rig, _lease| {
            kill(rig.guard());
            rig.until("back", || rig.size("main") == (2560, 1440));
        }),
    ];
    for (way, after, close) in ways {
        let window = Placed { window: 1, process: 7, place: [100, 900, 900, 1400] };
        let rig = sized_rig(|w| w.windows = vec![window]);
        let before = all_of_it(&rig);
        let lease = rig.resize(SIZE);
        assert_ne!(rig.screens.world(|w| w.looks.clone()), before.2, "Windows has chosen others");
        rig.until_noted();
        close(&rig, lease);
        if after > 0 {
            rig.pass(after - 100);
            assert_eq!(rig.size("main").0, 1920, "{way}: too early");
            rig.pass(100);
        }
        rig.until(way, || all_of_it(&rig) == before);
        rig.until_back();
        assert_eq!(all_of_it(&rig), before, "{way}");
    }
}

#[test]
fn a_size_goes_back_when_tether_or_both_processes_are_killed() {
    for both in [false, true] {
        let rig = sized_rig(|_| {});
        let before = all_of_it(&rig);
        let mut tether = process("tether with a size", rig.dir.path()).stdout(Stdio::piped()).spawn().unwrap();
        let lines = std::io::BufRead::lines(std::io::BufReader::new(tether.stdout.take().unwrap()));
        assert!(lines.map_while(Result::ok).any(|l| l.ends_with("held")));
        assert_eq!(rig.size("main"), (1920, 1080));
        if both {
            // Neither has the time to do anything.
            rig.screens.world(|w| w.refuses = 1000);
            tether.kill().unwrap();
            tether.wait().unwrap();
            kill(rig.guard());
            rig.screens.world(|w| w.refuses = 0);
            assert_eq!(rig.size("main"), (1920, 1080));
            let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
            rig.until("quiet", || next.runs() == (false, 0));
        } else {
            tether.kill().unwrap();
            tether.wait().unwrap();
        }
        rig.until("as before", || all_of_it(&rig) == before);
        rig.until("the note gone", || !rig.record().contains("\"before\""));
    }
}

#[test]
fn a_size_needs_no_trial_and_nothing_of_it_is_remembered() {
    let rig = sized_rig(|_| {});
    let lease = rig.resize(SIZE);
    assert_eq!((lease.shape(), lease.trial_left()), (Some(ShapeNow::Matched), None));
    assert!(!rig.shaper.keep(true), "there is nothing to answer");
    rig.pass(60_000);
    assert_eq!(rig.size("main"), (1920, 1080), "it stays as long as it is watched");
    assert!(!rig.screens.world(|w| w.saved != vec![monitor("left", -2560, 1440), monitor("main", 0, 1440)]));
    drop(lease);
    rig.pass(3_000);
    rig.until_own();
    assert!(!rig.shaper.has_sizes());
    assert!(rig.record().contains("\"sizes\":[]"), "{}", rig.record());
    assert!(!rig.done().iter().any(|d| d.contains("add") || d.contains("remove")), "the driver is not asked");
}

#[test]
fn from_full_screen_to_the_small_preview_and_back_a_size_does_not_flicker() {
    let rig = sized_rig(|_| {});
    let full = rig.resize(SIZE);
    let done = rig.done();
    drop(full);
    rig.pass(2_000);
    let small = rig.resize(SIZE);
    rig.pass(10_000);
    assert_eq!(rig.done(), done);
    // Another size: the latest one decides.
    let other = rig.resize(PcSize { width: 1280, height: 720 });
    assert_eq!(small.shape(), None);
    drop((small, other));
    rig.pass(3_000);
    rig.until_own();
}

/// The signal and its rate stay, so nothing goes black.
#[test]
fn a_size_keeps_the_signal_and_a_larger_one_is_not_to_be_had() {
    let rig = sized_rig(|_| {});
    let lease = rig.resize(PcSize { width: 1920, height: 1200 });
    let main = rig.main().0;
    assert_eq!((main.signal, main.rate, main.region), ((2560, 1440), 240_000, [128, 0, 2432, 1440]));
    drop(lease);
    rig.pass(3_000);
    rig.until_own();
    // One that needs a signal of its own could leave the monitor black, with no way back at
    // the PC. Also while a smaller size is on, which could go to it without a question.
    let larger = PcSize { width: 3840, height: 2160 };
    let rig = sized_rig(|_| {});
    let before = all_of_it(&rig);
    assert_eq!(rig.shaper.want(MAIN, larger).0, ShapeNow::Failed);
    assert_eq!((rig.launches(), all_of_it(&rig)), (0, before.clone()));
    let lease = rig.resize(SIZE);
    assert_eq!(rig.shaper.want(MAIN, larger).0, ShapeNow::Failed);
    drop(lease);
    rig.until_own();
    assert_eq!(all_of_it(&rig), before);
}

#[test]
fn what_cannot_be_had_changes_nothing() {
    // By Windows' own test, which is asked of the signal there is and of no other, by something in full screen, by another program's size, by a size
    // nobody has listed, and by a size that is one only for another rate.
    type Change = fn(&mut World);
    let cases: [(PcSize, ShapeNow, Change); 6] = [
        (SIZE, ShapeNow::Failed, |w| w.sizes_refused = true),
        (SIZE, ShapeNow::Busy, |w| w.full_screen = true),
        (SIZE, ShapeNow::Borrowed, |w| w.now[1].width = 1600),
        (PcSize { width: 1900, height: 1000 }, ShapeNow::Failed, |_| {}),
        (PcSize { width: 800, height: 600 }, ShapeNow::Failed, |w| w.modes.push(mode(800, 600, 60))),
        (PcSize { width: 1600, height: 900 }, ShapeNow::Failed, |w| w.modes.push(mode(1600, 900, 360))),
    ];
    for (size, why, change) in cases {
        let rig = sized_rig(change);
        let before = all_of_it(&rig);
        let (now, lease) = rig.shaper.want(MAIN, size);
        assert_eq!((now, lease.is_none(), rig.launches()), (why, true, 0));
        assert_eq!((all_of_it(&rig), rig.bar()), (before, Told::Own));
    }
}

/// What another program does for a while is waited out, for a size as for a shape.
#[test]
fn a_size_waits_for_a_game_or_another_program_and_then_goes_back() {
    for asked in [false, true] {
        let rig = sized_rig(|_| {});
        let before = all_of_it(&rig);
        let lease = rig.resize(SIZE);
        let ours = {
            rig.until_noted();
            rig.screens.world(|w| {
                let other = Monitor {
                    width: 1280,
                    height: 720,
                    signal: (1280, 720),
                    region: [0, 0, 1280, 720],
                    ..w.now[1].clone()
                };
                std::mem::replace(&mut w.now[1], other)
            })
        };
        lease.look();
        assert_eq!(lease.shape(), Some(ShapeNow::Borrowed));
        drop(lease);
        rig.pass(3_000);
        assert_eq!(rig.size("main"), (1280, 720));
        if asked {
            rig.shaper.back();
        } else {
            rig.screens.world(|w| w.now[1] = ours);
        }
        rig.until_own();
        assert_eq!(all_of_it(&rig), before);
    }
}

/// M9: a game may run at the very size the phone has set.
#[test]
fn a_game_at_the_phones_size_keeps_it_until_it_ends() {
    let rig = sized_rig(|_| {});
    let before = all_of_it(&rig);
    let lease = rig.resize(SIZE);
    rig.until_noted();
    rig.screens.world(|w| w.full_screen = true);
    drop(lease);
    rig.pass(3_000);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!((rig.size("main"), rig.bar()), ((1920, 1080), Told::Sized(1920, 1080)));
    assert_eq!(rig.shaper.want(MAIN, SIZE).0, ShapeNow::Busy);
    rig.screens.world(|w| w.full_screen = false);
    rig.until_own();
    assert_eq!(all_of_it(&rig), before);
    // A scale that was chosen at the PC before the game stays all the same.
    let lease = rig.resize(SIZE);
    rig.until_noted();
    rig.screens.world(|w| (w.full_screen, w.looks[1].percent) = (true, Some(175)));
    drop(lease);
    rig.pass(3_000);
    rig.screens.world(|w| w.full_screen = false);
    rig.until_own();
    assert_eq!(rig.screens.world(|w| w.looks[1].percent), Some(175));
    // A person who asks does not wait for it.
    let lease = rig.resize(SIZE);
    rig.screens.world(|w| w.full_screen = true);
    rig.shaper.back();
    rig.until_own();
    drop(lease);
    // Nor does a shape that nobody has said looks right: the monitor may be black.
    let rig = self::rig();
    let _lease = rig.want();
    rig.screens.world(|w| w.full_screen = true);
    rig.pass(15_000);
    rig.until_back();
}

/// The saved rule: what is saved with Tether's size goes back, and only that of it.
#[test]
fn a_size_that_is_saved_with_something_else_goes_back_and_the_rest_stays() {
    let rig = sized_rig(|_| {});
    let before = rig.main().0;
    let lease = rig.resize(SIZE);
    rig.until_noted();
    // Windows' settings save everything there is with a change on the other monitor.
    rig.screens.world(|w| {
        w.now[0].rate = 60_000;
        w.saved = w.now.clone();
    });
    lease.look();
    drop(lease);
    rig.pass(3_000);
    rig.until_own();
    assert_eq!(rig.main(), (before.clone(), before), "{:?}", rig.done());
    assert_eq!(rig.screens.world(|w| (w.now[0].rate, w.saved[0].rate)), (60_000, 60_000));
    // Only the rate of the same monitor.
    let rig = sized_rig(|_| {});
    let lease = rig.resize(SIZE);
    rig.until_noted();
    rig.screens.world(|w| {
        w.now[1].rate = 120_000;
        w.saved = w.now.clone();
    });
    drop(lease);
    rig.pass(3_000);
    rig.until_own();
    let (now, saved) = rig.main();
    assert_eq!((now.rate, saved.rate, saved.width), (120_000, 120_000, 2560));
}

#[test]
fn another_size_chosen_in_windows_settings_meanwhile_stays() {
    let rig = sized_rig(|_| {});
    let lease = rig.resize(SIZE);
    rig.until_noted();
    rig.screens.world(|w| {
        w.now[1] = Monitor { width: 1280, height: 720, ..monitor("main", 0, 1440) };
        w.saved = w.now.clone();
    });
    let theirs = all_of_it(&rig);
    lease.look();
    assert_eq!(lease.shape(), None);
    drop(lease);
    rig.pass(3_000);
    rig.until_back();
    assert_eq!(all_of_it(&rig), theirs);
}

/// N3 for a size: a note that is left over, and by now Windows has saved that same size.
#[test]
fn the_same_size_chosen_after_both_had_ended_stays_and_is_said() {
    let rig = sized_rig(|_| {});
    let lease = rig.resize(SIZE);
    rig.until_noted();
    let note = rig.record();
    drop(lease);
    rig.pass(3_000);
    rig.until_own();
    std::fs::write(rig.dir.path().join("shape.json"), note).unwrap();
    let before = all_of_it(&rig);
    rig.screens.world(|w| {
        (w.now[1].width, w.now[1].height) = (1920, 1080);
        w.saved = w.now.clone();
    });
    let theirs = all_of_it(&rig);
    let bar = Arc::new(Mutex::new(Told::Own));
    let told = bar.clone();
    let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), move |how| *told.lock().unwrap() = how);
    rig.until("quiet", || next.runs() == (false, 0));
    assert_eq!((all_of_it(&rig), *bar.lock().unwrap()), (theirs.clone(), Told::Stuck));
    next.leave_it();
    assert_eq!((all_of_it(&rig), *bar.lock().unwrap()), (theirs, Told::Own));
    assert!(!rig.record().contains("\"before\""));
    drop(before);
}

/// The owner's rule says all settings, so what Windows keeps to is said.
#[test]
fn a_rate_that_windows_keeps_is_said_until_it_is_right_again() {
    let rig = sized_rig(|_| {});
    let left = |rig: &Rig| rig.shaper.leftover().map(|l| (l.what, l.monitor));
    drop(rig.resize(SIZE));
    rig.screens.world(|w| w.stuck_rate = true);
    rig.pass(3_000);
    rig.until_own();
    assert_eq!(left(&rig), Some((Left::Rate(59), Some("The left one".into()))));
    assert_eq!(rig.bar(), Told::Own, "there is nothing Tether could put back");
    // Still so after another viewing, which found it like that.
    drop(rig.resize(SIZE));
    assert_eq!(rig.bar(), Told::Sized(1920, 1080));
    rig.pass(3_000);
    rig.until_own();
    assert_eq!(left(&rig), Some((Left::Rate(59), Some("The left one".into()))));
    // Windows says that something changed, and it was something else.
    let told = rig.bar.lock().unwrap().len();
    rig.shaper.look_again();
    assert!(left(&rig).is_some());
    rig.screens.world(|w| (w.stuck_rate, w.now[0].rate) = (false, 240_000));
    rig.shaper.look_again();
    assert_eq!(left(&rig), None);
    assert!(rig.bar.lock().unwrap().len() > told, "whoever shows it hears of it");
}

#[test]
fn what_windows_keeps_can_be_closed_and_another_choice_ends_it() {
    let rig = sized_rig(|w| w.stuck_rate = true);
    drop(rig.resize(SIZE));
    rig.pass(3_000);
    rig.until_own();
    assert!(rig.shaper.leftover().is_some());
    rig.shaper.leave_it();
    assert_eq!(rig.shaper.leftover(), None);
    drop(rig.resize(SIZE));
    rig.pass(3_000);
    rig.until_own();
    // It was as it is now before that viewing.
    assert_eq!(rig.shaper.leftover(), None);
    let rig = sized_rig(|w| w.stuck_rate = true);
    drop(rig.resize(SIZE));
    rig.pass(3_000);
    rig.until_own();
    rig.screens.world(|w| (w.stuck_rate, w.now[0].rate) = (false, 144_000));
    rig.shaper.look_again();
    assert_eq!(rig.shaper.leftover(), None, "someone has chosen that");
}

#[test]
fn hdr_a_scale_and_another_main_monitor_are_named() {
    // HDR that does not come back.
    let rig = sized_rig(|_| {});
    let lease = rig.resize(SIZE);
    rig.until_noted();
    rig.screens.world(|w| w.keeps_hdr = true);
    drop(lease);
    rig.pass(3_000);
    rig.until("tried", || rig.shaper.leftover().is_some());
    rig.until_quiet();
    assert_eq!(rig.shaper.leftover().unwrap().what, Left::Hdr(false));
    assert_eq!((rig.bar(), rig.size("main")), (Told::Stuck, (2560, 1440)));
    // The person turns it on: it is right again, and nothing is left to do.
    rig.screens.world(|w| (w.keeps_hdr, w.looks[1].hdr) = (false, Some(true)));
    rig.shaper.look_again();
    assert_eq!((rig.shaper.leftover(), rig.bar()), (None, Told::Own));
    assert!(!rig.record().contains("\"before\""));

    let rig = sized_rig(|_| {});
    let lease = rig.resize(SIZE);
    rig.until_noted();
    rig.screens.world(|w| w.keeps_scale = true);
    drop(lease);
    rig.pass(3_000);
    rig.until("tried", || rig.shaper.leftover().is_some());
    assert_eq!(rig.shaper.leftover().unwrap().what, Left::Scale(100));
    rig.until_quiet();
    rig.shaper.leave_it();
    assert_eq!((rig.shaper.leftover(), rig.bar()), (None, Told::Own));

    let rig = sized_rig(|_| {});
    let lease = rig.resize(SIZE);
    rig.screens.world(|w| w.other_main = true);
    drop(lease);
    rig.pass(3_000);
    rig.until("tried", || rig.shaper.leftover().is_some());
    let left = rig.shaper.leftover().unwrap();
    assert_eq!((left.what, left.monitor), (Left::Main, Some("The left one".into())));
}

/// M5: the bar is on the main screen, whichever the phone has set.
#[test]
fn with_two_screens_the_one_that_was_set_has_a_name() {
    let rig = sized_rig(|_| {});
    assert_eq!(rig.shaper.set_on(), None);
    let (_, lease) = rig.shaper.want(LEFT, SIZE);
    assert_eq!(rig.shaper.set_on(), Some("The left one".into()));
    rig.shaper.back();
    drop(lease);
    assert_eq!(rig.shaper.set_on(), None);
    let rig = sized_rig(|w| (w.now, w.saved) = (vec![monitor("main", 0, 1440)], vec![monitor("main", 0, 1440)]));
    let _lease = rig.shaper.want(MAIN, SIZE).1.unwrap();
    assert_eq!(rig.shaper.set_on(), None, "there is only this one");
}

/// M6: that is no fault of the size, and in a moment it works.
#[test]
fn while_another_is_not_back_yet_the_phone_is_told_to_wait() {
    let rig = sized_rig(|_| {});
    let lease = rig.resize(SIZE);
    rig.screens.world(|w| w.refuses = u32::MAX);
    drop(lease);
    rig.pass(3_000);
    rig.until("tried", || rig.bar() == Told::Stuck);
    assert_eq!(rig.shaper.want(MAIN, PcSize { width: 1280, height: 720 }).0, ShapeNow::Waiting);
    // The words are only for a phone that asks for a size.
    assert_eq!(rig.shaper.want(MAIN, PHONE).0, ShapeNow::Failed);
    rig.screens.world(|w| w.refuses = 0);
    rig.shaper.back();
    rig.until_own();
}

/// M8: a phone that asks without end does not switch the monitor without end.
#[test]
fn between_two_sizes_there_is_a_pause() {
    let rig = sized_rig(|_| {});
    let (now, looks) = (rig.clock(), Arc::new(AtomicUsize::new(0)));
    let looked = looks.clone();
    let clock = move || {
        looked.fetch_add(1, Ordering::SeqCst);
        now()
    };
    let options = Options { pause: Duration::from_secs(2), ..options(Arc::new(clock)) };
    let shaper = Arc::new(shaper(rig.dir.path(), "tether", options, |_| {}));
    let small = PcSize { width: 1280, height: 720 };
    let first = shaper.want(MAIN, SIZE);
    assert_eq!(first.0, ShapeNow::Matched);
    // Full screen and back, or a new quality: nothing to change, and nothing to wait for.
    let again = shaper.want(MAIN, SIZE);
    assert_eq!(again.0, ShapeNow::Matched);
    // Two more at once: only the latest one comes to it.
    let ask = |size| {
        let (shaper, before) = (shaper.clone(), looks.load(Ordering::SeqCst));
        let asks = std::thread::spawn(move || shaper.want(MAIN, size));
        rig.until("waiting", || looks.load(Ordering::SeqCst) > before);
        asks
    };
    let older = ask(small);
    rig.pass(1_000);
    let last = ask(PcSize { width: 1920, height: 1200 });
    assert_eq!(older.join().unwrap().0, ShapeNow::Overtaken);
    rig.pass(900);
    assert_eq!(rig.size("main"), (1920, 1080), "not yet");
    rig.pass(200);
    let last = last.join().unwrap();
    assert_eq!(last.0, ShapeNow::Matched);
    assert_eq!(rig.size("main"), (1920, 1200));
    assert!(!rig.done().iter().any(|d| d.contains("1280x720")), "{:?}", rig.done());
    shaper.back();
}

#[test]
fn what_windows_keeps_is_said_in_one_plain_sentence() {
    let said = |what, monitor: Option<&str>| Leftover { what, monitor: monitor.map(Into::into) }.sentence();
    let end = " You can change it in Windows\u{2019} display settings.";
    for (what, monitor, words) in [
        (Left::Rate(120), None, "Windows kept 120 Hz on this screen."),
        (Left::Rate(60), Some("Desk"), "Windows kept 60 Hz on the screen \u{201c}Desk\u{201d}."),
        (Left::Hdr(false), None, "HDR is still off for this screen."),
        (Left::Hdr(true), Some("Desk"), "HDR is still on for the screen \u{201c}Desk\u{201d}."),
        (Left::Scale(150), None, "Windows kept a display scale of 150% on this screen."),
        (Left::Main, Some("Desk"), "Windows kept \u{201c}Desk\u{201d} as the main screen."),
        (Left::Scaling, None, "Windows fits the picture in another way on this screen."),
    ] {
        assert_eq!(said(what, monitor), format!("{words}{end}"));
    }
}

/// The scale could not be put back after a listed size: the note is left over.
fn sized_given_up(rig: &Rig) {
    let lease = rig.resize(SIZE);
    rig.until_noted();
    rig.screens.world(|w| w.keeps_scale = true);
    drop(lease);
    rig.pass(3_000);
    rig.until_quiet();
    assert_eq!((rig.size("main"), rig.bar()), ((2560, 1440), Told::Stuck));
    rig.screens.world(|w| w.keeps_scale = false);
}

/// The monitor was switched off while it had a phone's size, and everything else is still to come.
fn left_while_away(rig: &Rig) {
    let lease = rig.resize(SIZE);
    rig.until_noted();
    unplug(rig);
    lease.look();
    drop(lease);
    rig.until_quiet();
    assert!(rig.shaper.waits());
}

/// N4: a remote desktop may well choose the very size that a phone had.
#[test]
fn another_program_at_the_size_the_phone_had_keeps_it() {
    for signal in [(1920, 1080), (2560, 1440)] {
        for viewing in [false, true] {
            let rig = sized_rig(|_| {});
            sized_given_up(&rig);
            rig.screens.world(|w| {
                let region = [0, 0, signal.0, signal.1];
                w.now[1] = Monitor { width: 1920, height: 1080, signal, region, ..w.now[1].clone() };
                w.done.clear();
            });
            let theirs = all_of_it(&rig);
            if viewing {
                let (now, lease) = rig.shaper.want(MAIN, PcSize { width: 1280, height: 720 });
                assert_eq!((now, lease.is_none()), (ShapeNow::Borrowed, true));
            } else {
                rig.pass(60_000);
                rig.until_quiet();
            }
            assert_eq!((all_of_it(&rig), rig.done()), (theirs, vec![]), "{signal:?}");
            // It ends, and what is missing comes after all.
            rig.screens.world(|w| w.now = w.saved.clone());
            rig.shaper.back();
            rig.until_own();
            assert_eq!(rig.screens.world(|w| w.looks[1].percent), Some(125));
        }
    }
}

/// N6: nobody has chosen anything by switching a monitor off.
#[test]
fn a_note_that_is_left_over_waits_for_a_monitor_that_goes_off() {
    for how in ["a later try", "a person", "the next start"] {
        let rig = sized_rig(|_| {});
        let before = all_of_it(&rig);
        sized_given_up(&rig);
        unplug(&rig);
        let next = match how {
            "the next start" => shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {}),
            _ => rig.shaper.clone(),
        };
        if how == "a person" {
            next.back();
        } else {
            rig.pass(60_000);
        }
        rig.until("quiet", || next.runs() == (false, 0));
        assert!(next.waits() && next.leftover().is_none(), "{how}");
        plug_in(&rig);
        next.look_again();
        rig.until("back", || all_of_it(&rig) == before);
        rig.until("quiet", || next.runs() == (false, 0));
        assert!(!next.waits() && !rig.record().contains("\"before\""), "{how}");
    }
}

/// N7: what Windows does not tell just then is nobody's choice either.
#[test]
fn a_look_that_is_not_told_when_the_monitor_returns_is_not_a_choice() {
    for (percent, hdr) in [(None, None), (Some(100), None), (None, Some(false))] {
        let rig = sized_rig(|_| {});
        let before = all_of_it(&rig);
        left_while_away(&rig);
        plug_in(&rig);
        rig.screens.world(|w| {
            (w.looks[1].percent, w.looks[1].hdr) = (percent, hdr);
            (w.keeps_scale, w.keeps_hdr) = (percent.is_none(), hdr.is_none());
        });
        rig.shaper.look_again();
        rig.until_quiet();
        assert!(rig.record().contains("\"before\""), "{percent:?} {hdr:?}: it still waits");
        // Windows has a word to say, but none about that.
        rig.shaper.look_again();
        assert!(rig.record().contains("\"before\""), "{percent:?} {hdr:?}: it is not right yet");
        rig.screens.world(|w| {
            w.looks[1].percent = w.looks[1].percent.or(Some(100));
            w.looks[1].hdr = w.looks[1].hdr.or(Some(false));
            (w.keeps_scale, w.keeps_hdr) = (false, false);
        });
        rig.pass(30_000);
        rig.until("back", || all_of_it(&rig) == before);
        rig.until_own();
    }
    // It never tells: five looks, and then it only stands there.
    let rig = sized_rig(|_| {});
    left_while_away(&rig);
    plug_in(&rig);
    rig.screens.world(|w| (w.looks[1].percent, w.keeps_scale) = (None, true));
    rig.shaper.look_again();
    rig.until_quiet();
    rig.until_given_up(&rig.shaper);
    rig.screens.world(|w| (w.looks[1].percent, w.keeps_scale) = (Some(100), false));
    rig.pass(3_600_000);
    assert_eq!((rig.screens.world(|w| w.looks[1].percent), rig.bar()), (Some(100), Told::Stuck));
    // Told once, and then not any more, neither the scale nor the monitor's looks at all.
    for all in [false, true] {
        let rig = sized_rig(|_| {});
        let before = all_of_it(&rig);
        sized_given_up(&rig);
        let looks = rig.screens.world(|w| {
            let looks = w.looks.clone();
            if all {
                w.looks.clear()
            } else {
                w.looks[1].percent = None
            }
            looks
        });
        rig.shaper.look_again();
        assert!(rig.record().contains("\"before\""), "{all}");
        rig.screens.world(|w| w.looks = looks);
        rig.shaper.back();
        rig.until_own();
        assert_eq!(all_of_it(&rig), before);
    }
    // While the size was on, too.
    let rig = sized_rig(|_| {});
    let before = all_of_it(&rig);
    let lease = rig.resize(SIZE);
    rig.until_noted();
    rig.screens.world(|w| (w.looks[1].percent, w.looks[1].hdr) = (None, None));
    drop(lease);
    rig.pass(3_000);
    rig.until_own();
    assert_eq!(all_of_it(&rig), before);
}

/// N8: nobody has said that it looks right, so it does not wait for whatever is in full screen.
#[test]
fn a_shape_on_trial_goes_back_under_a_game_however_it_ends() {
    let rig = rig();
    let lease = rig.want();
    rig.screens.world(|w| w.full_screen = true);
    drop(lease);
    rig.pass(3_000);
    rig.until("back", || !rig.matched());
    rig.until_quiet();
    rig.screens.world(|w| w.full_screen = false);
    // Tether is killed.
    let mut tether = tether_that_holds(&rig);
    let guard = rig.guard();
    rig.screens.world(|w| w.full_screen = true);
    tether.kill().unwrap();
    tether.wait().unwrap();
    rig.until("the second process gone", || !rig.alive(guard));
    assert!(!rig.matched());
    // One that was kept waits, whoever sees to it.
    let rig = kept_rig();
    let lease = rig.want();
    rig.screens.world(|w| w.full_screen = true);
    drop(lease);
    rig.pass(3_000);
    std::thread::sleep(Duration::from_millis(200));
    assert!(rig.matched());
    rig.screens.world(|w| w.full_screen = false);
    rig.until_back();
    // Also if it was kept only now.
    let rig = self::rig();
    let lease = rig.want();
    assert!(rig.shaper.keep(true) && !rig.record().contains("\"trial\":true"));
    rig.screens.world(|w| w.full_screen = true);
    drop(lease);
    rig.pass(3_000);
    std::thread::sleep(Duration::from_millis(200));
    assert!(rig.matched());
    rig.screens.world(|w| w.full_screen = false);
    rig.until_back();
}

/// F7: both processes died before the note said that the shape was on.
#[test]
fn a_shape_on_trial_does_not_wait_for_a_game_at_the_next_start() {
    let rig = rig();
    let lease = rig.want();
    let note = rig.record().replace("\"on\":true", "\"on\":false");
    assert!(note.contains("\"trial\":true"));
    let shaped = rig.screens.world(|w| w.now.clone());
    drop(lease);
    rig.shaper.back();
    rig.until_back();
    for (trial, waits) in [(true, false), (false, true)] {
        let note = note.replace("\"trial\":true", &format!("\"trial\":{trial}"));
        std::fs::write(rig.dir.path().join("shape.json"), note).unwrap();
        rig.screens.world(|w| (w.now, w.full_screen) = (shaped.clone(), true));
        let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
        if waits {
            std::thread::sleep(Duration::from_millis(500));
            assert!(rig.matched());
        } else {
            rig.until("back", || !rig.matched());
        }
        rig.screens.world(|w| w.full_screen = false);
        rig.until("back", || !rig.matched() && next.runs() == (false, 0));
    }
}

/// N9: pressed twice, and the second time there was nothing left to do.
#[test]
fn a_press_too_many_is_not_kept_for_another_time() {
    let rig = sized_rig(|_| {});
    let lease = rig.want();
    rig.until_noted();
    rig.screens.world(|w| w.keeps_scale = true);
    drop(lease);
    rig.pass(3_000);
    rig.until_quiet();
    rig.screens.world(|w| w.keeps_scale = false);
    rig.shaper.back();
    assert_eq!(rig.shaper.runs().1, 1, "the size is still being taken off the list");
    rig.shaper.back();
    rig.until_quiet();
    left_while_away(&rig);
    plug_in(&rig);
    rig.screens.world(|w| w.looks[1].percent = Some(175));
    rig.shaper.look_again();
    rig.until_quiet();
    assert_eq!(rig.screens.world(|w| w.looks[1].percent), Some(175), "the owner's");
}

/// N11: whoever wants the screen back does not want the next size either.
#[test]
fn put_back_during_the_pause_the_waiting_size_does_not_come() {
    for how in [Shaper::back as fn(&Shaper), Shaper::close] {
        let rig = sized_rig(|_| {});
        let options = Options { pause: Duration::from_secs(2), ..options(rig.clock()) };
        let shaper = Arc::new(shaper(rig.dir.path(), "tether", options, |_| {}));
        let _first = shaper.want(MAIN, SIZE);
        let (other, asked) = (shaper.clone(), shaper.asks().0);
        let asks = std::thread::spawn(move || other.want(MAIN, PcSize { width: 1280, height: 720 }));
        // It has asked, and from then on it waits: whoever asks later is not to be put off.
        rig.until("asked", || shaper.asks().0 > asked);
        how(&shaper);
        rig.pass(2_100);
        let second = asks.join().unwrap();
        assert_eq!((second.0, second.1.is_none()), (ShapeNow::Waiting, true));
        rig.until("back", || rig.size("main") == (2560, 1440));
        assert!(!rig.done().iter().any(|d| d.contains("1280x720")), "{:?}", rig.done());
    }
}

#[test]
fn put_back_while_the_last_size_goes_the_next_one_does_not_come() {
    for (wish, word) in
        [(Wish::Size(PcSize { width: 1280, height: 720 }), ShapeNow::Waiting), (PHONE.into(), ShapeNow::Failed)]
    {
        let rig = sized_rig(|_| {});
        let options = Options { retry: Duration::from_millis(500), ..options(rig.clock()) };
        let shaper = Arc::new(shaper(rig.dir.path(), "tether", options, |_| {}));
        let first = shaper.want(MAIN, SIZE).1;
        rig.until_noted();
        rig.screens.world(|w| w.refuses = 1_000);
        drop(first);
        rig.pass(3_000);
        let (other, asked) = (shaper.clone(), shaper.asks().0);
        let asks = std::thread::spawn(move || other.want(MAIN, wish));
        rig.until("asked", || shaper.asks().0 > asked);
        shaper.back();
        rig.screens.world(|w| w.refuses = 0);
        let second = asks.join().unwrap();
        assert_eq!((second.0, second.1.is_none()), (word, true));
        rig.until("back", || rig.size("main") == (2560, 1440) && shaper.runs() == (false, 0));
        assert_eq!(rig.done().iter().filter(|d| d.contains("main ") && !d.contains("main 2560x1440")).count(), 1);
    }
}

/// N12: Windows does not say that a film has ended.
#[test]
fn a_monitor_that_returned_under_a_game_is_looked_at_a_few_times_more() {
    let rig = sized_rig(|_| {});
    let before = all_of_it(&rig);
    left_while_away(&rig);
    rig.screens.world(|w| w.full_screen = true);
    plug_in(&rig);
    rig.shaper.look_again();
    rig.pass(30_000);
    assert!(rig.shaper.waits() && all_of_it(&rig) != before);
    rig.screens.world(|w| w.full_screen = false);
    rig.pass(60_000);
    rig.until("back", || all_of_it(&rig) == before);
    rig.until_own();
    assert!(!rig.shaper.waits());
    // Not for ever: after five it waits for a word of Windows.
    left_while_away(&rig);
    rig.screens.world(|w| w.full_screen = true);
    plug_in(&rig);
    rig.shaper.look_again();
    assert!(rig.until_given_up(&rig.shaper) >= 5);
    rig.screens.world(|w| w.full_screen = false);
    rig.pass(3_600_000);
    assert!(rig.shaper.waits() && all_of_it(&rig) != before);
    rig.shaper.look_again();
    rig.until("back", || all_of_it(&rig) == before);
    rig.until_own();
}

/// N14: it may never come back, or count as another one in another socket.
#[test]
fn what_waits_for_a_monitor_goes_with_the_shapes_or_after_a_month() {
    let rig = sized_rig(|_| {});
    left_while_away(&rig);
    assert!(rig.shaper.has_sizes(), "there is something to forget");
    let told = rig.bar.lock().unwrap().len();
    assert!(rig.shaper.forget());
    assert!(!rig.shaper.waits() && !rig.shaper.has_sizes() && !rig.record().contains("\"before\""));
    assert!(rig.bar.lock().unwrap().len() > told, "whoever listens for it hears that it is over");

    let rig = sized_rig(|_| {});
    left_while_away(&rig);
    let note: serde_json::Value = serde_json::from_str(&rig.record()).unwrap();
    for (days, waits) in [(29, true), (31, false)] {
        let mut note = note.clone();
        let mark = note["away"][0]["mark"].as_u64().unwrap();
        note["away"][0]["mark"] = (mark - days * 24 * 3600 * 1_000_000_000).into();
        std::fs::write(rig.dir.path().join("shape.json"), note.to_string()).unwrap();
        let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
        assert_eq!((next.waits(), rig.record().contains("\"before\"")), (waits, waits), "{days} days");
    }
}

/// N5: the phone had set 150, which nobody kept, and then a size.
#[test]
fn what_a_scale_was_before_it_was_tried_comes_back_with_the_size() {
    for how in ["Tether", "its second process", "the next start"] {
        for early in [true, false] {
            let rig = sized_rig(|_| {});
            let before = all_of_it(&rig);
            rig.screens.world(|w| w.looks[1].percent = Some(150));
            let lease = rig.resize(SIZE);
            assert!(!rig.shaper.unkept(LEFT, 125), "another monitor");
            // Writing the note can hold up a busy disk for seconds. "No" is "not now" then, and
            // whoever asks does so again, as the controller does.
            let unkept = || rig.until("noted as not kept", || rig.shaper.unkept(MAIN, 125));
            if early {
                unkept();
            }
            rig.until_noted();
            if !early {
                unkept();
            }
            let note = rig.record();
            match how {
                "Tether" => {
                    drop(lease);
                    rig.pass(3_000);
                }
                _ => kill(rig.guard()),
            }
            rig.until_own();
            if how == "the next start" {
                std::fs::write(rig.dir.path().join("shape.json"), note).unwrap();
                rig.screens.world(|w| w.looks[1].percent = Some(150));
                let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
                rig.until("quiet", || next.runs() == (false, 0));
            }
            assert_eq!(all_of_it(&rig), before, "{how} {early}");
            assert!(!rig.shaper.unkept(MAIN, 200), "it is over");
        }
    }
}

/// N10: a remote desktop has just taken the screen, or the size has just gone back.
#[test]
fn a_scale_for_a_size_that_is_not_there_is_not_noted() {
    let rig = sized_rig(|_| {});
    let lease = rig.resize(SIZE);
    rig.until_noted();
    let note = rig.record();
    rig.screens.world(|w| {
        let region = [0, 0, 1280, 720];
        w.now[1] = Monitor { width: 1280, height: 720, signal: (1280, 720), region, ..w.now[1].clone() };
    });
    assert!(!rig.shaper.scaled(MAIN, 150) && !rig.shaper.unkept(MAIN, 150));
    assert_eq!(rig.record(), note);
    rig.screens.world(|w| w.now = w.saved.clone());
    drop(lease);
    rig.pass(3_000);
    rig.until_own();
    assert!(!rig.shaper.scaled(MAIN, 150));
}

/// N5: while the size waits for a game to end, a scale from the phone is still for that size.
#[test]
fn a_scale_chosen_while_the_size_waits_for_a_game_goes_with_it() {
    let rig = sized_rig(|_| {});
    let before = all_of_it(&rig);
    let lease = rig.resize(SIZE);
    rig.until_noted();
    rig.screens.world(|w| w.full_screen = true);
    drop(lease);
    rig.pass(3_000);
    std::thread::sleep(Duration::from_millis(200));
    assert!(rig.shaper.viewing(MAIN).is_some());
    assert!(rig.shaper.scaled(MAIN, 150));
    rig.screens.world(|w| w.looks[1].percent = Some(150));
    rig.screens.world(|w| w.full_screen = false);
    rig.until_own();
    assert_eq!((all_of_it(&rig), rig.shaper.viewing(MAIN)), (before, None));
    // Without the second process it cannot be noted, and so it is not set either.
    let rig = sized_rig(|_| {});
    let before = all_of_it(&rig);
    let _lease = rig.resize(SIZE);
    rig.until_noted();
    rig.screens.world(|w| w.refuses = 1_000);
    kill(rig.guard());
    rig.until("tried", || rig.screens.world(|w| w.refuses < 1_000));
    assert!(rig.shaper.viewing(MAIN).is_some() && !rig.shaper.scaled(MAIN, 150));
    rig.screens.world(|w| w.refuses = 0);
    rig.until_own();
    assert_eq!((all_of_it(&rig), rig.shaper.viewing(MAIN)), (before, None));
}

// The real rules for the scale over those for the size, on the same pretend screens.

mod common;

impl common::Screens for Pretend {
    fn scales(&self) -> Vec<(tether_control::Scale, String)> {
        self.world(|w| {
            let percent = |key: &str| w.looks.iter().find(|l| l.key == key).and_then(|l| l.percent).unwrap();
            let choices = vec![100, 125, 150, 175];
            let scale = |m: &Monitor| tether_control::Scale {
                x: m.x,
                y: m.y,
                percent: percent(&m.key),
                recommended: 100,
                choices: choices.clone(),
            };
            w.now.iter().map(|m| (scale(m), m.key.clone())).collect()
        })
    }
    fn set(&self, at: (i32, i32), percent: u16) -> bool {
        let key = self.world(|w| w.now.iter().find(|m| (m.x, m.y) == at).map(|m| m.key.clone()));
        key.is_some_and(|key| self.set_percent(&key, percent))
    }
}

/// What the app does with the two.
#[derive(Clone)]
struct App {
    shaper: Shaper,
    at: Arc<Mutex<(i32, i32)>>,
    lease: Arc<Mutex<Option<Lease>>>,
}

impl tether_control::Hooks for App {
    fn phone_audio_paused(&self) -> Option<bool> {
        None
    }
    fn set_phone_audio_paused(&self, _paused: bool) -> Result<(), tether_link::CommandError> {
        Ok(())
    }
    fn approve_pairing(&self, _name: &str) -> bool {
        false
    }
    fn pc_size(&self) -> Option<bool> {
        Some(true)
    }
    fn screen(&self, ask: &ScreenAsk) -> Result<Box<dyn ScreenSource>, ScreenNo> {
        *self.lease.lock().unwrap() = self.shaper.want(*self.at.lock().unwrap(), ask.size.unwrap()).1;
        Err(ScreenNo::Unavailable)
    }
    fn viewing(&self, at: (i32, i32)) -> Option<u64> {
        self.shaper.viewing(at)
    }
    fn scaled(&self, at: (i32, i32), percent: u16) -> bool {
        self.shaper.scaled(at, percent)
    }
    fn unkept(&self, at: (i32, i32), percent: u16) -> bool {
        self.shaper.unkept(at, percent)
    }
    fn beside(&self, at: (i32, i32), percent: u16, set: &dyn Fn() -> bool) -> bool {
        self.shaper.beside(at, percent, set)
    }
    fn before_power(&self) {
        self.shaper.before_power();
    }
}

type Pc = tether_control::Controller<common::FakeMachine>;

impl App {
    /// A phone watches that screen in another size.
    fn watch(&self, pc: &Pc, at: (i32, i32)) {
        self.asks(pc, at);
        assert!(self.lease.lock().unwrap().is_some());
    }
    fn asks(&self, pc: &Pc, at: (i32, i32)) {
        *self.at.lock().unwrap() = at;
        let ask = ScreenAsk { screen: None, height: 720, fps: 30, shape: None, size: Some(SIZE), over: None };
        assert!(pc.screen(tether_link::Fingerprint([1; 32]), &ask).is_err());
    }
}

fn joined(rig: &Rig, scale_keep: u64) -> (Pc, App) {
    let machine = common::FakeMachine::default();
    machine.pc().screens = Some(Box::new(Pretend { dir: rig.dir.path().into(), who: "person" }));
    let app = App { shaper: rig.shaper.clone(), at: Arc::new(Mutex::new(MAIN)), lease: Arc::default() };
    let options = tether_control::Options { scale_keep: Duration::from_millis(scale_keep), ..Default::default() };
    let file = rig.dir.path().join("control.json");
    (tether_control::Controller::with_options(machine, app.clone(), file, options), app)
}

fn scale_at(at: (i32, i32), percent: u16) -> tether_link::Command {
    tether_link::Command::SetScale { x: at.0, y: at.1, percent }
}

const RIGHT: (i32, i32) = (2560, 0);

/// F1: with another size the corner of a monitor moves, its own or that of another one.
#[test]
fn a_scale_nobody_kept_goes_back_wherever_its_monitor_is_by_then() {
    // Where the scale is tried, where the size is, and whether the second monitor is on the right.
    for (tried, sized, right) in [(LEFT, LEFT, false), (MAIN, LEFT, false), (RIGHT, MAIN, true), (RIGHT, RIGHT, true)] {
        // The size is over before the time is up, or after it; and the scale is tried before the
        // size or, on the other monitor, during it.
        for (over_first, during) in [(false, false), (true, false), (true, true)] {
            if during && tried == sized {
                continue;
            }
            let rig = sized_rig(|w| {
                if right {
                    (w.now[0].x, w.saved[0].x) = (2560, 2560);
                }
            });
            let before = all_of_it(&rig);
            let (pc, app) = joined(&rig, 2_500);
            if during {
                app.watch(&pc, sized);
                rig.until_noted();
                let all = common::Screens::scales(&rig.screens);
                let key = if tried == MAIN { "main" } else { "left" };
                let at = all.iter().find(|(_, k)| k == key).map(|(s, _)| (s.x, s.y)).unwrap();
                pc.run(&scale_at(at, 175)).unwrap();
            } else {
                pc.run(&scale_at(tried, 175)).unwrap();
                app.watch(&pc, sized);
                rig.until_noted();
            }
            if !over_first {
                std::thread::sleep(Duration::from_millis(3_000));
            }
            *app.lease.lock().unwrap() = None;
            rig.pass(3_000);
            rig.until_quiet();
            let what = format!("tried at {tried:?}, size at {sized:?}, over first {over_first}, during {during}");
            rig.until(&what, || all_of_it(&rig) == before);
            // And it stays so.
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(all_of_it(&rig), before, "{what}");
        }
    }
}

/// The scale of the one monitor goes back while the other one begins a size, or ends it.
#[test]
fn a_scale_and_a_size_that_end_together_do_not_spoil_each_other() {
    for begins in [true, false] {
        let rig = sized_rig(|_| {});
        let before = all_of_it(&rig);
        let (pc, app) = joined(&rig, if begins { 300 } else { 2_000 });
        let tried = Instant::now();
        pc.run(&scale_at(LEFT, 175)).unwrap();
        rig.screens.world(|w| w.slow = if begins { 600 } else { 0 });
        app.watch(&pc, MAIN);
        rig.until_noted();
        if !begins {
            // The time of the scale is up in the middle of the change back.
            rig.screens.world(|w| w.slow = 1_500);
            std::thread::sleep(Duration::from_millis(1_200).saturating_sub(tried.elapsed()));
        }
        *app.lease.lock().unwrap() = None;
        rig.pass(3_000);
        rig.until_own();
        rig.until("as before", || all_of_it(&rig) == before);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(all_of_it(&rig), before, "begins: {begins}");
    }
}

/// F4: also when Windows refuses the size.
#[test]
fn a_scale_that_is_kept_while_a_size_begins_is_kept() {
    for refused in [false, true] {
        let rig = sized_rig(|w| w.slow = 700);
        let (pc, app) = joined(&rig, 2_000);
        pc.run(&scale_at(MAIN, 175)).unwrap();
        rig.screens.world(|w| w.sizes_refused = refused);
        std::thread::scope(|s| {
            s.spawn(|| app.asks(&pc, MAIN));
            std::thread::sleep(Duration::from_millis(300));
            pc.run(&tether_link::Command::KeepScale).unwrap();
        });
        assert!(pc.state().scales.iter().all(|s| s.undo.is_none()));
        std::thread::sleep(Duration::from_millis(2_300));
        *app.lease.lock().unwrap() = None;
        rig.pass(3_000);
        rig.until_quiet();
        assert_eq!(rig.screens.world(|w| w.looks[1].percent), Some(175), "refused: {refused}");
    }
}

/// F2: Windows keeps a scale in steps from the recommended one, so what the phone has set for its
/// size can be another number on the monitor's own.
#[test]
fn a_scale_from_the_phone_is_no_choice_of_the_owner_when_the_monitor_returns() {
    for phone in [true, false] {
        for off in [true, false] {
            let rig = sized_rig(|_| {});
            let before = all_of_it(&rig);
            let lease = rig.resize(SIZE);
            rig.until_noted();
            if phone {
                assert!(rig.shaper.scaled(MAIN, 150));
                assert!(rig.screens.set_percent("main", 150));
            }
            let note = rig.record();
            let next = if off {
                unplug(&rig);
                lease.look();
                drop(lease);
                rig.until_quiet();
                plug_in(&rig);
                rig.shaper.clone()
            } else {
                // Both processes had ended, and Windows was started again.
                drop(lease);
                rig.pass(3_000);
                rig.until_own();
                std::fs::write(rig.dir.path().join("shape.json"), note).unwrap();
                rig.screens.world(|w| w.looks[1].percent = Some(200));
                shaper(rig.dir.path(), "next", options(rig.clock()), |_| {})
            };
            rig.screens.world(|w| w.looks[1].percent = Some(200));
            next.look_again();
            rig.until("quiet", || next.runs() == (false, 0));
            // Nobody can tell whose it is: it stays, the bar says so, and a press puts it back.
            rig.until_given_up(&next);
            assert_eq!(rig.screens.world(|w| w.looks[1].percent), Some(200), "phone {phone}, off {off}");
            assert_eq!(rig.record().contains("\"before\""), phone, "phone {phone}, off {off}");
            next.back();
            rig.until("quiet", || next.runs() == (false, 0));
            assert_eq!(all_of_it(&rig) == before, phone, "phone {phone}, off {off}");
        }
    }
}

/// F3: nor what has to wait for the end of a film.
#[test]
fn forgetting_during_a_film_does_not_leave_a_screen_as_the_phone_had_it() {
    let rig = sized_rig(|_| {});
    let before = all_of_it(&rig);
    left_while_away(&rig);
    rig.screens.world(|w| w.full_screen = true);
    plug_in(&rig);
    rig.shaper.look_again();
    assert!(!rig.shaper.forget());
    assert!(rig.shaper.waits());
    rig.screens.world(|w| w.full_screen = false);
    rig.shaper.look_again();
    rig.until_own();
    assert_eq!(all_of_it(&rig), before);
    assert!(rig.shaper.forget() && !rig.shaper.waits());
}

/// F3: only what is still away is forgotten, not what can be put right now.
#[test]
fn forgetting_first_puts_back_what_is_there_again() {
    let rig = sized_rig(|_| {});
    let before = all_of_it(&rig);
    left_while_away(&rig);
    rig.screens.world(|w| w.full_screen = true);
    plug_in(&rig);
    rig.shaper.look_again();
    assert!(rig.shaper.waits() && all_of_it(&rig) != before);
    // The film is over, and Windows does not say so.
    rig.screens.world(|w| w.full_screen = false);
    assert!(rig.shaper.forget());
    rig.until_own();
    assert_eq!(all_of_it(&rig), before);
    assert!(!rig.shaper.waits());
}

/// Another program, such as a remote desktop, has given the monitor a size of its own: it is there, but cannot be put right yet.
#[test]
fn forgetting_beside_a_remote_desktop_does_not_leave_a_screen_as_the_phone_had_it() {
    let rig = sized_rig(|_| {});
    let before = all_of_it(&rig);
    left_while_away(&rig);
    plug_in(&rig);
    rig.screens.world(|w| {
        w.now[1] =
            Monitor { width: 1280, height: 720, signal: (1280, 720), region: [0, 0, 1280, 720], ..w.now[1].clone() }
    });
    rig.shaper.look_again();
    rig.until_quiet();
    assert!(!rig.shaper.forget());
    assert!(rig.shaper.waits());
    rig.screens.world(|w| w.now = w.saved.clone());
    rig.shaper.look_again();
    rig.until_quiet();
    assert_eq!(all_of_it(&rig), before);
}

/// One monitor's size could not go back yet when the scale tried on another one ended: the button does not bring that scale back.
#[test]
fn a_scale_that_was_only_tried_does_not_come_back_with_a_size_that_goes_later() {
    // The time of the scale is a real one. If this PC was so busy that it was up before the tries
    // for the size had ended, that is another case: once more, with a longer one.
    let (rig, before, _pc) = [4_000, 12_000, 36_000]
        .into_iter()
        .find_map(|keep| {
            let rig = sized_rig(|_| {});
            let before = all_of_it(&rig);
            let (pc, app) = joined(&rig, keep);
            let tried = Instant::now();
            pc.run(&scale_at(LEFT, 175)).unwrap();
            app.watch(&pc, MAIN);
            rig.until_noted();
            rig.screens.world(|w| w.keeps_hdr = true);
            *app.lease.lock().unwrap() = None;
            rig.pass(3_000);
            rig.until_quiet();
            if tried.elapsed() < Duration::from_millis(keep) {
                return Some((rig, before, pc));
            }
            // Before its PC is gone.
            drop(pc);
            None
        })
        .expect("the tries for the size end");
    rig.until("the tried scale back", || rig.screens.world(|w| w.looks[0].percent) == Some(150));
    std::thread::sleep(Duration::from_millis(200));
    rig.screens.world(|w| w.keeps_hdr = false);
    rig.shaper.back();
    rig.until_quiet();
    assert_eq!(all_of_it(&rig), before);
}

/// A scale tried on another monitor ends just while the second process is at one of its later
/// tries for the size: the scale that nobody kept must not come back, neither then nor with the
/// button.
#[test]
#[ignore = "a fault that is known and not repaired yet: the tried scale comes back"]
fn a_scale_that_ends_during_a_later_try_does_not_come_back() {
    let mut wrong = Vec::new();
    // Each try reads the looks to see what is to be set, to see whether that was right, and once
    // more at its end; the first one also begins with it.
    for (during, reads) in [("before the second try sets anything", 4), ("at the end of the last try", 12)] {
        let rig = sized_rig(|w| w.looks[0].percent = Some(175));
        let lease = rig.resize(SIZE);
        rig.until_noted();
        rig.screens.world(|w| (w.keeps_hdr, w.reads) = (true, Some(reads)));
        drop(lease);
        rig.pass(3_000);
        rig.until("there", || rig.screens.world(|w| w.stands));
        rig.until("not back at the first try", || rig.bar() == Told::Stuck);
        // As the controller does it when the time of the scale is up.
        assert!(rig.shaper.beside(LEFT, 150, &|| rig.screens.set_percent("left", 150)));
        rig.screens.world(|w| w.reads = None);
        rig.until_quiet();
        let then = rig.screens.world(|w| w.looks[0].percent.unwrap());
        rig.screens.world(|w| w.keeps_hdr = false);
        rig.shaper.back();
        rig.until_quiet();
        let last = rig.screens.world(|w| w.looks[0].percent.unwrap());
        if (then, last) != (150, 150) {
            wrong.push(format!("{during}: {then}%, and {last}% after the button"));
        }
    }
    assert!(wrong.is_empty(), "150% was to stay. {wrong:?}");
}

const TABLET: PhoneShape = PhoneShape { width: 2800, height: 1752, upright: false };

/// The same shape but for two columns: the answer is the one a shape that is there gets.
#[test]
fn a_monitor_that_has_nearly_the_tablets_shape_is_not_touched() {
    let like_it = |m: &mut Monitor| {
        (m.height, m.signal, m.region) = (1600, (2560, 1600), [0, 0, 2560, 1600]);
    };
    let rig = rig_with(|w| {
        like_it(&mut w.now[1]);
        like_it(&mut w.saved[1]);
    });
    let (now, lease) = rig.shaper.want(MAIN, TABLET);
    assert_eq!((now, lease.is_none()), (ShapeNow::Matched, true));
    assert_eq!((rig.done().len(), rig.launches(), rig.shaper.has_sizes()), (0, 0, false));
}

#[test]
fn a_lying_tablet_has_its_shape_and_everything_goes_back() {
    let rig = rig();
    let before = all_of_it(&rig);
    let (now, lease) = rig.shaper.want(MAIN, TABLET);
    assert_eq!((now, rig.size("main")), (ShapeNow::Trial, (2302, 1440)));
    drop(lease);
    rig.pass(3_000);
    rig.until("back", || all_of_it(&rig) == before);
    rig.until_back();
}

/// From the gamepad: what the person has said of a program that fills the screen.
const NOT_YET: Option<bool> = Some(false);
const MATCH_NOW: Option<bool> = Some(true);

/// Long enough for the second process to have looked a few times more.
fn a_while() {
    std::thread::sleep(Duration::from_millis(200));
}

/// Nothing was changed, nothing was added and no second process was begun.
fn assert_untouched(rig: &Rig) {
    assert_eq!((rig.done().len(), rig.launches(), rig.shaper.has_sizes()), (0, 0, false));
}

#[test]
fn an_older_phone_hears_the_same_of_a_game_and_of_a_program_without_borders() {
    for game in [false, true] {
        let rig = rig_with(|w| (w.full_screen, w.window) = (game, !game));
        for (now, lease) in [rig.shaper.want(MAIN, PHONE), rig.shaper.ask(MAIN, PHONE, None)] {
            assert_eq!((now, lease.is_none()), (ShapeNow::Busy, true));
        }
        assert_untouched(&rig);
    }
}

#[test]
fn the_gamepad_hears_which_of_the_two_it_is_and_nothing_is_touched() {
    for (game, is) in [(false, ShapeNow::Busy), (true, ShapeNow::Owned)] {
        let rig = rig_with(|w| (w.full_screen, w.window) = (game, !game));
        let (now, lease) = rig.shaper.ask(MAIN, PHONE, NOT_YET);
        assert_eq!((now, lease.is_none()), (is, true));
        assert_untouched(&rig);
    }
    // With nothing there it needs no tap.
    let rig = rig();
    assert_eq!(rig.shaper.ask(MAIN, PHONE, NOT_YET).0, ShapeNow::Trial);
}

#[test]
fn a_person_can_have_the_shape_under_a_program_without_borders_and_never_under_a_game() {
    let rig = rig_with(|w| w.window = true);
    let (now, lease) = rig.shaper.ask(MAIN, PHONE, MATCH_NOW);
    assert_eq!((now, lease.is_some(), rig.matched()), (ShapeNow::Trial, true, true));
    let rig = rig_with(|w| w.full_screen = true);
    let (now, lease) = rig.shaper.ask(MAIN, PHONE, MATCH_NOW);
    assert_eq!((now, lease.is_none()), (ShapeNow::Owned, true));
    assert_untouched(&rig);
}

/// One of Windows' sizes has no such question.
#[test]
fn a_size_comes_under_nothing_and_does_not_hear_the_new_word() {
    for game in [false, true] {
        let rig = sized_rig(|w| (w.full_screen, w.window) = (game, !game));
        let (now, lease) = rig.shaper.ask(MAIN, SIZE, MATCH_NOW);
        assert_eq!((now, lease.is_none()), (ShapeNow::Busy, true));
        assert_untouched(&rig);
    }
}

#[test]
fn after_the_gamepad_the_screen_goes_back_under_a_program_without_borders() {
    for over in [NOT_YET, MATCH_NOW] {
        let rig = kept_rig();
        let before = all_of_it(&rig);
        let lease = rig.shaper.ask(MAIN, PHONE, over).1.unwrap();
        rig.screens.world(|w| w.window = true);
        drop(lease);
        a_while();
        assert!(rig.matched(), "not before its time");
        rig.pass(3_000);
        rig.until("back", || all_of_it(&rig) == before);
        rig.until_back();
    }
}

#[test]
fn after_the_gamepad_the_screen_waits_for_a_game_that_owns_it() {
    let rig = kept_rig();
    let before = all_of_it(&rig);
    let lease = rig.shaper.ask(MAIN, PHONE, MATCH_NOW).1.unwrap();
    rig.screens.world(|w| w.full_screen = true);
    drop(lease);
    rig.pass(3_000);
    a_while();
    assert!(rig.matched());
    // Out of the game for a moment, with its window still as large as the screen.
    rig.screens.world(|w| (w.full_screen, w.window) = (false, true));
    rig.until("back", || all_of_it(&rig) == before);
    rig.until_back();
}

#[test]
fn after_the_preview_the_screen_still_waits_for_a_program_without_borders() {
    let rig = kept_rig();
    let lease = rig.want();
    rig.screens.world(|w| w.window = true);
    drop(lease);
    rig.pass(3_000);
    a_while();
    assert!(rig.matched());
    rig.screens.world(|w| w.window = false);
    rig.until_back();
}

/// The preview is closed, and its monitor waits for the program. Then the gamepad is opened.
#[test]
fn a_tap_ends_the_waiting_that_the_preview_has_left() {
    let rig = kept_rig();
    let before = all_of_it(&rig);
    drop(rig.want());
    rig.screens.world(|w| w.window = true);
    rig.pass(3_000);
    let waits = rig.done();
    for (game, over, is) in [
        (false, None, ShapeNow::Busy),
        (false, NOT_YET, ShapeNow::Busy),
        (true, None, ShapeNow::Busy),
        (true, NOT_YET, ShapeNow::Owned),
        (true, MATCH_NOW, ShapeNow::Owned),
    ] {
        rig.screens.world(|w| w.full_screen = game);
        let (now, lease) = rig.shaper.ask(MAIN, PHONE, over);
        assert_eq!((now, lease.is_none(), rig.done()), (is, true, waits.clone()), "{game} {over:?}");
    }
    rig.screens.world(|w| w.full_screen = false);
    let (now, lease) = rig.shaper.ask(MAIN, PHONE, MATCH_NOW);
    assert_eq!((now, rig.matched()), (ShapeNow::Matched, true), "{:?}", rig.done());
    drop(lease);
    rig.pass(3_000);
    rig.until("back", || all_of_it(&rig) == before);
    rig.until_back();
}

#[test]
fn the_last_viewing_says_whether_the_way_back_waits() {
    for (first, last, waits) in [(None, NOT_YET, false), (MATCH_NOW, None, true)] {
        let rig = kept_rig();
        let one = rig.shaper.ask(MAIN, PHONE, first).1.unwrap();
        let two = rig.shaper.ask(MAIN, PHONE, last).1.unwrap();
        rig.screens.world(|w| w.window = true);
        drop((one, two));
        rig.pass(3_000);
        a_while();
        assert_eq!(rig.matched(), waits, "{first:?} {last:?}");
        rig.screens.world(|w| w.window = false);
        rig.until_back();
    }
}

#[test]
fn from_the_preview_to_the_gamepad_is_one_change_if_it_is_quick_and_two_if_not() {
    for (passes, times) in [(2_000, 1), (3_000, 2)] {
        let rig = kept_rig();
        drop(rig.want());
        rig.pass(passes);
        if times == 2 {
            rig.until_back();
        }
        let (now, lease) = rig.shaper.ask(MAIN, PHONE, NOT_YET);
        assert_eq!((now, lease.is_some()), (ShapeNow::Matched, true));
        let set = rig.done().iter().filter(|d| d.contains("1194")).count();
        assert_eq!(set, times, "{:?}", rig.done());
    }
}

/// Nothing of the gamepad is noted: whoever has only the note, or nobody to ask, is careful.
#[test]
fn if_tether_is_killed_during_the_gamepad_the_screen_waits_as_it_always_has() {
    let rig = kept_rig();
    let mut tether = tether_as("tether for the gamepad", &rig);
    assert!(rig.matched());
    rig.screens.world(|w| w.window = true);
    tether.kill().unwrap();
    tether.wait().unwrap();
    a_while();
    assert!(rig.matched());
    rig.screens.world(|w| w.window = false);
    rig.until("back", || !rig.matched());
    rig.until("the second process gone", || !rig.alive(rig.guard()));
    assert!(!rig.record().contains("over"), "{}", rig.record());
}

#[test]
fn if_the_second_process_is_killed_during_the_gamepad_tether_puts_the_screen_back() {
    let rig = kept_rig();
    let before = all_of_it(&rig);
    let lease = rig.shaper.ask(MAIN, PHONE, MATCH_NOW).1.unwrap();
    rig.until_noted();
    rig.screens.world(|w| w.window = true);
    kill(rig.guard());
    rig.until("back", || all_of_it(&rig) == before);
    rig.until_back();
    assert_eq!(lease.shape(), None);
}

#[test]
fn sleep_and_closing_tether_do_not_wait_for_a_program_without_borders_after_the_gamepad() {
    for sleep in [true, false] {
        let rig = kept_rig();
        let before = all_of_it(&rig);
        let _lease = rig.shaper.ask(MAIN, PHONE, MATCH_NOW).1.unwrap();
        rig.screens.world(|w| w.window = true);
        if sleep {
            rig.shaper.before_power();
        } else {
            rig.shaper.close();
        }
        rig.until("back", || all_of_it(&rig) == before);
        rig.until_back();
    }
}

/// The game sets a size of its own over the one the gamepad has: each hears it in its own words.
#[test]
fn a_game_that_takes_the_screen_during_the_gamepad_is_named_until_it_is_over() {
    let rig = kept_rig();
    let preview = rig.want();
    let gamepad = rig.shaper.ask(MAIN, PHONE, NOT_YET).1.unwrap();
    let ours = for_a_while(&rig);
    rig.screens.world(|w| w.full_screen = true);
    gamepad.look();
    assert_eq!((gamepad.shape(), preview.shape()), (Some(ShapeNow::Owned), Some(ShapeNow::Busy)));
    assert_eq!(rig.bar(), Told::Shaped, "nothing new is put in front of the game");
    a_while();
    assert_eq!(rig.size("main"), (1920, 1080));
    rig.screens.world(|w| (w.full_screen, w.now) = (false, ours));
    rig.until_back();
    assert_eq!(gamepad.shape(), None);
}

/// What is left over from before keeps its own careful rule, whoever asks.
#[test]
fn what_is_left_over_waits_for_a_program_without_borders_also_when_the_gamepad_asks() {
    let rig = kept_rig();
    let before = all_of_it(&rig);
    given_up(&rig);
    rig.screens.world(|w| w.window = true);
    let is = (all_of_it(&rig), rig.done());
    assert_eq!(rig.shaper.ask(MAIN, PHONE, MATCH_NOW).0, ShapeNow::Borrowed);
    assert_eq!((all_of_it(&rig), rig.done()), is);
    rig.screens.world(|w| w.window = false);
    rig.pass(600_000);
    rig.until("back", || all_of_it(&rig) == before);
    rig.until_back();
}

/// The same tablet, standing.
const STANDS: PhoneShape = PhoneShape { upright: true, ..TABLET };
const NARROW: (i32, i32) = (902, 1440);

/// With scales, HDR and windows, so that everything Windows can change with the size is there.
fn standing_rig() -> (Rig, (Layout, Layout, Vec<Look>, Vec<Placed>)) {
    let window = |window, process, place| Placed { window, process, place };
    let rig = rig_with(|w| {
        w.windows = vec![window(1, 10, [1800, 200, 2500, 1400]), window(2, 20, [-2000, 100, -1000, 900])];
    });
    let before = all_of_it(&rig);
    (rig, before)
}

impl Rig {
    /// Everything as before, nothing left running, and no size that nobody kept.
    fn until_all_is(&self, before: &(Layout, Layout, Vec<Look>, Vec<Placed>)) {
        self.until("back", || all_of_it(self) == *before);
        self.until_back();
    }
}

#[test]
fn a_standing_tablet_is_asked_for_fifteen_seconds_and_then_everything_goes_back() {
    for (at, key) in [(MAIN, "main"), (LEFT, "left")] {
        let (rig, before) = standing_rig();
        let (now, lease) = rig.shaper.want(at, STANDS);
        assert_eq!((now, rig.size(key)), (ShapeNow::Trial, NARROW));
        rig.pass(14_000);
        assert_eq!(rig.size(key), NARROW);
        rig.pass(1_000);
        rig.until_all_is(&before);
        assert_eq!(lease.unwrap().shape(), None);
        assert!(!rig.shaper.has_sizes(), "nobody has kept it");
    }
}

/// Turned, it asks again. Each way it is held is on trial for itself, and once.
#[test]
fn lying_and_standing_are_two_shapes_and_each_is_asked_about_once() {
    let (rig, before) = standing_rig();
    let mut last = None;
    for (shape, is) in [(TABLET, (2302, 1440)), (STANDS, NARROW), (PHONE, (2560, 1194))] {
        let (now, lease) = rig.shaper.want(MAIN, shape);
        assert_eq!((now, rig.size("main")), (ShapeNow::Trial, is));
        assert!(rig.shaper.keep(true));
        last = lease;
    }
    for (shape, is) in [(TABLET, (2302, 1440)), (STANDS, NARROW), (PHONE, (2560, 1194))] {
        let (now, lease) = rig.shaper.want(MAIN, shape);
        assert_eq!((now, rig.size("main")), (ShapeNow::Matched, is), "the sizes of all three are kept");
        last = lease;
    }
    drop(last);
    rig.pass(3_000);
    rig.until_all_is(&before);
}

#[test]
fn however_a_standing_tablet_leaves_everything_is_as_before() {
    type Way = (&'static str, fn(&Rig, Lease));
    let ways: [Way; 7] = [
        ("closed, or the link lost", |rig, lease| {
            drop(lease);
            rig.pass(3_000);
        }),
        ("Back on the tablet", |rig, _lease| assert!(rig.shaper.keep(false))),
        ("Put the screen back", |rig, _lease| rig.shaper.back()),
        ("sleep", |rig, _lease| rig.shaper.before_power()),
        ("Tether closed", |rig, lease| {
            rig.shaper.close();
            drop(lease);
        }),
        ("the second process killed", |rig, _lease| kill(rig.guard())),
        ("a game over it, on trial", |rig, lease| {
            rig.screens.world(|w| w.full_screen = true);
            drop(lease);
            rig.pass(3_000);
        }),
    ];
    for (way, leaves) in ways {
        let (rig, before) = standing_rig();
        let lease = rig.shaper.want(MAIN, STANDS).1.unwrap();
        assert_eq!(rig.size("main"), NARROW);
        rig.until_noted();
        leaves(&rig, lease);
        rig.until(way, || all_of_it(&rig) == before);
        rig.until_back();
    }
}

#[test]
fn a_standing_shape_goes_back_when_tether_or_both_processes_are_killed() {
    for both in [false, true] {
        let (rig, before) = standing_rig();
        let mut tether = tether_as("tether for a standing tablet", &rig);
        assert_eq!(rig.size("main"), NARROW);
        rig.until_noted();
        if both {
            rig.screens.world(|w| w.refuses = u32::MAX);
            kill(rig.guard());
        }
        tether.kill().unwrap();
        tether.wait().unwrap();
        if both {
            a_while();
            rig.screens.world(|w| w.refuses = 0);
            assert_eq!(rig.size("main"), NARROW, "nobody is left to put it back");
            let next = shaper(rig.dir.path(), "next", options(Arc::new(Instant::now)), |_| {});
            rig.until("back", || all_of_it(&rig) == before && next.runs() == (false, 0));
        }
        rig.until("back", || all_of_it(&rig) == before);
    }
}

#[test]
fn a_monitor_that_goes_off_with_a_standing_shape_has_its_own_when_it_returns() {
    let rig = rig();
    let before = all_of_it(&rig);
    let lease = rig.shaper.want(MAIN, STANDS).1.unwrap();
    rig.until_noted();
    unplug(&rig);
    lease.look();
    drop(lease);
    rig.pass(3_000);
    rig.until_quiet();
    plug_in(&rig);
    rig.shaper.look_again();
    rig.until("back", || all_of_it(&rig) == before);
    rig.until_quiet();
    // One that is changed at the PC meanwhile stays as the person has set it.
    let lease = rig.shaper.want(MAIN, STANDS).1.unwrap();
    rig.until_noted();
    rig.screens.world(|w| {
        w.now[1] = monitor("main", 0, 1080);
        w.saved = w.now.clone();
    });
    lease.look();
    rig.until_quiet();
    assert_eq!((rig.size("main"), lease.shape()), ((2560, 1080), None));
}

/// Narrower than the driver or Windows will have it.
#[test]
fn a_standing_shape_that_is_refused_leaves_nothing_behind() {
    let refusals: [fn(&mut World); 5] = [
        |w| w.unlisted = true,
        |w| w.takes_none = true,
        |w| w.lands_on = Some((1024, 768)),
        |w| w.hangs_on_set = true,
        |w| w.refuses = 1,
    ];
    for refuses in refusals {
        let (rig, before) = standing_rig();
        rig.screens.world(refuses);
        let clock: Arc<dyn Fn() -> Instant + Send + Sync> = Arc::new(Instant::now);
        let shaper = shaper(rig.dir.path(), "tether", Options { answer: AT_ONCE, ..options(clock) }, |_| {});
        let (now, lease) = shaper.want(MAIN, STANDS);
        assert_eq!((now, lease.is_none()), (ShapeNow::Failed, true));
        rig.screens.world(|w| w.lands_on = None);
        rig.until("as before", || {
            let (now, saved, ..) = all_of_it(&rig);
            (now, saved) == (before.0.clone(), before.1.clone())
        });
        rig.until("quiet", || shaper.runs() == (false, 0));
        assert!(!shaper.has_sizes(), "{:?}", rig.done());
    }
}
