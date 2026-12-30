//! The controller: finding players, and asking one for things, in an
//! encrypted message each.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::envelope::{ANSWER_MAX, SEALED, pack_request, unpack_answer};
use super::name::{device_name, tidy};
use super::sealed::{End, Keys, Pairing};
use super::server::controller;
use super::speaker::Speaker;
use super::{BUSY, FULL, PLAY_ONLY, SHOWN_OUT, UNREACHED, WRONG_CODE};
use super::{Cmd, Hello, IDLE, Order, Pair, Picture, Reply, SERVICE, STRANGER_MAX, Sync};
use crate::audio::scope::Sound;
use crate::browse::covers::CoverTarget;
use crate::cast::Target;
use crate::cast::controller::{Ask, HOLD, Piece};
use crate::http_server::percent_encode;
use crate::locks::LockExt;

/// A player on the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    /// "host:port".
    pub addr: String,
    /// Controlled before, and remembered with its code.
    pub known: bool,
    /// It answered this time.
    pub here: bool,
    /// It can be controlled.
    pub controls: bool,
    /// It lets others play on it.
    pub plays: bool,
    /// It can do that in step with other devices.
    pub in_step: bool,
}

impl Found {
    /// As a list of players has it: "Living room - 192.168.1.5:7373".
    pub fn label(&self) -> String {
        let not = if self.here { "" } else { " (not found)" };
        format!("{}{not}", named(&self.name, &self.addr))
    }
}

/// A player's name and where it is. There may be no name to say.
pub fn named(name: &str, addr: &str) -> String {
    if name == addr {
        return addr.into();
    }
    format!("{name} - {addr}")
}

/// Players that announced themselves within `wait`, apart from the one
/// that did so as `me` ([`super::Server::id`]).
pub fn discover(wait: Duration, me: Option<&str>) -> Vec<Found> {
    let Ok(daemon) = mdns_sd::ServiceDaemon::new() else {
        return Vec::new();
    };
    let Ok(rx) = daemon.browse(SERVICE) else {
        let _ = daemon.shutdown();
        return Vec::new();
    };
    let deadline = Instant::now() + wait;
    let mut out: Vec<Found> = Vec::new();
    // One on a cable and Wi-Fi at once says so on both.
    let mut seen: Vec<String> = me.map(str::to_string).into_iter().collect();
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
                let host = s.host.trim_end_matches(".local.");
                if seen.iter().any(|h| h == host) {
                    continue;
                }
                seen.push(host.to_string());
                let name = tidy(s.get_property_val_str("name").unwrap_or_default());
                let addr = format!("{ip}:{}", s.port);
                out.push(Found {
                    name: if name.is_empty() { addr.clone() } else { name },
                    addr,
                    known: false,
                    here: true,
                    // One from before 5.1 doesn't say.
                    controls: s.get_property_val_str("control") != Some("0"),
                    plays: s.get_property_val_str("play") == Some("1"),
                    in_step: s.get_property_val_str("step") == Some("1"),
                });
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let _ = daemon.stop_browse(SERVICE);
    let _ = daemon.shutdown();
    out
}

/// How long an answer may take, unless it's known to be a slow one.
const PROMPT: Duration = Duration::from_secs(4);
/// For a picture, which may have to come from a music server first.
const PICTURE: Duration = Duration::from_secs(20);
/// For sending one.
const UPLOAD: Duration = Duration::from_secs(60);
/// For sound, which takes a while to come when there's none.
const SOUND: Duration = HOLD.saturating_add(PROMPT);
/// The same with a player that waits only as long as it's asked to
/// ([`Ask::hold`]): less while it plays, since there are only a few seconds
/// ready and the connection may be a dead one.
const WAIT: Duration = Duration::from_secs(1);
const WAIT_PAUSED: Duration = Duration::from_secs(4);
/// And how long that sound may take to get here.
const SOUND_COMES: Duration = Duration::from_millis(2500);

/// Talks to a [`Server`]. Clones share one pairing.
#[derive(Clone)]
pub struct Client {
    base: String,
    /// What the player at the other end knows this one by, and calls it.
    id: String,
    name: String,
    pub(super) code: String,
    http: Arc<Mutex<Http>>,
    line: Arc<Mutex<Option<Arc<Line>>>>,
    /// It's here to play its own music there, not to control the player.
    plays: bool,
    /// Said goodbye: no pairing again.
    gone: Arc<AtomicBool>,
}

/// The connections to the other end, which all of its clones share.
type Http = Arc<reqwest::blocking::Client>;

fn connections() -> Result<Http, String> {
    crate::net::client_builder()
        .timeout(PROMPT)
        .connect_timeout(Duration::from_secs(3))
        // A player answers for itself.
        .redirect(reqwest::redirect::Policy::none())
        // Let go of a connection before the server does, rather than
        // finding out it's closed by using it.
        .pool_idle_timeout(IDLE / 2)
        .build()
        .map(Arc::new)
        .map_err(|e| e.to_string())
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
        Ok(Client {
            base: format!("http://{addr}"),
            id: crate::random::hex::<8>(),
            name: device_name().into(),
            code: code.trim().to_string(),
            http: Arc::new(Mutex::new(connections()?)),
            line: Arc::default(),
            plays: false,
            gone: Arc::default(),
        })
    }

    /// What the player at the other end calls this one, if not by the
    /// device's own name.
    pub fn called(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }

    /// For playing on the device at the other end, not controlling it.
    pub fn to_play(mut self) -> Self {
        self.plays = true;
        self
    }

    /// "host:port", as given to [`Client::new`].
    pub fn addr(&self) -> &str {
        self.base.trim_start_matches("http://")
    }

    /// This end, as a device for the player at the other end to play on.
    pub fn me(&self) -> Target {
        controller(self.id.clone(), self.name.clone())
    }

    /// Use another code from now on. Clones made before keep the old one,
    /// and its pairing.
    pub(super) fn set_code(&mut self, code: &str) {
        self.code = code.trim().to_string();
        self.line = Arc::default();
    }

    /// Send what `ask` makes, and take up to `max` bytes of answer. None if
    /// the other end doesn't know the pairing any more.
    fn fetch(
        &self,
        ask: impl FnOnce(&reqwest::blocking::Client) -> reqwest::blocking::RequestBuilder,
        max: usize,
    ) -> Result<Option<Vec<u8>>, String> {
        let http = self.http.locked().clone();
        let lost = |why: String| {
            self.reconnect(&http);
            format!("{UNREACHED} {}: {why}", self.addr())
        };
        let r = ask(&http).send().map_err(|e| lost(root_cause(&e)))?;
        if r.status() == reqwest::StatusCode::GONE {
            return Ok(None);
        }
        check(r.status().as_u16())?;
        let body = crate::net::read_body(r, max).map_err(|e| lost(e.to_string()))?;
        Ok(Some(body))
    }

    /// One of the connections in `failed` broke, or nothing came on it.
    /// After a change of Wi-Fi the others are dead too, and each would take
    /// its time to find out: the next request opens a new one.
    fn reconnect(&self, failed: &Http) {
        let mut now = self.http.locked();
        if Arc::ptr_eq(&now, failed)
            && let Ok(new) = connections()
        {
            *now = new;
        }
    }

    /// Who's there. Needs no code.
    pub fn hello(&self) -> Result<Hello, String> {
        let ask = |http: &reqwest::blocking::Client| http.get(format!("{}/api/hello", self.base));
        let body = self.fetch(ask, crate::net::BODY_JSON)?;
        let body = body.unwrap_or_default();
        serde_json::from_slice(&body).map_err(|_| format!("{} isn't PatinaPlayer", self.addr()))
    }

    // ----- Encrypted -----

    /// The pairing, for this thread alone. Another one can be busy making
    /// it, and a few more waiting to, with nobody at the other end.
    fn hold(&self, until: Instant) -> Result<MutexGuard<'_, Option<Arc<Line>>>, String> {
        loop {
            match self.line.try_lock() {
                Ok(l) => return Ok(l),
                Err(TryLockError::Poisoned(e)) => return Ok(e.into_inner()),
                Err(TryLockError::WouldBlock) => {
                    let left = self.left(until)?;
                    std::thread::sleep(left.min(Duration::from_millis(5)));
                }
            }
        }
    }

    /// The pairing in use, or a new one by `until`.
    fn line(&self, until: Instant) -> Result<Arc<Line>, String> {
        let mut line = self.hold(until)?;
        if let Some(l) = &*line {
            return Ok(l.clone());
        }
        let until = until.min(Instant::now() + PROMPT);
        if self.gone.load(Ordering::Relaxed) {
            return Err(format!("done with {}", self.addr()));
        }
        let odd = || format!("{} can't be paired with", self.addr());
        let (half, ours) = Pairing::start(End::Controller, &self.code);
        let ask = Pair {
            share: hex::encode(ours),
            ..Default::default()
        };
        let (half_key, left) = (say(&ask)?, self.left(until)?);
        let ask = |http: &reqwest::blocking::Client| {
            http.post(format!("{}/api/pair", self.base))
                .timeout(left)
                .header("Content-Type", "application/json")
                .body(half_key)
        };
        let body = self.fetch(ask, STRANGER_MAX)?.ok_or_else(odd)?;
        let back: Pair = serde_json::from_slice(&body).map_err(|_| odd())?;
        let theirs = hex::decode(back.share).map_err(|_| odd())?;
        let l = Arc::new(Line {
            session: back.session,
            keys: half.finish(&theirs).ok_or_else(odd)?,
        });
        // Whether the codes were the same shows now, to both ends. Until
        // then this is a stranger, who gets nothing worth having.
        let me = say(&Hello {
            play: self.plays,
            ..Hello::from(&self.name, &self.id)
        })?;
        let (status, _) = self
            .through(&l, "POST /api/hello", &me, until, STRANGER_MAX)?
            .ok_or_else(odd)?;
        check(status)?;
        *line = Some(l.clone());
        Ok(l)
    }

    /// How long there is until `until`.
    fn left(&self, until: Instant) -> Result<Duration, String> {
        until
            .checked_duration_since(Instant::now())
            .filter(|t| !t.is_zero())
            .ok_or_else(|| format!("{} took too long", self.addr()))
    }

    /// Ask something by way of pairing `l`. None if the other end doesn't
    /// know that any more, and so did nothing.
    fn through(
        &self,
        l: &Line,
        what: &str,
        body: &[u8],
        until: Instant,
        max: usize,
    ) -> Result<Option<(u16, Vec<u8>)>, String> {
        let (n, sealed) = l
            .keys
            .ask(pack_request(what, body))
            .ok_or("it can't be encrypted")?;
        let left = self.left(until)?;
        let ask = |http: &reqwest::blocking::Client| {
            http.post(format!("{}/api/sealed", self.base))
                .header("X-Session", &l.session)
                .header("Content-Type", SEALED)
                .timeout(left)
                .body(sealed)
        };
        let Some(sealed) = self.fetch(ask, max)? else {
            return Ok(None);
        };
        l.keys
            .answer(n, sealed)
            .and_then(unpack_answer)
            .map(Some)
            .ok_or_else(|| format!("what {} answered can't be read", self.addr()))
    }

    /// Ask something: "GET /api/scope". The status and the body it gives,
    /// within `patience`, whatever it takes to get them.
    pub(super) fn ask(
        &self,
        what: &str,
        body: &[u8],
        patience: Duration,
    ) -> Result<(u16, Vec<u8>), String> {
        let until = Instant::now() + patience;
        let l = self.line(until)?;
        // One that broke before its time was up may be one the other end
        // had closed. Only for what does nothing over there: that may well
        // have got the first.
        let harmless = what.starts_with("GET ") || what == "POST /api/state";
        let answer = match self.through(&l, what, body, until, ANSWER_MAX) {
            Err(e) if harmless && e.starts_with(UNREACHED) && self.left(until).is_ok() => {
                self.through(&l, what, body, until, ANSWER_MAX)?
            }
            r => r?,
        };
        if let Some(a) = answer {
            return Ok(a);
        }
        // It started again, or this end was quiet for long. Or it has a
        // new code, which pairing again finds out.
        {
            let mut line = self.hold(until)?;
            if line.as_ref().is_some_and(|now| Arc::ptr_eq(now, &l)) {
                *line = None;
            }
        }
        let l = self.line(until)?;
        self.through(&l, what, body, until, ANSWER_MAX)?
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

    fn image(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        let (status, body) = self.ask(&format!("GET {path}"), &[], PICTURE)?;
        if status == 404 {
            return Ok(None);
        }
        check(status).map(|()| Some(body))
    }

    pub fn send(&self, c: &Cmd) -> Result<(), String> {
        self.send_within(c, PROMPT)
    }

    pub(super) fn send_within(&self, c: &Cmd, patience: Duration) -> Result<(), String> {
        self.post("/api/cmd", &say(c)?, patience).map(|_| ())
    }

    /// Do `cmd`, if there is one, and hear what's new since `sync`. Waits
    /// up to `patience` for that.
    pub fn sync(&self, cmd: Option<Cmd>, sync: Sync, patience: Duration) -> Result<Reply, String> {
        let body = match cmd {
            Some(cmd) => {
                let order = Order {
                    cmd,
                    sync: Some(sync),
                    within: u64::try_from(patience.as_millis()).ok(),
                };
                self.post("/api/cmd", &say(&order)?, patience)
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

    /// The next `frames` frames of what the player plays here, from `from`
    /// on. None if it doesn't play here. Waits for the sound to come.
    pub fn stream(&self, from: u64, frames: usize) -> Result<Option<Piece>, String> {
        self.sound_from(&format!("from={from}&frames={frames}"), SOUND)
    }

    /// The next `frames` frames for `out`, with marks if the player has
    /// them ([`Piece::marked`]).
    pub(super) fn stream_to(&self, out: &Speaker, frames: usize) -> Result<Option<Piece>, String> {
        let ask = Ask {
            marks: true,
            hold: if out.is_paused() { WAIT_PAUSED } else { WAIT },
            held: out.is_paused(),
            left: out.left_frames(),
        };
        let patience = if out.marks() {
            ask.hold + SOUND_COMES
        } else {
            SOUND
        };
        let what = format!("from={}&frames={frames}&{}", out.next(), ask.to_query());
        self.sound_from(&what, patience)
    }

    fn sound_from(&self, query: &str, patience: Duration) -> Result<Option<Piece>, String> {
        let what = format!("GET /api/stream?{query}");
        let (status, body) = self.ask(&what, &[], patience)?;
        if status == 404 {
            return Ok(None);
        }
        check(status)?;
        let p = Piece::from_bytes(&body);
        p.map(Some).ok_or_else(|| "that isn't sound".into())
    }

    /// Say this one is done controlling it, and ask nothing more. It would
    /// find out, but not at once.
    pub fn bye(&self) {
        let l = {
            let mut line = self.line.locked();
            self.gone.store(true, Ordering::Relaxed);
            line.take()
        };
        if let Some(l) = l {
            let until = Instant::now() + PROMPT;
            let _ = self.through(&l, "POST /api/bye", &[], until, STRANGER_MAX);
        }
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
        403 => Err(SHOWN_OUT.into()),
        405 => Err(PLAY_ONLY.into()),
        409 => Err(BUSY.into()),
        423 => Err(FULL.into()),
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
