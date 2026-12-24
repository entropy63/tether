//! Reads this Windows PC and changes nothing. A build machine may have no sound
//! device and one screen, so only the shape of the answers is checked.

#![cfg(windows)]

use tether_control::{firewall, public_network, Machine, SystemMachine};

#[test]
fn reading_the_pc_works() {
    let pc = SystemMachine;
    assert!(!pc.pc_name().is_empty());

    let volume = pc.volume();
    if let Some((percent, _)) = volume {
        assert!(percent <= 100);
    }
    let outputs = pc.outputs();
    assert!(outputs.iter().filter(|o| o.current).count() <= 1);
    assert!(outputs.iter().all(|o| !o.id.is_empty() && o.id.len() <= 512 && !o.name.is_empty()));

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
