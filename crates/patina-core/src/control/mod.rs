//! Remote control over the local network: PatinaPlayer on a phone (or
//! another computer) driving this one, all of it. Its library, its queue
//! and its settings show in the other one's own window or terminal, and
//! everything done there is done here.
//!
//! The player being controlled runs a [`Server`]: a small HTTP server
//! speaking JSON, off until you turn it on, and only for whoever gives
//! its code. It announces itself with mDNS (`_patinaplayer._tcp`), so the
//! other side can list it without typing an address. The other side is a
//! [`Client`], and a [`link::Link`] keeps one going while a front end
//! shows the player at the other end.
//!
//! - `GET /api/hello`: who's there, and which [`API`] it speaks.
//! - `POST /api/pair`: agree on a key, by way of the code.
//! - `POST /api/sealed`: any of the rest, encrypted, and so is its answer.
//!
//! What goes inside that, as "METHOD /path", a line break and the body:
//!
//! - `POST /api/cmd`: do one thing. The body is a [`Cmd`]:
//!   `{"cmd":"next"}`. With a [`Sync`] under `sync`, the answer is a
//!   [`Reply`]: what it gave back, and what's new since.
//! - `POST /api/state`: just what's new. The body is a [`Sync`].
//! - `GET /api/state`, `GET /api/queue`: what's playing and coming up, in
//!   short, for anything that doesn't show the whole app.
//! - `GET /api/art`: the cover of what's playing, or with `kind`, `path`
//!   and `size`, any other. `POST /api/art` saves one.
//! - `GET /api/scope`: the sound going out, for a visualizer.
//!
//! What the messages mean to the app is in [`crate::browse::far`].
//!
//! The code itself never crosses the network, and nothing but who's there
//! goes unencrypted: see [`sealed`].

pub mod link;
pub mod sealed;
pub mod wire;

use crate::locks::LockExt;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use serde::{Deserialize, Serialize};

use self::sealed::{End, Keys, Pairing};
use crate::PlayState;
use crate::audio::scope::{Scope, Sound};
use crate::browse::covers::CoverTarget;
pub use crate::browse::far::{Cmd, Reply, Sync};
use crate::http_server::{self, Conn, Request, percent_encode};
use crate::player::Player;
use crate::queue::Repeat;
use crate::track::MediaKind;

/// The version of the commands and answers. It goes up whenever one
/// changes shape, and controlling a whole app takes the same one at both
/// ends: two that don't match say so, rather than half work. 1, which
/// didn't say, had only what `GET /api/state` shows. 3 is encrypted.
pub const API: u32 = 3;

const SERVICE: &str = "_patinaplayer._tcp.local.";
/// The most of the queue the other side gets: around the song playing.
const QUEUE_BACK: usize = 20;
const QUEUE_AHEAD: usize = 280;

/// What's playing, as the other side shows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// The controlled player's name: its machine's.
    pub name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// "playing", "paused" or "stopped".
    pub state: String,
    pub position_ms: u64,
    /// 0 for a live stream.
    pub duration_ms: u64,
    /// Slider position, 0 to 1.
    pub volume: f64,
    pub muted: bool,
    pub shuffle: bool,
    /// "off", "all" or "one".
    pub repeat: String,
    /// Hearted, not, or can't be.
    pub loved: Option<bool>,
    pub live: bool,
    /// Changes when the cover does; empty with none.
    pub art: String,
    /// Changes when the queue does.
    pub queue: u64,
    pub current: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QueueItem {
    pub id: u64,
    pub title: String,
    pub artist: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Queue {
    pub current: Option<u64>,
    pub items: Vec<QueueItem>,
}

/// Who's there.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    pub app: String,
    pub name: String,
    #[serde(default)]
    pub api: u32,
}

/// Both ends of `POST /api/pair`: half a key each, as hex, and with the
/// answer, what to call the pairing from then on.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Pair {
    share: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    session: String,
}

/// A command as it's sent: on its own, or with what the controller has
/// already, for the answer to say what's new.
#[derive(Debug, Serialize, Deserialize)]
struct Order {
    #[serde(flatten)]
    cmd: Cmd,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sync: Option<Sync>,
}

/// Something for the app to do, on its own thread.
pub struct Ask {
    pub cmd: Option<Cmd>,
    /// What to answer, and where to.
    pub sync: Option<(Sync, Sender<Reply>)>,
}

/// Rouses the app when there's something for it in [`App::asks`]. A front
/// end that only looks now and then sets one, so a click on the
/// controller doesn't wait for that.
#[derive(Clone, Default)]
pub struct Waker(Arc<Mutex<Option<Rouse>>>);

type Rouse = Box<dyn Fn() + Send>;

impl Waker {
    pub fn set(&self, f: impl Fn() + Send + 'static) {
        *self.0.locked() = Some(Box::new(f));
    }

    fn wake(&self) {
        if let Some(f) = &*self.0.locked() {
            f();
        }
    }
}

/// What the server needs of the app it lets others control.
#[derive(Clone)]
pub struct App {
    /// Takes what the player can't do by itself.
    pub asks: Sender<Ask>,
    pub waker: Waker,
    /// The playing song's heart, kept up to date by the browser.
    pub loved: Arc<Mutex<Option<bool>>>,
    /// The library's file, for artists' pictures.
    pub library: PathBuf,
}

/// Which picture to fetch: a song's, a folder's or an artist's.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Picture {
    Track(PathBuf),
    Dir(PathBuf),
    Artist(String),
}

/// This machine's name, for the other side's list.
pub fn machine_name() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s != "localhost")
        .unwrap_or_else(|| {
            if cfg!(target_os = "android") {
                "Android phone".into()
            } else {
                "PatinaPlayer".into()
            }
        })
}

/// How many digits a new code has.
pub const CODE_DIGITS: usize = 8;

/// A fresh code. Codes saved before (six digits) still work.
pub fn new_code() -> String {
    crate::random::digits(CODE_DIGITS)
}

// ----- The server -----

/// Wrong codes from one address lately: after too many, that address
/// waits a minute. Kept per address, so someone guessing can't lock out
/// the phone that has the right code.
struct Guard {
    misses: u32,
    since: Instant,
}

/// Someone who paired, and may or may not have had the right code.
struct Session {
    keys: Arc<Keys>,
    ip: IpAddr,
    standing: Standing,
    last: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Standing {
    /// Nothing came yet that shows the code was right.
    New,
    /// The one message that gets to show it is being looked at.
    Trying,
    Proved,
}

/// Wrong codes one address gets in a minute.
const MAX_MISSES: u32 = 10;
/// Connections at once. A controller showing the whole app keeps a few
/// open: one for commands, one for news and some for covers.
const MAX_CONNS: usize = 32;
/// The biggest body: a cover someone picked, or a long list of songs for
/// a playlist. Only taken from whoever has the code.
const BODY_MAX: usize = 48 << 20;
/// The biggest from anyone else: half a key, or the message that shows
/// they have it.
const STRANGER_MAX: usize = 1024;
/// Pairings kept. A controller has one.
const MAX_SESSIONS: usize = 64;
/// How long one is kept after its last message. The controller pairs
/// again by itself if it comes back later.
const SESSION: Duration = Duration::from_secs(600);
/// How long to wait for a pairing's first message.
const FIRST: Duration = Duration::from_secs(20);
/// Answers at least this big are squeezed: a list of a few hundred songs.
/// Less is a packet or two either way.
const SQUEEZE: usize = 16 * 1024;
/// How long a connection stays open with nothing asked.
const IDLE: Duration = Duration::from_secs(20);
/// How long the app gets to answer.
const ANSWER: Duration = Duration::from_secs(20);
/// How long writing an answer may be stuck.
const WRITE: Duration = Duration::from_secs(20);

struct ServerCtx {
    player: Player,
    /// Behind a lock so a new code takes effect without a restart.
    code: Mutex<String>,
    name: String,
    app: App,
    stop: Arc<AtomicBool>,
    guards: Mutex<HashMap<IpAddr, Guard>>,
    sessions: Mutex<HashMap<String, Session>>,
}

impl ServerCtx {
    /// True if `ip` may try a code now. It counts as a wrong one until
    /// [`Self::proved`]: someone guessing doesn't say how it went.
    fn may_try(&self, ip: IpAddr) -> bool {
        let mut g = self.guards.locked();
        g.retain(|_, v| v.since.elapsed() <= Duration::from_secs(60));
        let v = g.entry(ip).or_insert(Guard {
            misses: 0,
            since: Instant::now(),
        });
        let may = v.misses < MAX_MISSES;
        v.misses += u32::from(may);
        may
    }

    /// The pairings, without the ones that have been quiet too long.
    fn sessions(&self) -> MutexGuard<'_, HashMap<String, Session>> {
        let mut all = self.sessions.locked();
        all.retain(|_, s| {
            let long = match s.standing {
                Standing::Proved => SESSION,
                _ => FIRST,
            };
            s.last.elapsed() < long
        });
        all
    }

    /// Keep a new pairing.
    fn admit(&self, id: String, keys: Keys, ip: IpAddr) {
        let mut all = self.sessions();
        while all.len() >= MAX_SESSIONS {
            // Whoever is only guessing goes before a real controller.
            let least = all.iter().min_by_key(|(_, s)| (s.standing, s.last));
            let Some(id) = least.map(|(id, _)| id.clone()) else {
                break;
            };
            all.remove(&id);
        }
        all.insert(
            id,
            Session {
                keys: Arc::new(keys),
                ip,
                standing: Standing::New,
                last: Instant::now(),
            },
        );
    }

    /// The keys of pairing `id`, and whether it's known to have had the
    /// code. One that isn't gets a single message to show it: with more,
    /// each could try another code.
    fn session(&self, id: &str) -> Option<(Arc<Keys>, bool)> {
        let mut all = self.sessions();
        let s = all.get_mut(id)?;
        let proved = match s.standing {
            Standing::New => {
                s.standing = Standing::Trying;
                false
            }
            Standing::Trying => return None,
            Standing::Proved => true,
        };
        Some((s.keys.clone(), proved))
    }

    /// A message of pairing `id` opened, so it had the right code.
    fn proved(&self, id: &str) {
        let mut all = self.sessions.locked();
        // Not there if the code changed just now, and then it stays out.
        let Some(s) = all.get_mut(id) else { return };
        s.last = Instant::now();
        if s.standing != Standing::Proved {
            s.standing = Standing::Proved;
            if let Some(v) = self.guards.locked().get_mut(&s.ip) {
                v.misses = v.misses.saturating_sub(1);
            }
        }
    }

    /// Hand the app something to do.
    fn tell(&self, ask: Ask) {
        let _ = self.app.asks.send(ask);
        self.app.waker.wake();
    }

    /// The same, and wait for its answer.
    fn ask(&self, cmd: Option<Cmd>, sync: Sync) -> Option<Reply> {
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.tell(Ask {
            cmd,
            sync: Some((sync, tx)),
        });
        rx.recv_timeout(ANSWER).ok()
    }
}

/// Lets other players control this one. Stops when dropped.
pub struct Server {
    stop: Arc<AtomicBool>,
    port: u16,
    mdns: Option<(mdns_sd::ServiceDaemon, String)>,
    ctx: Arc<ServerCtx>,
    /// The accept loop. Dropping the server waits for it, so the port is
    /// free again by the time `drop` returns.
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    /// Listen on `port` (0 for any free one) on every address, and say so
    /// on the network.
    pub fn start(player: Player, port: u16, code: &str, app: App) -> std::io::Result<Server> {
        let listener = TcpListener::bind(("0.0.0.0", port))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let name = machine_name();
        let ctx = Arc::new(ServerCtx {
            player,
            code: Mutex::new(code.to_string()),
            name: name.clone(),
            app,
            stop: stop.clone(),
            guards: Mutex::default(),
            sessions: Mutex::default(),
        });
        let ctx2 = ctx.clone();
        let thread = http_server::serve(
            listener,
            stop.clone(),
            MAX_CONNS,
            "patina-remote",
            move |sock, ip| handle(sock, ip, &ctx2),
        )?;
        let mdns = advertise(&name, port);
        log::info!("remote control: listening on port {port}");
        Ok(Server {
            stop,
            port,
            mdns,
            ctx,
            thread: Some(thread),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Swap the code. Whoever had the old one gets turned away from the
    /// next request on.
    pub fn set_code(&self, code: &str) {
        let mut now = self.ctx.code.locked();
        *now = code.to_string();
        // With the code still locked: nobody finishes pairing with the
        // old one after this.
        self.ctx.sessions.locked().clear();
        self.ctx.guards.locked().clear();
    }
}

fn advertise(name: &str, port: u16) -> Option<(mdns_sd::ServiceDaemon, String)> {
    let daemon = mdns_sd::ServiceDaemon::new().ok()?;
    let host = format!(
        "{}.local.",
        name.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
    );
    let info = mdns_sd::ServiceInfo::new(SERVICE, name, &host, "", port, &[("name", name)][..])
        .ok()?
        .enable_addr_auto();
    let full = info.get_fullname().to_string();
    match daemon.register(info) {
        Ok(()) => Some((daemon, full)),
        Err(e) => {
            log::info!("remote control: can't announce it on the network: {e}");
            let _ = daemon.shutdown();
            None
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // The loop checks the flag every 50 ms and drops the listener when
        // it leaves. Without waiting, starting a new server on the same
        // port right after this fails with "address in use".
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if let Some((d, full)) = self.mdns.take() {
            let _ = d.unregister(&full);
            let _ = d.shutdown();
        }
    }
}

/// What to answer: the status line, the kind, and the body.
type Answer = (&'static str, &'static str, Vec<u8>);

fn json<T: Serialize>(v: &T) -> Answer {
    match serde_json::to_vec(v) {
        Ok(body) => ("200 OK", "application/json", body),
        Err(e) => {
            log::error!("remote control: can't say something: {e}");
            text("500 Internal Server Error", "it can't be said")
        }
    }
}

fn text(status: &'static str, why: impl Into<String>) -> Answer {
    (status, "text/plain", why.into().into_bytes())
}

fn handle(sock: TcpStream, ip: IpAddr, ctx: &ServerCtx) {
    let _ = sock.set_nodelay(true);
    let _ = sock.set_write_timeout(Some(WRITE));
    let mut conn = Conn::new(&sock);
    while conn.wait(IDLE, &ctx.stop) {
        let Some(mut req) = conn.head() else { return };
        let answer = match req.path.as_str() {
            // Who's there: no code needed, so a list can show the name.
            "/api/hello" => Err(json(&hello(ctx))),
            "/api/pair" => {
                if conn.body(&mut req, STRANGER_MAX).is_none() {
                    return;
                }
                pair(&req, ip, ctx)
            }
            // Looked up each time: a connection that was let in stops
            // working the moment the code changes or remote control goes
            // off.
            "/api/sealed" => {
                let id = req.header("x-session").unwrap_or_default().to_string();
                match ctx.session(&id) {
                    None => Err(text("410 Gone", "pair again")),
                    Some((keys, proved)) => {
                        let max = if proved { BODY_MAX } else { STRANGER_MAX };
                        if conn.body(&mut req, max).is_none() {
                            return;
                        }
                        unseal(std::mem::take(&mut req.body), &id, &keys, proved, ctx)
                    }
                }
            }
            // A PatinaPlayer from before the encryption.
            _ => Err(text(
                "426 Upgrade Required",
                "update the PatinaPlayer you're controlling this one with",
            )),
        };
        let stay = answer.is_ok();
        let (status, kind, body) = answer.unwrap_or_else(|no| no);
        if !http_server::respond_and_stay(&sock, &req, stay, status, kind, &body) {
            return http_server::part(&sock);
        }
    }
}

fn hello(ctx: &ServerCtx) -> Hello {
    Hello {
        app: "PatinaPlayer".into(),
        name: ctx.name.clone(),
        api: API,
    }
}

/// Agree on a key with someone who may have the code. An error ends the
/// connection, here and in [`unseal`].
fn pair(req: &Request, ip: IpAddr, ctx: &ServerCtx) -> Result<Answer, Answer> {
    if !ctx.may_try(ip) {
        return Err(text("429 Too Many Requests", "wait a minute"));
    }
    let bad = || text("400 Bad Request", "that isn't half a key");
    let ask: Pair = serde_json::from_slice(&req.body).map_err(|_| bad())?;
    let theirs = hex::decode(ask.share).map_err(|_| bad())?;
    // Held until it's on the list, which a new code clears.
    let code = ctx.code.locked();
    let (half, ours) = Pairing::start(End::Player, &code);
    let keys = half.finish(&theirs).ok_or_else(bad)?;
    let session = crate::random::hex::<16>();
    ctx.admit(session.clone(), keys, ip);
    Ok(json(&Pair {
        share: hex::encode(ours),
        session,
    }))
}

/// Do what an encrypted message asks, and encrypt the answer.
fn unseal(
    body: Vec<u8>,
    id: &str,
    keys: &Keys,
    proved: bool,
    ctx: &ServerCtx,
) -> Result<Answer, Answer> {
    let Some((n, said)) = keys.hear(body) else {
        if proved {
            // Changed on the way, or sent a second time. Whoever paired is
            // still welcome.
            return Err(text("400 Bad Request", "that can't be read"));
        }
        ctx.sessions.locked().remove(id);
        std::thread::sleep(Duration::from_millis(500));
        return Err(text("401 Unauthorized", WRONG_CODE));
    };
    ctx.proved(id);
    let (status, kind, body) = match unpack_request(said) {
        Some(req) => route(&req, ctx),
        None => text("400 Bad Request", ""),
    };
    match keys.reply(n, pack_answer(status, kind, body)) {
        Some(sealed) => Ok(("200 OK", SEALED, sealed)),
        None => Err(text("500 Internal Server Error", "it can't be encrypted")),
    }
}

/// The kind of anything encrypted.
const SEALED: &str = "application/octet-stream";

/// A request as it goes inside: "POST /api/cmd", a line break, the body.
fn pack_request(what: &str, body: &[u8]) -> Vec<u8> {
    [what.as_bytes(), b"\n", body].concat()
}

fn unpack_request(said: Vec<u8>) -> Option<Request> {
    let (what, body) = first_line(said)?;
    let (method, target) = what.split_once(' ')?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    Some(Request {
        method: method.into(),
        path: path.into(),
        query: query.into(),
        headers: Vec::new(),
        body,
    })
}

/// An answer as it goes inside: "200" or "200 gzip", a line break, the
/// body. Squeezed before it's encrypted, since nothing is left to squeeze
/// after.
fn pack_answer(status: &str, kind: &str, body: Vec<u8>) -> Vec<u8> {
    let status = status.split(' ').next().unwrap_or_default();
    let small = (body.len() >= SQUEEZE && !kind.starts_with("image/"))
        .then(|| squeeze(&body))
        .flatten();
    match small {
        Some(b) => [status.as_bytes(), b" gzip\n", &b].concat(),
        None => [status.as_bytes(), b"\n", &body].concat(),
    }
}

fn unpack_answer(said: Vec<u8>) -> Option<(u16, Vec<u8>)> {
    let (status, body) = first_line(said)?;
    match status.split_once(' ') {
        Some((s, "gzip")) => Some((s.parse().ok()?, unsqueeze(&body)?)),
        Some(_) => None,
        None => Some((status.parse().ok()?, body)),
    }
}

/// The first line, and what's after it.
fn first_line(mut said: Vec<u8>) -> Option<(String, Vec<u8>)> {
    let end = said.iter().position(|&b| b == b'\n')?;
    let rest = said.split_off(end + 1);
    said.truncate(end);
    Some((String::from_utf8(said).ok()?, rest))
}

fn squeeze(body: &[u8]) -> Option<Vec<u8>> {
    let out = Vec::with_capacity(body.len() / 6);
    let mut z = flate2::write::GzEncoder::new(out, flate2::Compression::fast());
    z.write_all(body).ok()?;
    z.finish().ok()
}

fn unsqueeze(small: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(small)
        .take(ANSWER_MAX as u64 + 1)
        .read_to_end(&mut out)
        .ok()?;
    (out.len() <= ANSWER_MAX).then_some(out)
}

fn route(req: &Request, ctx: &ServerCtx) -> Answer {
    let reply = |r: Option<Reply>| match r {
        Some(r) => json(&r),
        None => text("503 Service Unavailable", "the app is busy"),
    };
    let bad = |e: serde_json::Error| text("400 Bad Request", e.to_string());
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/hello") => json(&hello(ctx)),
        ("GET", "/api/state") => json(&state(ctx)),
        ("GET", "/api/queue") => json(&queue(&ctx.player)),
        ("POST", "/api/state") => match serde_json::from_slice::<Sync>(&req.body) {
            Ok(sync) => reply(ctx.ask(None, sync)),
            Err(e) => bad(e),
        },
        ("POST", "/api/cmd") => {
            let Order { cmd, sync } = match serde_json::from_slice(&req.body) {
                Ok(o) => o,
                Err(e) => return bad(e),
            };
            // Play, pause and skip don't wait for the app, which may be
            // in the middle of reading a long list.
            let cmd = match cmd.direct() {
                Some(c) => {
                    ctx.player.send(c);
                    None
                }
                None => Some(cmd),
            };
            if let Some(sync) = sync {
                return reply(ctx.ask(cmd, sync));
            }
            if cmd.is_some() {
                ctx.tell(Ask { cmd, sync: None });
            }
            json(&serde_json::json!({ "ok": true }))
        }
        ("GET", "/api/art") => match art_file(req, ctx) {
            Some((bytes, kind)) => ("200 OK", kind, bytes),
            None => text("404 Not Found", ""),
        },
        ("POST", "/api/art") => {
            let target = req.param("target").unwrap_or_default();
            match serde_json::from_slice::<CoverTarget>(&target) {
                Ok(t) => json(&t.save(&req.body)),
                Err(e) => bad(e),
            }
        }
        ("GET", "/api/scope") => (
            "200 OK",
            "application/octet-stream",
            sound(req, ctx.player.scope()),
        ),
        _ => text("404 Not Found", ""),
    }
}

fn state(ctx: &ServerCtx) -> State {
    let p = &ctx.player;
    let snap = p.snapshot();
    let q = p.queue();
    let (title, artist, album, art) = match &snap.track {
        Some(t) => {
            let title = match (&snap.live_title, t.kind) {
                (Some(lt), MediaKind::Radio) if !lt.trim().is_empty() => lt.clone(),
                _ => t.display_title(),
            };
            let art = if t.path.as_os_str().is_empty() {
                String::new()
            } else {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                t.path.hash(&mut h);
                format!("{:016x}", h.finish())
            };
            (
                title,
                t.artist.clone().unwrap_or_default(),
                t.album.clone().unwrap_or_default(),
                art,
            )
        }
        None => Default::default(),
    };
    State {
        name: ctx.name.clone(),
        title,
        artist,
        album,
        state: match snap.state {
            PlayState::Playing => "playing",
            PlayState::Paused => "paused",
            PlayState::Stopped => "stopped",
        }
        .into(),
        position_ms: snap.position.as_millis() as u64,
        duration_ms: if snap.live {
            0
        } else {
            snap.duration.map_or(0, |d| d.as_millis() as u64)
        },
        volume: snap.volume,
        muted: snap.muted,
        shuffle: snap.shuffle,
        repeat: match snap.repeat {
            Repeat::Off => "off",
            Repeat::All => "all",
            Repeat::One => "one",
        }
        .into(),
        loved: *ctx.app.loved.locked(),
        live: snap.live,
        art,
        queue: q.version,
        current: snap.current,
    }
}

fn queue(p: &Player) -> Queue {
    let current = p.snapshot().current;
    let q = p.queue();
    let order = q.play_order();
    let at = current.and_then(|c| q.position(c)).unwrap_or(0);
    let from = at.saturating_sub(QUEUE_BACK);
    let to = (at + QUEUE_AHEAD + 1).min(order.len());
    Queue {
        current,
        items: order[from.min(to)..to]
            .iter()
            .filter_map(|&id| q.get(id))
            .map(|e| QueueItem {
                id: e.id,
                title: e.info.display_title(),
                artist: e.info.artist.clone().unwrap_or_default(),
            })
            .collect(),
    }
}

/// The cover asked for, or with nothing asked for, the one of what's
/// playing.
fn art_file(req: &Request, ctx: &ServerCtx) -> Option<(Vec<u8>, &'static str)> {
    use std::os::unix::ffi::OsStringExt;
    let size = req
        .param("size")
        .and_then(|s| String::from_utf8(s).ok()?.parse().ok())
        .unwrap_or(600u32)
        .clamp(32, 1200);
    let name = req.param("path");
    let path = || {
        let p = PathBuf::from(std::ffi::OsString::from_vec(name.clone()?));
        (!p.as_os_str().is_empty()).then_some(p)
    };
    let f = match req.param("kind").as_deref() {
        Some(b"track") => crate::art::cached_file(&path()?, size)?,
        Some(b"dir") => crate::art::cached_dir_file(&path()?, size)?,
        Some(b"artist") => {
            let lib = crate::library::Library::open(&ctx.app.library).ok()?;
            let name = String::from_utf8(name?).ok()?;
            crate::artist_art::cached_file(&lib, &name, size)?
        }
        Some(_) => return None,
        None => {
            let t = ctx.player.snapshot().track?;
            if t.path.as_os_str().is_empty() {
                return None;
            }
            crate::art::cached_file(&t.path, size)?
        }
    };
    let kind = match f.extension().and_then(|e| e.to_str()) {
        Some("png") => "image/png",
        _ => "image/jpeg",
    };
    Some((std::fs::read(f).ok()?, kind))
}

/// The sound that went out since the sample the other side has up to, for
/// its visualizer: where these start, how old the newest are, their rate,
/// and then the samples, all little end first.
fn sound(req: &Request, scope: &Scope) -> Vec<u8> {
    let from = req
        .param("from")
        .and_then(|s| String::from_utf8(s).ok()?.parse::<u64>().ok())
        .unwrap_or(0);
    scope.watch(Duration::from_secs(2));
    scope.since(from).to_bytes()
}

// ----- The client -----

/// A player on the network that can be controlled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    /// "host:port".
    pub addr: String,
}

/// Players that announced themselves within `wait`.
pub fn discover(wait: Duration) -> Vec<Found> {
    let Ok(daemon) = mdns_sd::ServiceDaemon::new() else {
        return Vec::new();
    };
    let Ok(rx) = daemon.browse(SERVICE) else {
        let _ = daemon.shutdown();
        return Vec::new();
    };
    let deadline = Instant::now() + wait;
    let mut out: Vec<Found> = Vec::new();
    let me = machine_name();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match rx.recv_timeout(left) {
            Ok(mdns_sd::ServiceEvent::ServiceResolved(s)) => {
                let Some(ip) = s.get_addresses_v4().into_iter().next() else {
                    continue;
                };
                let name = s
                    .get_property_val_str("name")
                    .map(str::to_string)
                    .unwrap_or_else(|| s.host.trim_end_matches(".local.").to_string());
                let addr = format!("{ip}:{}", s.port);
                if name != me && !out.iter().any(|f| f.addr == addr) {
                    out.push(Found { name, addr });
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let _ = daemon.stop_browse(SERVICE);
    let _ = daemon.shutdown();
    out
}

/// What the server says to the wrong code.
pub const WRONG_CODE: &str = "wrong code";
/// The biggest answer: a queue and a list of 100,000 songs each, with room
/// to spare.
const ANSWER_MAX: usize = 512 << 20;

/// How long an answer may take, unless it's known to be a slow one.
const PROMPT: Duration = Duration::from_secs(4);
/// For a picture, which may have to come from a music server first.
const PICTURE: Duration = Duration::from_secs(20);
/// For sending one.
const UPLOAD: Duration = Duration::from_secs(60);

/// Talks to a [`Server`]. Clones share one pairing.
#[derive(Clone)]
pub struct Client {
    base: String,
    code: String,
    http: reqwest::blocking::Client,
    line: Arc<Mutex<Option<Arc<Line>>>>,
}

/// A pairing, from the controller's end.
struct Line {
    session: String,
    keys: Keys,
}

impl Client {
    /// `addr` is "host" or "host:port".
    pub fn new(addr: &str, code: &str) -> Result<Client, String> {
        let addr = addr.trim();
        let addr = if addr
            .rsplit_once(':')
            .is_some_and(|(_, p)| p.parse::<u16>().is_ok())
        {
            addr.to_string()
        } else {
            format!("{addr}:{}", crate::config::REMOTE_PORT)
        };
        let http = crate::net::client_builder()
            .timeout(PROMPT)
            .connect_timeout(Duration::from_secs(3))
            // Let go of a connection before the server does, rather than
            // finding out it's closed by using it.
            .pool_idle_timeout(IDLE / 2)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Client {
            base: format!("http://{addr}"),
            code: code.trim().to_string(),
            http,
            line: Arc::default(),
        })
    }

    /// "host:port", as given to [`Client::new`].
    pub fn addr(&self) -> &str {
        self.base.trim_start_matches("http://")
    }

    /// Use another code from now on. Clones made before keep the old one,
    /// and its pairing.
    fn set_code(&mut self, code: &str) {
        self.code = code.trim().to_string();
        self.line = Arc::default();
    }

    /// Send it, and take up to `max` bytes of answer. None if the other
    /// end doesn't know the pairing any more.
    fn fetch(
        &self,
        r: reqwest::blocking::RequestBuilder,
        max: usize,
    ) -> Result<Option<Vec<u8>>, String> {
        let r = r
            .send()
            .map_err(|e| format!("can't reach {}: {}", self.addr(), root_cause(&e)))?;
        if r.status() == reqwest::StatusCode::GONE {
            return Ok(None);
        }
        check(r.status().as_u16())?;
        let body = crate::net::read_body(r, max).map_err(|e| e.to_string())?;
        Ok(Some(body))
    }

    /// Who's there. Needs no code.
    pub fn hello(&self) -> Result<Hello, String> {
        let r = self.http.get(format!("{}/api/hello", self.base));
        let body = self.fetch(r, crate::net::BODY_JSON)?.unwrap_or_default();
        serde_json::from_slice(&body).map_err(|_| format!("{} isn't PatinaPlayer", self.addr()))
    }

    // ----- Encrypted -----

    /// The pairing in use, or a new one.
    fn line(&self) -> Result<Arc<Line>, String> {
        let mut line = self.line.locked();
        if let Some(l) = &*line {
            return Ok(l.clone());
        }
        let odd = || format!("{} can't be paired with", self.addr());
        let (half, ours) = Pairing::start(End::Controller, &self.code);
        let ask = Pair {
            share: hex::encode(ours),
            ..Default::default()
        };
        let r = self
            .http
            .post(format!("{}/api/pair", self.base))
            .header("Content-Type", "application/json")
            .body(serde_json::to_vec(&ask).map_err(|e| e.to_string())?);
        let body = self.fetch(r, STRANGER_MAX)?.ok_or_else(odd)?;
        let back: Pair = serde_json::from_slice(&body).map_err(|_| odd())?;
        let theirs = hex::decode(back.share).map_err(|_| odd())?;
        let l = Arc::new(Line {
            session: back.session,
            keys: half.finish(&theirs).ok_or_else(odd)?,
        });
        // Whether the codes were the same shows now, to both ends. Until
        // then this is a stranger, who gets nothing worth having.
        self.through(&l, "GET /api/hello", &[], PROMPT, STRANGER_MAX)?
            .ok_or_else(odd)?;
        *line = Some(l.clone());
        Ok(l)
    }

    /// Ask something by way of pairing `l`. None if the other end doesn't
    /// know that any more, and so did nothing.
    fn through(
        &self,
        l: &Line,
        what: &str,
        body: &[u8],
        patience: Duration,
        max: usize,
    ) -> Result<Option<(u16, Vec<u8>)>, String> {
        let (n, sealed) = l
            .keys
            .ask(pack_request(what, body))
            .ok_or("it can't be encrypted")?;
        let r = self
            .http
            .post(format!("{}/api/sealed", self.base))
            .header("X-Session", &l.session)
            .header("Content-Type", SEALED)
            .timeout(patience)
            .body(sealed);
        let Some(sealed) = self.fetch(r, max)? else {
            return Ok(None);
        };
        l.keys
            .answer(n, sealed)
            .and_then(unpack_answer)
            .map(Some)
            .ok_or_else(|| format!("what {} answered can't be read", self.addr()))
    }

    /// Ask something: "GET /api/state". The status and the body it gives.
    fn ask(&self, what: &str, body: &[u8], patience: Duration) -> Result<(u16, Vec<u8>), String> {
        let l = self.line()?;
        if let Some(a) = self.through(&l, what, body, patience, ANSWER_MAX)? {
            return Ok(a);
        }
        // It started again, or this end was quiet for long. Or it has a
        // new code, which pairing again finds out.
        {
            let mut line = self.line.locked();
            if line.as_ref().is_some_and(|now| Arc::ptr_eq(now, &l)) {
                *line = None;
            }
        }
        let l = self.line()?;
        self.through(&l, what, body, patience, ANSWER_MAX)?
            .ok_or_else(|| format!("{} keeps forgetting the pairing", self.addr()))
    }

    fn get(&self, path: &str) -> Result<Vec<u8>, String> {
        let (status, body) = self.ask(&format!("GET {path}"), &[], PROMPT)?;
        check(status).map(|()| body)
    }

    fn post(&self, path: &str, body: &[u8], patience: Duration) -> Result<Vec<u8>, String> {
        let (status, body) = self.ask(&format!("POST {path}"), body, patience)?;
        check(status).map(|()| body)
    }

    pub fn state(&self) -> Result<State, String> {
        read(&self.get("/api/state")?)
    }

    pub fn queue(&self) -> Result<Queue, String> {
        read(&self.get("/api/queue")?)
    }

    /// The cover of what's playing, if it has one.
    pub fn art(&self) -> Result<Option<Vec<u8>>, String> {
        self.image("/api/art")
    }

    fn image(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        let (status, body) = self.ask(&format!("GET {path}"), &[], PICTURE)?;
        if status == 404 {
            return Ok(None);
        }
        check(status).map(|()| Some(body))
    }

    pub fn send(&self, c: &Cmd) -> Result<(), String> {
        self.post("/api/cmd", &say(c)?, PROMPT).map(|_| ())
    }

    /// Do `cmd`, if there is one, and hear what's new since `sync`. Waits
    /// up to `patience` for that.
    pub fn sync(&self, cmd: Option<Cmd>, sync: Sync, patience: Duration) -> Result<Reply, String> {
        let body = match cmd {
            Some(cmd) => {
                let sync = Some(sync);
                self.post("/api/cmd", &say(&Order { cmd, sync })?, patience)
            }
            None => self.post("/api/state", &say(&sync)?, patience),
        }?;
        read(&body)
    }

    /// Any picture the other player has, `size` pixels square.
    pub fn picture(&self, p: &Picture, size: u32) -> Result<Option<Vec<u8>>, String> {
        use std::os::unix::ffi::OsStrExt;
        let name = |p: &Path| percent_encode(p.as_os_str().as_bytes());
        let (kind, name) = match p {
            Picture::Track(p) => ("track", name(p)),
            Picture::Dir(p) => ("dir", name(p)),
            Picture::Artist(n) => ("artist", percent_encode(n.as_bytes())),
        };
        self.image(&format!("/api/art?kind={kind}&size={size}&path={name}"))
    }

    /// The sound going out there, from sample `from` on.
    pub fn sound(&self, from: u64) -> Result<Sound, String> {
        let body = self.get(&format!("/api/scope?from={from}"))?;
        Sound::from_bytes(&body).ok_or_else(|| "that isn't sound".into())
    }

    /// Save a picture there, as an album's cover or an artist's picture.
    pub fn save_cover(&self, t: &CoverTarget, bytes: &[u8]) -> Result<crate::cover::Saved, String> {
        let target = percent_encode(&say(t)?);
        read::<Result<_, String>>(&self.post(
            &format!("/api/art?target={target}"),
            bytes,
            UPLOAD,
        )?)?
    }
}

fn say<T: Serialize>(v: &T) -> Result<Vec<u8>, String> {
    serde_json::to_vec(v).map_err(|e| e.to_string())
}

fn read<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, String> {
    serde_json::from_slice(body).map_err(|e| e.to_string())
}

fn check(status: u16) -> Result<(), String> {
    match status {
        200..=299 => Ok(()),
        401 => Err(WRONG_CODE.into()),
        429 => Err("too many wrong codes: wait a minute".into()),
        s => Err(format!("it answered {s}")),
    }
}

fn root_cause(e: &reqwest::Error) -> String {
    let mut src: &dyn std::error::Error = e;
    while let Some(s) = src.source() {
        src = s;
    }
    src.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The commands from before the whole app could be controlled mean
    /// what they did.
    #[test]
    fn commands_are_what_they_were() {
        use crate::Command;
        for (said, does) in [
            (r#"{"cmd":"toggle"}"#, Command::TogglePause),
            (r#"{"cmd":"next"}"#, Command::Next),
            (r#"{"cmd":"prev"}"#, Command::Back),
            (
                r#"{"cmd":"seek","ms":61000}"#,
                Command::Seek(Duration::from_secs(61)),
            ),
            (r#"{"cmd":"volume","value":0.5}"#, Command::SetVolume(0.5)),
            (r#"{"cmd":"volume","value":7}"#, Command::SetVolume(1.0)),
            (r#"{"cmd":"mute"}"#, Command::ToggleMute),
            (r#"{"cmd":"shuffle"}"#, Command::ToggleShuffle),
            (r#"{"cmd":"repeat"}"#, Command::CycleRepeat),
            (r#"{"cmd":"play_entry","id":7}"#, Command::PlayEntry(7)),
        ] {
            let c = serde_json::from_str::<Order>(said).unwrap();
            assert!(c.sync.is_none());
            let c = c.cmd.direct().unwrap();
            assert_eq!(format!("{c:?}"), format!("{does:?}"), "{said}");
        }
        // The heart is the app's to do.
        let c = serde_json::from_str::<Cmd>(r#"{"cmd":"love"}"#).unwrap();
        assert!(matches!(c, Cmd::Love {}) && c.direct().is_none());
    }

    #[test]
    fn a_command_reads_as_it_was_sent() {
        let o = Order {
            cmd: Cmd::SetSearch {
                q: "björk".to_string(),
            },
            sync: Some(Sync::default()),
        };
        let s = serde_json::to_string(&o).unwrap();
        assert!(s.starts_with(r#"{"cmd":"set_search","q":"björk""#), "{s}");
        let o: Order = serde_json::from_str(&s).unwrap();
        assert!(matches!(o.cmd, Cmd::SetSearch { q } if q == "björk"));
        assert!(o.sync.is_some());
    }

    #[test]
    fn what_goes_inside_comes_out() {
        let r = unpack_request(pack_request("POST /api/art?target=a%20b", b"\n\0\xff\n")).unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", "/api/art"));
        assert_eq!(r.param("target").unwrap(), b"a b");
        assert_eq!(r.body, b"\n\0\xff\n");

        let long = b"songs ".repeat(SQUEEZE);
        for (kind, squeezed) in [("application/json", true), ("image/png", false)] {
            for body in [&b""[..], b"\nx", &long] {
                let said = pack_answer("404 Not Found", kind, body.to_vec());
                assert_eq!(said.len() < body.len(), squeezed && body.len() > SQUEEZE);
                assert_eq!(unpack_answer(said).unwrap(), (404, body.to_vec()));
            }
        }
        for odd in ["", "200", "200 zip\n", "ok\n", "200 gzip\nnot it"] {
            assert!(unpack_answer(odd.into()).is_none(), "{odd}");
        }
    }

    #[test]
    fn codes_are_eight_digits() {
        for _ in 0..20 {
            let c = new_code();
            assert_eq!(c.len(), CODE_DIGITS);
            assert!(c.chars().all(|c| c.is_ascii_digit()));
        }
    }
}
