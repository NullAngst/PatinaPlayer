//! The small HTTP server behind remote control ([`crate::control`]) and
//! casting ([`crate::cast`]): accepting connections and reading requests,
//! with limits, since anyone on the network can connect.
//!
//! - A request has [`DEADLINE`] to arrive whole, however slowly it comes:
//!   a timeout per read alone lets a byte every few seconds hold a
//!   connection open forever.
//! - The request line and headers together stop at [`HEAD_MAX`] bytes, and
//!   a body at whatever the caller allows.
//! - At most `max_conns` connections at once. One more gets a 503 and is
//!   closed, instead of another thread.
//!
//! A [`Conn`] can take one request after another, for a client that has
//! many: a new connection for each takes several trips over the network.
//!
//! With nobody connecting, nothing runs: the listener's thread sleeps until
//! someone does, or until it's over.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Time for a whole request to arrive.
pub const DEADLINE: Duration = Duration::from_secs(10);
/// The request line and every header, together.
pub const HEAD_MAX: usize = 16 * 1024;
/// Before trying again, when a connection can't be taken: with no file
/// handles left, it's there to take over and over.
const ACCEPT_AGAIN: Duration = Duration::from_millis(200);
/// How often a connection waiting for its next request looks whether the
/// server has stopped.
const STOP_EVERY: Duration = Duration::from_secs(1);
/// How long to wait for a client to close its end.
const PART: Duration = Duration::from_secs(1);
/// Headers past this many are a client up to no good.
const MAX_HEADERS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    /// The path, with the query string cut off.
    pub path: String,
    /// The query string: what's after the "?".
    pub query: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// A header's value, by name in any case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// A value from the query string. As bytes, since it can be a file's
    /// name.
    pub fn param(&self, name: &str) -> Option<Vec<u8>> {
        self.query
            .split('&')
            .filter_map(|p| p.split_once('='))
            .find(|(k, _)| *k == name)
            .map(|(_, v)| percent_decode(v))
    }

    /// The client is done after this one.
    fn last(&self) -> bool {
        self.header("connection")
            .is_some_and(|c| c.eq_ignore_ascii_case("close"))
    }
}

/// A query string's value, as it was before [`percent_encode`].
fn percent_decode(v: &str) -> Vec<u8> {
    let b = v.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| v.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(c) => {
                out.push(c);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    out
}

/// Bytes as a query string's value: everything but letters, digits and a
/// few marks as "%" and two hex digits.
pub fn percent_encode(v: &[u8]) -> String {
    let mut out = String::with_capacity(v.len());
    for &c in v {
        if c.is_ascii_alphanumeric() || b"-._~/".contains(&c) {
            out.push(char::from(c));
        } else {
            out.push_str(&format!("%{c:02X}"));
        }
    }
    out
}

/// Read one request from `sock`, taking a body of up to `body_max`
/// bytes. None for anything malformed, too big or too slow.
pub fn read_request(sock: &TcpStream, body_max: usize) -> Option<Request> {
    let mut c = Conn::new(sock);
    let mut req = c.head()?;
    c.body(&mut req, body_max)?;
    Some(req)
}

/// A connection, read one request at a time.
pub struct Conn<'a> {
    r: BufReader<Deadline<'a>>,
}

impl<'a> Conn<'a> {
    pub fn new(sock: &'a TcpStream) -> Self {
        let start = Instant::now();
        Self {
            r: BufReader::new(Deadline { sock, start }),
        }
    }

    /// Wait up to `idle` for the next request to begin. False when it's
    /// over: closed, idle too long, or `stop` was set.
    pub fn wait(&mut self, idle: Duration, stop: &AtomicBool) -> bool {
        let start = Instant::now();
        let sock = self.r.get_ref().sock;
        while self.r.buffer().is_empty() {
            if stop.load(Ordering::Relaxed) || start.elapsed() >= idle {
                return false;
            }
            if sock.set_read_timeout(Some(STOP_EVERY)).is_err() {
                return false;
            }
            match sock.peek(&mut [0u8; 1]) {
                Ok(0) => return false,
                Ok(_) => break,
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::Interrupted
                    ) => {}
                Err(_) => return false,
            }
        }
        !stop.load(Ordering::Relaxed)
    }

    /// The next request, but for its body: who's asking is checked before
    /// taking that in. The whole request has [`DEADLINE`] from here.
    pub fn head(&mut self) -> Option<Request> {
        self.r.get_mut().start = Instant::now();
        let r = &mut self.r;
        let mut head_left = HEAD_MAX;
        let mut line = |r: &mut BufReader<Deadline>| -> Option<String> {
            let mut buf = Vec::new();
            let n = r
                .by_ref()
                .take(head_left as u64)
                .read_until(b'\n', &mut buf)
                .ok()?;
            if n == 0 || !buf.ends_with(b"\n") {
                // Closed early, or the head ran past HEAD_MAX.
                return None;
            }
            head_left -= n;
            String::from_utf8(buf).ok()
        };
        let first = line(r)?;
        let mut parts = first.split_whitespace();
        let method = parts.next()?.to_string();
        let target = parts.next()?;
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let mut headers = Vec::new();
        loop {
            let l = line(r)?;
            let l = l.trim_end_matches(['\r', '\n']);
            if l.is_empty() {
                break;
            }
            if headers.len() == MAX_HEADERS {
                return None;
            }
            if let Some((k, v)) = l.split_once(':') {
                headers.push((k.trim().to_string(), v.trim().to_string()));
            }
        }
        Some(Request {
            method,
            path: path.to_string(),
            query: query.to_string(),
            headers,
            body: Vec::new(),
        })
    }

    /// And its body, of up to `max` bytes.
    pub fn body(&mut self, req: &mut Request, max: usize) -> Option<()> {
        let len: usize = match req.header("content-length") {
            Some(v) => v.parse().ok()?,
            None => 0,
        };
        if len > max {
            return None;
        }
        req.body = vec![0; len];
        self.r.read_exact(&mut req.body).ok()
    }
}

/// End a connection whose last request may not have been read whole. Just
/// closing it then throws the answer away before the client has it.
pub fn part(mut sock: &TcpStream) {
    if sock.shutdown(std::net::Shutdown::Write).is_err() {
        return;
    }
    let start = Instant::now();
    let mut left = HEAD_MAX * 4;
    let mut buf = [0u8; 4096];
    while left > 0 && start.elapsed() < PART {
        let _ = sock.set_read_timeout(Some(PART));
        match sock.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => left = left.saturating_sub(n),
        }
    }
}

/// Reads from the socket with what's left of [`DEADLINE`] as the timeout.
struct Deadline<'a> {
    sock: &'a TcpStream,
    start: Instant,
}

impl Read for Deadline<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = DEADLINE.saturating_sub(self.start.elapsed());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.sock.set_read_timeout(Some(left))?;
        let mut sock: &TcpStream = self.sock;
        sock.read(buf)
    }
}

/// A whole response, then the connection closes.
pub fn respond(sock: &mut TcpStream, status: &str, kind: &str, body: &[u8]) {
    let _ = write_response(sock, status, kind, "Connection: close\r\n", body);
}

/// A whole response to one request of a [`Conn`]. With `stay`, the
/// connection can be used again; without, the client is told it can't, or
/// its next request would go to one that's closed. True if it stays open.
pub fn respond_and_stay(
    mut sock: &TcpStream,
    req: &Request,
    stay: bool,
    status: &str,
    kind: &str,
    body: &[u8],
) -> bool {
    let stay = stay && !req.last();
    let extra = if stay {
        "Connection: keep-alive\r\n"
    } else {
        "Connection: close\r\n"
    };
    write_response(&mut sock, status, kind, extra, body).is_ok() && stay
}

/// In one write: a small body on its own after the head would wait for the
/// other side to say it got that, which it puts off for 40 ms.
fn write_response(
    sock: &mut impl Write,
    status: &str,
    kind: &str,
    extra: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let mut out = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\n{extra}\r\n",
        body.len()
    )
    .into_bytes();
    out.extend_from_slice(body);
    sock.write_all(&out)
}

/// A listener and the thread that takes its connections. Dropping it sets
/// the `stop` it was started with and waits for the thread, so the port is
/// free again right after: starting anew on the same one used to fail with
/// "address in use".
pub struct Serving {
    stop: Arc<AtomicBool>,
    /// The thread wakes up when this goes.
    awake: Option<waiting::Awake>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Serving {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let Some(t) = self.thread.take() else { return };
        if let Some(a) = self.awake.take() {
            a.wake(&t);
        }
        let _ = t.join();
    }
}

/// Accept connections on `listener` for as long as what this gives is
/// kept, each on a thread of its own running `handle`, at most `max_conns`
/// at once. `stop` is for `handle` to see that it's over. `name` names the
/// threads.
pub fn serve(
    listener: TcpListener,
    stop: Arc<AtomicBool>,
    max_conns: usize,
    name: &str,
    handle: impl Fn(TcpStream, IpAddr) + Send + Sync + 'static,
) -> std::io::Result<Serving> {
    let (over, awake) = waiting::start(&listener)?;
    let handle = Arc::new(handle);
    let open = Arc::new(AtomicUsize::new(0));
    let conn_name = format!("{name}-conn");
    let thread = std::thread::Builder::new().name(name.to_string());
    let name = name.to_string();
    let accept = move || {
        while waiting::for_one(&listener, &over) {
            let (mut sock, peer) = match listener.accept() {
                // Nobody, but the knock that says it's over.
                Ok(_) if waiting::is_over(&over) => return,
                Ok(a) => a,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(e) => {
                    log::warn!("{name}: accept failed: {e}");
                    std::thread::sleep(ACCEPT_AGAIN);
                    continue;
                }
            };
            let _ = sock.set_nonblocking(false);
            if open.fetch_add(1, Ordering::AcqRel) >= max_conns {
                open.fetch_sub(1, Ordering::AcqRel);
                log::info!("{name}: turned {peer} away, {max_conns} connections open");
                respond(&mut sock, "503 Service Unavailable", "text/plain", b"busy");
                continue;
            }
            let (handle, open2) = (handle.clone(), open.clone());
            let spawned = std::thread::Builder::new()
                .name(conn_name.clone())
                .spawn(move || {
                    // Counted back down however handle ends.
                    let _done = Done(open2);
                    handle(sock, peer.ip());
                });
            if spawned.is_err() {
                open.fetch_sub(1, Ordering::AcqRel);
            }
        }
    };
    Ok(Serving {
        stop,
        awake: Some(awake),
        thread: Some(thread.spawn(accept)?),
    })
}

/// Waiting for a connection and for the end at once.
#[cfg(unix)]
mod waiting {
    use super::*;
    use rustix::event::{PollFd, PollFlags, poll};
    use std::io::{PipeReader, PipeWriter};

    pub type Over = PipeReader;
    /// Closing it is what wakes the thread.
    pub struct Awake(#[expect(dead_code, reason = "open for as long as it's kept")] PipeWriter);

    pub fn start(listener: &TcpListener) -> std::io::Result<(Over, Awake)> {
        // One that's gone again by the time it's taken mustn't leave the
        // thread waiting for the next.
        listener.set_nonblocking(true)?;
        let (over, awake) = std::io::pipe()?;
        Ok((over, Awake(awake)))
    }

    impl Awake {
        pub fn wake(self, _thread: &JoinHandle<()>) {}
    }

    /// Sleep until someone connects. False when it's over instead.
    pub fn for_one(listener: &TcpListener, over: &Over) -> bool {
        loop {
            let mut both = [
                PollFd::new(listener, PollFlags::IN),
                PollFd::new(over, PollFlags::IN),
            ];
            match poll(&mut both, None) {
                Ok(_) if !both[1].revents().is_empty() => return false,
                Ok(_) => return true,
                Err(rustix::io::Errno::INTR) => {}
                Err(e) => {
                    log::warn!("can't wait for connections: {e}");
                    std::thread::sleep(ACCEPT_AGAIN);
                }
            }
        }
    }

    pub fn is_over(_over: &Over) -> bool {
        false
    }
}

/// The same where a pipe can't be waited for together with a listener: the
/// thread sleeps in `accept`, and the end is a connection too, from here.
#[cfg(not(unix))]
mod waiting {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

    pub type Over = Arc<AtomicBool>;
    pub struct Awake {
        over: Over,
        at: SocketAddr,
    }

    /// How long the thread gets to notice.
    const NOTICE: Duration = Duration::from_secs(2);

    pub fn start(listener: &TcpListener) -> std::io::Result<(Over, Awake)> {
        let mut at = listener.local_addr()?;
        if at.ip().is_unspecified() {
            at.set_ip(match at.ip() {
                IpAddr::V4(_) => Ipv4Addr::LOCALHOST.into(),
                IpAddr::V6(_) => Ipv6Addr::LOCALHOST.into(),
            });
        }
        let over = Over::default();
        Ok((over.clone(), Awake { over, at }))
    }

    impl Awake {
        pub fn wake(self, thread: &JoinHandle<()>) {
            self.over.store(true, Ordering::Release);
            let until = Instant::now() + NOTICE;
            while !thread.is_finished() && Instant::now() < until {
                let _ = TcpStream::connect_timeout(&self.at, Duration::from_millis(200));
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    pub fn for_one(_listener: &TcpListener, over: &Over) -> bool {
        !is_over(over)
    }

    pub fn is_over(over: &Over) -> bool {
        over.load(Ordering::Acquire)
    }
}

struct Done(Arc<AtomicUsize>);

impl Drop for Done {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A connected pair: what the client writes, the server reads.
    fn pair() -> (TcpStream, TcpStream) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let (s, _) = l.accept().unwrap();
        (c, s)
    }

    #[test]
    fn reads_a_request_with_a_body() {
        let (mut c, s) = pair();
        c.write_all(b"POST /api/cmd?x=1 HTTP/1.1\r\nX-Code: 12\r\nContent-Length: 4\r\n\r\nbody")
            .unwrap();
        let r = read_request(&s, 64).unwrap();
        assert_eq!(r.method, "POST");
        assert_eq!(r.path, "/api/cmd");
        assert_eq!(r.header("x-code"), Some("12"));
        assert_eq!(r.body, b"body");
    }

    #[test]
    fn takes_one_request_after_another() {
        let (mut c, s) = pair();
        c.write_all(b"GET /a HTTP/1.1\r\n\r\nPOST /b HTTP/1.1\r\nContent-Length: 2\r\n\r\nhi")
            .unwrap();
        let stop = AtomicBool::new(false);
        let mut conn = Conn::new(&s);
        assert!(conn.wait(Duration::from_secs(1), &stop));
        assert_eq!(conn.head().unwrap().path, "/a");
        assert!(conn.wait(Duration::from_secs(1), &stop));
        let mut b = conn.head().unwrap();
        conn.body(&mut b, 64).unwrap();
        assert_eq!((b.path.as_str(), b.body.as_slice()), ("/b", &b"hi"[..]));
        // Nothing more comes.
        assert!(!conn.wait(Duration::from_millis(10), &stop));
        drop(c);
        assert!(!conn.wait(Duration::from_secs(5), &stop));
    }

    #[test]
    fn any_file_name_fits_in_a_query() {
        let name = b"/music/Bj\xf6rk & co/100% = \"Yes\"?.flac";
        let (mut c, s) = pair();
        c.write_all(
            format!(
                "GET /art?size=9&path={} HTTP/1.1\r\n\r\n",
                percent_encode(name)
            )
            .as_bytes(),
        )
        .unwrap();
        let r = read_request(&s, 0).unwrap();
        assert_eq!(r.param("path").unwrap(), name);
        assert_eq!(r.param("size").unwrap(), b"9");
        assert_eq!(r.param("nope"), None);
    }

    #[test]
    fn refuses_a_head_without_end_and_a_big_body() {
        let (mut c, s) = pair();
        let junk = vec![b'a'; HEAD_MAX + 10];
        c.write_all(b"GET /").unwrap();
        c.write_all(&junk).unwrap();
        assert!(read_request(&s, 64).is_none());

        let (mut c, s) = pair();
        c.write_all(b"POST / HTTP/1.1\r\nContent-Length: 1000\r\n\r\n")
            .unwrap();
        assert!(read_request(&s, 64).is_none());
    }

    #[test]
    fn caps_connections() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let serving = serve(l, Arc::default(), 1, "test-http", |s, _| {
            // Hold the one slot until the client goes.
            let _ = (&s).read(&mut [0u8; 1]);
        })
        .unwrap();
        let first = TcpStream::connect(addr).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let mut second = TcpStream::connect(addr).unwrap();
        let mut got = String::new();
        second.read_to_string(&mut got).unwrap();
        assert!(got.starts_with("HTTP/1.1 503"), "{got}");
        drop(first);
        drop(serving);
    }

    /// Nobody waits for a look at the listener now and then: not whoever
    /// connects, nor whoever ends it. And the port is free after.
    #[test]
    fn connections_and_the_end_are_noticed_at_once() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let serving = serve(l, stop.clone(), 4, "test-http", |mut s, _| {
            respond(&mut s, "200 OK", "text/plain", b"hi");
        })
        .unwrap();
        let start = Instant::now();
        for _ in 0..40 {
            let mut c = TcpStream::connect(addr).unwrap();
            let mut got = String::new();
            c.read_to_string(&mut got).unwrap();
            assert!(got.ends_with("hi"), "{got}");
        }
        drop(serving);
        assert!(start.elapsed() < Duration::from_secs(1), "{start:?}");
        assert!(stop.load(Ordering::Relaxed));
        TcpListener::bind(addr).expect("the port is free");
    }
}
