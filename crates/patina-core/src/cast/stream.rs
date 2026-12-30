//! The live stream a Chromecast or a DLNA renderer plays: one endless WAV
//! file over HTTP, from a server of its own on a free port.
//!
//! Hand-rolled rather than a server library: the whole job is one URL,
//! and renderers are fussy about the answer. Many don't take chunked
//! transfer, so the body is plain bytes until the connection closes, and
//! DLNA ones want their own headers saying it's a stream.

use crate::locks::LockExt;
use std::collections::HashMap;
use std::io::Write;
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};

use super::RATE;
use crate::http_server::{self, Serving};

/// Blocks a listener can fall behind by before it misses some: two
/// seconds of 20 ms blocks.
const BACKLOG: usize = 100;
/// Renderers on the stream at once: every room of a house, with room
/// to spare for one reconnecting before its old connection drops.
const MAX_LISTENERS: usize = 16;
/// Of those from one address: some renderers look at the stream before
/// they play it, but one device doesn't get to take every place.
const PER_ADDRESS: usize = 4;

/// Nobody has listened yet, or somebody is about to begin.
const NOBODY: u64 = u64::MAX;
const NEW: u64 = u64::MAX - 1;

/// A block of the stream, shared by every listener.
type Block = Arc<[u8]>;
/// Who's listening.
type Listeners = Arc<Mutex<Vec<Sender<Block>>>>;

pub(super) struct Broadcast {
    clients: Listeners,
    /// When a block last had someone to go to. None before the first.
    heard: Mutex<Option<Instant>>,
    /// Frames sent so far, and how many of them there had been when
    /// somebody last began to listen: the stream begins there for them.
    sent: AtomicU64,
    joined: Arc<AtomicU64>,
    /// Until it's closed.
    serving: Mutex<Option<Serving>>,
}

impl Broadcast {
    /// Listen on a free port on every address. Gives the port, and the path
    /// the stream is at: one nobody can guess, since only the device should
    /// hear it, and it's told.
    pub(super) fn start(stop: Arc<AtomicBool>) -> std::io::Result<(Broadcast, u16, String)> {
        let path = format!("/{}/stream.wav", crate::random::hex::<16>());
        let p2 = path.clone();
        let listener = TcpListener::bind("0.0.0.0:0")?;
        let port = listener.local_addr()?.port();
        let clients: Listeners = Arc::default();
        let joined = Arc::new(AtomicU64::new(NOBODY));
        let (c2, s2, j2) = (clients.clone(), stop.clone(), joined.clone());
        let places = Places::default();
        let serving = http_server::serve(
            listener,
            stop,
            MAX_LISTENERS,
            "patina-cast-http",
            move |mut sock, ip| {
                let Some(_place) = places.take(ip) else {
                    let _ = sock.write_all(BUSY);
                    return;
                };
                log::info!("cast: {ip} connected for the stream");
                serve(sock, &p2, &c2, &j2, &s2);
            },
        )?;
        let serving = Mutex::new(Some(serving));
        let heard = Mutex::new(None);
        let b = Broadcast {
            clients,
            heard,
            sent: AtomicU64::new(0),
            joined,
            serving,
        };
        Ok((b, port, path))
    }

    /// Hand a block to everyone listening. A listener too far behind
    /// misses it rather than holding the others up.
    pub(super) fn send(&self, pcm: &[u8]) {
        let block: Block = Arc::from(pcm);
        let mut clients = self.clients.locked();
        let sent = self.sent.fetch_add(pcm.len() as u64 / 4, Ordering::Relaxed);
        // Whoever came since the last block starts with this one.
        let _ = (self.joined).compare_exchange(NEW, sent, Ordering::Relaxed, Ordering::Relaxed);
        clients.retain(|c| {
            !matches!(
                c.try_send(block.clone()),
                Err(TrySendError::Disconnected(_))
            )
        });
        if !clients.is_empty() {
            *self.heard.locked() = Some(Instant::now());
        }
    }

    /// Frames sent since the one who came last began to listen.
    pub(super) fn how_far_in(&self) -> Option<u64> {
        let from = self.joined.load(Ordering::Relaxed);
        let sent = self.sent.load(Ordering::Relaxed);
        (from < NEW).then(|| sent.saturating_sub(from))
    }

    /// How long nobody has been listening, once someone has.
    pub(super) fn unheard_for(&self) -> Option<Duration> {
        self.heard.locked().map(|t| t.elapsed())
    }

    pub(super) fn close(&self) {
        drop(self.serving.locked().take());
        // Dropping the senders ends each client's loop.
        self.clients.locked().clear();
    }
}

const BUSY: &[u8] =
    b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

/// How many connections each address has.
#[derive(Default)]
struct Places(Mutex<HashMap<IpAddr, usize>>);

/// One of them, given up when dropped.
struct Place<'a> {
    of: &'a Places,
    ip: IpAddr,
}

impl Places {
    fn take(&self, ip: IpAddr) -> Option<Place<'_>> {
        let mut g = self.0.locked();
        let n = g.entry(ip).or_default();
        if *n >= PER_ADDRESS {
            return None;
        }
        *n += 1;
        Some(Place { of: self, ip })
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        let mut g = self.of.0.locked();
        if let Some(n) = g.get_mut(&self.ip) {
            *n -= 1;
            if *n == 0 {
                g.remove(&self.ip);
            }
        }
    }
}

/// The WAV header for a stream of unknown length: sizes at their largest,
/// which players take as "until it ends".
pub(super) fn wav_header() -> [u8; 44] {
    let mut h = [0u8; 44];
    let ch: u16 = 2;
    let bits: u16 = 16;
    let block = ch * bits / 8;
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&ch.to_le_bytes());
    h[24..28].copy_from_slice(&RATE.to_le_bytes());
    h[28..32].copy_from_slice(&(RATE * block as u32).to_le_bytes());
    h[32..34].copy_from_slice(&block.to_le_bytes());
    h[34..36].copy_from_slice(&bits.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    // Anything less is taken for a length, and a renderer stops there:
    // six hours in.
    h[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
    h
}

fn serve(
    mut sock: TcpStream,
    path: &str,
    clients: &Mutex<Vec<Sender<Block>>>,
    joined: &AtomicU64,
    stop: &AtomicBool,
) {
    let Some(req) = http_server::read_request(&sock, 0) else {
        return;
    };
    let method = req.method.as_str();
    if req.path != path || !(method == "GET" || method == "HEAD") {
        let _ = sock
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    }
    let head = "HTTP/1.1 200 OK\r\n\
                Content-Type: audio/wav\r\n\
                Cache-Control: no-cache\r\n\
                Connection: close\r\n\
                Accept-Ranges: none\r\n\
                transferMode.dlna.org: Streaming\r\n\
                contentFeatures.dlna.org: DLNA.ORG_OP=00;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000\r\n\
                Server: PatinaPlayer\r\n\r\n";
    if sock.write_all(head.as_bytes()).is_err() || method == "HEAD" {
        return;
    }
    let _ = sock.set_write_timeout(Some(Duration::from_secs(10)));
    let _ = sock.set_nodelay(true);
    if sock.write_all(&wav_header()).is_err() {
        return;
    }
    let (tx, rx): (Sender<Block>, Receiver<Block>) = bounded(BACKLOG);
    {
        let mut all = clients.locked();
        joined.store(NEW, Ordering::Relaxed);
        all.push(tx);
    }
    while !stop.load(Ordering::Relaxed) {
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(b) => {
                if sock.write_all(&b).is_err() {
                    break;
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(_) => break,
        }
    }
    let _ = sock.shutdown(std::net::Shutdown::Both);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn the_header_says_48k_stereo_16_bit() {
        let h = wav_header();
        assert_eq!(&h[0..4], b"RIFF");
        assert_eq!(u16::from_le_bytes([h[22], h[23]]), 2);
        assert_eq!(u32::from_le_bytes([h[24], h[25], h[26], h[27]]), 48_000);
        assert_eq!(u32::from_le_bytes([h[28], h[29], h[30], h[31]]), 192_000);
        assert_eq!(u16::from_le_bytes([h[34], h[35]]), 16);
        // The one size that says it isn't known.
        assert_eq!(&h[4..8], &[0xff; 4]);
        assert_eq!(&h[40..44], &[0xff; 4]);
    }

    #[test]
    fn one_address_leaves_places_for_the_others() {
        let p = Places::default();
        let (a, b) = ([10, 0, 0, 1].into(), [10, 0, 0, 2].into());
        let mut held: Vec<_> = (0..PER_ADDRESS).map(|_| p.take(a).unwrap()).collect();
        assert!(p.take(a).is_none());
        assert!(p.take(b).is_some());
        held.pop();
        assert!(p.take(a).is_some());
        drop(held);
        assert!(p.0.locked().is_empty());
    }

    #[test]
    fn it_knows_when_the_listener_has_gone() {
        let stop = Arc::new(AtomicBool::new(false));
        let (b, port, path) = Broadcast::start(stop).unwrap();
        let wait = |what: &str, done: &dyn Fn() -> bool| {
            let until = Instant::now() + Duration::from_secs(10);
            while !done() {
                assert!(Instant::now() < until, "never {what}");
                b.send(&[0; 3840]);
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        // Nobody yet: still on its way, which isn't gone.
        b.send(&[0; 4]);
        assert_eq!(b.unheard_for(), None);
        let mut sock = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(sock, "GET {path} HTTP/1.1\r\n\r\n").unwrap();
        wait("listened", &|| b.unheard_for().is_some());
        drop(sock);
        let gone = Duration::from_millis(300);
        wait("gone", &|| b.unheard_for().is_some_and(|t| t > gone));
        b.close();
    }

    #[test]
    fn a_listener_gets_the_header_then_the_blocks() {
        let stop = Arc::new(AtomicBool::new(false));
        let (b, port, path) = Broadcast::start(stop.clone()).unwrap();
        let mut sock = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(sock, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        // Wait for it to sign up, sending as the output would.
        let mut got = Vec::new();
        let mut buf = [0u8; 4096];
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            b.send(&[1, 2, 3, 4]);
            std::thread::sleep(Duration::from_millis(20));
            sock.set_nonblocking(true).unwrap();
            while let Ok(n) = sock.read(&mut buf) {
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
            }
            sock.set_nonblocking(false).unwrap();
            if got.windows(4).any(|w| w == [1, 2, 3, 4]) {
                break;
            }
        }
        let text = String::from_utf8_lossy(&got);
        assert!(text.starts_with("HTTP/1.1 200 OK"), "{text}");
        assert!(text.contains("Content-Type: audio/wav"));
        let body = got
            .windows(4)
            .position(|w| w == b"RIFF")
            .expect("a WAV header");
        assert!(got[body + 44..].starts_with(&[1, 2, 3, 4]));
        b.close();
    }

    #[test]
    fn anything_else_is_not_found() {
        let stop = Arc::new(AtomicBool::new(false));
        let (b, port, path) = Broadcast::start(stop).unwrap();
        // Only the device is told where the music is.
        for other in ["/etc/passwd", "/stream.wav", "/", &format!("{path}x")] {
            let mut sock = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(sock, "GET {other} HTTP/1.1\r\n\r\n").unwrap();
            let mut s = String::new();
            sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let _ = sock.read_to_string(&mut s);
            assert!(s.starts_with("HTTP/1.1 404"), "{other}: {s}");
        }
        b.close();
    }
}
