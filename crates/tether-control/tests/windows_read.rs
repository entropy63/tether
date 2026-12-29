//! Reads this Windows PC and changes nothing. A build machine may have no sound
//! device and one screen, so only the shape of the answers is checked.

#![cfg(windows)]

use tether_control::{firewall, public_network, Machine, SystemMachine};

#[test]
fn reading_the_pc_works() {
    let pc = SystemMachine::default();
    assert!(!pc.pc_name().is_empty());

    let volume = pc.volume();
    if let Some((percent, _)) = volume {
        assert!(percent <= 100);
    }
    let outputs = pc.outputs();
    assert!(outputs.iter().filter(|o| o.current).count() <= 1);
    assert!(outputs.iter().all(|o| !o.id.is_empty() && o.id.len() <= 512 && !o.name.is_empty()));

    assert!(pc.has_mixer());
    let sessions = pc.sound_sessions();
    assert!(sessions.iter().all(|s| !s.app.is_empty() && s.volume <= 100));
    assert!(sessions.iter().filter(|s| s.system).all(|s| s.app == "system"));
    println!("{} sound sessions", sessions.len());

    let projection = pc.projection();
    let adapters = pc.adapters();
    assert!(!adapters.is_empty(), "a build machine has a network card");
    assert!(adapters.iter().any(|a| a.up && !a.ipv4.is_empty()));

    println!(
        "volume {volume:?}, {} outputs, projection {projection:?}, {} adapters ({} physical), SignalRGB {}, \
         public network {}, firewall rule {}",
        outputs.len(),
        adapters.len(),
        adapters.iter().filter(|a| a.physical).count(),
        pc.has_signalrgb(),
        public_network(),
        firewall::allows(&std::env::current_exe().unwrap()),
    );
}

#[test]
fn one_reading_of_the_pc() {
    let pc = SystemMachine::default();
    let started = std::time::Instant::now();
    let stats = pc.stats();
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
    println!("{stats:?} in {:?}; in the way of input: {:?}", started.elapsed(), pc.input_blocked(true));
    assert!(stats.cpu_percent.is_some_and(|p| p <= 100));
    assert!(stats.memory.is_some_and(|m| m.used < m.total));
    assert!(stats.disk.is_some_and(|d| d.used < d.total));
    assert!(stats.disk_name.is_some_and(|n| n.len() == 2 && n.ends_with(':')));
    assert!(stats.uptime_secs.is_some_and(|u| u > 0));
    assert_eq!(stats.cpu_celsius, None);
    assert!(stats.disks.iter().any(|d| d.space.is_some()));
    // A second one right after measures from the first and needs no long wait.
    let started = std::time::Instant::now();
    assert!(pc.stats().cpu_percent.is_some());
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

/// Run by hand; says only whether there is a microphone, never which.
#[test]
#[ignore = "reads the microphone's level and mute"]
fn reading_the_microphone() {
    let mic = SystemMachine::default().mic();
    assert!(mic.is_none_or(|m| m.volume <= 100));
    println!("a microphone: {}", mic.is_some());
}

/// Asked with every reading of the state, so it must cost nothing: no library of the
/// driver is loaded for it, and nothing is changed.
#[test]
fn asking_whether_a_monitor_could_take_a_phones_shape_loads_nothing() {
    use tether_control::screens;
    use tether_control::shape::{Display, Shaper};
    use windows::core::w;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;

    let folder = tempfile::tempdir().unwrap();
    let launch = || Err(std::io::Error::other("nothing is started"));
    let note = folder.path().join("shape.json");
    let shaper = Shaper::new(std::sync::Arc::new(screens::Screens), launch, |_| {}, note, Default::default());
    let started = std::time::Instant::now();
    let possible = shaper.possible();
    println!("possible: {possible}, asked in {:?}", started.elapsed());
    // SAFETY: a question about this process.
    assert!(unsafe { GetModuleHandleW(w!("amdadlx64.dll")) }.is_err());
    for (_, m) in screens::named_monitors() {
        assert!(m.width > 0 && m.height > 0 && m.signal.0 >= 0 && m.region[2] > m.region[0]);
    }
    for look in screens::Screens.looks() {
        println!("scale {:?}, HDR {:?}", look.percent, look.hdr);
        assert!(look.percent.is_none_or(|p| (100..=500).contains(&p)));
    }
}
