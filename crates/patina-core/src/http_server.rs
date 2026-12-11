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
/// Headers past this many are a client up to no good.
const MAX_HEADERS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    /// The path, with the query string cut off.
    pub path: String,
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
}

/// Read one request from `sock`, taking a body of up to `body_max`
/// bytes. None for anything malformed, too big or too slow.
pub fn read_request(sock: &TcpStream, body_max: usize) -> Option<Request> {
    let start = Instant::now();
    let mut r = BufReader::new(Deadline { sock, start });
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
    let first = line(&mut r)?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.split('?').next()?.to_string();
    let mut headers = Vec::new();
    loop {
        let l = line(&mut r)?;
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
    let mut req = Request {
        method,
        path,
        headers,
        body: Vec::new(),
    };
    let len: usize = match req.header("content-length") {
        Some(v) => v.parse().ok()?,
        None => 0,
    };
    if len > body_max {
        return None;
    }
    req.body = vec![0; len];
    r.read_exact(&mut req.body).ok()?;
    Some(req)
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
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = sock.write_all(head.as_bytes());
    let _ = sock.write_all(body);
}

/// Accept connections on `listener` until `stop` is set, each on a thread
/// of its own running `handle`, at most `max_conns` at once. The listener
/// must be non-blocking. `name` names the threads.
pub fn serve(
    listener: TcpListener,
    stop: Arc<AtomicBool>,
    max_conns: usize,
    name: &str,
    handle: impl Fn(TcpStream, IpAddr) + Send + Sync + 'static,
) -> std::io::Result<JoinHandle<()>> {
    let handle = Arc::new(handle);
    let open = Arc::new(AtomicUsize::new(0));
    let conn_name = format!("{name}-conn");
    let name = name.to_string();
    std::thread::Builder::new()
        .name(name.clone())
        .spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut sock, peer)) => {
                        let _ = sock.set_nonblocking(false);
                        if open.fetch_add(1, Ordering::AcqRel) >= max_conns {
                            open.fetch_sub(1, Ordering::AcqRel);
                            log::info!("{name}: turned {peer} away, {max_conns} connections open");
                            respond(&mut sock, "503 Service Unavailable", "text/plain", b"busy");
                            continue;
                        }
                        let (handle, open2) = (handle.clone(), open.clone());
                        let spawned =
                            std::thread::Builder::new()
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
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    Err(e) => {
                        log::warn!("{name}: accept failed: {e}");
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
            }
        })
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
        l.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let t = serve(l, stop.clone(), 1, "test-http", |s, _| {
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
        stop.store(true, Ordering::Relaxed);
        t.join().unwrap();
    }
}
