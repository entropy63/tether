//! "Show the processor's temperature on the phone": real phone sessions against the real
//! controller, the real switch and the real install button, with a pretend PC, a pretend reader
//! and a pretend installer.

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use tether_control::heat::{DriverInstall, DriverIs, FetchNo, HeatSays, HeatSwitch, InstallSays, Setup, Shop};
use tether_link::types::{InputEvent, Key, MouseButton};
use tether_link::{Command, Handler};

const NOW: Duration = Duration::ZERO;

fn with_switch(rig: &Rig) -> (HeatSwitch, FakeReader) {
    let reader = FakeReader::default();
    let place = Arc::new(FakePlace(DriverIs::Ready));
    let around = FakeAround(rig.controller.clone());
    (HeatSwitch::new(rig.pc.2.clone(), reader.clone(), place, around), reader)
}

/// Counts how often anything was fetched.
#[derive(Clone, Default)]
struct FakeShop(Arc<AtomicUsize>);

impl Shop for FakeShop {
    fn fetch(&self) -> Result<Box<dyn Setup>, FetchNo> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(FetchNo::Offline)
    }
}

#[test]
fn a_phone_that_watches_the_stats_gets_the_temperature_only_while_it_is_on() {
    let mut rig = rig();
    let (switch, reader) = with_switch(&rig);
    for _ in 0..3 {
        assert_eq!(rig.session.stats().unwrap().cpu_celsius, None);
    }
    assert_eq!(reader.used(), (0, 0));
    switch.turn_on(NOW);
    let first = rig.session.stats().unwrap();
    // The rest is as ever, and the first answer did not wait.
    assert_eq!((first.cpu_celsius, first.cpu_percent), (None, Some(12)));
    wait_until(|| reader.used() == (1, 1));
    let looked = Instant::now();
    while rig.session.stats().unwrap().cpu_celsius != Some(71) {
        assert!(looked.elapsed() < Duration::from_secs(1), "it is there with the next look");
    }
    for _ in 0..20 {
        rig.session.stats().unwrap();
    }
    assert_eq!(reader.used(), (1, 1), "at most one reading in two seconds");
    switch.turn_off();
    assert_eq!(rig.session.stats().unwrap().cpu_celsius, None);
}

#[test]
fn a_phone_can_neither_turn_it_on_nor_install_the_driver() {
    let mut rig = rig();
    let (switch, reader) = with_switch(&rig);
    let (missing, shop) = (Arc::new(FakePlace(DriverIs::Missing)), FakeShop::default());
    let install = DriverInstall::new(missing, shop.clone(), || {});
    // Its click, or its Enter, on the page: the page passes on how long that does not count yet.
    let click = InputEvent::Click { button: MouseButton::Left };
    for event in [click, InputEvent::Key { key: Key::Enter }] {
        rig.session.input(vec![event]).unwrap();
        switch.turn_on(rig.controller.allow_in());
        install.install(rig.controller.allow_in());
        install.clean_up(rig.controller.allow_in());
        assert_eq!((switch.view().says, install.says()), (HeatSays::Off, InstallSays::Idle));
    }
    // Nor does anything else that it can ask for.
    rig.session.run(Command::PlayPause).unwrap();
    rig.session.state().unwrap();
    rig.session.stats().unwrap();
    assert_eq!((reader.used(), shop.0.load(Ordering::SeqCst)), ((0, 0), 0));
    // At the PC, long enough after: the same calls do it.
    switch.turn_on(NOW);
    install.install(NOW);
    assert_eq!((switch.view().says, install.says()), (HeatSays::On, InstallSays::Offline));
    // And off is never kept from anybody.
    rig.session.input(vec![InputEvent::Click { button: MouseButton::Left }]).unwrap();
    switch.turn_off();
    assert_eq!(switch.view().says, HeatSays::Off);
}

#[test]
fn only_a_phone_that_asks_for_the_stats_has_the_reader_started() {
    let mut rig = rig();
    let (switch, reader) = with_switch(&rig);
    switch.at_start(true);
    rig.session.state().unwrap();
    rig.session.run(Command::SetVolume { percent: 10 }).unwrap();
    assert_eq!(rig.controller.plain_stats().unwrap().cpu_celsius, None);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(reader.used(), (0, 0));
    rig.session.stats().unwrap();
    wait_until(|| reader.used() == (1, 1));
    assert_eq!(rig.controller.plain_stats().unwrap().cpu_celsius, None, "not for others either");
}

/// The page "Stats" on the PC asks the controller as a phone's session does.
#[test]
fn the_page_on_the_pc_looks_like_a_phone_and_whoever_shares_its_reading_gets_no_temperature() {
    let rig = rig();
    let (switch, reader) = with_switch(&rig);
    for _ in 0..3 {
        assert_eq!(rig.controller.stats().unwrap().cpu_celsius, None);
    }
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!((reader.used(), switch.view().on), ((0, 0), false), "looking turns nothing on");
    switch.at_start(true);
    let looked = Instant::now();
    while rig.controller.stats().unwrap().cpu_celsius != Some(71) {
        assert!(looked.elapsed() < Duration::from_secs(5));
    }
    assert_eq!(reader.used(), (1, 1));
    // Claude asks while the page's reading runs.
    let controller = rig.controller.clone();
    let page = std::thread::spawn(move || controller.stats());
    wait_until(|| rig.pc.pc().reading.0 == 1);
    assert_eq!(rig.controller.plain_stats().unwrap().cpu_celsius, None);
    assert_eq!(page.join().unwrap().unwrap().cpu_celsius, Some(71));
}
