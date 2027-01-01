//! The PC's copy of the list of downloads, which all phones are served from: each says by one
//! number what it has seen, and gets what is newer. Only the PC side uses it.

use std::collections::{HashMap, VecDeque};
use std::time::SystemTime;

use super::{After, DOWNLOADS_ROOM};
use super::{Download, DownloadState, DownloadsAre, DownloadsCard, DownloadsDone, DownloadsNow, UnpackState};

/// What is remembered of downloads that are gone, or finished and quiet, for phones that have
/// not heard yet. One that is further behind gets everything anew.
const REMEMBERED: usize = 1_000;
/// What is around the rows, with the longest `after`.
const HEAD: usize = 400;

struct Kept {
    row: Download,
    rev: u64,
}

pub struct Board {
    is: DownloadsAre,
    starting: bool,
    rows: HashMap<String, Kept>,
    gone: VecDeque<(String, u64)>,
    finished: u32,
    after: After,
    can_keep: bool,
    /// The last number given. A phone that says it has seen everything.
    last: u64,
    /// A phone that has seen less than this gets everything anew. All rows are above it.
    floor: u64,
    card: DownloadsCard,
    /// Its number when something other than the count of the finished ones changed last.
    card_moved: u64,
    /// Where counting the finished ones began, and where it is now.
    done: (u64, u64),
}

impl Default for Board {
    fn default() -> Self {
        // Not from 1 again after a restart: a phone may still hold a number of before. In
        // millionths of a second it stays ahead of whatever is counted here, and yet below what
        // a JavaScript or a Java number holds.
        let start = SystemTime::UNIX_EPOCH.elapsed().map_or(1, |d| d.as_micros() as u64).max(1);
        Self {
            is: DownloadsAre::Unknown,
            starting: false,
            rows: HashMap::new(),
            gone: VecDeque::new(),
            finished: 0,
            after: After::default(),
            can_keep: false,
            last: start,
            floor: start,
            card: DownloadsCard { rev: start, ..DownloadsCard::default() },
            card_moved: start,
            done: (start, start),
        }
    }
}

/// Finished, and nothing more happens to it: it is on the pages of the finished ones only.
fn is_quiet(row: &Download) -> bool {
    let unpacks = row.unpack.is_some_and(|u| matches!(u.state, UnpackState::Waiting | UnpackState::Running));
    row.state == DownloadState::Finished && !row.uploading && !unpacks
}

impl Board {
    fn next(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    pub fn is(&self) -> DownloadsAre {
        self.is
    }

    /// There is no list, for this reason. Whether that is news.
    pub fn set(&mut self, is: DownloadsAre, starting: bool) -> bool {
        if (self.is, self.starting) == (is, starting) {
            return false;
        }
        (self.is, self.starting) = (is, starting);
        self.rows = HashMap::new();
        self.gone = VecDeque::new();
        (self.finished, self.after, self.can_keep) = (0, After::default(), false);
        self.floor = self.next();
        self.deal();
        true
    }

    /// The download manager says what is new. With `full` that is all that goes on; otherwise
    /// `gone` are the ones that left. A finished one that was never here counts as finished just
    /// now if that was after `since`, in milliseconds since 1970. Whether anything is news.
    pub fn change(&mut self, full: bool, rows: Vec<Download>, gone: &[String], since: u64) -> bool {
        let before = self.last;
        // Names come from strangers, and one that is too large would never fit in a message.
        let rows: Vec<Download> = rows.into_iter().filter_map(Download::clean).collect();
        if self.is != DownloadsAre::List {
            (self.is, self.starting) = (DownloadsAre::List, false);
            self.floor = self.next();
        }
        if full {
            let there: std::collections::HashSet<&str> = rows.iter().map(|r| r.id.as_str()).collect();
            let left = self.rows.values().filter(|k| !there.contains(k.row.id.as_str()) && !is_quiet(&k.row));
            let left: Vec<String> = left.map(|k| k.row.id.clone()).collect();
            left.iter().for_each(|id| self.remove(id));
        } else {
            gone.iter().for_each(|id| self.remove(id));
        }
        for row in rows {
            let old = self.rows.get(&row.id).map(|k| &k.row);
            if old == Some(&row) {
                continue;
            }
            if row.state == DownloadState::Finished {
                let news = match old {
                    Some(old) => old.state != DownloadState::Finished,
                    None => row.finished.is_some_and(|at| at > since),
                };
                self.done.1 += u64::from(news);
            }
            let rev = self.next();
            self.gone.retain(|(id, _)| *id != row.id);
            self.rows.insert(row.id.clone(), Kept { row, rev });
        }
        self.prune();
        self.last != before
    }

    /// The rest of what it says. Whether that is news.
    pub fn head(&mut self, finished: u32, after: After) -> bool {
        let news = (self.finished, self.after) != (finished, after);
        if news {
            (self.finished, self.after) = (finished, after);
            self.next();
        }
        self.deal();
        news
    }

    /// Whether the download manager that runs now can take one off the list and keep what has
    /// arrived. Until it says so it cannot. Whether that is news.
    pub fn keeps(&mut self, can: bool) -> bool {
        let news = self.can_keep != can;
        if news {
            self.can_keep = can;
            self.next();
        }
        news
    }

    pub fn can_keep(&self) -> bool {
        self.can_keep
    }

    fn remove(&mut self, id: &str) {
        // One that no phone has ever seen is none to tell of.
        if self.rows.remove(id).is_some() {
            let rev = self.next();
            self.gone.push_back((id.to_string(), rev));
        }
    }

    fn prune(&mut self) {
        let mut quiet: Vec<(u64, String)> =
            self.rows.values().filter(|k| is_quiet(&k.row)).map(|k| (k.rev, k.row.id.clone())).collect();
        if quiet.len().max(self.gone.len()) <= REMEMBERED {
            return;
        }
        quiet.sort();
        for (_, id) in quiet.iter().take(quiet.len().saturating_sub(REMEMBERED / 2)) {
            self.rows.remove(id);
        }
        self.gone.drain(..self.gone.len().saturating_sub(REMEMBERED / 2));
        // Nobody can tell any more what a phone from before has missed.
        self.floor = self.next();
        let mut rest: Vec<(u64, String)> = self.rows.values().map(|k| (k.rev, k.row.id.clone())).collect();
        rest.sort();
        for (_, id) in rest {
            let rev = self.next();
            if let Some(kept) = self.rows.get_mut(&id) {
                kept.rev = rev;
            }
        }
    }

    /// Everything a phone does not have that has seen `seen` (0: nothing), as much as fits into
    /// a message. `None`: it has all.
    pub fn now(&self, seen: u64) -> Option<DownloadsNow> {
        if seen == self.last {
            return None;
        }
        let mut now = DownloadsNow { rev: self.last, is: self.is, starting: self.starting, ..Default::default() };
        if self.is != DownloadsAre::List {
            return Some(now);
        }
        (now.finished, now.after, now.can_keep) = (self.finished, Some(self.after), self.can_keep);
        now.full = seen < self.floor || seen > self.last;
        let from = if now.full { self.floor } else { seen };
        let rows = self.rows.values().filter(|k| k.rev > from && !(now.full && is_quiet(&k.row)));
        let mut news: Vec<(u64, Result<&Download, &String>)> = rows.map(|k| (k.rev, Ok(&k.row))).collect();
        if !now.full {
            news.extend(self.gone.iter().filter(|g| g.1 > from).map(|g| (g.1, Err(&g.0))));
        }
        news.sort_by_key(|n| n.0);
        let mut left = DOWNLOADS_ROOM - HEAD;
        let mut told = from;
        for (rev, what) in news {
            let size = what.map_or_else(|id| id.len() + 3, Download::len_in_message);
            if size > left {
                (now.more, now.rev) = (true, told);
                break;
            }
            left -= size;
            told = rev;
            match what {
                Ok(row) => now.rows.push(row.clone()),
                Err(id) => now.gone.push(id.clone()),
            }
        }
        Some(now)
    }

    /// The same for the card on Home.
    pub fn card(&self, seen: u64) -> Option<DownloadsCard> {
        (self.card.rev != seen).then_some(self.card)
    }

    /// Whether the card differs from the one with this number in the count of the finished ones
    /// only. That can wait for the next look.
    pub fn card_can_wait(&self, seen: u64) -> bool {
        (self.card_moved..self.card.rev).contains(&seen)
    }

    fn deal(&mut self) {
        let mut card = DownloadsCard { rev: self.card.rev, is: self.is, ..DownloadsCard::default() };
        let (mut done, mut size) = (0u128, 0u128);
        for Kept { row, .. } in self.rows.values() {
            match row.state {
                DownloadState::Downloading => {
                    card.downloading += 1;
                    card.speed = card.speed.saturating_add(row.speed.unwrap_or(0));
                    if let Some(all) = row.size.filter(|s| *s > 0) {
                        done += u128::from(row.done.min(all));
                        size += u128::from(all);
                    }
                }
                DownloadState::Waiting => card.waiting += 1,
                DownloadState::Paused => card.paused += 1,
                DownloadState::Failed => card.failed += 1,
                _ if !is_quiet(row) && !row.uploading => card.unpacking += 1,
                _ => {}
            }
        }
        card.percent = (size > 0).then(|| (done * 100 / size.max(1)) as u8);
        card.finished = (self.is == DownloadsAre::List).then_some(self.finished);
        if card != self.card {
            card.rev += 1;
            if (DownloadsCard { rev: self.card.rev, finished: self.card.finished, ..card }) != self.card {
                self.card_moved = card.rev;
            }
            self.card = card;
        }
    }

    /// How many have finished since `mark`.
    pub fn done(&self, mark: u64) -> DownloadsDone {
        let (start, now) = self.done;
        let count = if (start..=now).contains(&mark) { now - mark } else { 0 };
        DownloadsDone { mark: now, count: count.try_into().unwrap_or(u32::MAX) }
    }

    /// Whether anything downloads, or will by itself.
    pub fn is_busy(&self) -> bool {
        let goes_on = |k: &Kept| matches!(k.row.state, DownloadState::Downloading | DownloadState::Waiting);
        self.rows.values().any(goes_on)
    }

    pub fn row(&self, id: &str) -> Option<&Download> {
        self.rows.get(id).map(|k| &k.row)
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    fn row(n: usize, state: DownloadState) -> Download {
        Download { id: format!("id-{n}"), name: format!("file {n}"), state, added: n as u64, ..Download::default() }
    }

    fn running(n: usize, done: u64) -> Download {
        Download { done, size: Some(100), speed: Some(5), ..row(n, DownloadState::Downloading) }
    }

    fn finished(n: usize, at: u64) -> Download {
        Download { finished: Some(at), ..row(n, DownloadState::Finished) }
    }

    /// What a phone makes of the answers.
    #[derive(Default)]
    struct Phone {
        seen: u64,
        rows: HashMap<String, Download>,
        fulls: u32,
        asked: u32,
    }

    impl Phone {
        fn ask(&mut self, board: &Board) {
            while let Some(now) = board.now(self.seen) {
                self.asked += 1;
                assert!(self.asked < 10_000, "it never ends");
                assert!(serde_json::to_vec(&now).unwrap().len() <= DOWNLOADS_ROOM);
                if now.full {
                    self.rows.clear();
                    self.fulls += 1;
                }
                now.rows.into_iter().for_each(|r| _ = self.rows.insert(r.id.clone(), r));
                now.gone.iter().for_each(|id| _ = self.rows.remove(id));
                self.seen = now.rev;
                if !now.more {
                    break;
                }
            }
        }
    }

    #[test]
    fn two_phones_each_get_what_they_have_not_seen() {
        let mut board = Board::default();
        assert!(board.change(true, vec![running(1, 1), running(2, 1)], &[], 0));
        let (mut one, mut two) = (Phone::default(), Phone::default());
        one.ask(&board);
        assert!(board.change(false, vec![running(1, 50)], &["id-2".into(), "never-seen".into()], 0));
        let now = board.now(one.seen).unwrap();
        assert_eq!((now.full, now.more, now.rows.len(), now.gone.as_slice()), (false, false, 1, &["id-2".into()][..]));
        two.ask(&board);
        one.ask(&board);
        assert!(one.rows == two.rows && one.rows.len() == 1 && one.rows["id-1"].done == 50);
        assert_eq!((one.fulls, two.fulls), (1, 1));
        // The same again is no news, and a number from nowhere gets everything.
        assert!(!board.change(false, vec![running(1, 50)], &[], 0));
        assert_eq!(board.now(one.seen), None);
        assert!(board.now(u64::MAX).unwrap().full && board.now(7).unwrap().full);
    }

    #[test]
    fn five_hundred_with_long_names_come_in_parts() {
        let mut board = Board::default();
        let long = |n| Download { name: "ع".repeat(300), ..running(n, 1) };
        board.change(true, (0..500).map(long).collect(), &[], 0);
        let mut phone = Phone::default();
        phone.ask(&board);
        assert_eq!((phone.rows.len(), phone.fulls), (500, 1));
        assert!(phone.asked > 3);
        // One that changes while the parts are on the way is not lost.
        let mut other = Phone::default();
        let first = board.now(0).unwrap();
        assert!(first.more);
        other.seen = first.rev;
        first.rows.iter().for_each(|r| _ = other.rows.insert(r.id.clone(), r.clone()));
        let early = first.rows[0].id.trim_start_matches("id-").parse().unwrap();
        board.change(false, vec![running(early, 77)], &[], 0);
        other.ask(&board);
        assert_eq!((other.rows.len(), other.rows[&format!("id-{early}")].done), (500, 77));
    }

    #[test]
    fn a_restart_of_the_download_manager_tells_only_what_is_other() {
        let mut board = Board::default();
        board.change(true, vec![running(1, 1), running(2, 1)], &[], 0);
        let mut phone = Phone::default();
        phone.ask(&board);
        let paused = Download { state: DownloadState::Paused, speed: None, ..running(1, 1) };
        board.change(true, vec![paused], &[], 0);
        phone.ask(&board);
        assert_eq!((phone.rows.len(), phone.rows["id-1"].state), (1, DownloadState::Paused));
        // Nothing of the list is left when it is not there.
        assert!(board.set(DownloadsAre::NotRunning, false) && !board.set(DownloadsAre::NotRunning, false));
        let now = board.now(phone.seen).unwrap();
        assert_eq!((now.is, now.rows.len(), now.after), (DownloadsAre::NotRunning, 0, None));
        assert_eq!(board.now(now.rev), None);
        assert!(board.set(DownloadsAre::NotRunning, true));
        assert!(board.now(now.rev).unwrap().starting);
        board.change(true, Vec::new(), &[], 0);
        let now = board.now(now.rev).unwrap();
        assert!(now.full && now.is == DownloadsAre::List && !now.starting);
    }

    #[test]
    fn whether_something_can_be_kept_follows_the_download_manager() {
        let mut board = Board::default();
        board.change(true, vec![running(1, 1)], &[], 0);
        let now = board.now(0).unwrap();
        assert!(!now.can_keep && !board.keeps(false), "not until it says so");
        assert!(board.keeps(true) && !board.keeps(true));
        let now = board.now(now.rev).unwrap();
        assert!(now.can_keep && !now.full && now.rows.is_empty());
        // An older one took its place.
        assert!(board.keeps(false));
        let now = board.now(now.rev).unwrap();
        assert!(!now.can_keep);
        // Nobody knows while there is no list.
        board.keeps(true);
        board.set(DownloadsAre::NotRunning, false);
        assert!(!board.can_keep() && !board.now(now.rev).unwrap().can_keep);
        board.change(true, Vec::new(), &[], 0);
        assert!(!board.now(0).unwrap().can_keep);
    }

    #[test]
    fn finished_ones_are_counted_once_and_told_once() {
        let mut board = Board::default();
        board.change(true, vec![running(1, 1), running(2, 1)], &[], 0);
        let first = board.done(0);
        assert_eq!(first.count, 0);
        let mut phone = Phone::default();
        phone.ask(&board);
        // One of them, one that began and ended in between, and an old one that is unpacked.
        let unpack = Some(Unpacking { state: UnpackState::Running, ..Unpacking::default() });
        let old = Download { unpack, ..finished(4, 400) };
        board.change(false, vec![finished(1, 900), finished(3, 901), old.clone()], &[], 500);
        assert_eq!(board.done(first.mark).count, 2);
        phone.ask(&board);
        assert_eq!(phone.rows["id-1"].state, DownloadState::Finished);
        let later = board.done(first.mark);
        board.change(false, vec![Download { can_unpack: true, ..finished(1, 900) }], &[], 500);
        assert_eq!((board.done(later.mark).count, board.done(first.mark).count), (0, 2));
        // A mark of before a restart of the PC.
        assert_eq!(board.done(later.mark + 5).count, 0);
        // Whoever comes now finds the quiet ones on their pages only.
        let now = board.now(0).unwrap();
        let mut ids: Vec<_> = now.rows.iter().map(|r| r.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["id-2", "id-4"]);
    }

    #[test]
    fn the_card_counts_only_known_sizes() {
        let mut board = Board::default();
        let unknown = Download { size: None, done: 1 << 40, speed: Some(10), ..running(3, 0) };
        let paused = row(4, DownloadState::Paused);
        board.change(true, vec![running(1, 50), running(2, 0), unknown, paused], &[], 0);
        board.head(7, After::default());
        let card = board.card(0).unwrap();
        assert_eq!((card.downloading, card.paused, card.percent, card.speed), (3, 1, Some(25), 20));
        assert_eq!(board.card(card.rev), None);
        // The countdown is not on the card: no news for Home.
        assert!(board.head(7, After { seconds: 9, ..After::default() }));
        assert_eq!(board.card(card.rev), None);
        board.set(DownloadsAre::Off, false);
        let off = board.card(card.rev).unwrap();
        assert_eq!((off.is, off.downloading, off.percent), (DownloadsAre::Off, 0, None));
    }

    #[test]
    fn the_card_knows_how_many_have_finished_and_when_that_is_all_that_is_new() {
        let mut board = Board::default();
        assert_eq!(board.card(0).unwrap().finished, None, "nobody has looked yet");
        board.change(true, vec![running(1, 50)], &[], 0);
        board.head(3, After::default());
        let card = board.card(0).unwrap();
        assert_eq!((card.downloading, card.finished), (1, Some(3)));
        assert!(!board.card_can_wait(0) && !board.card_can_wait(card.rev));
        // One is removed from the finished ones.
        board.head(2, After::default());
        let later = board.card(card.rev).unwrap();
        assert_eq!((later.downloading, later.finished), (1, Some(2)));
        assert!(board.card_can_wait(card.rev) && !board.card_can_wait(0));
        // And one ends: that is more than the number.
        board.change(false, vec![finished(1, 9)], &[], 0);
        board.head(3, After::default());
        assert_eq!(board.card(later.rev).unwrap().finished, Some(3));
        assert!(!board.card_can_wait(later.rev) && !board.card_can_wait(card.rev));
        board.set(DownloadsAre::NotRunning, false);
        assert_eq!(board.card(0).unwrap().finished, None);
    }

    #[test]
    fn it_does_not_grow_without_end() {
        let mut board = Board::default();
        board.change(true, vec![running(0, 1)], &[], 0);
        let mut phone = Phone::default();
        phone.ask(&board);
        for n in 1..5_000 {
            board.change(false, vec![finished(n, 1)], &[format!("id-{}", n / 2)], 0);
        }
        board.change(false, vec![running(9_000, 1)], &[], 0);
        assert!(board.rows.len() <= REMEMBERED + 1 && board.gone.len() <= REMEMBERED);
        // A phone from long ago begins anew, and that comes to an end.
        phone.ask(&board);
        assert_eq!(phone.fulls, 2);
        assert_eq!(phone.rows.keys().collect::<Vec<_>>(), ["id-9000"]);
        assert_eq!(board.now(phone.seen), None);
    }
}
