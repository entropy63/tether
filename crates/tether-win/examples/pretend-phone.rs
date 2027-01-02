//! Only for trials: a phone as the PC's camera, without a phone. It pairs with the text that is in
//! the code on the Phones page, and then does as the phone does, with a moving test picture.
//!
//! `cargo run -p tether-win --example pretend-phone -- "<text of the code>"`
//!
//! Words on standard input, each with Enter: `stop`, `busy`, `hot`, `touch` and `off` give that as
//! the reason why there is no picture, `on` takes it back; `cut` hangs up in the middle as a lost
//! Wi-Fi does; `turn` turns the phone by a quarter. Nothing of it is kept: the next start pairs anew.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
#[path = "../tests/common/mod.rs"]
mod common;

#[cfg(windows)]
fn main() {
    if let Err(e) = phone::run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod phone {
    use std::fmt::Debug;
    use std::sync::mpsc::{channel, Receiver};
    use std::time::{Duration, Instant};

    use tether_frames::{test_picture, Size};
    use tether_link::camera::{CameraNo, CameraReady, CameraStream, Lens, LensId, LensKind, Packet};
    use tether_link::{client, Identity, Session};

    use super::common::clip;

    const SIZE: Size = Size::P720;

    fn say<E: Debug>(e: E) -> String {
        format!("{e:?}")
    }

    fn ready(on: bool, seen: u64) -> CameraReady {
        let lens = |id: &str, front, kind, zoom| {
            LensId::new(id).map(|id| Lens {
                id,
                front,
                kind,
                zoom,
                least: 100,
                most: 800,
                moves: true,
                sizes: vec![720],
                rates: Vec::new(),
            })
        };
        let lenses = [lens("1", true, LensKind::Front, 100), lens("0", false, LensKind::Main, 100)];
        CameraReady { on, seen, lenses: lenses.into_iter().flatten().collect(), ..CameraReady::default() }
    }

    pub fn run() -> Result<(), String> {
        let code = std::env::args().nth(1).ok_or("the text of the code is missing")?;
        let phone = Identity::generate()?;
        let record = client::pair(&phone, &code, "Pretend phone").map_err(say)?;
        println!("paired; making the picture");
        let video = clip(SIZE, 4_000_000, (0..90).map(|n| test_picture(SIZE, n)));
        let (tell, words) = channel();
        std::thread::spawn(move || {
            for line in std::io::stdin().lines().map_while(Result::ok) {
                if tell.send(line.trim().to_string()).is_err() {
                    return;
                }
            }
        });
        let mut waits = Session::open(&phone, &record).map_err(say)?;
        let (mut no, mut seen, mut turn) = (None, 0, 0);
        println!("ready");
        loop {
            // Short, so that a word is soon heard. A phone waits for minutes.
            let told =
                waits.wait_all(2, 0, None, None, Some(ready(no != Some(CameraNo::Off), seen))).map_err(say)?.camera;
            while let Ok(word) = words.try_recv() {
                hear(&word, &mut no, &mut turn);
            }
            if let Some(told) = told {
                seen = told.call;
                println!("{}", if seen == 0 { "no app uses the camera" } else { "an app uses the camera" });
            }
            if seen == 0 {
                continue;
            }
            if let Some(no) = no {
                waits.camera_no(seen, no).map_err(say)?;
                continue;
            }
            let Ok(mut stream) = Session::open(&phone, &record).map_err(say)?.camera(seen).map_err(say)? else {
                seen = 0;
                continue;
            };
            println!("the picture goes: {:?}", stream.info());
            let why = play(&mut stream, &video, &words, &mut no, &mut turn);
            println!("{why}");
        }
    }

    /// A word of the person. `true`: hang up.
    fn hear(word: &str, no: &mut Option<CameraNo>, turn: &mut u8) -> bool {
        *no = match word {
            "stop" => Some(CameraNo::Stopped),
            "busy" => Some(CameraNo::InUse),
            "hot" => Some(CameraNo::TooHot),
            "touch" => Some(CameraNo::Touch),
            "off" => Some(CameraNo::Off),
            "on" => None,
            "turn" => {
                *turn = (*turn + 1) % 4;
                *no
            }
            "cut" => return true,
            _ => {
                println!("stop, busy, hot, touch, off, on, cut, turn");
                *no
            }
        };
        false
    }

    fn play(
        stream: &mut CameraStream,
        video: &[Vec<u8>],
        words: &Receiver<String>,
        no: &mut Option<CameraNo>,
        turn: &mut u8,
    ) -> &'static str {
        let (mut next, mut turned) = (Instant::now(), None);
        loop {
            for (i, data) in video.iter().enumerate() {
                while let Ok(word) = words.try_recv() {
                    if hear(&word, no, turn) {
                        return "hung up";
                    }
                }
                if let Some(no) = *no {
                    let _ = stream.swap(&Packet::End(no));
                    return "ended, and said why";
                }
                if turned != Some(*turn) {
                    turned = Some(*turn);
                    let _ = stream.swap(&Packet::Look { turn: *turn, front: true, warm: 0 });
                }
                if stream.swap(&Packet::Picture { key: i == 0, data: data.clone() }).is_err() {
                    return "the PC has hung up";
                }
                next = (next + Duration::from_secs(1) / 30).max(Instant::now());
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        }
    }
}
