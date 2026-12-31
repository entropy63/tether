//! The question "may this phone pair?", between the connection that waits for the
//! answer and the page where the person gives it. Every way of not saying yes is no.

use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long the person has.
pub const ANSWER_TIME: Duration = Duration::from_secs(60);

#[derive(Default)]
struct State {
    /// Questions are taken only while a code is wanted on screen.
    open: bool,
    next: u64,
    question: Option<Question>,
    /// When the last question was settled.
    ended: Option<Instant>,
}

struct Question {
    id: u64,
    name: String,
    until: Instant,
    answer: Option<bool>,
}

/// What the page shows.
#[derive(Debug, PartialEq, Eq)]
pub struct Asked {
    pub id: u64,
    pub name: String,
    pub seconds: u64,
}

#[derive(Default)]
pub struct Approval {
    state: Mutex<State>,
    changed: Condvar,
}

impl Approval {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// A code is about to show.
    pub fn open(&self) {
        self.state().open = true;
    }

    /// Say no to the open question, and to any that arrives before [`Approval::open`].
    pub fn close(&self) {
        let mut state = self.state();
        state.open = false;
        if let Some(q) = &mut state.question {
            q.answer.get_or_insert(false);
        }
        self.changed.notify_all();
    }

    /// Ask and wait. `asked` is called once the question can be seen.
    pub fn ask(&self, name: &str, limit: Duration, asked: impl FnOnce()) -> bool {
        let id = {
            let mut state = self.state();
            if !state.open || state.question.is_some() {
                state.ended = Some(Instant::now());
                return false;
            }
            state.next += 1;
            let id = state.next;
            let until = Instant::now() + limit;
            state.question = Some(Question { id, name: name.to_string(), until, answer: None });
            id
        };
        asked();
        let mut state = self.state();
        loop {
            // Only this call removes the question it made.
            let Some(q) = state.question.as_ref().filter(|q| q.id == id) else { return false };
            let left = q.until.saturating_duration_since(Instant::now());
            if q.answer.is_some() || left.is_zero() {
                let yes = q.answer == Some(true);
                state.question = None;
                state.ended = Some(Instant::now());
                return yes;
            }
            state = self.changed.wait_timeout(state, left).unwrap_or_else(|p| p.into_inner()).0;
        }
    }

    /// The question waiting for an answer.
    pub fn question(&self) -> Option<Asked> {
        let state = self.state();
        let q = state.question.as_ref().filter(|q| q.answer.is_none())?;
        let left = q.until.saturating_duration_since(Instant::now());
        (!left.is_zero()).then(|| Asked { id: q.id, name: q.name.clone(), seconds: left.as_secs().max(1) })
    }

    /// The person's answer to question `id`. A late or stale one counts for nothing, and
    /// neither does a yes while `wait` is not over: the question stays open then.
    pub fn answer(&self, id: u64, yes: bool, wait: Duration) -> bool {
        let mut state = self.state();
        let Some(q) = state.question.as_mut() else { return false };
        let soon = yes && !wait.is_zero();
        if q.id != id || q.answer.is_some() || soon || Instant::now() >= q.until {
            return false;
        }
        q.answer = Some(yes);
        self.changed.notify_all();
        true
    }

    /// A question is open, or was settled so recently that the phone may not have its
    /// reply yet: the listener must not close.
    pub fn holding(&self, linger: Duration) -> bool {
        let state = self.state();
        state.question.is_some() || state.ended.is_some_and(|at| at.elapsed() < linger)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::sync::Arc;

    const LONG: Duration = Duration::from_secs(5);
    const NOW: Duration = Duration::ZERO;

    /// Ask on another thread and wait until the question is visible.
    fn asking(approval: &Arc<Approval>) -> std::thread::JoinHandle<bool> {
        let (seen, saw) = mpsc::channel();
        let other = approval.clone();
        let thread = std::thread::spawn(move || other.ask("Phone", LONG, || seen.send(()).unwrap()));
        saw.recv().unwrap();
        thread
    }

    #[test]
    fn yes_means_yes_and_only_for_that_question() {
        let approval = Arc::new(Approval::default());
        approval.open();
        let thread = asking(&approval);
        let q = approval.question().unwrap();
        assert_eq!(q.name, "Phone");
        assert!(q.seconds <= 5);
        assert!(!approval.answer(q.id + 1, true, NOW));
        assert!(approval.question().is_some());
        assert!(approval.holding(Duration::ZERO));
        assert!(approval.answer(q.id, true, NOW));
        assert!(!approval.answer(q.id, false, NOW), "answered once");
        assert!(thread.join().unwrap());
        assert!(approval.question().is_none());
        assert!(!approval.holding(Duration::ZERO));
        assert!(approval.holding(LONG), "the reply still has to go out");
    }

    #[test]
    fn a_yes_that_comes_too_soon_counts_for_nothing_and_a_no_always_counts() {
        let approval = Arc::new(Approval::default());
        approval.open();
        let thread = asking(&approval);
        let id = approval.question().unwrap().id;
        let soon = Duration::from_millis(1);
        assert!(!approval.answer(id, true, soon));
        assert!(approval.question().is_some(), "it can be pressed again");
        assert!(approval.answer(id, false, soon));
        assert!(!thread.join().unwrap());
    }

    #[test]
    fn no_answer_and_closing_mean_no() {
        let approval = Arc::new(Approval::default());
        assert!(!approval.ask("x", LONG, || panic!("nothing to show")), "no code on screen");
        approval.open();
        assert!(!approval.ask("x", Duration::from_millis(30), || {}), "nobody answered");
        let thread = asking(&approval);
        let id = approval.question().unwrap().id;
        assert!(!approval.ask("second", LONG, || panic!("one at a time")));
        approval.close();
        assert!(approval.question().is_none());
        assert!(!approval.answer(id, true, NOW), "too late");
        assert!(!thread.join().unwrap());
        assert!(!approval.ask("x", LONG, || panic!("closed")));
    }
}
