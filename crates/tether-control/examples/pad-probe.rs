//! For a trial with the owner of the PC: does the driver ViGEmBus do what the gamepad needs?
//!
//! `pad-probe` only says whether the driver is there. `pad-probe --plug` really plugs an
//! Xbox 360 controller into this PC for about 25 seconds. Every program that listens to
//! controllers sees it move its left stick, so close games first, and never run it without
//! the owner's yes.

#[cfg(windows)]
fn main() {
    use tether_control::{Machine, PadDriver, SystemMachine};
    let driver = SystemMachine::default().pad_driver();
    println!("driver: {driver:?}");
    if std::env::args().nth(1).as_deref() != Some("--plug") {
        println!("Nothing was plugged in. With --plug a controller is, for about 25 seconds.");
    } else if driver == PadDriver::Ready {
        trial::run();
    }
}

#[cfg(not(windows))]
fn main() {
    println!("Only for Windows.");
}

#[cfg(windows)]
mod trial {
    use std::time::{Duration, Instant};

    use tether_control::{Machine, Pad, PadError, SystemMachine};
    use tether_link::pad::PadState;
    use windows::Win32::UI::Input::XboxController::{XInputGetState, XInputSetState, XINPUT_STATE, XINPUT_VIBRATION};

    const LIMIT: Duration = Duration::from_secs(2);
    const PACE: Duration = Duration::from_millis(8);

    /// What a game reads of the player `index`.
    fn seen(index: u32) -> Option<XINPUT_STATE> {
        let mut state = XINPUT_STATE::default();
        // SAFETY: `state` outlives the call.
        (unsafe { XInputGetState(index, &mut state) } == 0).then_some(state)
    }

    /// Until `done`, looked at all the time; `None` after [`LIMIT`].
    fn time(mut done: impl FnMut() -> bool) -> Option<Duration> {
        let start = Instant::now();
        while !done() {
            if start.elapsed() > LIMIT {
                return None;
            }
            std::hint::spin_loop();
        }
        Some(start.elapsed())
    }

    fn numbers(what: &str, mut times: Vec<Duration>) {
        times.sort();
        let Some(most) = times.last() else { return println!("{what}: none") };
        let at = |percent: usize| times[(times.len() - 1) * percent / 100];
        println!("{what}: {} times, p50 {:?}, p99 {:?}, most {most:?}", times.len(), at(50), at(99));
    }

    /// Set it, again and again while the driver refuses. How often it did.
    fn put(pad: &mut dyn Pad, state: &PadState) -> u32 {
        let start = Instant::now();
        let mut refused = 0;
        loop {
            match pad.set(state) {
                Ok(()) => return refused,
                Err(PadError::NotTaken) if start.elapsed() < LIMIT => refused += 1,
                Err(e) => panic!("the controller failed: {e:?}"),
            }
            std::thread::sleep(Duration::from_micros(250));
        }
    }

    pub fn run() {
        let before: Vec<bool> = (0..4).map(|n| seen(n).is_some()).collect();
        println!("players before: {before:?}");
        let start = Instant::now();
        let mut pad = match SystemMachine::default().plug_pad() {
            Ok(pad) => pad,
            Err(why) => return println!("plugging in failed after {:?}: {why:?}", start.elapsed()),
        };
        println!("ready after {:?}", start.elapsed());

        // Which player is it? The one that holds what only we hold.
        let mark = PadState { buttons: 0x0020, lt: 77, ..PadState::default() };
        put(&mut *pad, &mark);
        let mut player = None;
        time(|| {
            player = (0..4).find(|n| seen(*n).is_some_and(|s| s.Gamepad.bLeftTrigger == 77));
            player.is_some()
        });
        let Some(player) = player else { return println!("no player shows what was pressed") };
        println!("seen as player {} after {:?}", player + 1, start.elapsed());
        put(&mut *pad, &PadState::default());

        // As the phone sends while a thumb moves.
        let (mut refused, mut total) = (0, 0_u32);
        let mut calls = Vec::new();
        let start = Instant::now();
        let mut next = start;
        while start.elapsed() < Duration::from_secs(20) {
            total += 1;
            let state = PadState { lx: (total % 200) as i16 * 100 - 10_000, ..PadState::default() };
            let at = Instant::now();
            match pad.set(&state) {
                Ok(()) => {}
                Err(PadError::NotTaken) => refused += 1,
                Err(PadError::Gone) => return println!("gone after {total} reports"),
            }
            calls.push(at.elapsed());
            next += PACE;
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        }
        println!("{total} reports in {:?}, {refused} refused at the first try", start.elapsed());
        numbers("one report", calls);

        let mut reach = Vec::new();
        for n in 1..=100_u8 {
            let at = Instant::now();
            put(&mut *pad, &PadState { rt: n, ..PadState::default() });
            if time(|| seen(player).is_some_and(|s| s.Gamepad.bRightTrigger == n)).is_some() {
                reach.push(at.elapsed());
            }
            std::thread::sleep(PACE);
        }
        numbers("report to XInputGetState", reach);
        put(&mut *pad, &PadState::default());

        let mut back = Vec::new();
        for n in 1..=50_u16 {
            // The upper half of each number is what the driver hands on.
            let motors = XINPUT_VIBRATION { wLeftMotorSpeed: n << 8, wRightMotorSpeed: (100 + n) << 8 };
            let at = Instant::now();
            // SAFETY: `motors` outlives the call.
            unsafe { XInputSetState(player, &motors) };
            if time(|| pad.rumble() == (n as u8, 100 + n as u8)).is_some() {
                back.push(at.elapsed());
            }
            std::thread::sleep(PACE);
        }
        numbers("XInputSetState to rumble", back);
        // SAFETY: as above.
        unsafe { XInputSetState(player, &XINPUT_VIBRATION::default()) };

        let start = Instant::now();
        drop(pad);
        println!("unplugged after {:?}", start.elapsed());
        match time(|| seen(player).is_none()) {
            Some(gone) => println!("gone for games after {gone:?}"),
            None => println!("still seen {LIMIT:?} later"),
        }
    }
}
