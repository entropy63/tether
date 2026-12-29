//! The button "Install the driver": what happens in which order. How each thing is done is
//! behind [`Shop`] and [`Setup`].
//!
//! Only the page on the PC reaches it, and not while a phone has just used this PC. A driver
//! that runs is never removed, as other programs use it.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::{DriverIs, Place, StartNo};

/// What the page says about it.
#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InstallSays {
    #[default]
    Idle,
    Downloading,
    /// Windows may be asking the person.
    Installing,
    /// A half-removed copy is in the way: [`DriverInstall::clean_up`] is offered.
    Blocked,
    /// The person said no to Windows' question.
    Refused,
    /// It could not be downloaded.
    Offline,
    /// What came is not the file that Tether knows.
    Wrong,
    /// Windows has to be restarted first.
    Restart,
    Failed,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchNo {
    Offline,
    Wrong,
    /// It could not be put on the disk.
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Install,
    /// The installer's own way to take away what is left of the driver.
    Remove,
}

/// The driver's installer: checked, and held so that nobody can change it. Dropped, it is
/// removed from the disk.
pub trait Setup {
    /// Run it with administrator rights and wait for it. Its exit code is one of Windows'
    /// error numbers.
    fn run(&self, step: Step) -> Result<u32, StartNo>;
}

pub trait Shop: Send + Sync + 'static {
    fn fetch(&self) -> Result<Box<dyn Setup>, FetchNo>;
}

const DONE: u32 = 0;
/// `ERROR_ALREADY_EXISTS`
const IN_THE_WAY: u32 = 183;
/// `ERROR_SUCCESS_REBOOT_INITIATED` and `ERROR_SUCCESS_REBOOT_REQUIRED`
const RESTART: [u32; 2] = [1641, 3010];
/// Windows may take a moment to start a driver that has just been installed.
const APPEARS: Duration = Duration::from_secs(10);

struct Inner {
    place: Arc<dyn Place>,
    shop: Box<dyn Shop>,
    changed: Box<dyn Fn() + Send + Sync>,
    says: Mutex<InstallSays>,
    appears: Duration,
}

#[derive(Clone)]
pub struct DriverInstall(Arc<Inner>);

impl DriverInstall {
    pub fn new(place: Arc<dyn Place>, shop: impl Shop, changed: impl Fn() + Send + Sync + 'static) -> Self {
        Self::with(place, shop, changed, APPEARS)
    }

    fn with(
        place: Arc<dyn Place>,
        shop: impl Shop,
        changed: impl Fn() + Send + Sync + 'static,
        appears: Duration,
    ) -> Self {
        let (shop, changed) = (Box::new(shop), Box::new(changed));
        Self(Arc::new(Inner { place, shop, changed, says: Mutex::default(), appears }))
    }

    fn state(&self) -> MutexGuard<'_, InstallSays> {
        self.0.says.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn says(&self) -> InstallSays {
        *self.state()
    }

    fn set(&self, says: InstallSays) {
        *self.state() = says;
        (self.0.changed)();
    }

    /// The person pressed "Install the driver" at the PC. `wait` is for how long that does not
    /// count yet. Returns when it is over.
    pub fn install(&self, wait: Duration) {
        self.press(wait, false);
    }

    /// The person pressed "Clean up and install", which is there only after a half-removed copy
    /// was in the way.
    pub fn clean_up(&self, wait: Duration) {
        self.press(wait, true);
    }

    fn press(&self, wait: Duration, clean: bool) {
        let place = &self.0.place;
        if !wait.is_zero() || !place.processor() || place.driver() == DriverIs::Ready {
            return;
        }
        {
            let mut says = self.state();
            let busy = matches!(*says, InstallSays::Downloading | InstallSays::Installing);
            if busy || (clean && *says != InstallSays::Blocked) {
                return;
            }
            *says = InstallSays::Downloading;
        }
        (self.0.changed)();
        let end = self.work(clean);
        log::info!("driver: {end:?}");
        self.set(end);
    }

    fn work(&self, clean: bool) -> InstallSays {
        let driver = || self.0.place.driver();
        let setup = match self.0.shop.fetch() {
            Ok(setup) => setup,
            Err(FetchNo::Offline) => return InstallSays::Offline,
            Err(FetchNo::Wrong) => return InstallSays::Wrong,
            Err(FetchNo::Failed) => return InstallSays::Failed,
        };
        // Another program may have brought it meanwhile.
        if driver() == DriverIs::Ready {
            return InstallSays::Done;
        }
        self.set(InstallSays::Installing);
        if clean {
            // Looked at here, right before, and not only when the button was drawn.
            if driver().runs() {
                return InstallSays::Failed;
            }
            match setup.run(Step::Remove) {
                Ok(DONE) => {}
                Ok(code) if RESTART.contains(&code) => return InstallSays::Restart,
                Ok(code) => {
                    log::warn!("driver: cleaning up ended with {code}");
                    return InstallSays::Failed;
                }
                Err(StartNo::Refused) => return InstallSays::Refused,
                Err(StartNo::Failed) => return InstallSays::Failed,
            }
        }
        match setup.run(Step::Install) {
            Ok(DONE) => {
                let start = Instant::now();
                while driver() != DriverIs::Ready {
                    if start.elapsed() >= self.0.appears {
                        log::warn!("driver: installed, and it is not there");
                        return InstallSays::Failed;
                    }
                    std::thread::sleep(Duration::from_millis(100).min(self.0.appears));
                }
                InstallSays::Done
            }
            Ok(code) if RESTART.contains(&code) => InstallSays::Restart,
            // Once: what is still in the way after cleaning up needs a person.
            Ok(IN_THE_WAY) if !clean && !driver().runs() => InstallSays::Blocked,
            Ok(code) => {
                log::warn!("driver: the installer ended with {code}");
                InstallSays::Failed
            }
            Err(StartNo::Refused) => InstallSays::Refused,
            Err(StartNo::Failed) => InstallSays::Failed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

    const NOW: Duration = Duration::ZERO;

    struct World {
        zen: AtomicBool,
        driver: Mutex<DriverIs>,
        fetch_no: Mutex<Option<FetchNo>>,
        /// What the installer ends with, one after the other, and what the driver is then.
        ends: Mutex<Vec<(Result<u32, StartNo>, DriverIs)>>,
        /// "fetch", each step, and "gone" when the file is removed.
        did: Mutex<Vec<&'static str>>,
        /// The download does not end yet.
        held: AtomicBool,
        /// What the driver is once the download is there.
        brings: Mutex<Option<DriverIs>>,
        changes: AtomicUsize,
    }

    #[derive(Clone)]
    struct Of(Arc<World>);
    struct File(Arc<World>);

    impl Place for Of {
        fn processor(&self) -> bool {
            self.0.zen.load(SeqCst)
        }
        fn driver(&self) -> DriverIs {
            *self.0.driver.lock().unwrap()
        }
    }
    impl Shop for Of {
        fn fetch(&self) -> Result<Box<dyn Setup>, FetchNo> {
            self.0.did.lock().unwrap().push("fetch");
            while self.0.held.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            if let Some(driver) = self.0.brings.lock().unwrap().take() {
                *self.0.driver.lock().unwrap() = driver;
            }
            match *self.0.fetch_no.lock().unwrap() {
                Some(no) => Err(no),
                None => Ok(Box::new(File(self.0.clone()))),
            }
        }
    }
    impl Setup for File {
        fn run(&self, step: Step) -> Result<u32, StartNo> {
            self.0.did.lock().unwrap().push(if step == Step::Install { "install" } else { "remove" });
            let (end, driver) = self.0.ends.lock().unwrap().remove(0);
            *self.0.driver.lock().unwrap() = driver;
            end
        }
    }
    impl Drop for File {
        fn drop(&mut self) {
            self.0.did.lock().unwrap().push("gone");
        }
    }

    use DriverIs::{Missing, Partial, Ready, Stopped};

    fn world(driver: DriverIs, ends: &[(Result<u32, StartNo>, DriverIs)]) -> (Arc<World>, DriverInstall) {
        let world = Arc::new(World {
            zen: AtomicBool::new(true),
            driver: Mutex::new(driver),
            fetch_no: Mutex::new(None),
            ends: Mutex::new(ends.to_vec()),
            did: Mutex::default(),
            held: AtomicBool::new(false),
            brings: Mutex::new(None),
            changes: AtomicUsize::new(0),
        });
        let (of, told) = (Of(world.clone()), world.clone());
        let install = DriverInstall::with(
            Arc::new(of.clone()),
            of,
            move || {
                told.changes.fetch_add(1, SeqCst);
            },
            Duration::from_millis(20),
        );
        (world, install)
    }

    impl World {
        fn did(&self) -> Vec<&'static str> {
            std::mem::take(&mut self.did.lock().unwrap())
        }
    }

    #[test]
    fn it_is_fetched_installed_and_removed_again_and_only_a_driver_that_is_there_counts() {
        let (world, install) = world(Missing, &[(Ok(0), Ready)]);
        assert_eq!(install.says(), InstallSays::Idle);
        install.install(NOW);
        assert_eq!((install.says(), world.did()), (InstallSays::Done, vec!["fetch", "install", "gone"]));
        assert_eq!(world.changes.load(SeqCst), 3, "downloading, installing, done");
        for there in [Missing, Stopped, Partial] {
            let (world, install) = self::world(Missing, &[(Ok(0), there)]);
            install.install(NOW);
            assert_eq!((install.says(), world.did().len()), (InstallSays::Failed, 3), "{there:?}");
        }
    }

    #[test]
    fn nothing_happens_without_a_press_that_counts_or_without_a_need() {
        let (world, install) = world(Missing, &[]);
        install.install(Duration::from_millis(1));
        install.clean_up(NOW);
        world.zen.store(false, SeqCst);
        install.install(NOW);
        world.zen.store(true, SeqCst);
        *world.driver.lock().unwrap() = Ready;
        install.install(NOW);
        assert_eq!((install.says(), world.did()), (InstallSays::Idle, vec![]));
    }

    #[test]
    fn each_way_it_can_end_is_said() {
        for (end, says) in [
            (Err(StartNo::Refused), InstallSays::Refused),
            (Err(StartNo::Failed), InstallSays::Failed),
            (Ok(3010), InstallSays::Restart),
            (Ok(1641), InstallSays::Restart),
            (Ok(5), InstallSays::Failed),
            (Ok(183), InstallSays::Blocked),
        ] {
            let (world, install) = world(Missing, &[(end, Missing)]);
            install.install(NOW);
            assert_eq!((install.says(), world.did()), (says, vec!["fetch", "install", "gone"]), "{end:?}");
        }
        for (no, says) in [
            (FetchNo::Offline, InstallSays::Offline),
            (FetchNo::Wrong, InstallSays::Wrong),
            (FetchNo::Failed, InstallSays::Failed),
        ] {
            let (world, install) = world(Missing, &[]);
            *world.fetch_no.lock().unwrap() = Some(no);
            install.install(NOW);
            assert_eq!((install.says(), world.did()), (says, vec!["fetch"]));
        }
    }

    #[test]
    fn a_half_removed_copy_is_cleaned_up_only_with_one_more_press() {
        let (world, install) = world(Missing, &[(Ok(183), Stopped), (Ok(0), Missing), (Ok(0), Ready)]);
        install.install(NOW);
        assert_eq!((install.says(), world.did()), (InstallSays::Blocked, vec!["fetch", "install", "gone"]));
        install.clean_up(Duration::from_millis(1));
        assert_eq!((install.says(), world.did()), (InstallSays::Blocked, vec![]), "a phone's press");
        install.clean_up(NOW);
        assert_eq!((install.says(), world.did()), (InstallSays::Done, vec!["fetch", "remove", "install", "gone"]));
        for (end, says) in [
            (Ok(3010), InstallSays::Restart),
            (Ok(2), InstallSays::Failed),
            (Err(StartNo::Refused), InstallSays::Refused),
        ] {
            let (world, install) = self::world(Missing, &[(Ok(183), Missing), (end, Missing)]);
            install.install(NOW);
            install.clean_up(NOW);
            assert_eq!(install.says(), says);
            assert_eq!(world.did()[3..], ["fetch", "remove", "gone"], "not installed over it");
        }
        // Still in the way: not offered again and again.
        let (_world, install) = self::world(Missing, &[(Ok(183), Missing), (Ok(0), Missing), (Ok(183), Missing)]);
        install.install(NOW);
        install.clean_up(NOW);
        assert_eq!(install.says(), InstallSays::Failed);
    }

    #[test]
    fn a_driver_that_runs_is_never_removed() {
        for runs in [Ready, Partial] {
            // In the way is one that works: nothing to clean up is offered.
            let (world, install) = world(Missing, &[(Ok(183), runs)]);
            install.install(NOW);
            assert_eq!(install.says(), InstallSays::Failed);
            install.clean_up(NOW);
            assert!(!world.did().contains(&"remove"));
            // It came between the two presses, or while the file was fetched.
            for late in [false, true] {
                let (world, install) = self::world(Missing, &[(Ok(183), Missing)]);
                install.install(NOW);
                assert_eq!(install.says(), InstallSays::Blocked);
                if late {
                    *world.brings.lock().unwrap() = Some(runs);
                } else {
                    *world.driver.lock().unwrap() = runs;
                }
                install.clean_up(NOW);
                assert!(!world.did().contains(&"remove"), "{runs:?} {late}");
            }
        }
    }

    #[test]
    fn a_second_press_meanwhile_does_nothing() {
        let (world, install) = world(Missing, &[(Ok(0), Ready)]);
        world.held.store(true, SeqCst);
        let other = install.clone();
        let first = std::thread::spawn(move || other.install(NOW));
        while install.says() != InstallSays::Downloading {
            std::thread::yield_now();
        }
        install.install(NOW);
        install.clean_up(NOW);
        world.held.store(false, SeqCst);
        first.join().unwrap();
        assert_eq!((install.says(), world.did()), (InstallSays::Done, vec!["fetch", "install", "gone"]));
    }

    #[test]
    fn the_page_is_told_in_these_words() {
        use InstallSays::*;
        let all = [Idle, Downloading, Installing, Blocked, Refused, Offline, Wrong, Restart, Failed, Done];
        assert_eq!(
            serde_json::to_string(&all).unwrap(),
            r#"["idle","downloading","installing","blocked","refused","offline","wrong","restart","failed","done"]"#
        );
    }
}
