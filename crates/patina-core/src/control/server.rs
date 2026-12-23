//! The player being controlled: a small HTTP server that lets others in
//! who have its code, and passes what they ask on to the app.

use std::net::{IpAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crossbeam_channel::Sender;
use serde::Serialize;

use super::door::Door;
use super::envelope::{SEALED, pack_answer, unpack_request};
use super::sealed::Keys;
use super::{
    BUSY, Cmd, FULL, Hello, IDLE, MAX_CONTROLLERS, Order, Pair, Reply, SERVICE, STRANGER_MAX, Sync,
    WRONG_CODE,
};
use crate::audio::scope::Scope;
use crate::browse::covers::CoverTarget;
use crate::cast::{Kind, Target};
use crate::http_server::{self, Conn, DEADLINE, Request};
use crate::locks::LockExt;
use crate::player::Player;

/// Something for the app to do, on its own thread.
pub struct Ask {
    pub cmd: Option<Cmd>,
    /// What to answer, and where to.
    pub sync: Option<(Sync, Sender<Reply>)>,
    /// The controller that asks, by its id.
    pub from: String,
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
    /// The library's file, for artists' pictures.
    pub library: PathBuf,
    /// This player is controlling another one, so nobody controls it.
    pub away: Arc<AtomicBool>,
}

/// Connections at once. A controller keeps up to six open: for commands,
/// for news, for the sound, for the visualizer and two for covers. With
/// some left for whoever is only looking.
const MAX_CONNS: usize = 6 * MAX_CONTROLLERS + 6;
/// The biggest body: a cover someone picked, or a long list of songs for
/// a playlist. Only taken from whoever has the code.
const BODY_MAX: usize = 48 << 20;
/// How long the app gets to answer.
const ANSWER: Duration = Duration::from_secs(20);
/// How long writing an answer may be stuck.
const WRITE: Duration = Duration::from_secs(20);

struct ServerCtx {
    player: Player,
    door: Door,
    name: Mutex<String>,
    app: App,
    stop: Arc<AtomicBool>,
}

impl ServerCtx {
    /// Hand the app something to do.
    fn tell(&self, ask: Ask) {
        let _ = self.app.asks.send(ask);
        self.app.waker.wake();
    }

    /// The same, and wait for its answer.
    fn ask(&self, cmd: Option<Cmd>, sync: Sync, from: String) -> Option<Reply> {
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.tell(Ask {
            cmd,
            sync: Some((sync, tx)),
            from,
        });
        rx.recv_timeout(ANSWER).ok()
    }
}

/// A connection of a controller's, for as long as it's open. See
/// [`Door::hung_up`].
struct Line<'a> {
    door: &'a Door,
    who: String,
}

impl<'a> Line<'a> {
    fn new(door: &'a Door, who: String) -> Self {
        door.picked_up(&who);
        Self { door, who }
    }
}

impl Drop for Line<'_> {
    fn drop(&mut self) {
        self.door.hung_up(&self.who);
    }
}

/// Lets other players control this one. Stops when dropped.
pub struct Server {
    stop: Arc<AtomicBool>,
    port: u16,
    /// What it's announced as on the network. Not its name: two can have
    /// the same one, and it can change.
    id: String,
    mdns: Option<mdns_sd::ServiceDaemon>,
    ctx: Arc<ServerCtx>,
    /// The accept loop. Dropping the server waits for it, so the port is
    /// free again by the time `drop` returns.
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    /// Listen on `port` (0 for any free one) on every address, and say so
    /// on the network, as `name`.
    pub fn start(
        player: Player,
        port: u16,
        name: &str,
        code: &str,
        app: App,
    ) -> std::io::Result<Server> {
        let listener = TcpListener::bind(("0.0.0.0", port))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let ctx = Arc::new(ServerCtx {
            player,
            door: Door::new(code),
            name: Mutex::new(name.into()),
            app,
            stop: stop.clone(),
        });
        let ctx2 = ctx.clone();
        let thread = http_server::serve(
            listener,
            stop.clone(),
            MAX_CONNS,
            "patina-remote",
            move |sock, ip| handle(sock, ip, &ctx2),
        )?;
        let id = format!("patinaplayer-{}", crate::random::hex::<8>());
        let mdns = mdns_sd::ServiceDaemon::new().ok();
        if let Some(d) = &mdns {
            announce(d, &id, name, port);
        }
        log::info!("remote control: listening on port {port}");
        Ok(Server {
            stop,
            port,
            id,
            mdns,
            ctx,
            thread: Some(thread),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// What tells this player apart on the network ([`super::discover`]).
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Go by another name from now on.
    pub fn set_name(&self, name: &str) {
        *self.ctx.name.locked() = name.into();
        if let Some(d) = &self.mdns {
            announce(d, &self.id, name, self.port);
        }
    }

    /// Swap the code. Whoever had the old one gets turned away from the
    /// next request on.
    pub fn set_code(&self, code: &str) {
        self.ctx.door.set_code(code);
    }

    /// Who's controlling this player now, as devices to play on.
    pub fn controllers(&self) -> Vec<Target> {
        if self.ctx.app.away.load(Ordering::Relaxed) {
            return Vec::new();
        }
        let all = self.ctx.door.controllers().into_iter();
        all.map(|(id, name)| controller(id, name)).collect()
    }
}

/// The controller called `name`, as a device to play on.
pub(super) fn controller(id: String, name: String) -> Target {
    Target {
        kind: Kind::Controller,
        name,
        addr: id,
    }
}

/// Say on the network that the player `id` is here, or that it has another
/// name now.
fn announce(daemon: &mdns_sd::ServiceDaemon, id: &str, name: &str, port: u16) {
    let host = format!("{id}.local.");
    let said = mdns_sd::ServiceInfo::new(SERVICE, id, &host, "", port, &[("name", name)][..])
        .and_then(|info| daemon.register(info.enable_addr_auto()));
    if let Err(e) = said {
        log::info!("remote control: can't announce it on the network: {e}");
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
        if let Some(d) = self.mdns.take() {
            let _ = d.unregister(&format!("{}.{SERVICE}", self.id));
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
    // Someone who hasn't shown they have the code doesn't get to hold a
    // place for long.
    let mut patience = DEADLINE;
    let mut line = None;
    while conn.wait(patience, &ctx.stop) {
        let Some(mut req) = conn.head() else { return };
        let answer = match req.path.as_str() {
            // Who's there: no code needed, so a list can show the name.
            "/api/hello" => Err(json(&Hello::from(&ctx.name.locked(), ""))),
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
                match ctx.door.session(&id) {
                    None => Err(text("410 Gone", "pair again")),
                    Some((keys, proved)) => {
                        let max = if proved { BODY_MAX } else { STRANGER_MAX };
                        if conn.body(&mut req, max).is_none() {
                            return;
                        }
                        let answer = unseal(std::mem::take(&mut req.body), &id, &keys, proved, ctx);
                        if line.is_none() {
                            line = ctx.door.who(&id).map(|w| Line::new(&ctx.door, w));
                        }
                        answer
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
        if stay && req.path == "/api/sealed" {
            patience = IDLE;
        }
        let (status, kind, body) = answer.unwrap_or_else(|no| no);
        if !http_server::respond_and_stay(&sock, &req, stay, status, kind, &body) {
            return http_server::part(&sock);
        }
    }
}

/// Agree on a key with someone who may have the code. An error ends the
/// connection, here and in [`unseal`].
fn pair(req: &Request, ip: IpAddr, ctx: &ServerCtx) -> Result<Answer, Answer> {
    if !ctx.door.may_try(ip) {
        return Err(text("429 Too Many Requests", "wait a minute"));
    }
    let bad = || text("400 Bad Request", "that isn't half a key");
    let ask: Pair = serde_json::from_slice(&req.body).map_err(|_| bad())?;
    let theirs = hex::decode(ask.share).map_err(|_| bad())?;
    let (ours, session) = ctx.door.pair(&theirs, ip).ok_or_else(bad)?;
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
        ctx.door.turn_away(id);
        std::thread::sleep(Duration::from_millis(500));
        return Err(text("401 Unauthorized", WRONG_CODE));
    };
    ctx.door.proved(id);
    let (status, kind, body) = match unpack_request(said) {
        Some(req) => route(&req, id, ctx),
        None => text("400 Bad Request", ""),
    };
    match keys.reply(n, pack_answer(status, kind, body)) {
        Some(sealed) => Ok(("200 OK", SEALED, sealed)),
        None => Err(text("500 Internal Server Error", "it can't be encrypted")),
    }
}

/// Do what someone with the code asks, by way of pairing `id`.
fn route(req: &Request, id: &str, ctx: &ServerCtx) -> Answer {
    let reply = |r: Option<Reply>| match r {
        Some(r) => json(&r),
        None => text("503 Service Unavailable", "the app is busy"),
    };
    let bad = |e: serde_json::Error| text("400 Bad Request", e.to_string());
    // Asked every time, so it goes for whoever was in already too.
    if ctx.app.away.load(Ordering::Relaxed) && req.path != "/api/hello" {
        return text("409 Conflict", BUSY);
    }
    let full = || text("423 Locked", FULL);
    if !ctx.door.heard_from(id) {
        return full();
    }
    let from = || ctx.door.who(id).unwrap_or_default();
    match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/api/hello") => match serde_json::from_slice::<Hello>(&req.body) {
            Ok(who) if !ctx.door.introduce(id, &who.id, &who.name) => full(),
            Ok(_) => json(&Hello::from(&ctx.name.locked(), "")),
            Err(e) => bad(e),
        },
        ("POST", "/api/bye") => {
            ctx.door.leave(id);
            // The app may be playing on it.
            ctx.app.waker.wake();
            json(&serde_json::json!({ "ok": true }))
        }
        ("POST", "/api/state") => match serde_json::from_slice::<Sync>(&req.body) {
            Ok(sync) => reply(ctx.ask(None, sync, from())),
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
                return reply(ctx.ask(cmd, sync, from()));
            }
            if cmd.is_some() {
                ctx.tell(Ask {
                    cmd,
                    sync: None,
                    from: from(),
                });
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
        ("GET", "/api/scope") => ("200 OK", SEALED, sound(req, ctx.player.scope())),
        ("GET", "/api/stream") => {
            let (from, frames) = (number(req, "from"), number(req, "frames"));
            let piece = ctx.door.who(id).and_then(|who| {
                let outlet = ctx.player.outlet();
                outlet.take(&who, from, frames as usize, &ctx.stop)
            });
            match piece {
                Some(p) => ("200 OK", "audio/pcm", p.to_bytes()),
                None => text("404 Not Found", "it doesn't play there"),
            }
        }
        _ => text("404 Not Found", ""),
    }
}

/// The picture asked for: a song's cover, a folder's, or an artist's.
fn art_file(req: &Request, ctx: &ServerCtx) -> Option<(Vec<u8>, &'static str)> {
    use std::os::unix::ffi::OsStringExt;
    let size = req
        .param("size")
        .and_then(|s| String::from_utf8(s).ok()?.parse().ok())
        .unwrap_or(600u32)
        .clamp(32, 1200);
    let name = req.param("path").filter(|n| !n.is_empty())?;
    let path = |n| PathBuf::from(std::ffi::OsString::from_vec(n));
    let f = match req.param("kind")?.as_slice() {
        b"track" => crate::art::cached_file(&path(name), size)?,
        b"dir" => crate::art::cached_dir_file(&path(name), size)?,
        b"artist" => {
            let lib = crate::library::Library::open(&ctx.app.library).ok()?;
            let name = String::from_utf8(name).ok()?;
            crate::artist_art::cached_file(&lib, &name, size)?
        }
        _ => return None,
    };
    let kind = match f.extension().and_then(|e| e.to_str()) {
        Some("png") => "image/png",
        _ => "image/jpeg",
    };
    Some((std::fs::read(f).ok()?, kind))
}

/// The sound that went out since the sample the other side has up to, for
/// its visualizer.
fn sound(req: &Request, scope: &Scope) -> Vec<u8> {
    scope.watch(Duration::from_secs(2));
    scope.since(number(req, "from")).to_bytes()
}

/// A number from the query string, 0 without one.
fn number(req: &Request, name: &str) -> u64 {
    req.param(name)
        .and_then(|s| String::from_utf8(s).ok()?.parse().ok())
        .unwrap_or(0)
}
