//! Which shape of a connection carries a big file best: how many side by side, which buffers,
//! records and cipher. Run by hand, in a release build:
//! `cargo test --release -p tether-link --test shapes -- --ignored --nocapture --test-threads 1`

mod slow;

use std::io::{self, BufRead, IoSlice, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::ring::cipher_suite::{
    TLS13_AES_128_GCM_SHA256, TLS13_AES_256_GCM_SHA384, TLS13_CHACHA20_POLY1305_SHA256,
};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, Connection, DigitallySignedStruct, Error, ServerConfig, SignatureScheme};
use slow::{Cost, Counting, Line};

#[global_allocator]
static COUNTING: Counting = Counting;

#[derive(Debug)]
struct Anyone(Arc<CryptoProvider>);

impl ServerCertVerifier for Anyone {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Err(Error::General("TLS 1.3 only".into()))
    }
    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Ok(HandshakeSignatureValid::assertion())
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[derive(Clone, Copy)]
struct Shape {
    suite: rustls::SupportedCipherSuite,
    /// Plain bytes in one record.
    record: usize,
    /// Given to the encryption and written to the socket at once.
    buffer: usize,
    /// Read from the socket at once.
    read: usize,
    streams: usize,
    /// All records of a buffer in one call to the system.
    together: bool,
}

const SHAPE: Shape = Shape {
    suite: TLS13_AES_256_GCM_SHA384,
    record: 16 * 1024,
    buffer: 256 * 1024,
    read: 256 * 1024,
    streams: 1,
    together: true,
};

#[allow(deprecated)]
fn configs(shape: Shape) -> (Arc<ClientConfig>, Arc<ServerConfig>) {
    let provider =
        Arc::new(CryptoProvider { cipher_suites: vec![shape.suite], ..rustls::crypto::ring::default_provider() });
    let made = rcgen::generate_simple_self_signed(vec!["tether".to_string()]).unwrap();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(made.signing_key.serialize_der()));
    let mut client = ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Anyone(provider.clone())))
        .with_no_client_auth();
    client.max_fragment_size = Some(shape.record);
    let server = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![made.cert.der().clone()], key)
        .unwrap();
    (Arc::new(client), Arc::new(server))
}

struct One<'a>(&'a mut TcpStream);

/// Without `write_vectored`, as tether-link's own socket is: every record is a call of its own.
impl Write for One<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }
    fn write_vectored(&mut self, all: &[IoSlice<'_>]) -> io::Result<usize> {
        self.0.write(all.iter().find(|s| !s.is_empty()).map_or(&[][..], |s| s))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Send for so long or so many bytes.
fn send(mut conn: Connection, mut sock: TcpStream, shape: Shape, until: Instant, most: usize) -> Cost {
    while conn.is_handshaking() {
        conn.complete_io(&mut sock).unwrap();
    }
    conn.set_buffer_limit(None);
    let data: Vec<u8> = (0..shape.buffer).map(|i| (i as u32).wrapping_mul(2_654_435_761).to_be_bytes()[0]).collect();
    let before = Cost::now();
    let mut sent = 0;
    while sent < most && Instant::now() < until {
        conn.writer().write_all(&data).unwrap();
        while conn.wants_write() {
            let went = if shape.together { conn.write_tls(&mut sock) } else { conn.write_tls(&mut One(&mut sock)) };
            if went.is_err() {
                return Cost::now().since(before);
            }
        }
        sent += data.len();
    }
    conn.send_close_notify();
    let _ = conn.complete_io(&mut sock);
    Cost::now().since(before)
}

/// How many bytes came, and when the last of them.
fn receive(mut conn: Connection, mut sock: TcpStream, shape: Shape) -> (usize, Instant, Cost) {
    while conn.is_handshaking() {
        conn.complete_io(&mut sock).unwrap();
    }
    let (mut raw, mut got, mut last) = (vec![0; shape.read.max(1)], 0, Instant::now());
    let before = Cost::now();
    'all: loop {
        let n = match shape.read {
            0 => 0,
            _ => match sock.read(&mut raw) {
                Ok(n @ 1..) => n,
                _ => break,
            },
        };
        let mut left = &raw[..n];
        loop {
            // 0: straight from the socket, as rustls does by itself.
            let took = if shape.read == 0 { conn.read_tls(&mut sock) } else { conn.read_tls(&mut left) };
            if !matches!(took, Ok(1..)) {
                break 'all;
            }
            if conn.process_new_packets().is_err() {
                break 'all;
            }
            let mut reader = conn.reader();
            while let Ok(n) = reader.fill_buf().map(<[u8]>::len) {
                if n == 0 {
                    break;
                }
                got += n;
                last = Instant::now();
                reader.consume(n);
            }
            if shape.read > 0 && left.is_empty() {
                break;
            }
        }
    }
    (got, last, Cost::now().since(before))
}

struct Speed {
    speed: f64,
    send: Duration,
    receive: Duration,
}

fn run(shape: Shape, line: Option<Line>, time: Duration, most: usize) -> Speed {
    let (client, server) = configs(shape);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let port = line.map_or(port, |line| slow::over(port, line));
    let receiving: Vec<_> = (0..shape.streams)
        .map(|_| {
            let conn = rustls::ClientConnection::new(client.clone(), ServerName::try_from("tether").unwrap()).unwrap();
            let sock = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            std::thread::spawn(move || receive(conn.into(), sock, shape))
        })
        .collect();
    let sockets: Vec<_> = (0..shape.streams).map(|_| listener.accept().unwrap().0).collect();
    let started = Instant::now();
    let sending: Vec<_> = sockets
        .into_iter()
        .map(|sock| {
            sock.set_nodelay(true).unwrap();
            let conn = rustls::ServerConnection::new(server.clone()).unwrap();
            std::thread::spawn(move || send(conn.into(), sock, shape, started + time, most / shape.streams))
        })
        .collect();
    let sent: Duration = sending.into_iter().map(|t| t.join().unwrap().processor).sum();
    let all: Vec<_> = receiving.into_iter().map(|t| t.join().unwrap()).collect();
    let bytes: usize = all.iter().map(|r| r.0).sum();
    let took = all.iter().map(|r| r.1).max().unwrap().duration_since(started).as_secs_f64();
    let gb = bytes as f64 / 1e9;
    Speed {
        speed: bytes as f64 / 1e6 / took,
        send: sent.div_f64(gb),
        receive: all.iter().map(|r| r.2.processor).sum::<Duration>().div_f64(gb),
    }
}

#[test]
#[ignore = "measures"]
fn what_it_costs() {
    println!("| shape | speed | sending, processor | receiving, processor |\n|---|---|---|---|");
    let show = |name: &str, shape: Shape| {
        let r = run(shape, None, Duration::from_secs(20), 2_000_000_000);
        let secs = |d: Duration| d.as_secs_f64();
        println!("| {name} | {:.0} MB/s | {:.2} s/GB | {:.2} s/GB |", r.speed, secs(r.send), secs(r.receive));
    };
    show("first run, thrown away", SHAPE);
    show("AES-256-GCM, 16 KB records, 256 KB buffers", SHAPE);
    show("AES-128-GCM", Shape { suite: TLS13_AES_128_GCM_SHA256, ..SHAPE });
    show("ChaCha20-Poly1305", Shape { suite: TLS13_CHACHA20_POLY1305_SHA256, ..SHAPE });
    show("4 KB records", Shape { record: 4 * 1024, ..SHAPE });
    for kb in [16, 64, 128, 1024] {
        show(&format!("{kb} KB buffers"), Shape { buffer: kb * 1024, read: kb * 1024, ..SHAPE });
    }
    show("each record written by itself", Shape { together: false, ..SHAPE });
    show("read as rustls does by itself, 4 KB at a time", Shape { read: 0, ..SHAPE });
}

#[test]
#[ignore = "measures"]
fn side_by_side() {
    println!("| delay | lost (by formula) | 1 stream | 2 streams | 4 streams |\n|---|---|---|---|---|");
    for loss in [0.0, 0.005, 0.02] {
        for ms in [0, 2, 5, 10, 30] {
            let speed = |streams| {
                let line = Line::new(ms, 1000).losing(loss);
                run(Shape { streams, ..SHAPE }, Some(line), Duration::from_secs(3), usize::MAX).speed
            };
            let (one, two, four) = (speed(1), speed(2), speed(4));
            println!("| {ms} ms | {} % | {one:.1} | {two:.1} | {four:.1} |", loss * 100.0);
        }
    }
}
