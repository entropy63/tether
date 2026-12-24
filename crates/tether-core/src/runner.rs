//! Runs the controller on its own thread against a real (or fake) Bluetooth layer.

use crate::audio::{AudioEvent, Command, Controller, Ms, Outcome, Status, Timing};
use crate::settings::AudioSettings;
use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// The Bluetooth layer. It is made on the runner thread, lives there, and its
/// methods may block.
pub trait AudioBackend {
    fn connect(&mut self, phone_id: &str) -> Outcome;
    fn disconnect(&mut self);
}

enum Msg {
    Event(AudioEvent),
    Stop,
}

/// Cheap to clone; hand one to anything that needs to tell the audio part something
/// (the UI, the power-event watcher, the device watcher).
#[derive(Clone)]
pub struct AudioHandle {
    tx: Sender<Msg>,
    status: Arc<Mutex<Snapshot>>,
}

/// Last status plus when the next try is due, so the countdown stays live.
struct Snapshot {
    status: Status,
    retry_at: Option<Instant>,
}

impl AudioHandle {
    pub fn send(&self, ev: AudioEvent) {
        let _ = self.tx.send(Msg::Event(ev));
    }

    pub fn status(&self) -> Status {
        let snap = self.status.lock().unwrap_or_else(|p| p.into_inner());
        let mut status = snap.status.clone();
        if let Some(at) = snap.retry_at {
            let left = at.saturating_duration_since(Instant::now());
            status.retry_in_s = Some((left.as_millis() as u64).div_ceil(1000));
        }
        status
    }

    pub fn apply_settings(&self, s: AudioSettings) {
        self.send(AudioEvent::Settings(s));
    }
}

pub struct AudioRunner {
    handle: AudioHandle,
    thread: Option<JoinHandle<()>>,
}

impl AudioRunner {
    /// `make_backend` runs on the new thread and gets a handle for reporting events
    /// (phone dropped, phone nearby). `on_status` is called on that thread whenever
    /// the status changes; it must not call back into blocking `AudioHandle` methods.
    pub fn start<B: AudioBackend>(
        make_backend: impl FnOnce(AudioHandle) -> B + Send + 'static,
        timing: Timing,
        on_status: impl Fn(&Status) + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<Msg>();
        let shared = Arc::new(Mutex::new(Snapshot { status: Controller::new(timing).status(), retry_at: None }));
        let handle = AudioHandle { tx, status: shared.clone() };
        let for_backend = handle.clone();
        let thread = thread::Builder::new()
            .name("tether-audio".into())
            .spawn(move || run(make_backend(for_backend), timing, rx, &shared, on_status))
            .expect("spawn audio thread");
        Self { handle, thread: Some(thread) }
    }

    pub fn handle(&self) -> AudioHandle {
        self.handle.clone()
    }

    pub fn stop(mut self) {
        let _ = self.handle.tx.send(Msg::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(
    mut backend: impl AudioBackend,
    timing: Timing,
    rx: Receiver<Msg>,
    shared: &Mutex<Snapshot>,
    on_status: impl Fn(&Status),
) {
    let mut ctl = Controller::new(timing);
    let t0 = Instant::now();
    let now = move || -> Ms { t0.elapsed().as_millis() as Ms };
    let mut last = ctl.status();
    loop {
        // With no retry due this simply sleeps until someone sends a message:
        // no polling, so no processor use while waiting.
        let msg = match ctl.next_wake() {
            Some(at) => match rx.recv_timeout(Duration::from_millis(at.saturating_sub(now()))) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            },
            None => match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => break,
            },
        };
        // Events to process in order; a connect result is fed back in at once.
        let mut queue = VecDeque::new();
        match msg {
            Some(Msg::Stop) => break,
            Some(Msg::Event(e)) => queue.push_back(e),
            None => queue.push_back(AudioEvent::Tick),
        }
        while let Some(ev) = queue.pop_front() {
            for cmd in ctl.handle(ev, now()) {
                match cmd {
                    Command::Disconnect => backend.disconnect(),
                    Command::Connect(id) => {
                        // Show "Connecting" while the (slow) try runs.
                        publish(&ctl, t0, shared, &mut last, &on_status);
                        let res = backend.connect(&id);
                        queue.push_front(AudioEvent::ConnectDone(res));
                    }
                }
            }
        }
        publish(&ctl, t0, shared, &mut last, &on_status);
    }
    backend.disconnect();
}

fn publish(ctl: &Controller, t0: Instant, shared: &Mutex<Snapshot>, last: &mut Status, on_status: &impl Fn(&Status)) {
    let status = ctl.status();
    {
        let mut snap = shared.lock().unwrap_or_else(|p| p.into_inner());
        snap.retry_at = ctl.next_wake().map(|at| t0 + Duration::from_millis(at));
        snap.status = status.clone();
    }
    if status != *last {
        on_status(&status);
        *last = status;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::StatusKind;
    use crate::settings::PhoneRef;

    /// Fake Bluetooth: connect results are scripted, every call is recorded.
    struct Fake {
        script: VecDeque<Outcome>,
        calls: Arc<Mutex<Vec<String>>>,
    }
    impl AudioBackend for Fake {
        fn connect(&mut self, id: &str) -> Outcome {
            self.calls.lock().unwrap().push(format!("connect {id}"));
            self.script.pop_front().unwrap_or(Outcome::Connected)
        }
        fn disconnect(&mut self) {
            self.calls.lock().unwrap().push("disconnect".into());
        }
    }

    fn quick() -> Timing {
        Timing { first_retry_ms: 20, max_retry_ms: 80, resume_settle_ms: 20, min_gap_ms: 5 }
    }
    fn cfg() -> AudioSettings {
        AudioSettings {
            phone: Some(PhoneRef { id: "p1".into(), name: "Phone".into() }),
            auto_connect: true,
            paused: false,
        }
    }
    fn wait_for(h: &AudioHandle, kind: StatusKind) {
        for _ in 0..400 {
            if h.status().kind == kind {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("never reached {kind:?}, now {:?}", h.status());
    }

    #[test]
    fn real_thread_retries_until_the_phone_answers_then_survives_a_drop() {
        let calls = Arc::new(Mutex::new(vec![]));
        let fake = Fake { script: VecDeque::from([Outcome::TimedOut, Outcome::Denied]), calls: calls.clone() };
        let seen = Arc::new(Mutex::new(vec![]));
        let seen2 = seen.clone();
        let runner = AudioRunner::start(move |_| fake, quick(), move |s| seen2.lock().unwrap().push(s.kind));
        let h = runner.handle();
        h.apply_settings(cfg());
        wait_for(&h, StatusKind::Connected);
        assert_eq!(calls.lock().unwrap().iter().filter(|c| c.starts_with("connect")).count(), 3);
        h.send(AudioEvent::Dropped);
        wait_for(&h, StatusKind::Waiting);
        wait_for(&h, StatusKind::Connected);
        h.apply_settings(AudioSettings { paused: true, ..cfg() });
        wait_for(&h, StatusKind::Paused);
        assert_eq!(calls.lock().unwrap().last().unwrap(), "disconnect");
        assert!(seen.lock().unwrap().contains(&StatusKind::Waiting));
        assert!(seen.lock().unwrap().contains(&StatusKind::Connecting));
        h.apply_settings(cfg());
        wait_for(&h, StatusKind::Connected);
        runner.stop();
        assert_eq!(calls.lock().unwrap().last().unwrap(), "disconnect", "quitting lets the phone go");
    }
}
