//! What this PC plays now, as a phone would be told: for a person who sits at it and wants
//! to know. It listens for as many seconds as it is told (15) and writes one line for each
//! change, to this window only. It only reads: it presses no key and keeps nothing.
//!
//!     cargo run -p tether-control --example song-probe -- 30

use std::time::{Duration, Instant};

use tether_control::{Machine, SystemMachine};

fn main() {
    let secs = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(15);
    let pc = SystemMachine::default();
    let began = Instant::now();
    let Some(mut players) = pc.song_source() else { return println!("This PC does not tell what it plays.") };
    println!("listening after {:?}", began.elapsed());
    while began.elapsed() < Duration::from_secs(secs) {
        let reading = Instant::now();
        let read = players.read();
        let took = reading.elapsed();
        match read {
            Some((song, picture)) => println!(
                "{:?}: {} / {} / {}, {}, {:?} of {:?} ms at {} %, previous {}, next {}, {}, read in {took:?}",
                began.elapsed(),
                song.title,
                song.artist,
                song.app,
                if song.playing { "plays" } else { "stands" },
                song.position_ms,
                song.length_ms,
                song.speed,
                song.previous,
                song.next,
                picture.map_or("no picture".into(), |p| format!("picture of {} bytes", p.jpeg().len())),
            ),
            None => println!("{:?}: nothing, read in {took:?}", began.elapsed()),
        }
        while began.elapsed() < Duration::from_secs(secs) && !players.wait(Duration::from_millis(500)) {}
    }
}
