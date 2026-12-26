//! Staying in touch with the player being controlled: sending commands
//! and waiting for what they give, and asking what's new in between, from
//! a thread of its own so a slow network never holds a window up.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, bounded, never};

use super::name::tidy;
use super::pace::{AGAIN, EVERY, Pace};
use super::speaker::Speaker;
use super::{API, APP, BUSY, Client, Cmd, FULL, Picture, Reply, SHOWN_OUT, Sync, WRONG_CODE};
use crate::Command;
use crate::audio::AtomicF64;
use crate::audio::output::OutputConfig;
use crate::audio::scope::Scope;
use crate::browse::covers::CoverTarget;
use crate::cast::Target;
use crate::cover::Saved;
use crate::locks::LockExt;

/// How often to fetch sound while a visualizer shows it.
const FRAME: Duration = Duration::from_millis(30);
/// And to look whether one does.
const LOOK: Duration = Duration::from_millis(200);
/// How long to wait for what a command gives, with everything that takes.
/// The window stands still meanwhile, and after five seconds of that
/// Android offers to close the app.
const PATIENCE: Duration = Duration::from_secs(3);
/// And for news, which nobody stands still for.
const NEWS: Duration = Duration::from_secs(5);
/// When that can be a list of 100,000 songs.
const LONG: Duration = Duration::from_secs(20);
/// Without an answer for this long, say so, and for the other, give up.
const TROUBLE: Duration = Duration::from_secs(2);
pub(crate) const LOST: Duration = Duration::from_secs(12);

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
    name: Mutex<String>,
    /// What to ask with: what the copy here is up to date with. And
    /// whether that could bring something long.
    now: Mutex<(Sync, bool)>,
    /// Answers for the copy to take in.
    inbox: Mutex<Vec<(Reply, Instant)>>,
    commands: Mutex<Option<Receiver<Command>>>,
    pace: Mutex<Pace>,
    /// The pace has changed.
    kick: (Sender<()>, Receiver<()>),
    health: Mutex<Health>,
    /// This one, as a device for the other player to play on.
    me: Target,
    /// The output here, for playing on it.
    output: Mutex<Option<OutputConfig>>,
    /// It's another one than the speaker has open.
    moved: AtomicBool,
    scope: Mutex<Option<Arc<Scope>>>,
    /// The other player plays here.
    sounding: AtomicBool,
    /// How loud, as a gain.
    volume: Arc<AtomicF64>,
    /// What went wrong with that, waiting to be said.
    mute: Mutex<Option<String>>,
    stop: AtomicBool,
}

/// Call on the player at `addr`, with its code. This one is called `name`
/// there. Waits on the network.
pub fn connect(addr: &str, code: &str, name: &str) -> Result<Connected, String> {
    let client = Client::new(addr, code)?.called(name);
    let hello = client.hello()?;
    if hello.app != APP {
        return Err(format!("{} isn't PatinaPlayer", client.addr()));
    }
    let name = tidy(&hello.name);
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
    let me = client.me();
    Ok(Connected {
        link: Arc::new(Link {
            client: Mutex::new(client),
            name: Mutex::new(name),
            now: Mutex::default(),
            inbox: Mutex::default(),
            commands: Mutex::default(),
            pace: Mutex::default(),
            kick: bounded(1),
            health: Mutex::default(),
            me,
            output: Mutex::default(),
            moved: AtomicBool::default(),
            scope: Mutex::default(),
            sounding: AtomicBool::new(false),
            volume: Arc::new(AtomicF64::new(1.0)),
            mute: Mutex::default(),
            stop: AtomicBool::new(false),
        }),
        first,
    })
}

impl Link {
    /// The other player's name.
    pub fn name(&self) -> String {
        self.name.locked().clone()
    }

    /// It goes by another one now.
    pub fn set_name(&self, name: &str) {
        *self.name.locked() = tidy(name);
    }

    /// Its address, as "host:port".
    pub fn addr(&self) -> String {
        self.client.locked().addr().to_string()
    }

    /// Use another code from now on.
    pub fn set_code(&self, code: &str) {
        self.client.locked().set_code(code);
    }

    fn client(&self) -> Client {
        self.client.locked().clone()
    }

    // ----- For the copy here -----

    /// Begin asking what's new, passing on what's sent to `commands`, and
    /// filling `scope` while something draws from it.
    pub fn start(self: &Arc<Self>, commands: Receiver<Command>, scope: Arc<Scope>) {
        *self.commands.locked() = Some(commands.clone());
        *self.scope.locked() = Some(scope.clone());
        let spawn = |name: &str, f: Box<dyn FnOnce() + Send>| {
            std::thread::Builder::new()
                .name(name.into())
                .spawn(f)
                .map(|_| ())
        };
        let (a, b) = (self.clone(), self.clone());
        let ask = move || {
            a.run(&commands);
            a.leave();
        };
        let started = spawn("patina-link", Box::new(ask))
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

    /// Tell the other player this one is done with it. [`Self::close`] has
    /// it done, once the link was [started](Self::start).
    pub fn leave(&self) {
        self.client().bye();
    }

    /// Do `cmd`, and wait for what it gives.
    pub fn send(&self, cmd: Cmd, sync: Sync) -> Result<Reply, String> {
        if self.health.locked().failing.is_some() {
            return Err(self.no_answer());
        }
        let client = self.client();
        let until = Instant::now() + PATIENCE;
        let left = || until.saturating_duration_since(Instant::now());
        // In the order they were asked for.
        let waiting = self.commands.locked().clone();
        let r = waiting
            .iter()
            .flat_map(gather)
            .try_for_each(|c| client.send_within(&c, left()))
            .and_then(|()| client.sync(Some(cmd), sync, left()));
        match r {
            Ok(r) => {
                self.well();
                let mut p = self.pace.locked();
                p.heard(&r, Duration::ZERO);
                p.done();
                Ok(r)
            }
            Err(e) => {
                self.unwell(&client, &e);
                self.ask_at(Instant::now());
                log::warn!("remote control: {e}");
                Err(self.no_answer())
            }
        }
    }

    /// Keep an answer for the next [`Self::take`].
    pub fn put(&self, r: Reply, asked: Instant) {
        self.inbox.locked().push((r, asked));
        self.pace.locked().at = None;
    }

    /// The answers that came in since the last time.
    pub fn take(&self) -> Vec<(Reply, Instant)> {
        std::mem::take(&mut *self.inbox.locked())
    }

    /// What the copy is up to date with, once it has taken in what there
    /// was. With `more`, there's more to fetch right away.
    pub fn now(&self, sync: Sync, more: bool) {
        *self.now.locked() = (sync, more);
        self.pace.locked().caught_up(more);
        let _ = self.kick.0.try_send(());
    }

    fn ask_at(&self, t: Instant) {
        self.pace.locked().at = Some(t);
        let _ = self.kick.0.try_send(());
    }

    // ----- How it's going -----

    fn no_answer(&self) -> String {
        format!("No answer from {}", self.name())
    }

    /// Something to tell the person, once.
    pub fn trouble(&self) -> Option<String> {
        let mute = self.mute.locked().take();
        mute.or_else(|| self.health.locked().trouble.take())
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
                h.lost = Some(format!("{} has a new code", self.name()));
            }
            return;
        }
        if e == BUSY {
            h.lost = Some(format!(
                "{} went into remote control mode itself",
                self.name()
            ));
            return;
        }
        if e == FULL || e == SHOWN_OUT {
            // Out of touch for a while, and another one has its place. Or
            // someone there would rather not.
            h.lost = Some(format!("Can't control {} any more: {e}", self.name()));
            return;
        }
        let since = *h.failing.get_or_insert_with(Instant::now);
        if since.elapsed() >= TROUBLE && !h.told {
            h.told = true;
            h.trouble = Some(format!("{}. Trying again…", self.no_answer()));
        }
        if since.elapsed() >= LOST {
            h.lost = Some(format!("Lost {}: {e}", self.name()));
        }
    }

    // ----- Asking what's new -----

    fn run(&self, commands: &Receiver<Command>) {
        loop {
            let at = self.pace.locked().at;
            let time = at.map_or_else(never, crossbeam_channel::at);
            let (mut first, mut due) = (None, false);
            crossbeam_channel::select! {
                recv(commands) -> c => match c {
                    Ok(c) => first = Some(c),
                    Err(_) => return,
                },
                recv(self.kick.1) -> _ => {}
                recv(time) -> _ => due = true,
            }
            if self.stop.load(Ordering::Relaxed) || self.lost().is_some() {
                return;
            }
            let mut cmds = Vec::new();
            for c in first.iter().filter_map(Cmd::of).chain(gather(commands)) {
                c.queue(&mut cmds);
            }
            if cmds.is_empty() && !due {
                continue;
            }
            let client = self.client();
            // The last one brings what's new, if the copy here is ready
            // for that.
            let last = at.and_then(|_| cmds.pop());
            let mut r = cmds.iter().try_for_each(|c| client.send(c));
            if r.is_ok() && at.is_some() {
                r = self.ask(&client, last);
            } else if r.is_ok() {
                self.pace.locked().done();
            }
            match r {
                Ok(()) => self.well(),
                Err(e) => {
                    self.unwell(&client, &e);
                    self.ask_at(Instant::now() + AGAIN);
                }
            }
        }
    }

    /// Ask what's new, having done `cmd` if there is one.
    fn ask(&self, client: &Client, cmd: Option<Cmd>) -> Result<(), String> {
        let did = cmd.is_some();
        let (sync, more) = self.now.locked().clone();
        let patience = if more { LONG } else { NEWS };
        let asked = Instant::now();
        let r = client.sync(cmd, sync, patience)?;
        let mut p = self.pace.locked();
        p.heard(&r, asked.elapsed());
        if did {
            p.done();
        }
        drop(p);
        self.put(r, asked);
        Ok(())
    }

    // ----- Playing here -----

    /// This one, as a device for the other player to play on.
    pub fn me(&self) -> &Target {
        &self.me
    }

    /// The output to use when the other player plays here, from now on.
    pub fn set_output(&self, cfg: OutputConfig) {
        *self.output.locked() = Some(cfg);
        self.moved.store(true, Ordering::Relaxed);
    }

    /// It could.
    pub fn can_play(&self) -> bool {
        self.output.locked().is_some()
    }

    /// The other player plays here.
    pub fn is_sounding(&self) -> bool {
        self.sounding.load(Ordering::Relaxed)
    }

    /// This device's volume, on top of the other player's, for when it
    /// plays here.
    pub fn set_volume_here(&self, gain: f64) {
        self.volume.store(gain);
    }

    /// The other player plays on `t` now. Its sound comes out here if
    /// that's this one, until it says otherwise.
    pub fn plays_on(self: &Arc<Self>, t: Option<&Target>) {
        if t != Some(&self.me) || self.stop.load(Ordering::Relaxed) {
            return;
        }
        let (Some(cfg), Some(scope)) = (self.output.locked().clone(), self.scope.locked().clone())
        else {
            return;
        };
        if self.sounding.swap(true, Ordering::Relaxed) {
            return;
        }
        let link = self.clone();
        let started = std::thread::Builder::new()
            .name("patina-link-sound".into())
            .spawn(move || {
                let r = link.sound_out(Speaker::new(cfg, scope, link.volume.clone()));
                if let Err(e) = r {
                    link.cant_play(&e);
                }
                link.sounding.store(false, Ordering::Relaxed);
            });
        if let Err(e) = started {
            self.sounding.store(false, Ordering::Relaxed);
            self.cant_play(&e.to_string());
        }
    }

    fn cant_play(&self, why: &str) {
        *self.mute.locked() = Some(format!("Can't play here: {why}"));
        // Rather than have it play to nobody.
        let _ = self.client().send(&Cmd::CastTo { t: None });
    }

    /// Play what the other player sends for as long as it does.
    fn sound_out(&self, mut out: Speaker) -> Result<(), String> {
        // Nowhere in particular: from what's playing now.
        let mut from = u64::MAX;
        while !self.stop.load(Ordering::Relaxed) && self.lost().is_none() {
            if self.moved.swap(false, Ordering::Relaxed)
                && let Some(cfg) = self.output.locked().clone()
            {
                out.set_output(cfg);
            }
            let frames = match out.room() {
                Ok(frames) => frames,
                Err(wait) => {
                    std::thread::sleep(wait);
                    continue;
                }
            };
            match self.client().stream(from, frames) {
                Ok(Some(p)) => {
                    from = p.end();
                    out.play(&p)?;
                }
                Ok(None) => break,
                Err(e) => {
                    log::info!("remote control: no sound: {e}");
                    std::thread::sleep(AGAIN);
                }
            }
        }
        Ok(())
    }

    // ----- Pictures and sound -----

    /// Fetch the sound going out over there, for the visualizer here.
    fn listen(&self, scope: &Scope) {
        let mut from = 0;
        while !self.stop.load(Ordering::Relaxed) && self.lost().is_none() {
            // What plays here is drawn from as it's played.
            if !scope.is_on() || self.is_sounding() {
                std::thread::sleep(LOOK);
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
                Err(_) => std::thread::sleep(EVERY),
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
        let img = crate::art::decode_sent(&b).map_err(|e| e.to_string())?;
        Ok(Some(img.to_rgba8()))
    }

    /// The same as a file on this device, for things outside the app.
    pub fn picture_file(&self, p: &Picture, size: u32) -> Option<PathBuf> {
        crate::art::keep(&self.client().picture(p, size).ok()??)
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
