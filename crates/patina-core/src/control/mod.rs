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
//! - `POST /api/cmd`: do one thing. The body is a [`Cmd`]:
//!   `{"cmd":"next"}`. With a [`Sync`] under `sync`, the answer is a
//!   [`Reply`]: what it gave back, and what's new since.
//! - `POST /api/state`: just what's new. The body is a [`Sync`].
//! - `GET /api/state`, `GET /api/queue`: what's playing and coming up, in
//!   short, for a script, or a PatinaPlayer from before the rest.
//! - `GET /api/art`: the cover of what's playing, or with `kind`, `path`
//!   and `size`, any other. `POST /api/art` saves one.
//! - `GET /api/scope`: the sound going out, for a visualizer.
//!
//! What the messages mean to the app is in [`crate::browse::far`].
//!
//! The code keeps out the curious on a shared network, nothing more: it
//! crosses the network in the clear, as everything on plain HTTP does.

pub mod link;
pub mod wire;

use crate::locks::LockExt;
use std::collections::HashMap;
use std::net::{IpAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use serde::{Deserialize, Serialize};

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
/// didn't say, had only what `GET /api/state` shows.
pub const API: u32 = 2;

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

/// Wrong codes one address gets in a minute.
const MAX_MISSES: u32 = 10;
/// Connections at once. A controller showing the whole app keeps a few
/// open: one for commands, one for news and some for covers.
const MAX_CONNS: usize = 32;
/// The biggest body: a cover someone picked, or a long list of songs for
/// a playlist. Only taken from whoever has the code.
const BODY_MAX: usize = 48 << 20;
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
}

impl ServerCtx {
    /// True if `ip` may try a code now.
    fn may_try(&self, ip: IpAddr) -> bool {
        let mut g = self.guards.locked();
        g.retain(|_, v| v.since.elapsed() <= Duration::from_secs(60));
        g.get(&ip).is_none_or(|v| v.misses < MAX_MISSES)
    }

    fn missed(&self, ip: IpAddr) {
        let mut g = self.guards.locked();
        let e = g.entry(ip).or_insert(Guard {
            misses: 0,
            since: Instant::now(),
        });
        e.misses += 1;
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
            guards: Mutex::new(HashMap::new()),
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
        *self.ctx.code.locked() = code.to_string();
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

/// The same answer however much of the code is right, so timing gives
/// nothing away.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn handle(sock: TcpStream, ip: IpAddr, ctx: &ServerCtx) {
    let _ = sock.set_nodelay(true);
    let _ = sock.set_write_timeout(Some(WRITE));
    let mut conn = Conn::new(&sock);
    // The code is asked for each time: a connection that was let in stops
    // working the moment the code changes or remote control goes off.
    while conn.wait(IDLE, &ctx.stop) {
        let Some(mut req) = conn.head() else { return };
        let (answer, stay) = match let_in(&req, ip, ctx) {
            Err(a) => (a, false),
            Ok(()) => {
                if conn.body(&mut req, BODY_MAX).is_none() {
                    return;
                }
                (route(&req, ctx), true)
            }
        };
        let (status, kind, body) = answer;
        if !http_server::respond_and_stay(&sock, &req, stay, status, kind, &body) {
            return http_server::part(&sock);
        }
    }
}

/// Whether to go on with a request, or what to say instead. Nothing past
/// its headers has been read yet.
fn let_in(req: &Request, ip: IpAddr, ctx: &ServerCtx) -> Result<(), Answer> {
    // Who's there: no code needed, so a list can show the name.
    if req.path == "/api/hello" {
        return Err(json(&Hello {
            app: "PatinaPlayer".into(),
            name: ctx.name.clone(),
            api: API,
        }));
    }
    if !ctx.may_try(ip) {
        return Err(text("429 Too Many Requests", "wait a minute"));
    }
    let ok = req
        .header("x-code")
        .is_some_and(|c| same(c, &ctx.code.locked()));
    if !ok {
        ctx.missed(ip);
        std::thread::sleep(Duration::from_millis(500));
        return Err(text("401 Unauthorized", WRONG_CODE));
    }
    Ok(())
}

fn route(req: &Request, ctx: &ServerCtx) -> Answer {
    let reply = |r: Option<Reply>| match r {
        Some(r) => json(&r),
        None => text("503 Service Unavailable", "the app is busy"),
    };
    let bad = |e: serde_json::Error| text("400 Bad Request", e.to_string());
    match (req.method.as_str(), req.path.as_str()) {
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

/// Talks to a [`Server`].
#[derive(Clone)]
pub struct Client {
    base: String,
    code: String,
    http: reqwest::blocking::Client,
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
            .timeout(Duration::from_secs(4))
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
        })
    }

    /// "host:port", as given to [`Client::new`].
    pub fn addr(&self) -> &str {
        self.base.trim_start_matches("http://")
    }

    fn get(&self, path: &str) -> Result<reqwest::blocking::Response, String> {
        let r = self
            .http
            .get(format!("{}{path}", self.base))
            .header("X-Code", &self.code)
            .send()
            .map_err(|e| format!("can't reach {}: {}", self.addr(), root_cause(&e)))?;
        check(r)
    }

    pub fn state(&self) -> Result<State, String> {
        let body = crate::net::read_body(self.get("/api/state")?, crate::net::BODY_JSON)
            .map_err(|e| e.to_string())?;
        serde_json::from_slice(&body).map_err(|e| e.to_string())
    }

    pub fn queue(&self) -> Result<Queue, String> {
        let body = crate::net::read_body(self.get("/api/queue")?, crate::net::BODY_JSON)
            .map_err(|e| e.to_string())?;
        serde_json::from_slice(&body).map_err(|e| e.to_string())
    }

    /// The cover of what's playing, if it has one.
    pub fn art(&self) -> Result<Option<Vec<u8>>, String> {
        self.image("/api/art")
    }

    fn image(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        let r = self
            .http
            .get(format!("{}{path}", self.base))
            .header("X-Code", &self.code)
            // It may have to come from a music server first.
            .timeout(Duration::from_secs(20))
            .send()
            .map_err(|e| e.to_string())?;
        if r.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let r = check(r)?;
        crate::net::read_body(r, crate::net::BODY_IMAGE)
            .map(Some)
            .map_err(|e| e.to_string())
    }

    pub fn send(&self, c: &Cmd) -> Result<(), String> {
        self.post("/api/cmd", c, None).map(|_| ())
    }

    fn post<T: Serialize>(
        &self,
        path: &str,
        body: &T,
        patience: Option<Duration>,
    ) -> Result<reqwest::blocking::Response, String> {
        let mut r = self
            .http
            .post(format!("{}{path}", self.base))
            .header("X-Code", &self.code)
            .header("Content-Type", "application/json")
            .body(serde_json::to_vec(body).map_err(|e| e.to_string())?);
        if let Some(t) = patience {
            r = r.timeout(t);
        }
        let r = r
            .send()
            .map_err(|e| format!("can't reach {}: {}", self.addr(), root_cause(&e)))?;
        check(r)
    }

    /// Who's there. Needs no code.
    pub fn hello(&self) -> Result<Hello, String> {
        let body = crate::net::read_body(self.get("/api/hello")?, crate::net::BODY_JSON)
            .map_err(|e| e.to_string())?;
        serde_json::from_slice(&body).map_err(|_| format!("{} isn't PatinaPlayer", self.addr()))
    }

    /// Do `cmd`, if there is one, and hear what's new since `sync`. Waits
    /// up to `patience` for that.
    pub fn sync(&self, cmd: Option<Cmd>, sync: Sync, patience: Duration) -> Result<Reply, String> {
        let r = match cmd {
            Some(cmd) => {
                let sync = Some(sync);
                self.post("/api/cmd", &Order { cmd, sync }, Some(patience))
            }
            None => self.post("/api/state", &sync, Some(patience)),
        }?;
        let body = crate::net::read_body(r, ANSWER_MAX).map_err(|e| e.to_string())?;
        serde_json::from_slice(&body).map_err(|e| e.to_string())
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
        let r = self.get(&format!("/api/scope?from={from}"))?;
        let body = crate::net::read_body(r, crate::net::BODY_JSON).map_err(|e| e.to_string())?;
        Sound::from_bytes(&body).ok_or_else(|| "that isn't sound".into())
    }

    /// Save a picture there, as an album's cover or an artist's picture.
    pub fn save_cover(&self, t: &CoverTarget, bytes: &[u8]) -> Result<crate::cover::Saved, String> {
        let target = serde_json::to_vec(t).map_err(|e| e.to_string())?;
        let r = self
            .http
            .post(format!(
                "{}/api/art?target={}",
                self.base,
                percent_encode(&target)
            ))
            .header("X-Code", &self.code)
            .timeout(Duration::from_secs(60))
            .body(bytes.to_vec())
            .send()
            .map_err(|e| format!("can't reach {}: {}", self.addr(), root_cause(&e)))?;
        let body =
            crate::net::read_body(check(r)?, crate::net::BODY_JSON).map_err(|e| e.to_string())?;
        serde_json::from_slice(&body).map_err(|e| e.to_string())?
    }
}

fn check(r: reqwest::blocking::Response) -> Result<reqwest::blocking::Response, String> {
    match r.status().as_u16() {
        200..=299 => Ok(r),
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
    fn codes_are_eight_digits() {
        for _ in 0..20 {
            let c = new_code();
            assert_eq!(c.len(), CODE_DIGITS);
            assert!(c.chars().all(|c| c.is_ascii_digit()));
        }
        assert!(same("123456", "123456"));
        assert!(!same("123456", "123457"));
        assert!(!same("123456", "12345"));
    }
}
