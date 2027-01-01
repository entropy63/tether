//! Answers the phone: the page, the state, and the button.

use std::hash::{BuildHasher, RandomState};
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::http::{self, Route};
use crate::state::{Logic, State};
use crate::version;

/// The most connections at once.
const MOST: usize = 8;
/// For a whole request, and again for its answer.
pub const PATIENCE: Duration = Duration::from_secs(5);
/// How long one look at the PC is good for.
const FRESH: Duration = Duration::from_secs(2);
/// Little is needed, and it is only set aside, not used.
pub const STACK: usize = 256 * 1024;

const PAGE: &str = include_str!("../page/page.html");
const ICON: &[u8] = include_bytes!("../page/icon.png");

/// What the answers depend on: the real network, or a pretend one.
pub trait World: Send + Sync + 'static {
    fn name(&self) -> &str;
    fn welcome(&self, from: Ipv4Addr) -> bool;
    /// Time since the start.
    fn now(&self) -> Duration;
    /// Look at the PC. Takes up to a second.
    fn awake(&self) -> bool;
    /// Send one round of packets. Takes a moment.
    fn send(&self);
}

pub struct Helper<W> {
    world: W,
    patience: Duration,
    logic: Mutex<Logic>,
    /// The last look at the PC. Held while looking, so that several who ask at the
    /// same time share one look.
    look: Mutex<Option<(Duration, bool)>>,
    sending: Mutex<bool>,
    open: AtomicUsize,
}

/// One of the places for connections, free again when dropped.
struct Place<W: World>(Arc<Helper<W>>);

impl<W: World> Drop for Place<W> {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::Relaxed);
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<W: World> Helper<W> {
    pub fn new(world: W, patience: Duration) -> Arc<Self> {
        Arc::new(Helper {
            world,
            patience,
            logic: Mutex::default(),
            look: Mutex::default(),
            sending: Mutex::default(),
            open: AtomicUsize::new(0),
        })
    }

    /// Take a new connection, or drop it: strangers, and more than there is room for.
    pub fn take(self: &Arc<Self>, stream: TcpStream, from: IpAddr) {
        let IpAddr::V4(from) = from else { return };
        if !self.world.welcome(from) {
            return;
        }
        let place = Place(self.clone());
        if self.open.fetch_add(1, Ordering::Relaxed) >= MOST {
            return;
        }
        let _ = thread::Builder::new().stack_size(STACK).spawn(move || {
            place.0.serve(stream);
        });
    }

    fn serve(self: &Arc<Self>, mut stream: TcpStream) {
        let answer = match read(&mut stream, self.patience) {
            Ok(route) => self.answer(&route),
            Err(Some(status)) => http::refusal(status),
            Err(None) => return,
        };
        let sent = stream.set_write_timeout(Some(self.patience)).is_ok() && stream.write_all(&answer).is_ok();
        if sent && stream.shutdown(Shutdown::Write).is_ok() {
            // Closing with something unread would throw the answer away on its way.
            let end = Instant::now() + self.patience.min(Duration::from_secs(1));
            let mut rest = [0; 512];
            while matches!(read_some(&mut stream, &mut rest, end), Ok(n) if n > 0) {}
        }
    }

    fn answer(self: &Arc<Self>, route: &Route) -> Vec<u8> {
        match route {
            Route::Page => page(self.world.name()),
            Route::Icon => http::answer(200, "image/png", "", ICON),
            Route::Manifest => http::answer(200, "application/manifest+json", "", MANIFEST.as_bytes()),
            Route::State => self.state(),
            Route::Wake => {
                self.press();
                self.state()
            }
        }
    }

    fn state(&self) -> Vec<u8> {
        let (state, since) = self.look();
        http::answer(200, "application/json", "", state_json(self.world.name(), state, since).as_bytes())
    }

    fn look(&self) -> (State, u64) {
        let awake = {
            let mut look = lock(&self.look);
            match *look {
                Some((at, awake)) if self.world.now() < at + FRESH => awake,
                _ => {
                    let awake = self.world.awake();
                    *look = Some((self.world.now(), awake));
                    awake
                }
            }
        };
        lock(&self.logic).seen(self.world.now(), awake)
    }

    fn press(self: &Arc<Self>) {
        let first = {
            let mut logic = lock(&self.logic);
            logic.ask(self.world.now());
            logic.take(self.world.now())
        };
        if first {
            // The PC may have gone to sleep since the last look.
            *lock(&self.look) = None;
            self.world.send();
        }
        let mut sending = lock(&self.sending);
        if !*sending {
            let me = self.clone();
            *sending = thread::Builder::new().stack_size(STACK).spawn(move || me.keep_sending()).is_ok();
        }
    }

    /// Send again every few seconds until the PC answers or the time is over.
    fn keep_sending(&self) {
        loop {
            let wait = {
                let mut sending = lock(&self.sending);
                let wait = lock(&self.logic).wait(self.world.now());
                *sending = wait.is_some();
                wait
            };
            match wait {
                None => return,
                Some(Duration::ZERO) => {
                    self.look();
                    // Its own line: the lock must be free again while sending.
                    let due = lock(&self.logic).take(self.world.now());
                    if due {
                        self.world.send();
                    }
                }
                // Not longer, because another press can make it due earlier.
                Some(wait) => thread::sleep(wait.min(Duration::from_millis(500))),
            }
        }
    }
}

fn read_some(stream: &mut TcpStream, buffer: &mut [u8], end: Instant) -> std::io::Result<usize> {
    let left = end.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(ErrorKind::TimedOut.into());
    }
    stream.set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
    stream.read(buffer)
}

/// The whole request within the time. `Err(None)` when nobody is there to answer.
fn read(stream: &mut TcpStream, patience: Duration) -> Result<Route, Option<u16>> {
    let end = Instant::now() + patience;
    let mut bytes = [0u8; http::LIMIT];
    let mut have = 0;
    let mut request: Option<(Route, usize)> = None;
    loop {
        // Every request begins with a letter. This is something else, such as a
        // browser that tries https first: do not wait for more of it.
        if have > 0 && !bytes[0].is_ascii_alphabetic() {
            return Err(Some(400));
        }
        if request.is_none() {
            if let Some(head) = http::head_end(&bytes[..have]) {
                let parsed = http::parse(&bytes[..head]).map_err(Some)?;
                request = Some((parsed.route, head + parsed.body));
            }
        }
        match request.take() {
            Some((route, whole)) if have >= whole => return Ok(route),
            waiting => request = waiting,
        }
        if have == bytes.len() {
            return Err(Some(413));
        }
        match read_some(stream, &mut bytes[have..], end) {
            Ok(0) => return Err(None),
            Ok(n) => have += n,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => return Err(Some(408)),
            Err(_) => return Err(None),
        }
    }
}

const MANIFEST: &str = r##"{"name":"Wake PC","short_name":"Wake PC","start_url":"/","scope":"/","display":"standalone","background_color":"#0E1428","theme_color":"#0E1428","icons":[{"src":"/icon.png","sizes":"192x192","type":"image/png","purpose":"any"},{"src":"/icon.png","sizes":"192x192","type":"image/png","purpose":"maskable"}]}"##;

fn state_json(name: &str, state: State, since: u64) -> String {
    let mut escaped = String::with_capacity(name.len());
    for c in name.chars().filter(|c| !unseen(*c)) {
        match c {
            '"' | '\\' => escaped.extend(['\\', c]),
            c if c.is_control() => escaped.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => escaped.push(c),
        }
    }
    format!(r#"{{"v":1,"name":"{escaped}","state":"{}","since":{since}}}"#, state.word())
}

/// Signs that show nothing or turn the text around. Names hardly ever have one, but the
/// phone app takes no answer whose name does.
fn unseen(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// The page, with the PC's name and a word of its own for this one answer: only the
/// script and style that carry it may run.
fn page(name: &str) -> Vec<u8> {
    let mut safe = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '&' => safe.push_str("&amp;"),
            '<' => safe.push_str("&lt;"),
            '>' => safe.push_str("&gt;"),
            '"' => safe.push_str("&quot;"),
            c => safe.push(c),
        }
    }
    // The keys of the standard hasher come from Windows' random numbers.
    let nonce = format!("{:016x}{:016x}", RandomState::new().hash_one(1), RandomState::new().hash_one(2));
    let policy = format!(
        "Content-Security-Policy: default-src 'none'; script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'; \
         connect-src 'self'; img-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; \
         frame-ancestors 'none'\r\n"
    );
    let body = PAGE.replace("{{NONCE}}", &nonce).replace("{{VERSION}}", version::OWN).replace("{{NAME}}", &safe);
    http::answer(200, "text/html; charset=utf-8", &policy, body.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, AtomicU64};

    /// A pretend PC and clock. Nothing is ever sent.
    #[derive(Default)]
    struct Pretend {
        clock: AtomicU64,
        awake: AtomicBool,
        looks: AtomicUsize,
        rounds: AtomicUsize,
        stranger: bool,
    }

    impl World for Arc<Pretend> {
        fn name(&self) -> &str {
            "My-PC"
        }
        fn welcome(&self, from: Ipv4Addr) -> bool {
            from.is_loopback() && !self.stranger
        }
        fn now(&self) -> Duration {
            Duration::from_millis(self.clock.load(Ordering::SeqCst))
        }
        fn awake(&self) -> bool {
            self.looks.fetch_add(1, Ordering::SeqCst);
            self.awake.load(Ordering::SeqCst)
        }
        fn send(&self) {
            self.rounds.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct Site {
        world: Arc<Pretend>,
        address: std::net::SocketAddr,
    }

    fn site(world: Pretend, patience: Duration) -> Site {
        let world = Arc::new(world);
        let helper = Helper::new(world.clone(), patience);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let from = stream.peer_addr().unwrap().ip();
                helper.take(stream, from);
            }
        });
        Site { world, address }
    }

    impl Site {
        fn open(&self) -> TcpStream {
            let stream = TcpStream::connect(self.address).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            stream
        }
        fn ask(&self, request: &str) -> String {
            let mut stream = self.open();
            stream.write_all(request.as_bytes()).unwrap();
            rest(&mut stream)
        }
        fn get(&self, path: &str) -> String {
            self.ask(&format!("GET {path} HTTP/1.1\r\nHost: laptop\r\n\r\n"))
        }
        fn press(&self) -> String {
            self.ask("POST /wake HTTP/1.1\r\nHost: laptop\r\nX-Tether: 1\r\nContent-Length: 0\r\n\r\n")
        }
        fn at(&self, seconds: u64) {
            self.world.clock.store(seconds * 1000, Ordering::SeqCst);
        }
    }

    fn rest(stream: &mut TcpStream) -> String {
        let mut bytes = Vec::new();
        let _ = stream.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn until(what: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !what() {
            assert!(Instant::now() < end, "it never happened");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn asking_and_pressing() {
        let s = site(Pretend::default(), PATIENCE);
        s.at(100);
        let text = s.get("/state");
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"), "{text}");
        assert!(text.ends_with(r#"{"v":1,"name":"My-PC","state":"asleep","since":0}"#), "{text}");
        assert_eq!(s.world.rounds.load(Ordering::SeqCst), 0);

        assert!(s.press().ends_with(r#""state":"waking","since":0}"#));
        assert_eq!(s.world.rounds.load(Ordering::SeqCst), 1);
        // Pressing again at once sends nothing more.
        s.press();
        assert_eq!(s.world.rounds.load(Ordering::SeqCst), 1);
        // The next round comes by itself.
        s.at(106);
        until(|| s.world.rounds.load(Ordering::SeqCst) == 2);

        s.world.awake.store(true, Ordering::SeqCst);
        s.at(112);
        assert!(s.get("/state").contains(r#""state":"awake","since":0"#));
        s.at(125);
        thread::sleep(Duration::from_millis(700));
        assert_eq!(s.world.rounds.load(Ordering::SeqCst), 2);
    }

    /// The files are the phone app's own: the exact requests it sends, and the answers
    /// of the first published helper that its tests read.
    #[test]
    fn the_phone_app_is_served_as_by_the_first_helper() {
        macro_rules! file {
            ($name:literal) => {
                include_str!(concat!("../../../android/app/src/test/resources/wake/", $name, ".http"))
            };
        }
        let s = site(Pretend::default(), PATIENCE);
        assert_eq!(s.ask(file!("state")), file!("state-answer"));
        assert_eq!(s.world.rounds.load(Ordering::SeqCst), 0);
        assert_eq!(s.ask(file!("wake")), file!("wake-answer"));
        assert_eq!(s.world.rounds.load(Ordering::SeqCst), 1);
        // The address the app takes when nobody enters a port.
        let app = include_str!("../../../android/app/src/main/kotlin/app/tether/phone/link/WakeHelper.kt");
        assert!(app.contains(&format!("const val PORT = {}", crate::setup::PORT)));
        // The longest name and the longest time fit into what it reads.
        let longest = state_json(&"\u{1F600}".repeat(63), State::Waking, u64::MAX);
        assert!(http::answer(200, "application/json", "", longest.as_bytes()).len() < 4096);
    }

    #[test]
    fn one_look_is_good_for_two_seconds() {
        let s = site(Pretend::default(), PATIENCE);
        for (at, looks) in [(10, 1), (11, 1), (12, 2), (13, 2), (20, 3)] {
            s.at(at);
            s.get("/state");
            assert_eq!(s.world.looks.load(Ordering::SeqCst), looks, "at {at}");
        }
    }

    #[test]
    fn refusals() {
        let s = site(Pretend::default(), PATIENCE);
        let status = |text: String| text.split(' ').nth(1).map(str::to_owned);
        assert_eq!(status(s.ask("POST /wake HTTP/1.1\r\nHost: laptop\r\n\r\n")).as_deref(), Some("403"));
        assert_eq!(status(s.ask("GET / HTTP/1.1\r\nHost: evil.example\r\n\r\n")).as_deref(), Some("403"));
        assert_eq!(status(s.ask("nonsense\r\n\r\n")).as_deref(), Some("400"));
        let long = format!("GET / HTTP/1.1\r\nHost: laptop\r\nX: {}\r\n\r\n", "a".repeat(5000));
        assert_eq!(status(s.ask(&long)).as_deref(), Some("413"));
        assert_eq!(s.world.rounds.load(Ordering::SeqCst), 0);
        assert_eq!(s.world.looks.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn strangers_get_nothing() {
        let s = site(Pretend { stranger: true, ..Default::default() }, PATIENCE);
        let mut stream = s.open();
        let _ = stream.write_all(b"GET / HTTP/1.1\r\nHost: laptop\r\n\r\n");
        assert_eq!(rest(&mut stream), "");
    }

    #[test]
    fn slow_callers_are_cut_off() {
        let s = site(Pretend::default(), Duration::from_millis(600));
        let mut stream = s.open();
        let start = Instant::now();
        // A byte now and then does not buy more time.
        for byte in b"GET / HT".chunks(1) {
            stream.write_all(byte).unwrap();
            thread::sleep(Duration::from_millis(100));
        }
        assert!(rest(&mut stream).starts_with("HTTP/1.1 408 "));
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn what_is_no_http_is_refused_at_once() {
        let s = site(Pretend::default(), PATIENCE);
        let mut stream = s.open();
        let start = Instant::now();
        // How a browser begins with https. No end of a head ever comes.
        stream.write_all(&[0x16, 3, 1, 2, 0, 1, 0, 1]).unwrap();
        assert!(rest(&mut stream).starts_with("HTTP/1.1 400 "));
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn a_request_in_pieces_with_a_body() {
        let s = site(Pretend::default(), PATIENCE);
        let mut stream = s.open();
        for piece in ["POST /wake HTTP/1.1\r\nHost: lap", "top\r\nX-Tether: 1\r\nContent-Length: 6\r\n\r\nabc", "def"] {
            stream.write_all(piece.as_bytes()).unwrap();
            thread::sleep(Duration::from_millis(50));
        }
        assert!(rest(&mut stream).contains(r#""state":"waking""#));
    }

    #[test]
    fn no_more_than_eight_at_once() {
        let s = site(Pretend::default(), PATIENCE);
        let held: Vec<TcpStream> = (0..MOST).map(|_| s.open()).collect();
        // The ninth is closed without a word.
        let mut ninth = s.open();
        assert_eq!(rest(&mut ninth), "");
        drop(held);
        until(|| {
            let mut stream = s.open();
            let _ = stream.write_all(b"GET /icon.png HTTP/1.1\r\nHost: laptop\r\n\r\n");
            rest(&mut stream).starts_with("HTTP/1.1 200")
        });
    }

    #[test]
    fn the_page_is_closed_to_the_outside() {
        let s = site(Pretend::default(), PATIENCE);
        let (first, second) = (s.get("/"), s.get("/"));
        let nonce = |text: &str| text.split("'nonce-").nth(1).map(|t| t[..32].to_owned()).unwrap();
        assert_ne!(nonce(&first), nonce(&second));
        assert!(first.contains("default-src 'none'"));
        assert!(!first.contains("unsafe") && !first.contains("{{"));
        assert_eq!(first.matches(&format!("nonce=\"{}\"", nonce(&first))).count(), 2);
        assert!(first.contains("My-PC") && first.contains(&format!(">Tether Wake {}<", version::OWN)));
        // No address of another site anywhere, and no inline style or handler.
        for bad in ["http://", "https://", "//cdn", " style=", " onclick", "@import", "url("] {
            assert!(!PAGE.contains(bad), "{bad}");
        }
        for bad in ['\u{b7}', '\u{2014}', '\u{2013}'] {
            assert!(!PAGE.contains(bad), "{bad}");
        }
        for state in [
            "Checking",
            "On. Tether answers.",
            "Not answering. It is asleep, off, or Tether is closed.",
            "Waking... this can take up to a minute.",
            "It did not answer. If it is shut down or unplugged, only its power button helps.",
            "No connection to the computer that stays at home. Is Tailscale on?",
        ] {
            assert!(PAGE.contains(state), "{state}");
        }
        assert!(s.get("/manifest.webmanifest").contains(r#""name":"Wake PC""#));
    }

    #[test]
    fn names_are_made_safe() {
        // The app takes no answer whose name has signs that nobody sees.
        assert!(state_json("My\u{200f}-\u{202e}PC\u{feff}", State::Awake, 7).contains(r#""name":"My-PC""#));
        assert!(state_json("a\"b\\\n", State::Awake, 7).contains(r#""name":"a\"b\\\u000a","state":"awake","since":7"#));
        let text = String::from_utf8(page("<b>&\"")).unwrap();
        assert!(text.contains("&lt;b&gt;&amp;&quot;") && !text.contains("<b>"));
    }
}
