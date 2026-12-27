//! `tether.exe --mcp`: what Claude starts. It reads MCP from its input, asks the running
//! Tether, and writes the answers. It decides nothing, starts nothing, and ends with its
//! input.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::Value as Json;

use crate::mcp::{self, Job, Lost, Next, Session, MAX_LINE, MAX_WAITING};
use crate::pipe::{ask, wait_for_news, Place, Tether, MAX_CONNECTIONS};
use crate::wire::{Answer, Ask};

/// How long an answer that is on its way still gets after Claude has closed.
const LAST: Duration = Duration::from_millis(200);
/// How often a closed Tether is looked for: soon at first, then seldom.
const LOOK: (Duration, Duration) = (Duration::from_secs(5), Duration::from_secs(30));

struct Shared {
    place: Place,
    session: Mutex<Session>,
    /// The ids of requests that wait or are at work.
    open: Mutex<VecDeque<Json>>,
    jobs: Mutex<Jobs>,
    /// A thread asks for the list again, because it could not be had.
    again: AtomicBool,
}

/// Several can be at work at once, so that one that hangs does not hold up the others.
/// There is a thread only while there is something to do.
#[derive(Default)]
struct Jobs {
    at_work: u32,
    waiting: VecDeque<Job>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn say(message: &Json) {
    let mut line = message.to_string();
    line.push('\n');
    let mut out = std::io::stdout().lock();
    if out.write_all(line.as_bytes()).and_then(|()| out.flush()).is_err() {
        // Nobody reads any more.
        std::process::exit(0);
    }
}

enum Line {
    Text(Vec<u8>),
    TooLong,
    End,
}

/// One line. The rest of one that is too long is passed over, never kept.
fn next_line(input: &mut impl BufRead) -> Line {
    let mut line = Vec::new();
    match input.by_ref().take(MAX_LINE as u64 + 1).read_until(b'\n', &mut line) {
        Ok(0) | Err(_) => return Line::End,
        Ok(_) => {}
    }
    if line.last() == Some(&b'\n') || line.len() <= MAX_LINE {
        return Line::Text(line);
    }
    loop {
        let (used, done) = match input.fill_buf() {
            Ok([]) | Err(_) => return Line::End,
            Ok(part) => match part.iter().position(|b| *b == b'\n') {
                Some(end) => (end + 1, true),
                None => (part.len(), false),
            },
        };
        input.consume(used);
        if done {
            return Line::TooLong;
        }
    }
}

/// Everything for the go-between, from the program's arguments. Never comes back.
pub fn run() -> ! {
    let mut args = std::env::args().skip(2);
    let place = match (args.next().as_deref(), args.next(), args.next()) {
        // For the tests: another pipe, never the one of the installed Tether.
        (Some("--test"), Some(name), Some(exe)) => Place::test(&name, &exe),
        _ => Place::real(),
    };
    serve(place);
    std::process::exit(0)
}

fn serve(place: Place) {
    let shared = Arc::new(Shared {
        place,
        session: Mutex::default(),
        open: Mutex::default(),
        jobs: Mutex::default(),
        again: AtomicBool::new(false),
    });
    let mut watching = false;
    let mut input = BufReader::with_capacity(8 * 1024, std::io::stdin());
    loop {
        let line = match next_line(&mut input) {
            Line::End => break,
            Line::TooLong => {
                say(&mcp::too_long());
                continue;
            }
            Line::Text(line) if line.iter().all(u8::is_ascii_whitespace) => continue,
            Line::Text(line) => line,
        };
        let next = lock(&shared.session).take(&line);
        match next {
            Next::Nothing => {}
            Next::Say(message) => say(&message),
            Next::Forget(id) => lock(&shared.open).retain(|open| *open != id),
            Next::Ask(job) => {
                lock(&shared.open).push_back(job.id.clone());
                if let Err(job) = shared.clone().begin(job) {
                    lock(&shared.open).retain(|open| *open != job.id);
                    let message = lock(&shared.session).no_room(&job);
                    say(&message);
                }
            }
            Next::Watch(message) => {
                if let Some(message) = message {
                    say(&message);
                }
                if !watching {
                    let watcher = shared.clone();
                    let started = std::thread::Builder::new().name("watch".into()).spawn(move || watcher.watch());
                    watching = started.is_ok();
                }
            }
        }
    }
    let until = Instant::now() + LAST;
    while !lock(&shared.open).is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
}

impl Shared {
    /// Do it now, or once another one is done. Gives it back when too many wait.
    fn begin(self: Arc<Self>, job: Job) -> Result<(), Job> {
        let mut jobs = lock(&self.jobs);
        if jobs.at_work >= MAX_CONNECTIONS {
            if jobs.waiting.len() >= MAX_WAITING {
                return Err(job);
            }
            jobs.waiting.push_back(job);
            return Ok(());
        }
        let shared = self.clone();
        let first = job.clone();
        let started = std::thread::Builder::new().name("ask".into()).spawn(move || shared.work(first));
        if started.is_err() {
            return Err(job);
        }
        jobs.at_work += 1;
        Ok(())
    }

    fn work(self: Arc<Self>, mut job: Job) {
        loop {
            self.one(&job);
            let mut jobs = lock(&self.jobs);
            match jobs.waiting.pop_front() {
                Some(next) => job = next,
                None => {
                    jobs.at_work -= 1;
                    return;
                }
            }
        }
    }

    fn one(self: &Arc<Self>, job: &Job) {
        let wanted = || lock(&self.open).contains(&job.id);
        // Taken back while it waited: nothing is done.
        if !wanted() {
            return;
        }
        let answer = ask(&self.place, &job.ask).map(|(answer, _)| answer);
        let short = job.ask == Ask::Tools && matches!(answer, Err(Lost::Busy | Lost::Broken));
        let response = lock(&self.session).finish(job, answer);
        if wanted() {
            say(&response);
        }
        lock(&self.open).retain(|open| *open != job.id);
        // Tether is there and had no place: nothing else would tell Claude of the whole list.
        if short && !self.again.swap(true, Ordering::SeqCst) {
            let shared = self.clone();
            let asked = std::thread::Builder::new().name("again".into()).spawn(move || shared.ask_again());
            if asked.is_err() {
                self.again.store(false, Ordering::SeqCst);
            }
        }
    }

    fn ask_again(&self) {
        let mut pause = LOOK.0;
        loop {
            std::thread::sleep(pause);
            pause = (pause * 2).min(LOOK.1);
            // Before looking: a list that comes short from now on starts anew.
            self.again.store(false, Ordering::SeqCst);
            if self.look().0 || self.again.swap(true, Ordering::SeqCst) {
                return;
            }
        }
    }

    /// Ask for the list and tell Claude if it is another one. Whether it could be had, and
    /// what there is to wait for.
    fn look(&self) -> (bool, Option<(Tether, Option<String>)>) {
        let (tools, there) = match ask(&self.place, &Ask::Tools) {
            Ok((Answer::Tools { tools, news }, tether)) => (tools, Some((tether, news))),
            Ok(_) | Err(Lost::NotThere | Lost::NotTether) => (mcp::tools_without_tether(), None),
            Err(Lost::Busy | Lost::Broken | Lost::TooLong) => return (false, None),
        };
        let messages = lock(&self.session).now(&tools);
        messages.iter().for_each(say);
        (true, there)
    }

    /// Tell Claude when the list of tools is another one. Asks nothing again and again:
    /// it sleeps until Tether says so, and looks for Tether only while it is closed.
    fn watch(&self) {
        let mut pause = LOOK.0;
        loop {
            match self.look().1 {
                Some((tether, news)) => {
                    pause = LOOK.0;
                    wait_for_news(&tether, news.as_deref(), LOOK.1);
                }
                None => {
                    std::thread::sleep(pause);
                    pause = (pause * 2).min(LOOK.1);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_is_too_long_is_passed_over_and_the_next_one_read() {
        let mut text = vec![b'x'; 3 * MAX_LINE];
        text.extend_from_slice(b"\nnext\nlast");
        let mut input = BufReader::with_capacity(100, text.as_slice());
        assert!(matches!(next_line(&mut input), Line::TooLong));
        assert!(matches!(next_line(&mut input), Line::Text(l) if l == b"next\n"));
        assert!(matches!(next_line(&mut input), Line::Text(l) if l == b"last"));
        assert!(matches!(next_line(&mut input), Line::End));
    }

    #[test]
    fn the_longest_line_is_still_read() {
        let mut text = vec![b'x'; MAX_LINE];
        text.push(b'\n');
        assert!(matches!(next_line(&mut text.as_slice()), Line::Text(l) if l.len() == MAX_LINE + 1));
        let long = vec![b'x'; MAX_LINE + 1];
        assert!(matches!(next_line(&mut long.as_slice()), Line::End));
    }
}
