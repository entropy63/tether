//! Check program: prints what each source of the live stats returns on this PC and
//! what a reading costs. It only reads. Takes about half a minute.
//!
//! `stats-probe.exe [file to write the report to]`

fn main() {
    #[cfg(windows)]
    {
        let report = tether_control::stats_report();
        println!("{report}");
        if let Some(file) = std::env::args().nth(1) {
            if let Err(e) = std::fs::write(&file, &report) {
                eprintln!("Could not write {file}: {e}");
            }
        }
    }
    #[cfg(not(windows))]
    println!("This reads Windows.");
}
