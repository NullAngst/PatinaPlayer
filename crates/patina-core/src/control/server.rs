//! What others on the network come in by: a small HTTP server for whoever
//! has this player's code. It passes what they ask on to the app, for
//! those who control it, and to the [`Receiver`], for those who play here.

use std::net::{IpAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use serde::Serialize;

use super::door::Door;
use super::envelope::{SEALED, pack_answer, unpack_request};
use super::pictures::Pictures;
use super::play_here::Receiver;
use super::sealed::Keys;
use super::{
    BUSY, Cmd, FULL, Hello, IDLE, MAX_CONTROLLERS, Order, PLAY_ONLY, Pair, Reply, SERVICE,
    STRANGER_MAX, Sync, WRONG_CODE,
};
use crate::audio::scope::Scope;
use crate::browse::covers::CoverTarget;
use crate::cast::{Kind, Target, controller};
use crate::http_server::{self, Conn, DEADLINE, Request, Serving};
use crate::locks::LockExt;
use crate::player::Player;

/// Something for the app to do, on its own thread.
pub struct Ask {
    pub cmd: Option<Cmd>,
    /// What to answer, and where to.
    pub sync: Option<(Sync, Sender<Reply>)>,
    /// The controller that asks, by its id.
    pub from: String,
    /// Not to be done after this: whoever asked has given up on it.
    pub until: Option<Instant>,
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
/// a playlist.
const BODY_MAX: usize = 48 << 20;
/// The same where others only play: a cover is the most they send.
const PLAY_BODY_MAX: usize = (8 << 20) + (64 << 10);
/// How long the app gets to answer.
const ANSWER: Duration = Duration::from_secs(20);
/// How long writing an answer may be stuck.
const WRITE: Duration = Duration::from_secs(20);

/// What it takes to let others control this player.
pub struct Control {
    pub player: Player,
    pub app: App,
}

/// The same, as the server has it.
struct Controlled {
    player: Player,
    pictures: Pictures,
    app: App,
}

struct ServerCtx {
    /// None when it's only for playing on.
    control: Option<Controlled>,
    /// None when it's only for controlling.
    play: Mutex<Option<Arc<Receiver>>>,
    door: Door,
    name: Mutex<String>,
    stop: Arc<AtomicBool>,
}

impl ServerCtx {
    /// What it says of itself to anyone who asks.
    fn hello(&self) -> Hello {
        let play = self.play.locked().is_some();
        Hello {
            play,
            in_step: play,
            ..Hello::from(&self.name.locked(), "")
        }
    }

    /// What it announces on the network, to list it as what it is.
    fn traits(&self) -> [(&'static str, &'static str); 3] {
        let said = |yes| if yes { "1" } else { "0" };
        let play = self.play.locked().is_some();
        [
            ("control", said(self.control.is_some())),
            ("play", said(play)),
            ("step", said(play)),
        ]
    }
}

impl Controlled {
    /// Hand the app something to do.
    fn tell(&self, ask: Ask) {
        let _ = self.app.asks.send(ask);
        self.app.waker.wake();
    }

    /// The same, and wait for its answer.
    fn ask(
        &self,
        cmd: Option<Cmd>,
        sync: Sync,
        from: String,
        until: Option<Instant>,
    ) -> Option<Reply> {
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.tell(Ask {
            cmd,
            sync: Some((sync, tx)),
            from,
            until,
        });
        rx.recv_timeout(ANSWER).ok()
    }
}

/// Lets other players control this one. Stops when dropped.
pub struct Server {
    port: u16,
    /// What it's announced as on the network. Not its name: two can have
    /// the same one, and it can change.
    id: String,
    mdns: Option<mdns_sd::ServiceDaemon>,
    ctx: Arc<ServerCtx>,
    /// Dropping this frees the port, so a server started right after gets
    /// it.
    _listening: Serving,
}

impl Server {
    /// Listen on `port` (0 for any free one) on every address, and say so
    /// on the network, as `name`. For controlling this player, for playing
    /// on this device, or both.
    pub fn start(
        port: u16,
        name: &str,
        code: &str,
        control: Option<Control>,
        play: Option<Arc<Receiver>>,
    ) -> std::io::Result<Server> {
        let listener = TcpListener::bind(("0.0.0.0", port))?;
        let port = listener.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let ctx = Arc::new(ServerCtx {
            control: control.map(|Control { player, app }| Controlled {
                pictures: Pictures::new(player.clone(), app.library.clone()),
                player,
                app,
            }),
            play: Mutex::new(play),
            door: Door::new(code),
            name: Mutex::new(name.into()),
            stop: stop.clone(),
        });
        let ctx2 = ctx.clone();
        let listening = http_server::serve(
            listener,
            stop,
            MAX_CONNS,
            "patina-remote",
            move |sock, ip| handle(sock, ip, &ctx2),
        )?;
        let id = format!("patinaplayer-{}", crate::random::hex::<8>());
        let mdns = mdns_sd::ServiceDaemon::new().ok();
        if let Some(d) = &mdns {
            announce(d, &id, name, port, ctx.traits());
        }
        log::info!("remote control: listening on port {port}");
        Ok(Server {
            port,
            id,
            mdns,
            ctx,
            _listening: listening,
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
        self.announce();
    }

    /// Let others play here from now on, or not any more. Whoever controls
    /// this player stays.
    pub fn set_play(&self, play: Option<Arc<Receiver>>) {
        *self.ctx.play.locked() = play;
        self.announce();
    }

    /// Others can control this player.
    pub fn controls(&self) -> bool {
        self.ctx.control.is_some()
    }

    fn announce(&self) {
        if let Some(d) = &self.mdns {
            let name = self.ctx.name.locked().clone();
            announce(d, &self.id, &name, self.port, self.ctx.traits());
        }
    }

    /// Swap the code. Whoever had the old one gets turned away from the
    /// next request on.
    pub fn set_code(&self, code: &str) {
        self.ctx.door.set_code(code);
    }

    /// Have the controller `who`, by its id, stop controlling this player.
    pub fn show_out(&self, who: &str) {
        self.ctx.door.show_out(who);
    }

    /// The controller `who`, by its id, said goodbye.
    pub fn has_left(&self, who: &str) -> bool {
        self.ctx.door.has_left(who)
    }

    /// Who's controlling this player now, as devices to play on.
    pub fn controllers(&self) -> Vec<Target> {
        let control = self.ctx.control.as_ref();
        if control.is_none_or(|c| c.app.away.load(Ordering::Relaxed)) {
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
fn announce(
    daemon: &mdns_sd::ServiceDaemon,
    id: &str,
    name: &str,
    port: u16,
    [control, play, step]: [(&str, &str); 3],
) {
    let host = format!("{id}.local.");
    let said = mdns_sd::ServiceInfo::new(
        SERVICE,
        id,
        &host,
        "",
        port,
        &[("name", name), control, play, step][..],
    )
    .and_then(|info| daemon.register(info.enable_addr_auto()));
    if let Err(e) = said {
        log::info!("remote control: can't announce it on the network: {e}");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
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

fn handle(mut sock: TcpStream, ip: IpAddr, ctx: &ServerCtx) {
    let _ = sock.set_nodelay(true);
    let _ = sock.set_write_timeout(Some(WRITE));
    let mut stranger = ctx.door.knock(ip);
    if stranger.is_none() {
        let (status, kind, body) = text("503 Service Unavailable", "busy");
        return http_server::respond(&mut sock, status, kind, &body);
    }
    let mut conn = Conn::new(&sock);
    // Someone who hasn't shown they have the code doesn't get to hold a
    // place for long.
    let mut patience = DEADLINE;
    let mut line = None;
    while conn.wait(patience, &ctx.stop) {
        let Some(mut req) = conn.head() else { return };
        // A web page, which has no business here. It couldn't read the
        // answer, but its tries at pairing would count as this computer's.
        if req.header("origin").is_some() {
            let (status, kind, body) = text("403 Forbidden", "not for web pages");
            return http_server::respond(&mut sock, status, kind, &body);
        }
        let answer = match req.path.as_str() {
            // Who's there: no code needed, so a list can show the name.
            "/api/hello" => Err(json(&ctx.hello())),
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
                        let max = match &ctx.control {
                            _ if !proved => STRANGER_MAX,
                            Some(_) => BODY_MAX,
                            None => PLAY_BODY_MAX,
                        };
                        if conn.body(&mut req, max).is_none() {
                            return;
                        }
                        let body = std::mem::take(&mut req.body);
                        match unseal(body, &id, &keys, proved, ctx) {
                            Ok((n, said)) => {
                                // Only for one that could be read: anyone
                                // can say whose it is. And before what it
                                // asks for, which can take seconds: its
                                // last connection may close meanwhile.
                                drop(stranger.take());
                                line = line.or_else(|| ctx.door.pick_up(&id));
                                let answer = answer(n, said, &id, &keys, ctx);
                                // Or it said who it is just now.
                                line = line.or_else(|| ctx.door.pick_up(&id));
                                answer
                            }
                            Err(no) => Err(no),
                        }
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

/// What an encrypted message says, and its number.
fn unseal(
    body: Vec<u8>,
    id: &str,
    keys: &Keys,
    proved: bool,
    ctx: &ServerCtx,
) -> Result<(u64, Vec<u8>), Answer> {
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
    Ok((n, said))
}

/// Do what message `n` asks, and encrypt the answer.
fn answer(n: u64, said: Vec<u8>, id: &str, keys: &Keys, ctx: &ServerCtx) -> Result<Answer, Answer> {
    let (status, kind, body) = match unpack_request(said) {
        Some(req) => route(req, id, ctx),
        None => text("400 Bad Request", ""),
    };
    match keys.reply(n, pack_answer(status, kind, body)) {
        Some(sealed) => Ok(("200 OK", SEALED, sealed)),
        None => Err(text("500 Internal Server Error", "it can't be encrypted")),
    }
}

/// Do what someone with the code asks, by way of pairing `id`.
fn route(req: Request, id: &str, ctx: &ServerCtx) -> Answer {
    let playing = req.path == "/api/play" || req.path.starts_with("/api/play/");
    if req.path == "/api/hello" {
        return greet(&req, id, ctx);
    }
    if playing {
        return play(req, id, ctx);
    }
    match &ctx.control {
        Some(c) => control(&req, id, ctx, c),
        // One that played here says goodbye too.
        None if req.path == "/api/bye" => {
            ctx.door.leave(id);
            json(&serde_json::json!({ "ok": true }))
        }
        None => text("405 Method Not Allowed", PLAY_ONLY),
    }
}

/// Someone with the code says who it is, and what it's here for.
fn greet(req: &Request, id: &str, ctx: &ServerCtx) -> Answer {
    let who = match serde_json::from_slice::<Hello>(&req.body) {
        Ok(who) => who,
        Err(e) => return text("400 Bad Request", e.to_string()),
    };
    if ctx.control.is_none() && !who.play {
        return text("405 Method Not Allowed", PLAY_ONLY);
    }
    match ctx.door.introduce(id, &who.id, &who.name, who.play) {
        Ok(()) => json(&ctx.hello()),
        Err(why) => not_here(why),
    }
}

/// Play what another player sends.
fn play(req: Request, id: &str, ctx: &ServerCtx) -> Answer {
    // Not under the lock: an answer to sound waits until there's room.
    let receiver = ctx.play.locked().clone();
    let Some(receiver) = receiver else {
        return text("501 Not Implemented", "nothing plays here from others");
    };
    let Some((who, name)) = ctx.door.player(id) else {
        return text("410 Gone", "pair again");
    };
    match receiver.answer(req, (&who, &name), &ctx.stop) {
        Ok(v) => json(&v),
        Err((status, why)) => text(status, why),
    }
}

fn not_here(why: &'static str) -> Answer {
    match why {
        FULL => text("423 Locked", why),
        _ => text("403 Forbidden", why),
    }
}

/// Do what a controller asks.
fn control(req: &Request, id: &str, ctx: &ServerCtx, here: &Controlled) -> Answer {
    let reply = |r: Option<Reply>| match r {
        // The code changed while this waited for its answer, and that can
        // have the new one in it: only for whoever made it.
        Some(r) if r.code.is_none() && !ctx.door.knows(id) => text("410 Gone", "pair again"),
        Some(r) => json(&r),
        None => text("503 Service Unavailable", "the app is busy"),
    };
    let bad = |e: serde_json::Error| text("400 Bad Request", e.to_string());
    // Asked every time, so it goes for whoever was in already too.
    if here.app.away.load(Ordering::Relaxed) {
        return text("409 Conflict", BUSY);
    }
    if let Err(why) = ctx.door.heard_from(id) {
        return not_here(why);
    }
    if req.path != "/api/bye" && !ctx.door.controls(id) {
        return text("403 Forbidden", "say who you are first");
    }
    let from = || ctx.door.who(id).unwrap_or_default();
    match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/api/bye") => {
            ctx.door.leave(id);
            // The app may be playing on it.
            here.app.waker.wake();
            json(&serde_json::json!({ "ok": true }))
        }
        ("POST", "/api/state") => match serde_json::from_slice::<Sync>(&req.body) {
            Ok(sync) => reply(here.ask(None, sync, from(), None)),
            Err(e) => bad(e),
        },
        ("POST", "/api/cmd") => {
            let Order { cmd, sync, within } = match serde_json::from_slice(&req.body) {
                Ok(o) => o,
                Err(e) => return bad(e),
            };
            // Play, pause and skip don't wait for the app, which may be
            // in the middle of reading a long list.
            let cmd = match cmd.direct() {
                Some(c) => {
                    here.player.send(c);
                    None
                }
                None => Some(cmd),
            };
            if let Some(sync) = sync {
                let within = within.map(Duration::from_millis);
                let until = within.and_then(|t| Instant::now().checked_add(t));
                return reply(here.ask(cmd, sync, from(), until));
            }
            if cmd.is_some() {
                here.tell(Ask {
                    cmd,
                    sync: None,
                    from: from(),
                    until: None,
                });
            }
            json(&serde_json::json!({ "ok": true }))
        }
        ("GET", "/api/art") => match here.pictures.get(req) {
            Some((bytes, kind)) => ("200 OK", kind, bytes),
            None => text("404 Not Found", ""),
        },
        ("POST", "/api/art") => {
            let target = req.param("target").unwrap_or_default();
            match serde_json::from_slice::<CoverTarget>(&target) {
                Ok(t) => json(&here.pictures.save(&t, &req.body)),
                Err(e) => bad(e),
            }
        }
        ("GET", "/api/scope") => ("200 OK", SEALED, sound(req, here.player.scope())),
        ("GET", "/api/stream") => {
            let (from, frames) = (number(req, "from"), number(req, "frames"));
            let how = controller::Ask::read(|name| number(req, name));
            let piece = ctx.door.who(id).and_then(|who| {
                let outlet = here.player.outlet();
                let piece = outlet.take(&who, from, frames as usize, how, &ctx.stop);
                // It was here all along: that can have taken a while, and
                // a phone in a pocket asks for nothing else.
                ctx.door.still_here(&who);
                piece
            });
            match piece {
                Some(p) => ("200 OK", "audio/pcm", p.to_bytes()),
                None => text("404 Not Found", "it doesn't play there"),
            }
        }
        _ => text("404 Not Found", ""),
    }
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
