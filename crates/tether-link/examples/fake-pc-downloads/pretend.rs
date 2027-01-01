//! Made-up downloads that move by the clock, for the pretend PC. No file is ever made.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use tether_link::downloads::board::Board;
use tether_link::downloads::*;
use tether_link::Fingerprint;

const MB: u64 = 1_000_000;
const PASSWORD: &str = "tulip";

struct Look {
    id: String,
    connection: u64,
    /// When it is ready; `None`: never.
    ready: Option<Instant>,
    found: Result<Found, Why>,
    archive: bool,
}

struct Now {
    board: Board,
    rows: Vec<Download>,
    after: After,
    looks: Vec<Look>,
    /// For the ids.
    count: u32,
    torrent: TorrentParts,
    then: Instant,
    /// The countdown, or the start of the download manager, ends then.
    until: Option<Instant>,
}

pub struct Downloads {
    folder: PathBuf,
    now: Mutex<Now>,
}

fn millis() -> u64 {
    SystemTime::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis() as u64)
}

fn rows() -> Vec<Download> {
    use DownloadState::*;
    let at = millis();
    let mut count = 0;
    let mut row = |name: &str, state, mb: u64, done: u64, speed: u64| {
        count += 1;
        let finished = (state == Finished).then_some(at - 60_000 * count);
        let speed = (speed > 0).then_some(speed * MB / 10);
        let base = Download { id: format!("pretend-{count}"), name: name.into(), state, speed, ..Download::default() };
        Download {
            size: Some(mb * MB),
            done: done * MB,
            files: Some(1),
            added: at - 3_600_000 - count,
            finished,
            ..base
        }
    };
    let mut all = vec![
        row("ubuntu-26.04-desktop-amd64.iso", Downloading, 6_000, 3_300, 184),
        Download { torrent: true, files: Some(5), ..row("Hiking maps of Europe", Downloading, 4_400, 1_200, 31) },
        Download {
            can_unpack: true,
            unpack: Some(Unpacking { state: UnpackState::Running, percent: 62, why: None }),
            ..row("holiday-video.zip", Finished, 2_300, 2_300, 0)
        },
        row("nature-walks-in-spring-complete-collection-version-2.zip", Waiting, 3_600, 0, 0),
        row("رحلة العائلة إلى الجبل.mp4", Paused, 2_400, 900, 0),
        Download { why: Some(Why::NoConnection), ..row("city-sounds-recording.flac", Failed, 1_800, 610, 0) },
        // Nobody knows how large it is.
        Download { size: None, files: None, ..row("radio-programme.mp3", Downloading, 0, 12, 4) },
        Download { can_unpack: true, ..row("holiday-photos.zip", Finished, 1_400, 1_400, 0) },
        row("walking-guide.pdf", Finished, 48, 48, 0),
        // Needs a password.
        Download { can_unpack: true, ..row("garden-plans.zip", Finished, 220, 220, 0) },
        Download {
            torrent: true,
            uploading: true,
            up_speed: Some(MB / 5),
            files: Some(12),
            ..row("Bird songs", Finished, 900, 900, 0)
        },
    ];
    all.extend((1..=110).map(|n| row(&format!("lecture-{n:03}.pdf"), Finished, 3 + n, 3 + n, 0)));
    all
}

fn found(link: &str) -> (Option<u64>, Result<Found, Why>) {
    let folders = ["Downloads", "Videos", "Backup (D:)"];
    let folders = folders.iter().zip(0..).map(|(name, n)| Folder { n, name: (*name).into() }).collect();
    let file = |(n, (name, mb)): (usize, &(&str, u64))| FoundFile {
        n: n as u32,
        name: (*name).into(),
        size: Some(mb * MB),
        ..FoundFile::default()
    };
    let maps = [
        ("maps-north.zip", 1_300),
        ("maps-south.zip", 1_600),
        ("maps-mountains.zip", 1_500),
        ("photos-along-the-way.zip", 2_200),
        ("read-me.txt", 1),
    ];
    let has = |word: &str| link.contains(word);
    if has("missing") {
        return (Some(2), Err(Why::NotFound));
    }
    if has("many") {
        let file =
            |n| FoundFile { n, name: format!("الحلقة {}.mkv", n + 1), folder: "Season 1".into(), size: Some(MB) };
        let files = (0..250).map(file).collect();
        let name = "A very long series".into();
        return (
            Some(3),
            Ok(Found { name, size: Some(250 * MB), torrent: true, count: 250, files, folders, ..Found::default() }),
        );
    }
    if link.starts_with("magnet:") || link.is_empty() {
        let files = maps.iter().enumerate().map(file).collect();
        let name = "Hiking maps of Europe".into();
        let found = Found { name, size: Some(6_601 * MB), torrent: true, count: 5, files, folders, ..Found::default() };
        return (if has("nobody") { None } else { Some(4) }, Ok(found));
    }
    let name = link.split(['?', '#']).next().unwrap_or(link).trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let web_page = !name.contains('.') || has("web");
    let one = [(if web_page { "index.html" } else { name }, if web_page { 1 } else { 2_300 })];
    let files = one.iter().enumerate().map(file).collect();
    let size = Some(one[0].1 * MB);
    (Some(2), Ok(Found { name: one[0].0.into(), size, web_page, count: 1, files, folders, ..Found::default() }))
}

impl Now {
    /// Let as much time pass as has passed.
    fn go_on(&mut self, folder: &Path) {
        let passed = self.then.elapsed();
        if passed < Duration::from_millis(900) {
            return;
        }
        self.then = Instant::now();
        let there = |name: &str| folder.join(name).exists();
        if there("downloads-off") {
            self.looks.clear();
            self.board.set(DownloadsAre::Off, false);
            return;
        }
        if there("downloads-no") {
            self.board.set(DownloadsAre::NoGopeed, false);
            return;
        }
        if there("downloads-closed") {
            self.board.set(DownloadsAre::DoorClosed, false);
            return;
        }
        if there("downloads-stopped") {
            if self.board.is() != DownloadsAre::NotRunning {
                self.until = None;
            }
            if self.until.is_none_or(|u| u > Instant::now()) {
                self.board.set(DownloadsAre::NotRunning, self.until.is_some());
                return;
            }
            let _ = std::fs::remove_file(folder.join("downloads-stopped"));
            self.until = None;
        }
        let ms = passed.as_millis() as u64;
        let mut room = 3 - self.rows.iter().filter(|r| r.state == DownloadState::Downloading).count().min(3);
        for row in &mut self.rows {
            if row.state == DownloadState::Waiting && room > 0 {
                (row.state, row.speed, room) = (DownloadState::Downloading, Some(9 * MB), room - 1);
            } else if row.state == DownloadState::Downloading {
                let speed = row.speed.unwrap_or(5 * MB);
                row.done += speed * ms / 1000;
                // Up and down a little.
                row.speed = Some((speed * (95 + row.done / 7 % 11) / 100).max(MB / 4));
                if row.size.is_some_and(|s| row.done >= s) {
                    (row.done, row.state, row.speed) = (row.size.unwrap_or(0), DownloadState::Finished, None);
                    row.finished = Some(millis());
                }
            }
            if let Some(u) =
                row.unpack.as_mut().filter(|u| matches!(u.state, UnpackState::Waiting | UnpackState::Running))
            {
                u.percent = (u.percent + 3).min(100);
                u.state = if u.percent == 100 { UnpackState::Done } else { UnpackState::Running };
            }
        }
        self.count_down();
        self.tell();
        self.board.keeps(!there("downloads-no-keep"));
    }

    /// The PC would sleep now; this one only begins anew.
    fn count_down(&mut self) {
        let is = |s| self.rows.iter().filter(|r| r.state == s).count() as u32;
        self.after.paused = is(DownloadState::Paused);
        if self.after.action == AfterAction::Nothing {
            self.after = After { can: true, paused: self.after.paused, ..After::default() };
            return;
        }
        let waits = is(DownloadState::Downloading) + is(DownloadState::Waiting) + self.after.paused > 0;
        if waits {
            (self.after.phase, self.after.seconds, self.until) = (AfterPhase::Waiting, 0, None);
            return;
        }
        let until = *self.until.get_or_insert(Instant::now() + Duration::from_secs(60));
        (self.after.phase, self.after.seconds) =
            (AfterPhase::Counting, until.saturating_duration_since(Instant::now()).as_secs() as u32);
        if self.after.seconds == 0 {
            (self.after.action, self.until) = (AfterAction::Nothing, None);
        }
    }

    fn tell(&mut self) {
        let of = |r: &&Download| {
            r.state != DownloadState::Finished
                || r.uploading
                || r.unpack.is_some_and(|u| matches!(u.state, UnpackState::Waiting | UnpackState::Running))
                || self.board.row(&r.id).is_some()
        };
        let rows: Vec<Download> = self.rows.iter().filter(of).cloned().collect();
        self.board.change(self.board.is() != DownloadsAre::List, rows, &[], 0);
        let finished = self.rows.iter().filter(|r| r.state == DownloadState::Finished).count();
        self.board.head(finished as u32, self.after);
    }

    fn row(&mut self, id: &str, fine: impl Fn(&Download) -> bool) -> Result<&mut Download, Why> {
        let row = self.rows.iter_mut().find(|r| r.id == id).ok_or(Why::NoSuch)?;
        if fine(row) {
            Ok(row)
        } else {
            Err(Why::WrongState)
        }
    }

    fn off_the_list(&mut self, id: &str) {
        self.rows.retain(|r| r.id != id);
        self.board.change(false, Vec::new(), &[id.into()], 0);
    }

    fn look(&mut self, connection: u64, link: &str) -> Result<DownloadsAnswer, Why> {
        if self.looks.len() >= 8 {
            return Err(Why::TooManyLooks);
        }
        self.count += 1;
        let (secs, found) = found(link);
        let ready = secs.map(|s| Instant::now() + Duration::from_secs(s));
        let id = format!("{:016x}", 0xa3f5_c0d1_e2b4_0000_u64 + u64::from(self.count));
        self.looks.push(Look { id: id.clone(), connection, ready, found, archive: link.contains(".zip") });
        Ok(DownloadsAnswer::Look { look: id })
    }

    fn result(&mut self, look: &str, page: u32) -> Result<DownloadsAnswer, Why> {
        let look = self.looks.iter().find(|l| l.id == look).ok_or(Why::NoSuchLook)?;
        if look.ready.is_none_or(|r| r > Instant::now()) {
            return Ok(DownloadsAnswer::Looking);
        }
        Ok(match &look.found {
            Err(why) => DownloadsAnswer::LookFailed { why: *why },
            Ok(found) => {
                let page = page.max(1);
                let from = (page as usize - 1) * FILES_PAGE;
                let files = found.files.iter().skip(from).take(FILES_PAGE).cloned().collect();
                DownloadsAnswer::Ready(Found {
                    page,
                    pages: found.count.div_ceil(FILES_PAGE as u32),
                    files,
                    ..found.clone()
                })
            }
        })
    }

    fn ask(&mut self, connection: u64, ask: DownloadsAsk) -> Result<DownloadsAnswer, Why> {
        use DownloadState::*;
        let row = |row: &Download| Ok(DownloadsAnswer::Row { row: row.clone() });
        let removed = |moved| Ok(DownloadsAnswer::Removed { moved, stayed: 0, why: None, folder_stays: false });
        match self.board.is() {
            DownloadsAre::NotRunning if ask == DownloadsAsk::Start => {
                self.until.get_or_insert(Instant::now() + Duration::from_secs(3));
                self.board.set(DownloadsAre::NotRunning, true);
                return Ok(DownloadsAnswer::Ok);
            }
            DownloadsAre::NotRunning => return Err(Why::NotRunning),
            DownloadsAre::Off => return Err(Why::Off),
            DownloadsAre::NoGopeed => return Err(Why::NoGopeed),
            DownloadsAre::DoorClosed => return Err(Why::DoorClosed),
            _ => {}
        }
        match ask {
            DownloadsAsk::Start => Ok(DownloadsAnswer::Ok),
            DownloadsAsk::Pause { id } => {
                let r = self.row(&id, |r| matches!(r.state, Downloading | Waiting | Paused) || r.uploading)?;
                (r.uploading, r.up_speed, r.speed) = (false, None, None);
                r.state = if r.state == Finished { Finished } else { Paused };
                row(r)
            }
            DownloadsAsk::GoOn { id } => {
                let r = self.row(&id, |r| matches!(r.state, Downloading | Waiting | Paused))?;
                (r.state, r.speed) = (Downloading, Some(6 * MB));
                row(r)
            }
            DownloadsAsk::TryAgain { id } => {
                let r = self.row(&id, |r| matches!(r.state, Downloading | Failed))?;
                (r.state, r.speed, r.why) = (Downloading, Some(6 * MB), None);
                row(r)
            }
            DownloadsAsk::Remove { id } => {
                let r = self.row(&id, |r| r.state == Finished)?;
                if r.unpack.is_some_and(|u| u.state == UnpackState::Running) {
                    return Err(Why::Busy);
                }
                self.off_the_list(&id);
                removed(0)
            }
            DownloadsAsk::RemoveFile { id } => {
                let r = self.row(&id, |r| r.state == Finished)?;
                if r.unpack.is_some_and(|u| u.state == UnpackState::Running) {
                    return Err(Why::Busy);
                }
                self.off_the_list(&id);
                // One of them is in use, so that this can be seen too.
                if id == "pretend-9" {
                    let why = Some(Why::InUse);
                    return Ok(DownloadsAnswer::Removed { moved: 0, stayed: 1, why, folder_stays: false });
                }
                removed(1)
            }
            DownloadsAsk::Cancel { keep: true, .. } if !self.board.can_keep() => Err(Why::Unsupported),
            DownloadsAsk::Cancel { id, keep } => {
                self.row(&id, |r| r.state != Finished)?;
                self.off_the_list(&id);
                removed(u32::from(!keep))
            }
            DownloadsAsk::Finished { page } => {
                let mut all: Vec<Download> = self.rows.iter().filter(|r| r.state == Finished).cloned().collect();
                all.sort_by_key(|r| std::cmp::Reverse(r.finished));
                let count = all.len() as u32;
                let rows = all.into_iter().skip((page as usize - 1) * FINISHED_PAGE).take(FINISHED_PAGE).collect();
                let pages = count.div_ceil(FINISHED_PAGE as u32).max(1);
                Ok(DownloadsAnswer::Finished(FinishedPage { page, pages, count, rows }))
            }
            DownloadsAsk::Look { link } => self.look(connection, &link),
            DownloadsAsk::LookTorrent { size, from, data } => match self.torrent.add(size, from, &data) {
                TorrentPieces::More(from) => Ok(DownloadsAnswer::More { from }),
                TorrentPieces::Whole(_) => self.look(connection, ""),
                TorrentPieces::Bad(why) => Err(why),
            },
            DownloadsAsk::LookResult { look, page, .. } => self.result(&look, page),
            DownloadsAsk::LookStop { look } => {
                self.looks.retain(|l| l.id != look);
                Ok(DownloadsAnswer::Ok)
            }
            DownloadsAsk::Download { look, folder: to, files } => {
                let ready = self.result(&look, 1)?;
                let DownloadsAnswer::Ready(found) = ready else { return Err(Why::NotReady) };
                if found.folders.iter().all(|f| f.n != to) {
                    return Err(Why::BadFolder);
                }
                let numbers = files.map_or((0..found.count).collect(), |f| f.numbers());
                if numbers.iter().any(|n| *n >= found.count) {
                    return Err(Why::BadFiles);
                }
                let at = self.looks.iter().position(|l| l.id == look).ok_or(Why::NoSuchLook)?;
                let gone = self.looks.remove(at);
                let all = gone.found?.files;
                self.count += 1;
                let id = format!("pretend-new-{}", self.count);
                self.rows.push(Download {
                    id: id.clone(),
                    name: found.name,
                    state: Downloading,
                    size: Some(numbers.iter().filter_map(|n| all[*n as usize].size).sum()),
                    speed: Some(40 * MB),
                    files: Some(numbers.len() as u32),
                    torrent: found.torrent,
                    can_unpack: gone.archive && !found.torrent,
                    added: millis(),
                    ..Download::default()
                });
                Ok(DownloadsAnswer::Added { ids: vec![id], missing: 0 })
            }
            DownloadsAsk::Unpack { id, password, .. } => {
                let r = self.row(&id, |r| r.state == Finished && r.can_unpack)?;
                if r.name == "garden-plans.zip" && password.as_ref().map(Password::text) != Some(PASSWORD) {
                    return Err(if password.is_none() { Why::NeedsPassword } else { Why::WrongPassword });
                }
                r.unpack = Some(Unpacking { state: UnpackState::Waiting, percent: 0, why: None });
                let now = r.clone();
                self.board.change(false, vec![now.clone()], &[], u64::MAX);
                Ok(DownloadsAnswer::Row { row: now })
            }
            DownloadsAsk::After { action } => {
                (self.after.action, self.until) = (action, None);
                self.count_down();
                Ok(DownloadsAnswer::After { after: self.after })
            }
            DownloadsAsk::Unknown => Err(Why::UnknownAction),
        }
    }
}

impl Downloads {
    pub fn new(folder: PathBuf) -> Self {
        let now = Now {
            board: Board::default(),
            rows: rows(),
            after: After { can: true, ..After::default() },
            looks: Vec::new(),
            count: 0,
            torrent: TorrentParts::default(),
            then: Instant::now() - Duration::from_secs(1),
            until: None,
        };
        Self { folder, now: Mutex::new(now) }
    }

    /// The switch on the PC.
    pub fn on(&self) -> Option<bool> {
        Some(!self.folder.join("downloads-off").exists())
    }

    fn wait<T>(&self, timeout: Duration, gone: &dyn Fn() -> bool, look: impl Fn(&mut Now) -> Option<T>) -> Option<T> {
        let end = Instant::now() + timeout;
        loop {
            let mut now = self.now.lock().unwrap();
            now.go_on(&self.folder);
            if let Some(news) = look(&mut now) {
                return Some(news);
            }
            drop(now);
            if gone() || Instant::now() >= end {
                return None;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn list(&self, seen: u64, timeout: Duration, gone: &dyn Fn() -> bool) -> Option<DownloadsNow> {
        self.wait(timeout, gone, |now| now.board.now(seen))
    }

    pub fn card(&self, seen: u64, timeout: Duration, gone: &dyn Fn() -> bool) -> Option<DownloadsCard> {
        self.wait(timeout, gone, |now| now.board.card(seen))
    }

    /// As long as nobody calls the phone, which this PC never does.
    pub fn done(&self, mark: u64, timeout: Duration) -> Option<DownloadsDone> {
        // Held also while it is switched off, or the phone would ask again without end.
        let on = || self.on() == Some(true);
        self.wait(timeout, &|| false, |now| Some(now.board.done(mark)).filter(|d| on() && d.mark != mark));
        on().then(|| self.now.lock().unwrap().board.done(mark))
    }

    pub fn ask(
        &self,
        _phone: Fingerprint,
        connection: u64,
        ask: DownloadsAsk,
        gone: &dyn Fn() -> bool,
    ) -> DownloadsAnswer {
        let secs = if let DownloadsAsk::LookResult { secs, .. } = &ask { (*secs).min(30) } else { 0 };
        let end = Instant::now() + Duration::from_secs(u64::from(secs));
        loop {
            let mut now = self.now.lock().unwrap();
            now.go_on(&self.folder);
            let answer = now.ask(connection, ask.clone());
            if answer != Ok(DownloadsAnswer::Looking) || Instant::now() >= end || gone() {
                if now.board.is() == DownloadsAre::List {
                    now.tell();
                }
                return answer.unwrap_or_else(|why| DownloadsAnswer::No { why });
            }
            drop(now);
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn ended(&self, connection: u64) {
        self.now.lock().unwrap().looks.retain(|l| l.connection != connection);
    }
}
