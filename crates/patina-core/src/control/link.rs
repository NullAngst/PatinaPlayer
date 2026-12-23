//! Staying in touch with the player being controlled: sending commands
//! and waiting for what they give, and asking what's new in between, from
//! a thread of its own so a slow network never holds a window up.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, bounded, never};

use super::name::tidy;
use super::speaker::Speaker;
use super::{API, APP, BUSY, Client, Cmd, FULL, Picture, Reply, Sync, WRONG_CODE};
use crate::audio::AtomicF64;
use crate::audio::output::OutputConfig;
use crate::audio::scope::Scope;
use crate::browse::covers::CoverTarget;
use crate::browse::far::Seen;
use crate::cast::Target;
use crate::cover::Saved;
use crate::locks::LockExt;
use crate::queue::EntryId;
use crate::{Command, PlayState};

/// How soon to ask what's new after something was done, when its effects
/// come in.
const SOON: Duration = Duration::from_millis(40);
/// At the most for a moment after that, or after something changed by
/// itself, which seldom comes alone.
const AGAIN: Duration = Duration::from_millis(200);
const MOMENT: Duration = Duration::from_secs(1);
/// And with nothing going on.
const EVERY: Duration = Duration::from_secs(1);
/// At the most, if the answers are slow to come.
const SELDOM: Duration = Duration::from_secs(5);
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

/// When to ask what's new. Right after something was done, and then less
/// and less often as nothing comes of it.
#[derive(Default)]
struct Pace {
    wait: Duration,
    /// When something was last done from here.
    did: Option<Instant>,
    /// What was playing.
    playing: (PlayState, Option<EntryId>),
    /// When that ends: the next song shows on time this way.
    ends: Option<Instant>,
    /// When it's time. Not until the copy here has taken in the last
    /// answer: asking again would only bring the same. So a window that
    /// isn't drawing (a phone in a pocket) asks nothing at all.
    at: Option<Instant>,
}

impl Pace {
    /// Something was done from here.
    fn done(&mut self) {
        self.did = Some(Instant::now());
        self.wait = SOON;
    }

    /// `r` came in, after `took`.
    fn heard(&mut self, r: &Reply, took: Duration) {
        let s = &r.snap;
        let playing = (s.state, s.current);
        let news = r.is_news() || playing != self.playing;
        let lately = self.did.is_some_and(|t| t.elapsed() < MOMENT);
        let most = if news || lately { AGAIN } else { EVERY };
        // A list that takes a second to come isn't fetched again and
        // again while a scan changes it.
        self.wait = (self.wait * 3 / 2)
            .min(most)
            .max(took * 2)
            .clamp(SOON, SELDOM);
        self.playing = playing;
        self.ends = match s.duration {
            Some(d) if s.state == PlayState::Playing => {
                let left = d.saturating_sub(s.position).saturating_add(SOON);
                Instant::now().checked_add(left)
            }
            _ => None,
        };
    }

    /// The copy here is up to date with what was heard.
    fn caught_up(&mut self, more: bool) {
        let now = Instant::now();
        let next = now + if more { Duration::ZERO } else { self.wait };
        let ends = self.ends.filter(|e| *e > now);
        self.at = Some(ends.map_or(next, |e| e.min(next)));
    }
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
    pub fn now(&self, seen: Seen, have: Vec<u64>, more: bool) {
        let sync = Sync {
            seen,
            have,
            cursor: None,
        };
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
        if e == FULL {
            // Out of touch for a while, and another one has its place.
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

    /// The output to use when the other player plays here.
    pub fn set_output(&self, cfg: OutputConfig) {
        *self.output.locked() = Some(cfg);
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
        let img = image::load_from_memory(&b).map_err(|e| e.to_string())?;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// An answer with nothing new in it, `left` before the song ends.
    fn quiet(left: Option<Duration>) -> Reply {
        let mut r = Reply::default();
        if left.is_some() {
            r.snap.state = PlayState::Playing;
            r.snap.duration = left;
        }
        r
    }

    /// How long until it asks again.
    fn next(p: &mut Pace) -> Duration {
        p.caught_up(false);
        p.at.unwrap().saturating_duration_since(Instant::now())
    }

    #[test]
    fn it_asks_less_and_less_until_something_happens() {
        let mut p = Pace::default();
        p.done();
        assert!(next(&mut p) <= SOON);
        for _ in 0..8 {
            p.heard(&quiet(None), Duration::ZERO);
        }
        assert_eq!(p.wait, AGAIN, "it could still come");
        p.did = Instant::now().checked_sub(MOMENT);
        let mut asked = 0;
        while p.wait < EVERY {
            p.heard(&quiet(None), Duration::ZERO);
            asked += 1;
            assert!(asked < 10, "still {:?}", p.wait);
        }
        // Something new, over and over: a scan.
        let news = Reply {
            notes: vec![(1, crate::browse::Note::Info("hi".into()))],
            ..Reply::default()
        };
        for _ in 0..5 {
            p.heard(&news, Duration::ZERO);
            assert_eq!(p.wait, AGAIN);
        }
        // And slow to come.
        p.heard(&news, Duration::from_secs(1));
        assert_eq!(p.wait, Duration::from_secs(2));
        p.done();
        assert_eq!(p.wait, SOON);
    }

    #[test]
    fn it_asks_when_the_song_ends() {
        let mut p = Pace {
            wait: EVERY,
            playing: (PlayState::Playing, None),
            ..Pace::default()
        };
        p.heard(&quiet(Some(EVERY / 2)), Duration::ZERO);
        let t = next(&mut p);
        assert!(t > EVERY / 4 && t < EVERY * 3 / 4, "{t:?}");
        // Once it has ended there's nothing to wait for.
        p.ends = Some(Instant::now());
        assert!(next(&mut p) > EVERY * 3 / 4);
    }

    #[test]
    fn it_waits_for_the_copy_and_never_spins() {
        let mut p = Pace::default();
        assert!(p.at.is_none());
        p.heard(&quiet(None), Duration::ZERO);
        assert!(p.at.is_none(), "not taken in yet");
        assert!(p.wait >= SOON);
        p.caught_up(true);
        assert!(p.at.is_some_and(|t| t <= Instant::now()));
    }
}
