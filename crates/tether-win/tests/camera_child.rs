//! The second process of the camera with a real one, a real pipe, and video from Windows' own
//! encoder. No camera is made, no window opens, and nothing is registered.
#![cfg(windows)]

mod common;

use std::fs::File;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{apart, client, clip, watch, Came};
use tether_frames::{test_picture, Ask, Say, Size, Words, FPS};
use tether_win::camera::{probe_card, serve_camera, Child, Listener, Used, Who};

const ROLE: &str = "TETHER_TEST_CAMERA_CHILD";
/// A file for its processor time in microseconds, ten times a second.
const SPENT: &str = "TETHER_TEST_CAMERA_SPENT";
const LONG: Duration = Duration::from_secs(8);

/// This test program once more, as the second process.
fn child_command() -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", "the_second_process", "--nocapture", "--quiet"]).env(ROLE, "1");
    command
}

/// Not a test of its own: what [`child_command`] starts.
#[test]
fn the_second_process() {
    if std::env::var_os(ROLE).is_some() {
        if let Some(file) = std::env::var_os(SPENT) {
            std::thread::spawn(move || loop {
                let _ = std::fs::write(&file, spent().as_micros().to_string());
                std::thread::sleep(Duration::from_millis(100));
            });
        }
        std::process::exit(serve_camera());
    }
}

struct Rig {
    child: Child,
    pipe: Option<File>,
    came: Receiver<Came>,
    asked: Arc<AtomicU32>,
    /// As it should, or not.
    ended: Receiver<bool>,
    _listener: Listener,
}

fn used(size: Size) -> (Listener, File, Used) {
    let (tell, told) = channel();
    let (listener, address) = Listener::start(Who::Me, Box::new(move |used| drop(tell.send(used)))).unwrap();
    let mut pipe = client(&address);
    pipe.write_all(&Ask { size, fps: FPS }.to_bytes()).unwrap();
    (listener, pipe, told.recv_timeout(LONG).unwrap())
}

fn rig(size: Size) -> Rig {
    rig_of(size, child_command())
}

fn rig_of(size: Size, command: Command) -> Rig {
    let (listener, pipe, used) = used(size);
    let asked = Arc::new(AtomicU32::new(0));
    let (count, (end, ended)) = (asked.clone(), channel());
    let child = Child::start(
        command,
        used,
        Box::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }),
        Box::new(move |well, _| {
            let _ = end.send(well);
        }),
    )
    .unwrap();
    let came = watch(pipe.try_clone().unwrap(), size);
    Rig { child, pipe: Some(pipe), came, asked, ended, _listener: listener }
}

impl Rig {
    fn next(&self) -> Vec<u8> {
        self.within(LONG).expect("no picture")
    }

    fn within(&self, patience: Duration) -> Option<Vec<u8>> {
        let until = Instant::now() + patience;
        loop {
            let came = self.came.recv_timeout(until.saturating_duration_since(Instant::now())).ok()?;
            if came.picture.is_some() {
                return came.picture;
            }
        }
    }

    /// Play it as a phone would, 30 a second.
    fn play(&self, clip: &[Vec<u8>]) {
        let start = Instant::now();
        for (i, data) in clip.iter().enumerate() {
            self.child.picture(i == 0, data);
            std::thread::sleep((Duration::from_secs(1) * (i as u32 + 1) / 30).saturating_sub(start.elapsed()));
        }
    }

    /// Until one is as `wanted` to within `most`.
    fn until(&self, wanted: &[u8], size: Size, most: f64) {
        let until = Instant::now() + LONG;
        let mut best = f64::MAX;
        while Instant::now() < until {
            if let Some(picture) = self.within(LONG) {
                best = best.min(apart(&picture, wanted, size));
                if best < most {
                    return;
                }
            }
        }
        panic!("never as it should be: {best}");
    }
}

fn moving(size: Size, from: u32, many: u32) -> Vec<Vec<u8>> {
    clip(size, 20_000_000, (from..from + many).map(move |n| test_picture(size, n)))
}

#[test]
#[ignore = "decodes video, on the graphics card too: only when the PC is free"]
fn video_comes_out_as_it_went_in() {
    for size in [Size::P360, Size::P1080, Size::P2160] {
        let rig = rig(size);
        let many = 4;
        let video = moving(size, 0, many);
        assert_eq!(video.len(), many as usize);
        rig.play(&video);
        // The last one of them, and then nothing.
        rig.until(&test_picture(size, many - 1), size, 4.0);
        assert_eq!(rig.asked.load(Ordering::SeqCst), 0);
    }
}

#[test]
#[ignore = "decodes video, on the graphics card too: only when the PC is free"]
fn a_quarter_turn_stands_upright() {
    let size = Size::P720;
    let (w, h) = (size.width(), size.height());
    // Bright above left.
    let mut corner = vec![128u8; size.nv12()];
    for (i, y) in corner[..w * h].iter_mut().enumerate() {
        *y = if i % w < w / 2 && i / w < h / 2 { 200 } else { 60 };
    }
    let rig = rig(size);
    let video = clip(size, 8_000_000, (0..3).map(|_| corner.clone()));
    let near = |is: u8, wanted: u8| assert!(is.abs_diff(wanted) < 12, "{is} for {wanted}");
    for (turn, bright) in [(1, (1, 0)), (3, (0, 1)), (2, (1, 1)), (0, (0, 0))] {
        rig.child.look(turn);
        rig.play(&video);
        let mut last = rig.next();
        while let Some(newer) = rig.within(Duration::from_millis(300)) {
            last = newer;
        }
        let side = if turn % 2 == 1 { 438 } else { 0 };
        for x in 0..2 {
            for y in 0..2 {
                let at = (h / 4 + y * h / 2) * w + side + (w - 2 * side) / 4 + x * (w - 2 * side) / 2;
                near(last[at], if (x, y) == bright { 200 } else { 60 });
            }
        }
        if turn % 2 == 1 {
            // Black at the sides, and no colour.
            assert_eq!((last[10], last[w - 10], last[w * h + 10]), (16, 16, 128), "{turn}");
        }
    }
}

/// Another lens or quality while it runs: the video has another size then, the app's stays.
#[test]
#[ignore = "decodes video, on the graphics card too: only when the PC is free"]
fn a_new_size_in_the_video_keeps_the_apps_size() {
    let app = Size::P720;
    let rig = rig(app);
    for (i, size) in [Size::P1080, Size::P360, Size::P1440].into_iter().enumerate() {
        let from = i as u32 * 40;
        let video = moving(size, from, 4);
        while rig.came.try_recv().is_ok() {}
        let start = Instant::now();
        rig.play(&video);
        // Only the square is not in the same place.
        let last = test_picture(app, from + 3);
        let first = rig.next();
        assert!(start.elapsed() < Duration::from_millis(1500), "{size:?} {:?}", start.elapsed());
        if apart(&first, &last, app) >= 6.0 {
            rig.until(&last, app, 6.0);
        }
        assert_eq!(usize::from(rig.child.lines()), size.height());
    }
    assert_eq!(rig.asked.load(Ordering::SeqCst), 0);
}

#[test]
fn words_stand_still_but_the_pipe_does_not() {
    let rig = rig(Size::P720);
    rig.child.show(Some(Say { words: Words::Starting, tablet: false }));
    let words = rig.next();
    let begun = Instant::now();
    let beats: Vec<_> = std::iter::from_fn(|| rig.came.recv_timeout(Duration::from_millis(3300)).ok())
        .take_while(|_| begun.elapsed() < Duration::from_millis(3300))
        .collect();
    assert!((2..=4).contains(&beats.len()) && beats.iter().all(|came| came.picture.is_none()), "{}", beats.len());
    rig.child.show(Some(Say { words: Words::Starting, tablet: true }));
    assert!(apart(&rig.next(), &words, Size::P720) > 0.05);
    // Video that leans on what never came is not shown, and asked for anew after a second.
    rig.child.picture(false, &[0, 0, 1, 1]);
    std::thread::sleep(Duration::from_millis(1100).saturating_sub(begun.elapsed()));
    rig.child.picture(false, &[0, 0, 1, 1]);
    let start = Instant::now();
    while rig.asked.load(Ordering::SeqCst) == 0 {
        assert!(start.elapsed() < LONG);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "decodes video, on the graphics card too: only when the PC is free"]
fn video_behind_words_is_not_seen_and_is_there_as_soon_as_they_go() {
    let size = Size::P360;
    let rig = rig(size);
    rig.child.show(Some(Say { words: Words::Starting, tablet: false }));
    rig.next();
    let video = moving(size, 0, 5);
    rig.play(&video[..4]);
    assert_eq!(rig.within(Duration::from_millis(300)), None);
    rig.child.show(None);
    rig.child.picture(false, &video[4]);
    assert!(apart(&rig.next(), &test_picture(size, 4), size) < 4.0);
}

#[test]
#[ignore = "decodes video, on the graphics card too: only when the PC is free"]
fn rubbish_is_not_the_end() {
    let rig = rig(Size::P360);
    let mut noise = 0x9E37_79B9u32;
    let mut rubbish = || -> Vec<u8> {
        let bytes = (0..4000).map(|_| {
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            noise as u8
        });
        [0, 0, 0, 1].into_iter().chain(bytes).collect()
    };
    for i in 0..20 {
        rig.child.picture(i == 0, &rubbish());
    }
    let start = Instant::now();
    while rig.asked.load(Ordering::SeqCst) == 0 {
        assert!(start.elapsed() < LONG, "it never asked for a picture to begin with");
        std::thread::sleep(Duration::from_millis(10));
    }
    let video = moving(Size::P360, 0, 4);
    // One that leans on others that never came is not shown.
    rig.child.picture(false, &video[2]);
    rig.play(&video);
    rig.until(&test_picture(Size::P360, 3), Size::P360, 4.0);
}

#[test]
#[ignore = "decodes video, on the graphics card too: only when the PC is free"]
fn only_black_is_said() {
    let size = Size::P360;
    let rig = rig(size);
    rig.child.show(Some(Say { words: Words::Black, tablet: false }));
    let words = rig.next();
    rig.child.show(None);
    let black: Vec<u8> = std::iter::repeat_n(16, size.width() * size.height())
        .chain(std::iter::repeat_n(128, size.nv12() / 3))
        .collect();
    // Few pictures, far apart. It is said after two seconds of black, counted from the first one that came out,
    // and a decoder may take half a second to begin.
    for (i, data) in clip(size, 2_000_000, (0..11).map(|_| black.clone())).iter().enumerate() {
        rig.child.picture(i == 0, data);
        std::thread::sleep(Duration::from_millis(300));
    }
    rig.until(&words, size, 0.01);
    rig.play(&moving(size, 0, 4));
    std::thread::sleep(Duration::from_millis(300));
    rig.play(&moving(size, 4, 4));
    rig.until(&test_picture(size, 7), size, 4.0);
}

#[test]
fn it_ends_when_the_app_lets_go() {
    let mut rig = rig(Size::P720);
    rig.child.show(Some(Say { words: Words::Starting, tablet: false }));
    rig.next();
    // The reading thread has a handle of its own, and hangs in it: so the other end is ended.
    let pipe = rig.pipe.take().unwrap();
    let start = Instant::now();
    hang_up(&pipe);
    drop(pipe);
    assert_eq!(rig.ended.recv_timeout(LONG), Ok(true), "it goes on without an app");
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    rig.child.picture(true, &[1; 100]);
}

/// The reading thread ends with its next byte; then nobody has the other end any more.
fn hang_up(pipe: &File) {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::IO::CancelIoEx;
    let _ = unsafe { CancelIoEx(HANDLE(pipe.as_raw_handle()), None) };
}

#[test]
fn it_ends_when_tether_lets_go() {
    let rig = rig(Size::P720);
    rig.child.show(Some(Say { words: Words::Starting, tablet: false }));
    rig.next();
    let Rig { child, ended, .. } = rig;
    drop(child);
    ended.recv_timeout(LONG).expect("it goes on without Tether");
}

/// Started by hand, or by something that is not Tether.
#[test]
fn odd_input_ends_it() {
    let run = |input: &[u8]| {
        let mut child = child_command().stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let _ = child.stdin.take().unwrap().write_all(input);
        let mut said = Vec::new();
        child.stdout.take().unwrap().read_to_end(&mut said).unwrap();
        child.wait().unwrap().code()
    };
    let start = |pipe: u64| {
        let mut bytes = vec![0, 0, 0, 20, 101];
        bytes.extend(pipe.to_le_bytes());
        bytes.extend(Ask { size: Size::P720, fps: FPS }.to_bytes());
        bytes
    };
    for input in [vec![], vec![0, 0, 0, 0, 4], vec![0, 0, 0, 1, 9, 0], start(0xFFF0), start(0)] {
        assert_eq!(run(&input), Some(2), "{input:?}");
    }
}

#[test]
#[ignore = "decodes video, on the graphics card too: only when the PC is free"]
fn the_card_is_asked_in_a_moment() {
    let start = Instant::now();
    println!("decodes 4K on the card: {} after {:?}", probe_card(), start.elapsed());
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn the_popup_sees_what_the_app_gets() {
    let rig = rig(Size::P720);
    rig.child.show(Some(Say { words: Words::Starting, tablet: false }));
    rig.next();
    // The first time what stands there, though nothing changes.
    let (first, jpeg) = rig.child.preview(0).expect("no preview");
    assert!(jpeg.starts_with(&[0xFF, 0xD8]) && jpeg.len() > 1000, "{}", jpeg.len());
    // After that only what is new,
    let begun = Instant::now();
    assert_eq!(rig.child.preview(first), None);
    assert!(begun.elapsed() >= Duration::from_millis(900), "{:?}", begun.elapsed());
    // also if it came between two questions.
    rig.child.show(Some(Say { words: Words::Reconnecting, tablet: false }));
    let (second, other) = rig.child.preview(first).expect("it is not told");
    assert!(second != first && other != jpeg);
    // What comes between two questions is made all the same, and the next one gets the newest of it at once.
    let say = |words| rig.child.show(Some(Say { words, tablet: false }));
    for words in [Words::Starting, Words::Off, Words::Reconnecting] {
        say(words);
        std::thread::sleep(Duration::from_millis(100));
    }
    let begun = Instant::now();
    let (third, newest) = rig.child.preview(second).expect("it waits to be asked");
    assert!(begun.elapsed() < Duration::from_millis(50), "{:?}", begun.elapsed());
    assert_eq!((third, newest == other), (second + 3, true));
    // Nobody asks: a second later nothing is made any more.
    std::thread::sleep(Duration::from_millis(1100));
    for words in [Words::Starting, Words::Off, Words::Starting] {
        say(words);
        std::thread::sleep(Duration::from_millis(50));
    }
    let (last, seen) = rig.child.preview(0).expect("no preview");
    assert_eq!((last, seen == jpeg), (third + 1, true));
}

/// Turned on by hand: no app, no pipe.
fn pages() -> (Child, Arc<AtomicU32>, Receiver<bool>) {
    let asked = Arc::new(AtomicU32::new(0));
    let (count, (end, ended)) = (asked.clone(), channel());
    let asks = Box::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
    });
    let ends = Box::new(move |well, _| {
        let _ = end.send(well);
    });
    let child = Child::watch(child_command(), asks, ends).unwrap();
    (child, asked, ended)
}

#[test]
fn for_the_pages_alone_it_ends_when_nobody_looks() {
    let (child, _, ended) = pages();
    child.show(Some(Say { words: Words::Starting, tablet: false }));
    let (mut first, jpeg) = child.preview(0).expect("no preview");
    assert!(jpeg.starts_with(&[0xFF, 0xD8]));
    // The words may have been there before the question came, which has them shown once more.
    if let Some((again, same)) = child.preview(first) {
        assert!(same == jpeg);
        first = again;
    }
    let begun = Instant::now();
    let mut last = Instant::now();
    while begun.elapsed() < Duration::from_secs(3) {
        assert_eq!(child.preview(first), None, "nothing new");
        last = Instant::now();
    }
    assert!(ended.try_recv().is_err(), "somebody looks");
    assert_eq!(ended.recv_timeout(LONG), Ok(true), "it goes on for nobody");
    assert!((800..3000).contains(&last.elapsed().as_millis()), "{:?}", last.elapsed());
    // At once, and no harm.
    child.picture(true, &[1; 100]);
    let begun = Instant::now();
    assert_eq!(child.preview(first), None);
    assert!(begun.elapsed() < Duration::from_millis(300));
    // The next one has other numbers, so a page that still has the last picture gets what stands there.
    let (child, ..) = pages();
    child.show(Some(Say { words: Words::Starting, tablet: false }));
    let (next, same) = child.preview(first).expect("it takes it for an old one");
    assert!(next != first && same == jpeg);
}

#[test]
#[ignore = "decodes video, on the graphics card too: only when the PC is free"]
fn for_the_pages_alone_it_shows_the_video() {
    let (child, asked, _ended) = pages();
    let size = Size::P720;
    child.show(None);
    let video = moving(size, 0, 30);
    let mut seen = Vec::new();
    let mut after = 0;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for (i, data) in video.iter().enumerate() {
                child.picture(i == 0, data);
                std::thread::sleep(Duration::from_millis(33));
            }
        });
        while let Some((number, jpeg)) = child.preview(after) {
            after = number;
            seen.push(jpeg);
        }
    });
    assert!(seen.len() > 20 && seen.windows(2).all(|two| two[0] != two[1]), "{}", seen.len());
    assert_eq!((child.lines(), asked.load(Ordering::SeqCst)), (720, 0));
}

#[test]
fn previews_keep_to_sixty_a_second_and_the_last_one_is_not_left_out() {
    let rig = rig(Size::P360);
    rig.child.show(Some(Say { words: Words::Starting, tablet: false }));
    let (first, jpeg) = rig.child.preview(0).expect("no preview");
    // Much faster than that.
    let begun = Instant::now();
    for i in 0..200 {
        let words = if i % 2 == 0 { Words::Reconnecting } else { Words::Starting };
        rig.child.show(Some(Say { words, tablet: false }));
        rig.child.preview(first);
        std::thread::sleep(Duration::from_millis(2));
    }
    // The words may still be on their way.
    let (mut last, mut newest, mut took) = (first, Vec::new(), 0.0);
    while let Some((number, now)) = rig.child.preview(last) {
        (last, newest, took) = (number, now, begun.elapsed().as_secs_f64());
    }
    let made = f64::from(last - first);
    assert!(made <= (took + 0.1) * 60.0 + 3.0, "{made} in {took} s");
    assert!(newest == jpeg, "the last words are not seen");
}

/// Processor time of this process so far.
fn spent() -> Duration {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let [mut begun, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut begun, &mut ended, &mut kernel, &mut user) }.unwrap();
    let of = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    Duration::from_nanos((of(kernel) + of(user)) * 100)
}

/// Previews a second as a page gets them that draws for `DRAWS`, how old the newest picture is then,
/// and processor time in hundredths of one core: of the second process and of this one.
fn preview_costs(rate: u32, looks: bool, next: impl Fn(&Child, u32) + Sync) -> (f64, Duration, f64, f64) {
    const LENGTH: Duration = Duration::from_secs(5);
    const DRAWS: Duration = Duration::from_millis(4);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("spent");
    let mut command = child_command();
    command.env(SPENT, &file);
    let rig = rig_of(Size::P720, command);
    // It may be read just while it is written.
    let of_child = || loop {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        if let Ok(micros) = text.parse() {
            return Duration::from_micros(micros);
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let sent = std::sync::Mutex::new(Instant::now());
    let over = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let start = Instant::now();
            for i in 0.. {
                if over.load(Ordering::SeqCst) {
                    return;
                }
                *sent.lock().unwrap() = Instant::now();
                next(&rig.child, i);
                std::thread::sleep((Duration::from_secs(1) * (i + 1) / rate).saturating_sub(start.elapsed()));
            }
        });
        rig.next();
        std::thread::sleep(Duration::from_secs(1));
        let (begun, child, own) = (Instant::now(), of_child(), spent());
        let (mut after, mut late) = (0, Vec::new());
        while begun.elapsed() < LENGTH {
            if !looks {
                std::thread::sleep(Duration::from_millis(100));
            } else if let Some((number, _)) = rig.child.preview(after) {
                late.push(sent.lock().unwrap().elapsed());
                after = number;
                std::thread::sleep(DRAWS);
            }
            while rig.came.try_recv().is_ok() {}
        }
        let all = begun.elapsed().as_secs_f64();
        let (child, own) = ((of_child() - child).as_secs_f64(), (spent() - own).as_secs_f64());
        over.store(true, Ordering::SeqCst);
        late.sort();
        let half = late.get(late.len() / 2).copied().unwrap_or_default();
        (late.len() as f64 / all, half, 100.0 * child / all, 100.0 * own / all)
    })
}

fn print_costs(next: impl Fn(&Child, u32) + Sync) {
    for rate in [15, 24, 30, 60] {
        let (_, _, child, own) = preview_costs(rate, false, &next);
        let (shown, late, with_child, with_own) = preview_costs(rate, true, &next);
        println!(
            "{rate} in: {shown:.1} previews a second, half of them within {late:?}; \
             processor {child:.1} + {own:.1} % unseen, {with_child:.1} + {with_own:.1} % seen"
        );
    }
}

#[test]
#[ignore = "measures for a minute: built as for a release"]
fn what_previews_cost_without_video() {
    print_costs(|child, i| {
        let words = if i % 2 == 0 { Words::Starting } else { Words::Reconnecting };
        child.show(Some(Say { words, tablet: false }));
    });
}

#[test]
#[ignore = "decodes video, on the graphics card too: only when the PC is free"]
fn what_previews_cost() {
    let video = moving(Size::P720, 0, 300);
    print_costs(|child, i| {
        let at = i as usize % video.len();
        child.picture(at == 0, &video[at]);
    });
}
