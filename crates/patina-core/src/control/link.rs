//! Staying in touch with the player being controlled: sending commands
//! and waiting for what they give, and asking what's new in between, from
//! a thread of its own so a slow network never holds a window up.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, bounded};

use super::{API, Client, Cmd, Picture, Reply, Sync, WRONG_CODE};
use crate::Command;
use crate::audio::scope::Scope;
use crate::browse::covers::CoverTarget;
use crate::browse::far::Seen;
use crate::cover::Saved;
use crate::locks::LockExt;

/// How often to ask what's new, with nothing going on.
const EVERY: Duration = Duration::from_millis(200);
/// And for a moment after something was done, when its effects come in.
const SOON: Duration = Duration::from_millis(40);
const MOMENT: Duration = Duration::from_millis(800);
/// How often to fetch sound while a visualizer shows it.
const FRAME: Duration = Duration::from_millis(30);
/// How long to wait for what a command gives. The window waits too.
const PATIENCE: Duration = Duration::from_secs(5);
/// And for news, which can be a list of 100,000 songs.
const LONG: Duration = Duration::from_secs(20);
/// Without an answer for this long, say so, and for the other, give up.
const TROUBLE: Duration = Duration::from_secs(2);
const LOST: Duration = Duration::from_secs(12);

/// A player that answered, and the first of what it said.
pub struct Connected {
    pub link: Arc<Link>,
    pub first: Reply,
}

/// How it's going.
#[derive(Default)]
struct Health {
    /// Nothing has got through since.
    failing: Option<Instant>,
    /// That's been said.
    told: bool,
    /// Waiting to be said.
    trouble: Option<String>,
    /// It's over, and why.
    lost: Option<String>,
}

/// The line to the player being controlled.
pub struct Link {
    client: Mutex<Client>,
    name: String,
    /// What to ask with: what the copy here is up to date with. And
    /// whether that could bring something long.
    now: Mutex<(Sync, bool)>,
    /// Answers for the copy to take in.
    inbox: Mutex<Vec<(Reply, Instant)>>,
    commands: Mutex<Option<Receiver<Command>>>,
    /// Ask now rather than when it's time.
    kick: (Sender<()>, Receiver<()>),
    /// Ask often until then.
    hurry: Mutex<Option<Instant>>,
    health: Mutex<Health>,
    stop: AtomicBool,
}

/// Call on the player at `addr`, with its code. Waits on the network.
pub fn connect(addr: &str, code: &str) -> Result<Connected, String> {
    let client = Client::new(addr, code)?;
    let hello = client.hello()?;
    if hello.app != "PatinaPlayer" {
        return Err(format!("{} isn't PatinaPlayer", client.addr()));
    }
    let name = hello.name;
    if hello.api < API {
        return Err(format!(
            "{name} has an older PatinaPlayer, which can't be controlled from this one. Update it there."
        ));
    }
    if hello.api > API {
        return Err(format!(
            "{name} has a newer PatinaPlayer. Update this one to control it."
        ));
    }
    let first = client.sync(None, Sync::default(), LONG)?;
    Ok(Connected {
        link: Arc::new(Link {
            client: Mutex::new(client),
            name,
            now: Mutex::default(),
            inbox: Mutex::default(),
            commands: Mutex::default(),
            kick: bounded(1),
            hurry: Mutex::default(),
            health: Mutex::default(),
            stop: AtomicBool::new(false),
        }),
        first,
    })
}

impl Link {
    /// The other player's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its address, as "host:port".
    pub fn addr(&self) -> String {
        self.client.locked().addr().to_string()
    }

    /// Use another code from now on.
    pub fn set_code(&self, code: &str) {
        self.client.locked().code = code.to_string();
    }

    fn client(&self) -> Client {
        self.client.locked().clone()
    }

    // ----- For the copy here -----

    /// Begin asking what's new, passing on what's sent to `commands`, and
    /// filling `scope` while something draws from it.
    pub fn start(self: &Arc<Self>, commands: Receiver<Command>, scope: Arc<Scope>) {
        *self.commands.locked() = Some(commands.clone());
        let spawn = |name: &str, f: Box<dyn FnOnce() + Send>| {
            std::thread::Builder::new()
                .name(name.into())
                .spawn(f)
                .map(|_| ())
        };
        let (a, b) = (self.clone(), self.clone());
        let started = spawn("patina-link", Box::new(move || a.run(&commands)))
            .and_then(|()| spawn("patina-link-scope", Box::new(move || b.listen(&scope))));
        if let Err(e) = started {
            self.health.locked().lost = Some(format!("can't keep in touch: {e}"));
        }
    }

    /// Stop, for good.
    pub fn close(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.kick.0.try_send(());
    }

    /// Do `cmd`, and wait for what it gives.
    pub fn send(&self, cmd: Cmd, sync: Sync) -> Result<Reply, String> {
        if self.health.locked().failing.is_some() {
            return Err(self.no_answer());
        }
        let client = self.client();
        // In the order they were asked for.
        let waiting = self.commands.locked().clone();
        for c in waiting.iter().flat_map(gather) {
            let _ = client.send(&c);
        }
        let r = client.sync(Some(cmd), sync, PATIENCE);
        match r {
            Ok(r) => {
                self.well();
                self.hurry(false);
                Ok(r)
            }
            Err(e) => {
                self.unwell(&client, &e);
                let _ = self.kick.0.try_send(());
                log::warn!("remote control: {e}");
                Err(self.no_answer())
            }
        }
    }

    /// Keep an answer for the next [`Self::take`].
    pub fn put(&self, r: Reply, asked: Instant) {
        self.inbox.locked().push((r, asked));
    }

    /// The answers that came in since the last time.
    pub fn take(&self) -> Vec<(Reply, Instant)> {
        std::mem::take(&mut *self.inbox.locked())
    }

    /// What the copy is up to date with now. With `more`, there's more to
    /// fetch right away.
    pub fn now(&self, seen: Seen, have: Vec<u64>, more: bool) {
        let sync = Sync {
            seen,
            have,
            cursor: None,
        };
        *self.now.locked() = (sync, more);
        if more {
            self.hurry(true);
        }
    }

    fn hurry(&self, now: bool) {
        *self.hurry.locked() = Some(Instant::now() + MOMENT);
        if now {
            let _ = self.kick.0.try_send(());
        }
    }

    // ----- How it's going -----

    fn no_answer(&self) -> String {
        format!("No answer from {}", self.name)
    }

    /// Something to tell the person, once.
    pub fn trouble(&self) -> Option<String> {
        self.health.locked().trouble.take()
    }

    /// Why there's no point going on, once there isn't.
    pub fn lost(&self) -> Option<String> {
        self.health.locked().lost.clone()
    }

    fn well(&self) {
        *self.health.locked() = Health::default();
    }

    fn unwell(&self, asked_by: &Client, e: &str) {
        let mut h = self.health.locked();
        if e == WRONG_CODE {
            // Unless it was changed from here a moment ago.
            if asked_by.code == self.client.locked().code {
                h.lost = Some(format!("{} has a new code", self.name));
            }
            return;
        }
        let since = *h.failing.get_or_insert_with(Instant::now);
        if since.elapsed() >= TROUBLE && !h.told {
            h.told = true;
            h.trouble = Some(format!("{}. Trying again…", self.no_answer()));
        }
        if since.elapsed() >= LOST {
            h.lost = Some(format!("Lost {}: {e}", self.name));
        }
    }

    // ----- Asking what's new -----

    fn run(&self, commands: &Receiver<Command>) {
        let mut took = Duration::ZERO;
        loop {
            let soon = self.hurry.locked().is_some_and(|t| Instant::now() < t);
            let every = if soon { SOON } else { EVERY };
            // A list that takes a second to come isn't fetched again and
            // again while a scan changes it.
            let every = every.max(took * 2).min(Duration::from_secs(5));
            let mut first = None;
            crossbeam_channel::select! {
                recv(commands) -> c => match c {
                    Ok(c) => first = Some(c),
                    Err(_) => return,
                },
                recv(self.kick.1) -> _ => {}
                default(every) => {}
            }
            if self.stop.load(Ordering::Relaxed) || self.lost().is_some() {
                return;
            }
            let mut cmds = Vec::new();
            for c in first.iter().filter_map(Cmd::of).chain(gather(commands)) {
                c.queue(&mut cmds);
            }
            // The last answer hasn't been taken in yet: asking again would
            // only bring the same. A window that isn't drawing (a phone
            // in a pocket) asks nothing at all this way.
            let behind = !self.inbox.locked().is_empty();
            let last = if behind { None } else { cmds.pop() };
            if behind && cmds.is_empty() {
                continue;
            }
            let client = self.client();
            let mut r = cmds.iter().try_for_each(|c| client.send(c));
            if r.is_ok() && !behind {
                if last.is_some() {
                    self.hurry(false);
                }
                let (sync, more) = self.now.locked().clone();
                let patience = if more { LONG } else { PATIENCE };
                let asked = Instant::now();
                r = client
                    .sync(last, sync, patience)
                    .map(|r| self.put(r, asked));
                took = asked.elapsed();
            }
            match r {
                Ok(()) => self.well(),
                Err(e) => {
                    self.unwell(&client, &e);
                    took = EVERY;
                }
            }
        }
    }

    // ----- Pictures and sound -----

    /// Fetch the sound going out over there, for the visualizer here.
    fn listen(&self, scope: &Scope) {
        let mut from = 0;
        while !self.stop.load(Ordering::Relaxed) && self.lost().is_none() {
            if !scope.is_on() {
                std::thread::sleep(EVERY);
                continue;
            }
            match self.client().sound(from) {
                Ok(s) => {
                    from = s.end;
                    let samples: Vec<f64> = s.samples.iter().map(|&s| f64::from(s)).collect();
                    if !samples.is_empty() {
                        scope.push(&samples, 1, s.rate);
                    }
                    std::thread::sleep(FRAME);
                }
                Err(_) => std::thread::sleep(EVERY * 5),
            }
        }
    }

    /// Any picture the other player has, `size` pixels square. None if it
    /// has none, an error if it couldn't say. Waits on the network.
    pub fn picture(&self, p: &Picture, size: u32) -> Result<Option<image::RgbaImage>, String> {
        if self.health.locked().failing.is_some() {
            return Err(self.no_answer());
        }
        let Some(b) = self.client().picture(p, size)? else {
            return Ok(None);
        };
        let img = image::load_from_memory(&b).map_err(|e| e.to_string())?;
        Ok(Some(img.to_rgba8()))
    }

    /// Save a picture on the other player.
    pub fn save_cover(&self, t: &CoverTarget, bytes: &[u8]) -> Result<Saved, String> {
        self.client().save_cover(t, bytes)
    }
}

/// The commands waiting to go, without the ones another has overtaken.
fn gather(from: &Receiver<Command>) -> Vec<Cmd> {
    let mut out = Vec::new();
    for c in from.try_iter() {
        match Cmd::of(&c) {
            Some(c) => c.queue(&mut out),
            None => log::warn!("remote control: {c:?} isn't for the other player"),
        }
    }
    out
}
