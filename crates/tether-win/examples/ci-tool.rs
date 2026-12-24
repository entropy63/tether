//! Only for the Windows test run (ci/smoke.ps1); it is not part of the app.
//!
//! `seed <folder> <count>`: fill an empty history with `count` items.
//! `winv-on` / `restart-explorer`: the Win+V calls the settings page makes.

use std::time::{SystemTime, UNIX_EPOCH};

use tether_clip::{Capture, Content, Store};
use tether_win::{winv, Dpapi};

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["seed", folder, count] => {
            let count: u64 = count.parse().map_err(|_| "bad count")?;
            let (mut store, _) = Store::open(folder.as_ref(), &Dpapi).map_err(|e| format!("{e:?}"))?;
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_millis() as u64;
            for i in 0..count {
                let text = format!("needle-{i} a line of ordinary copied text, number {i} of {count}");
                let capture = Capture { content: Content::Text { text, html: None, rtf: None }, private: false };
                // A minute apart, the last one newest.
                store.add(capture, now - (count - i) * 60_000).map_err(|e| e.to_string())?;
            }
            println!("{} items", store.len());
            Ok(())
        }
        ["winv-on"] => winv::enable(),
        ["restart-explorer"] => winv::restart_explorer(),
        _ => Err("usage: seed <folder> <count> | winv-on | restart-explorer".into()),
    }
}
