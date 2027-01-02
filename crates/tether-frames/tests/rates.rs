//! What an app shows of a camera that sends 15, 24 or 30 pictures a second, while the camera part goes on
//! telling apps 30: how long each picture stays, and that none is missed or comes after a newer one.

use std::time::{Duration, Instant};

use tether_frames::{Pace, FPS};

const STEP: Duration = Duration::from_micros(100);

/// When the app asks for its next picture.
#[derive(Clone, Copy)]
enum App {
    /// As soon as it has one.
    Always,
    /// At its own 30 a second, so long after the first picture was sent. It waits for each.
    Ticks(Duration),
}

/// Of all pictures of a run but those of its first second, in milliseconds.
#[derive(Clone, Copy, Debug)]
struct Seen {
    /// How long one was shown before the next new one.
    shortest: f64,
    longest: f64,
    /// How long one had been there before it was shown.
    waited: f64,
    missed: u32,
}

/// Twenty seconds. Each picture comes up to `late` after its time.
fn watch(rate: u32, app: App, late: Duration) -> Seen {
    let begin = Instant::now();
    let comes = |n: u32| {
        // Evenly spread, and the same in every run.
        let share = f64::from(n.wrapping_mul(2_654_435_769) >> 16) / 65_536.0;
        begin + Duration::from_secs(1) * n / rate + late.mul_f64(share)
    };
    let mut pace = Pace::new(FPS);
    let (mut next, mut shown) = (0, None::<(u32, Instant)>);
    let mut asks = match app {
        App::Always => begin,
        App::Ticks(after) => begin + after,
    };
    let mut seen = Seen { shortest: f64::MAX, longest: 0.0, waited: 0.0, missed: 0 };
    let mut now = begin;
    while now < begin + Duration::from_secs(20) {
        while comes(next) <= now {
            next += 1;
            pace.fresh();
        }
        if next > 0 && asks <= now && pace.due(now) <= now {
            pace.given(now);
            asks = match app {
                App::Always => now,
                // Those that went by while it waited are left out.
                App::Ticks(after) => {
                    let period = Duration::from_secs(1) / FPS as u32;
                    let gone = now.saturating_duration_since(begin + after).as_nanos() / period.as_nanos();
                    begin + after + period * (gone as u32 + 1)
                }
            };
            let picture = next - 1;
            let millis = |from: Instant| (now - from).as_secs_f64() * 1000.0;
            match shown {
                Some((last, _)) if last == picture => {}
                before => {
                    if let Some((last, _)) = before {
                        seen.missed += picture - last - 1;
                    }
                    if let Some((_, since)) = before.filter(|_| picture > rate) {
                        seen.shortest = seen.shortest.min(millis(since));
                        seen.longest = seen.longest.max(millis(since));
                        seen.waited = seen.waited.max(millis(comes(picture)));
                    }
                    shown = Some((picture, now));
                }
            }
        }
        now += STEP;
    }
    seen
}

/// The worst of several apps, which ask at other moments.
fn worst(rate: u32, late: u64) -> [Seen; 2] {
    let late = Duration::from_millis(late);
    let always = watch(rate, App::Always, late);
    let ticks = (0..11).map(|n| watch(rate, App::Ticks(Duration::from_millis(3 * n)), late));
    let ticks = ticks.reduce(|a, b| Seen {
        shortest: a.shortest.min(b.shortest),
        longest: a.longest.max(b.longest),
        waited: a.waited.max(b.waited),
        missed: a.missed + b.missed,
    });
    let out = [always, ticks.unwrap()];
    for (who, seen) in ["asks at once", "asks 30 times"].iter().zip(out) {
        println!("{rate} a second, {who}, up to {} ms late: {seen:.1?}", late.as_millis());
    }
    out
}

#[test]
fn fifteen_and_twenty_four_a_second_come_out_evenly() {
    // The shortest and the longest that a picture may be seen, for both kinds of apps. 24 into 30 cannot be
    // even: the apps that ask 30 times show three pictures once and the fourth twice, as films on a screen.
    for (rate, late, bounds) in [
        (15, 0, [(66.0, 67.0), (66.0, 67.0)]),
        (15, 5, [(61.0, 72.0), (61.0, 72.0)]),
        (24, 0, [(26.0, 57.0), (33.0, 67.0)]),
        (24, 5, [(26.0, 57.0), (26.0, 67.0)]),
        (30, 0, [(33.0, 34.0), (33.0, 34.0)]),
        (30, 5, [(28.0, 39.0), (28.0, 39.0)]),
    ] {
        for (seen, (shortest, longest)) in worst(rate, late).iter().zip(bounds) {
            assert!(seen.shortest >= shortest && seen.longest <= longest, "{rate}, {late} ms late: {seen:?}");
            assert_eq!(seen.missed, 0, "{rate}, {late} ms late");
            // Never later than an app's own next request.
            assert!(seen.waited < 34.0, "{rate}, {late} ms late: {seen:?}");
        }
    }
}
