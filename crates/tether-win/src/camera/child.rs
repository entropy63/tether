//! The second process: it has the phone's video decoded, turned and put in the app's size, and
//! writes it into the app's pipe. It holds no keys, opens no connection, and ends with its use,
//! so that nothing of it stays loaded while no app uses the camera. With the camera turned on by hand it
//! has no pipe, makes the preview for the pages and nothing else, and ends when nobody looks.

use std::io::{self, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tether_frames::{Ask, Head, Say, Size, Thin, HEAD};
use tether_link::camera::Packet;
use windows::core::Result;
use windows::Win32::Foundation::{ERROR_IO_PENDING, E_ABORT, HANDLE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Media::MediaFoundation::{MFStartup, MFSTARTUP_LITE, MF_VERSION};
use windows::Win32::Storage::FileSystem::{GetFileType, ReadFile, WriteFile, FILE_TYPE_PIPE};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{WaitForMultipleObjects, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

use super::care::{Care, Do};
use super::decode::{Card, Decoder, Frame};
use super::fit::{is_black, place, Plain};
use super::pipe::Event;
use super::turn::Turn;
use super::wire::{Order, KEY_PLEASE, LINES, PREVIEW};
use super::{preview, words};

/// Pictures that wait to be decoded. More of them wait in Tether, and then on the phone.
const WAITING: usize = 4;
/// The camera part hears something at least this often.
const BEAT: Duration = Duration::from_secs(1);
/// An app that takes no picture for so long has gone.
const STUCK: Duration = Duration::from_secs(2);
/// For the pages alone: so long after the last preview that was wanted it ends. With the second for which
/// each question counts ([`preview::LOOKS`]) that is two after the last one.
const ALONE: Duration = Duration::from_secs(1);

/// The whole life of the second process; what it gives is its exit code. 2: it was started by
/// something else than Tether.
pub fn serve_camera() -> i32 {
    let mut input = io::stdin().lock();
    let (pipe, ask) = match Order::read(&mut input) {
        Ok(Some(Order::Start { pipe, ask })) => {
            let pipe = pipe as usize as *mut std::ffi::c_void;
            // SAFETY: only a question; a number that is no handle of ours gives another answer.
            if unsafe { GetFileType(HANDLE(pipe)) } != FILE_TYPE_PIPE {
                return 2;
            }
            // SAFETY: Tether has made this handle for this process, and nobody else here knows it.
            (Some(unsafe { OwnedHandle::from_raw_handle(pipe) }), ask)
        }
        Ok(Some(Order::Watch(ask))) => (None, ask),
        _ => return 2,
    };
    let Ok(slot) = Slot::new() else { return 3 };
    let slot = Arc::new(slot);
    let (orders, work) = sync_channel(WAITING);
    let (out, size) = (slot.clone(), ask.size);
    let writing = std::thread::Builder::new().name("camera-app".into()).spawn(move || {
        // Whatever ended it: the app has let go, or nobody looks any more.
        match pipe {
            Some(pipe) => drop(feed(&pipe, size, &out)),
            None => watch(size, &out),
        }
        std::process::exit(0);
    });
    let working = std::thread::Builder::new().name("camera-video".into()).spawn(move || {
        let end = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Work::new(slot, ask).run(&work)));
        std::process::exit(if end.is_ok() { 0 } else { 3 });
    });
    if writing.is_err() || working.is_err() {
        return 3;
    }
    {
        let mut out = io::stdout().lock();
        let _ = out.write_all(MARK).and_then(|()| out.flush());
    }
    loop {
        match Order::read(&mut input) {
            Ok(Some(order @ (Order::Say(_) | Order::Peek { .. } | Order::Packet(_)))) => {
                // It waits here while the decoder is behind.
                if orders.send(order).is_err() {
                    return 3;
                }
            }
            // Tether has ended, or does not want it any more.
            Ok(None) => return 0,
            Err(e) if e.kind() != io::ErrorKind::InvalidData => return 0,
            _ => return 2,
        }
    }
}

/// Whether this PC's graphics card decodes the largest video: 1 yes, 0 no. In a process of its
/// own, because drivers stay loaded.
pub fn probe_card() -> i32 {
    begin();
    i32::from(Card::new().and_then(|card| card.decodes_all()).unwrap_or(false))
}

fn begin() {
    com();
    // SAFETY: it may be called at any time.
    let _ = unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) };
}

fn com() {
    // SAFETY: once on this thread, before everything that needs it.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

/// Finished pictures on their way to the app.
struct Slot {
    pictures: Mutex<Pictures>,
    fresh: Event,
}

#[derive(Default)]
struct Pictures {
    newest: Option<Vec<u8>>,
    /// Memory to use again.
    spare: Vec<Vec<u8>>,
    /// Somebody looks at the previews until then.
    looks: Option<Instant>,
    /// The last one put here went to the app, and nobody looked at the previews then.
    passed: bool,
}

impl Slot {
    fn new() -> Result<Self> {
        Ok(Self { pictures: Mutex::default(), fresh: Event::once()? })
    }

    fn pictures(&self) -> MutexGuard<'_, Pictures> {
        self.pictures.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn put(&self, picture: Vec<u8>) {
        let mut pictures = self.pictures();
        let late = pictures.newest.replace(picture);
        pictures.spare.extend(late);
        pictures.passed = false;
        self.fresh.set();
    }

    fn take(&self) -> Option<Vec<u8>> {
        self.pictures().newest.take()
    }

    /// Nobody has looked for a moment.
    fn alone(&self, now: Instant) -> bool {
        self.pictures().looks.is_none_or(|until| now >= until + ALONE)
    }

    /// Previews are wanted for a while. `true`: the one that stands there has gone without.
    fn peek(&self, now: Instant) -> bool {
        let mut pictures = self.pictures();
        pictures.looks = Some(now + preview::LOOKS);
        std::mem::take(&mut pictures.passed)
    }

    /// Whether the last one taken is to be a preview.
    fn looked_at(&self, now: Instant) -> bool {
        let mut pictures = self.pictures();
        let looked_at = pictures.looks.is_some_and(|until| now < until);
        // A newer one may be here already, and its turn comes.
        pictures.passed = !looked_at && pictures.newest.is_none();
        looked_at
    }

    fn spare(&self) -> Option<Vec<u8>> {
        self.pictures().spare.pop()
    }

    fn give_back(&self, picture: Vec<u8>) {
        self.pictures().spare.push(picture);
    }
}

/// Write what is newest until the other end closes.
fn feed(pipe: &OwnedHandle, size: Size, slot: &Slot) -> Result<()> {
    com();
    let pipe = HANDLE(pipe.as_raw_handle());
    // The camera part never writes after its hello, so this ends only with the pipe.
    let (gone, mut nothing) = (Event::new()?, [0u8; 16]);
    let mut reading = OVERLAPPED { hEvent: gone.handle(), ..Default::default() };
    let reading = &raw mut reading;
    // SAFETY: the process ends when this function does, so the memory outlives the read.
    match unsafe { ReadFile(pipe, Some(&mut nothing), None, Some(reading)) } {
        Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {}
        other => return other,
    }
    let (wrote, mut number) = (Event::new()?, 0u32);
    let write = |mut from: &[u8]| -> Result<()> {
        while !from.is_empty() {
            let mut writing = OVERLAPPED { hEvent: wrote.handle(), ..Default::default() };
            let writing = &raw mut writing;
            // SAFETY: `from` and `writing` live until Windows is done with them, which
            // `GetOverlappedResult` waits for.
            unsafe {
                match WriteFile(pipe, Some(from), None, Some(writing)) {
                    Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => return Err(e),
                    _ => {}
                }
                let first = WaitForMultipleObjects(&[wrote.handle(), gone.handle()], false, STUCK.as_millis() as u32);
                if first != WAIT_OBJECT_0 {
                    let _ = CancelIoEx(pipe, Some(writing));
                }
                let mut length = 0;
                let done = GetOverlappedResult(pipe, writing, &mut length, true);
                if first != WAIT_OBJECT_0 {
                    return Err(E_ABORT.into());
                }
                done?;
                from = &from[length as usize..];
            }
        }
        Ok(())
    };
    let (mut last, mut wait) = (Last::default(), BEAT);
    loop {
        // SAFETY: two events that live as long as this function.
        let first =
            unsafe { WaitForMultipleObjects(&[gone.handle(), slot.fresh.handle()], false, wait.as_millis() as u32) };
        if first == WAIT_OBJECT_0 || first == WAIT_FAILED {
            return Ok(());
        }
        match slot.take() {
            Some(picture) => {
                number = number.wrapping_add(1);
                let head: [u8; HEAD] = Head::picture(size, number).to_bytes();
                write(&head)?;
                write(&picture)?;
                last.is(picture, slot);
            }
            None if first == WAIT_TIMEOUT && last.picture.is_none() => write(&Head::beat(size).to_bytes())?,
            None => {}
        }
        // After the app has it. Here, where the picture is anyway: no copy, no thread.
        wait = last.shows(size, slot);
    }
}

/// The same for nobody but the pages, until they have not looked for a moment.
fn watch(size: Size, slot: &Slot) {
    com();
    slot.peek(Instant::now());
    let (mut last, mut wait) = (Last::default(), ALONE);
    while !slot.alone(Instant::now()) {
        // SAFETY: an event that lives as long as this function.
        unsafe { WaitForSingleObject(slot.fresh.handle(), wait.as_millis() as u32) };
        if let Some(picture) = slot.take() {
            last.is(picture, slot);
        }
        wait = last.shows(size, slot);
    }
}

/// The picture that the pages have not seen yet.
#[derive(Default)]
struct Last {
    picture: Option<Vec<u8>>,
    pace: preview::Pace,
}

impl Last {
    /// Only the newest one is ever of use to them.
    fn is(&mut self, picture: Vec<u8>, slot: &Slot) {
        if let Some(late) = self.picture.replace(picture) {
            slot.give_back(late);
        }
    }

    /// Shows it if somebody looks. The time until it is to be tried again.
    fn shows(&mut self, size: Size, slot: &Slot) -> Duration {
        let Some(picture) = self.picture.take() else { return BEAT };
        let now = Instant::now();
        if slot.looked_at(now) {
            if let Some(later) = self.pace.wait(now) {
                // Should no newer one come, this one is not forgotten.
                self.picture = Some(picture);
                return later + Duration::from_millis(1);
            }
            match preview::jpeg(&picture, (size.width(), size.height())) {
                Ok(jpeg) => tell(PREVIEW, &jpeg),
                Err(e) => log::warn!("camera: no preview: {e}"),
            }
        }
        slot.give_back(picture);
        BEAT
    }
}

/// How the video is decoded now.
struct Video {
    /// `None`: on the processor.
    card: Option<Card>,
    decoder: Decoder,
    turn: Option<Turn>,
}

impl Video {
    fn new(on_card: bool, fps: u16) -> Result<Self> {
        let made = on_card.then(|| {
            let card = Card::new()?;
            Ok::<_, windows::core::Error>((Decoder::new(Some(&card), fps)?, card))
        });
        if let Some(Ok((decoder, card))) = made {
            return Ok(Self { card: Some(card), decoder, turn: None });
        }
        Ok(Self { card: None, decoder: Decoder::new(None, fps)?, turn: None })
    }

    /// `frame` upright and in the app's size.
    fn finish(&mut self, frame: &Frame, turn: u8, size: Size, to: &mut [u8]) -> Result<()> {
        let app = (size.width() as u32, size.height() as u32);
        let Some(card) = &self.card else {
            let (rows, pitch) = (frame.layout.rows as usize, frame.layout.pitch as usize);
            let done = frame.read(|data| {
                // Whole pairs, because two columns and two rows share their colour.
                let (left, top) = (frame.layout.seen.left as usize & !1, frame.layout.seen.top as usize & !1);
                let light = data.get(top * pitch + left..)?;
                // So that the colour is where it is expected: below all rows that are left.
                let colour = rows * pitch + top / 2 * pitch + left;
                let shift = colour.checked_sub(top * pitch + left)?;
                let rows = shift / pitch;
                let size = frame.layout.size();
                place(Plain { data: light, pitch, rows, size }, turn, app, to).then_some(())
            })?;
            return done.ok_or_else(|| E_ABORT.into());
        };
        if !self.turn.as_ref().is_some_and(|t| t.fits(frame.layout, turn)) {
            self.turn = None;
            self.turn = Some(Turn::new(card, frame.layout, turn, app)?);
        }
        self.turn.as_ref().ok_or(E_ABORT)?.run(card, frame, to)
    }
}

struct Work {
    slot: Arc<Slot>,
    size: Size,
    fps: u16,
    thin: Thin,
    video: Option<Video>,
    care: Care,
    turn: u8,
    /// What Tether wants to be said.
    say: Option<Say>,
    tablet: bool,
    /// What stands in the app now in place of the video.
    stands: Option<Say>,
    /// Of the video, as Tether has been told.
    lines: u16,
}

impl Work {
    fn new(slot: Arc<Slot>, Ask { size, fps }: Ask) -> Self {
        begin();
        Self {
            slot,
            size,
            fps,
            thin: Thin::new(fps),
            video: None,
            care: Care::new(Instant::now()),
            turn: 0,
            say: None,
            tablet: false,
            stands: None,
            lines: 0,
        }
    }

    fn run(mut self, orders: &Receiver<Order>) {
        while let Ok(order) = orders.recv() {
            match order {
                Order::Say(say) => {
                    self.say = say;
                    self.tablet = say.map_or(self.tablet, |say| say.tablet);
                }
                Order::Packet(Packet::Look { turn, .. }) => self.turn = turn,
                Order::Packet(Packet::Picture { key, data }) => self.picture(key, &data),
                // Video comes by itself; words stand, so they are put there once more.
                Order::Peek { again } => {
                    if let (true, Some(say)) = (self.slot.peek(Instant::now()) || again, self.stands) {
                        self.slot.put(words::draw(say, self.size));
                    }
                }
                Order::Packet(_) | Order::Start { .. } | Order::Watch(_) => {}
            }
            let say = self.say.or(self.care.own.map(|words| Say { words, tablet: self.tablet }));
            if say != self.stands {
                self.stands = say;
                if let Some(say) = say {
                    self.slot.put(words::draw(say, self.size));
                }
            }
        }
    }

    fn picture(&mut self, key: bool, data: &[u8]) {
        match self.care.comes(key, Instant::now()) {
            Do::Decode => {}
            Do::Skip => return,
            Do::Ask => return tell(KEY_PLEASE, &[]),
        }
        match self.decode(data) {
            Ok(None) if !self.care.nothing() => {}
            Ok(None) => self.failed("it gives no picture"),
            Err(e) => self.failed(&e.to_string()),
            Ok(Some(picture)) => {
                let size = (self.size.width(), self.size.height());
                self.care.shows(Instant::now(), || is_black(&picture, size));
                if self.say.is_none() && self.care.own.is_none() {
                    self.stands = None;
                    self.slot.put(picture);
                } else {
                    self.slot.give_back(picture);
                }
            }
        }
    }

    /// Also while words stand, so that the video is there as soon as they go.
    fn decode(&mut self, data: &[u8]) -> Result<Option<Vec<u8>>> {
        if self.video.is_none() {
            self.video = Some(Video::new(self.care.on_card, self.fps)?);
        }
        let video = self.video.as_mut().ok_or(E_ABORT)?;
        let Some(frame) = video.decoder.feed(data)? else { return Ok(None) };
        let lines = lines(frame.layout.size());
        if lines != self.lines {
            self.lines = lines;
            tell(LINES, &lines.to_le_bytes());
        }
        // Decoded it must be, since the next one leans on it. The dear part comes after that.
        if !self.thin.takes(Instant::now()) {
            return Ok(None);
        }
        let mut picture = self.slot.spare().unwrap_or_else(|| vec![0; self.size.nv12()]);
        video.finish(&frame, self.turn, self.size, &mut picture)?;
        Ok(Some(picture))
    }

    /// The next picture that stands on its own gets a new decoder.
    fn failed(&mut self, why: &str) {
        log::warn!("camera: the video cannot be shown: {why}");
        self.care.fails(Instant::now());
        self.video = None;
        tell(KEY_PLEASE, &[]);
    }
}

/// As a person calls them. Every size that a phone is asked for is a multiple of 18, and of H.264 one
/// of 16: some encoders do not say that the last few lines are none, so 1088 is 1080.
fn lines((width, height): (u32, u32)) -> u16 {
    (width.min(height) / 18 * 18) as u16
}

/// Before the first word to Tether. What a driver or a test may print before it is not for us.
const MARK: &[u8] = b"\0tether camera\0";

/// To Tether. If it is not there any more, the input ends too.
fn tell(kind: u8, body: &[u8]) {
    let mut out = io::stdout().lock();
    let mut bytes = vec![kind];
    bytes.extend((body.len() as u32).to_be_bytes());
    bytes.extend(body);
    let _ = out.write_all(&bytes).and_then(|()| out.flush());
}

/// In Tether: wait for the mark.
pub fn begins(from: &mut impl Read) -> io::Result<()> {
    let mut last = [0; MARK.len()];
    while last != MARK {
        last.rotate_left(1);
        from.read_exact(&mut last[MARK.len() - 1..])?;
    }
    Ok(())
}

/// What [`tell`] has told, read in Tether.
pub fn hear(from: &mut impl Read, most: usize) -> io::Result<(u8, Vec<u8>)> {
    let mut head = [0; 5];
    from.read_exact(&mut head)?;
    let length = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if length > most {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; length];
    from.read_exact(&mut body)?;
    Ok((head[0], body))
}

#[cfg(test)]
mod tests {
    #[test]
    fn lines_are_called_as_a_person_does() {
        for (size, lines) in [((1280, 720), 720), ((1920, 1088), 1080), ((640, 368), 360), ((3840, 2160), 2160)] {
            assert_eq!(super::lines(size), lines);
            assert_eq!(super::lines((size.1, size.0)), lines);
        }
    }
}
