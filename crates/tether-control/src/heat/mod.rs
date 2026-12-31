//! The processor's temperature, for the phone's Stats.
//!
//! ```text
//! phone -> Controller -> Machine -> CpuHeat ..> HeatSwitch --local pipe--> reader -> PawnIO
//! ```
//!
//! Windows gives it to no program, and the driver that can read it (PawnIO, which the person
//! installs) opens only for administrators. So a second Tether process with administrator
//! rights reads it. That one is this same program, started with "runas" and nothing else of
//! Tether in it. It takes ONE message, "read", and answers with degrees or with "none": no
//! address, no register and no name ever comes over the pipe. It never writes a register.
//!
//! * [`register`] is what the one number that is read means, and for which processors.
//! * [`reader`] is the reader's part.
//! * [`CpuHeat`] is what the stats see: the last value or none, and never a wait.
//! * [`switch`] is the switch on the PC, off until the person turns it on there. It has the
//!   reader started when somebody looks, and ended when nobody does.
//! * [`install`] is the button that gets the driver.
//!
//! The pipe is in `windows/pipe.rs`, the driver in `windows/heat.rs`, and getting the driver
//! in `windows/setup.rs`.

mod install;
mod reader;
mod register;
mod switch;

pub use crate::admin::{End, Line, Link, Own, StartNo, Started, Starter};
pub use install::{DriverInstall, FetchNo, InstallSays, Setup, Shop, Step};
pub use reader::{attend, Driver, DriverNo, Thermometer, NONE, READ};
pub use register::{celsius, Cpu, ADDRESS};
pub use switch::{CpuHeat, HeatSays, HeatSwitch, HeatView, Times};

/// Starts the program as the reader; the name of the pipe follows it.
pub const FLAG: &str = "--cpu-temperature";

/// The module that the driver runs for the reader. Signed by the driver's maker, who alone
/// can make one that it takes: AMDFamily17 of PawnIO.Modules 0.2.2 (LGPL-2.1-or-later), as in
/// `app/Third-party-notices.txt`.
pub const MODULE: &[u8] = include_bytes!("AMDFamily17.bin");

/// How the driver is on this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverIs {
    Ready,
    /// It runs, and other programs may be using it, but the file Tether needs is not there.
    Partial,
    /// Installed, and does not run.
    Stopped,
    Missing,
}

impl DriverIs {
    /// Then it is never removed, whatever else is wrong: other programs use it.
    pub fn runs(self) -> bool {
        matches!(self, DriverIs::Ready | DriverIs::Partial)
    }
}

/// The PC, as far as this needs it. Only looks, and quickly.
pub trait Place: Send + Sync + 'static {
    /// The processor is one whose temperature the module can read.
    fn processor(&self) -> bool;
    fn driver(&self) -> DriverIs;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_module_is_the_one_that_was_looked_at() {
        use sha2::Digest;
        let sum: String = sha2::Sha256::digest(MODULE).iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            (MODULE.len(), sum.as_str()),
            (9300, "099dc01d6db97ea997fec4a461e191cc64b9d7ce47c9d2153c451c56c2adcf50")
        );
    }

    #[test]
    fn its_licence_and_source_are_shipped_with_it() {
        let notices = include_str!("../../../../app/Third-party-notices.txt");
        for part in [
            "Copyright (C) 2025 namazso",
            "https://github.com/namazso/PawnIO.Modules/tree/0.2.2",
            "099dc01d6db97ea997fec4a461e191cc64b9d7ce47c9d2153c451c56c2adcf50",
            "GNU LESSER GENERAL PUBLIC LICENSE",
            "END OF TERMS AND CONDITIONS",
        ] {
            assert!(notices.contains(part), "{part}");
        }
        assert!(include_str!("../../../../app/tauri.conf.json").contains("Third-party-notices.txt"));
    }

    #[test]
    fn a_driver_that_runs_counts_as_used_even_if_a_part_is_missing() {
        assert!(DriverIs::Ready.runs() && DriverIs::Partial.runs());
        assert!(!DriverIs::Stopped.runs() && !DriverIs::Missing.runs());
    }
}
