//! Playing on another PatinaPlayer that lets others do that
//! ([`super::play_here`]): this player's sound goes there, with what it's
//! from, and the buttons pressed there come back.
//!
//! The player's output fills an [`Outlet`], as it does for a controller.
//! One thread here takes the sound out of that and sends it on, as fast as
//! the answers ask for it. Another says what's playing, twice a second:
//! that's also how the other end knows this one is still here while
//! nothing plays.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::UNREACHED;
use super::client::Client;
use super::play_here::{ENDED, Press, Song, Told, Took};
use crate::audio::AtomicF64;
use crate::audio::output::heard;
use crate::cast::Target;
use crate::cast::controller::{Ask, GROUP, Outlet, Piece};
use crate::http_server::percent_encode;
use crate::locks::LockExt;
use crate::output_on::clock::{self, Clock};
use crate::output_on::limits;
use crate::player::{Command, PlayState, Player};

/// How often it says what's playing.
const TELL: Duration = Duration::from_millis(500);
/// How long the other end may be out of reach before that's it. Wi-Fi
/// takes a few seconds to come back by itself, and a box that's being
/// updated a few more to start again.
const PATIENCE: Duration = Duration::from_secs(20);
/// Before trying again, but for the first time: the connection broke, and
/// a new one may do.
const AGAIN: Duration = Duration::from_millis(400);
/// For an answer that waits until there's room for more sound, a few
/// seconds at the very most.
const SOUND: Duration = Duration::from_secs(6);
const ANSWER: Duration = Duration::from_secs(6);
/// How long to wait for sound here before saying that there's none.
const WAIT: Duration = Duration::from_secs(1);
/// A cover is a few hundred kilobytes.
const COVER: Duration = Duration::from_secs(20);
/// How long the last song's may stay up while this one's is on its way.
const STALE: Duration = Duration::from_secs(2);
/// Its size, for a TV.
const COVER_SIZE: u32 = 900;

/// Why it can't play there.
#[derive(Debug, Clone, PartialEq, Eq)]
enum No {
    /// It started again, or gave up on this end: begin anew.
    StartFirst,
    /// Perhaps in a moment.
    Unreached(String),
    /// It answers, and can't play: its sound card is off, or taken.
    Broken(String),
    /// That won't change.
    Never(String),
}

/// What it takes for a device to play in step with others.
#[derive(Debug)]
pub struct Step {
    clock: Mutex<Clock>,
    /// How much later than the others it plays, in nanoseconds: whatever
    /// is behind it may take its time with the sound, or not.
    pub delay: AtomicI64,
    /// How loud it is, next to the others.
    pub gain: AtomicF64,
    /// What it said last of how late it is, in microseconds.
    pub off: Mutex<Option<i32>>,
    /// It can't say.
    pub guessed: AtomicBool,
}

impl Step {
    pub fn new(delay_ns: i64, gain: f64) -> Self {
        Self {
            clock: Mutex::default(),
            delay: AtomicI64::new(delay_ns),
            gain: AtomicF64::new(gain),
            off: Mutex::default(),
            guessed: AtomicBool::new(false),
        }
    }

    /// `piece` as that device is to have it: with times on its clock. None
    /// while what that says isn't known.
    fn fit(&self, mut piece: Piece) -> Option<Piece> {
        let delay = self.delay.load(Ordering::Relaxed);
        if let Some(line) = piece.stamp.as_mut().and_then(|s| s.line.as_mut()) {
            line.due = self.clock.locked().there(line.due)? + delay;
        }
        piece.gain = piece.gain.map(|g| g * self.gain.load() as f32);
        Some(piece)
    }
}

/// This player's sound going to another device, until it's dropped.
pub struct PlayThere {
    target: Target,
    stop: Arc<AtomicBool>,
    why: Arc<Mutex<Option<String>>>,
    well: Arc<Mutex<Instant>>,
}

struct Way {
    client: Client,
    player: Player,
    outlet: Arc<Outlet>,
    target: Target,
    stop: Arc<AtomicBool>,
    why: Arc<Mutex<Option<String>>>,
    /// It plays in step with others.
    step: Option<Arc<Step>>,
    /// When either thread last got through.
    well: Arc<Mutex<Instant>>,
    /// When it last started over there. Both threads hear that it has to,
    /// and it's one of them that does.
    started: Mutex<Option<Instant>>,
}

/// See whether `client` can play there, and be the one who does from now
/// on. For the moment a device is picked: a wrong code shows right away.
pub fn start(client: &Client) -> Result<(), String> {
    say_start(client).map_err(|no| match no {
        No::Unreached(why) | No::Broken(why) | No::Never(why) => why,
        No::StartFirst => "it didn't answer".into(),
    })
}

impl PlayThere {
    /// Send what `player` plays to `target`, by way of `client`, which has
    /// [`start`]ed.
    pub fn new(client: Client, player: &Player, target: Target) -> Self {
        Self::with(client, player, target, None)
    }

    /// The same as one of several devices that play in step.
    pub fn in_step(client: Client, player: &Player, target: Target, step: Arc<Step>) -> Self {
        Self::with(client, player, target, Some(step))
    }

    fn with(client: Client, player: &Player, target: Target, step: Option<Arc<Step>>) -> Self {
        let there = Self {
            target: target.clone(),
            stop: Arc::default(),
            why: Arc::default(),
            well: Arc::new(Mutex::new(Instant::now())),
        };
        let way = Arc::new(Way {
            client,
            player: player.clone(),
            outlet: player.outlet().clone(),
            target,
            stop: there.stop.clone(),
            why: there.why.clone(),
            step,
            well: there.well.clone(),
            started: Mutex::default(),
        });
        let (telling, checking) = (way.clone(), way.clone());
        let threads = [
            spawn("patina-play-there", move || way.send()),
            spawn("patina-play-tell", move || telling.tell()),
            match checking.step.clone() {
                Some(step) => spawn("patina-play-clock", move || checking.check(&step)),
                None => spawn("patina-play-clock", || ()),
            },
        ];
        if let Some(e) = threads.into_iter().find_map(Result::err) {
            *there.why.locked() = Some(e.to_string());
        }
        there
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    /// How long it hasn't answered. Half a second or so is as usual, while
    /// it's paused too.
    pub fn quiet_for(&self) -> Duration {
        self.well.locked().elapsed()
    }

    /// Why it stopped, once it has.
    pub fn over(&self) -> Option<String> {
        self.why.locked().clone()
    }
}

impl Drop for PlayThere {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new().name(name.into()).spawn(f)
}

impl Way {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn give_up(&self, why: String) {
        self.why.locked().get_or_insert(why);
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Do `f` until it works, starting anew where that's what it takes.
    /// None if it's over.
    fn keep_at<T>(&self, f: impl Fn() -> Result<T, No>) -> Option<T> {
        let mut again = Duration::ZERO;
        let since = Instant::now();
        while !self.stopped() {
            let no = match f() {
                Ok(t) => {
                    *self.well.locked() = Instant::now();
                    return Some(t);
                }
                Err(No::StartFirst) => match self.start_over() {
                    Ok(()) => No::StartFirst,
                    Err(no) => no,
                },
                Err(no) => no,
            };
            match no {
                No::Never(why) => self.give_up(why),
                No::Unreached(why) if self.well.locked().elapsed() >= PATIENCE => {
                    self.give_up(why);
                }
                // Saying what's playing still gets through, so it's not
                // `well` that tells.
                No::Broken(why) if since.elapsed() >= PATIENCE => self.give_up(why),
                _ => std::thread::sleep(std::mem::replace(&mut again, AGAIN)),
            }
        }
        None
    }

    fn start_over(&self) -> Result<(), No> {
        let mut started = self.started.locked();
        if started.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
            say_start(&self.client)?;
            *started = Some(Instant::now());
        }
        Ok(())
    }

    /// The sound, for as long as it goes there.
    fn send(&self) {
        let (mut from, mut frames) = (0, 1);
        let mut ask = Ask::default();
        let mut who = self.target.addr.as_str();
        if self.step.is_some() {
            // Wherever the others are.
            (who, from) = (GROUP, u64::MAX);
            ask.marks = true;
        }
        while !self.stopped() {
            let Some(piece) = self.outlet.take(who, from, frames, ask, &self.stop) else {
                // The player hasn't got round to it yet, or it plays
                // elsewhere now, and this is about to be dropped.
                std::thread::sleep(AGAIN / 10);
                continue;
            };
            let piece = match &self.step {
                None => piece,
                Some(step) => match step.fit(piece) {
                    Some(piece) => piece,
                    None => {
                        std::thread::sleep(AGAIN / 20);
                        continue;
                    }
                },
            };
            let Some(took) = self.keep_at(|| send_piece(&self.client, &piece)) else {
                return;
            };
            from = took.next.unwrap_or(piece.end());
            frames = took.frames.max(1);
            if took.marks {
                ask = Ask {
                    marks: true,
                    hold: WAIT,
                    held: piece.paused,
                    left: took.left,
                };
            }
            if let Some(step) = &self.step {
                *step.off.locked() = took.off_us;
                step.guessed.store(took.guessed, Ordering::Relaxed);
            }
            self.pressed(took.presses);
        }
    }

    /// What time it is there, over and over.
    fn check(&self, step: &Step) {
        let mut n = 0;
        while !self.stopped() {
            let asked = heard::now();
            let told = post(&self.client, "/api/play/clock", &[], ANSWER);
            let back = heard::now();
            match told.and_then(|t| read::<clock::Told>(&t)) {
                Ok(told) => step.clock.locked().checked(asked, &told, back),
                Err(No::Never(why)) => return self.give_up(why),
                // The others find out too, and do something about it.
                Err(_) => {}
            }
            n += 1;
            let wait = if n < limits::CHECK_FIRST {
                limits::CHECK_SOON
            } else {
                limits::CHECK_EVERY
            };
            let until = Instant::now() + wait;
            while Instant::now() < until && !self.stopped() {
                std::thread::sleep(wait.min(AGAIN / 10));
            }
        }
    }

    /// What it's from, and what's pressed there. And that it's over.
    fn tell(&self) {
        let mut cover = Cover::default();
        while !self.stopped() {
            let song = Song {
                cover: cover.key(&self.player),
                ..now_playing(&self.player)
            };
            let Some(told) = self.keep_at(|| send_song(&self.client, &song)) else {
                break;
            };
            self.pressed(told.presses);
            if told.cover
                && let Some(picture) = cover.picture(&song.cover)
            {
                let key = percent_encode(song.cover.as_bytes());
                let _ = post(
                    &self.client,
                    &format!("/api/play/cover?key={key}"),
                    &picture,
                    COVER,
                );
            }
            self.wait(&song, &cover);
        }
        // Not when the other end said it's over.
        if self.why.locked().is_none() {
            let _ = post(&self.client, "/api/play/end", &[], ANSWER);
        }
        self.client.bye();
    }

    /// Buttons pressed at the other end.
    fn pressed(&self, all: Vec<Press>) {
        for p in all {
            self.player.send(match p {
                Press::Toggle => Command::TogglePause,
                Press::Play => Command::Play,
                Press::Pause => Command::Pause,
                Press::Next => Command::Next,
                Press::Previous => Command::Back,
            });
        }
    }

    /// Until it's time to say it again, or there's something else to say.
    fn wait(&self, said: &Song, cover: &Cover) {
        let until = Instant::now() + TELL;
        while Instant::now() < until && !self.stopped() {
            std::thread::sleep(TELL / 10);
            let now = now_playing(&self.player);
            if now.playing != said.playing || now.title != said.title || cover.found_one() {
                return;
            }
        }
    }
}

/// The playing song's cover, looked for on a thread of its own: it may
/// have to come from a server first.
#[derive(Default)]
struct Cover {
    of: Option<PathBuf>,
    /// As of when: it can be given another one while it plays.
    changes: u64,
    /// What the thread came back with, once it has. It may be none.
    found: Arc<Mutex<Option<Option<Picture>>>>,
    /// The one to show. The last song's stays while this one's is looked
    /// for: on an album it's the same one, and otherwise the picture would
    /// go blank between any two songs.
    shown: Option<Picture>,
    since: Option<Instant>,
}

/// What tells it from others, and its file's bytes.
type Picture = (String, Vec<u8>);

impl Cover {
    /// Tells the cover of what `player` plays from others. Empty for none.
    fn key(&mut self, player: &Player) -> String {
        let track = player.snapshot().track.and_then(|t| t.art_path());
        let changes = crate::cover::changes();
        if track != self.of || changes != self.changes {
            self.changes = changes;
            self.found = Arc::default();
            self.since = Some(Instant::now());
            self.of.clone_from(&track);
            match track {
                Some(track) => {
                    let found = self.found.clone();
                    let _ = spawn("patina-play-cover", move || {
                        let file = crate::art::cached_file(&track, COVER_SIZE);
                        let bytes = file.and_then(|f| std::fs::read(f).ok());
                        *found.locked() = Some(bytes.map(|b| (name_of(&b), b)));
                    });
                }
                None => *self.found.locked() = Some(None),
            }
        }
        if let Some(found) = self.found.locked().take() {
            self.shown = found;
            self.since = None;
        } else if self.since.is_some_and(|t| t.elapsed() >= STALE) {
            self.shown = None;
        }
        let shown = self.shown.as_ref();
        shown.map(|(k, _)| k.clone()).unwrap_or_default()
    }

    /// There's another one to tell of.
    fn found_one(&self) -> bool {
        self.found.locked().is_some()
    }

    fn picture(&self, key: &str) -> Option<Vec<u8>> {
        let shown = self.shown.as_ref().filter(|(k, _)| k == key);
        shown.map(|(_, b)| b.clone())
    }
}

/// The same for the same picture: an album's songs share one.
fn name_of(picture: &[u8]) -> String {
    let mut h = DefaultHasher::new();
    picture.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn now_playing(player: &Player) -> Song {
    let s = player.snapshot();
    let Some(t) = s.track else {
        return Song::default();
    };
    let ms = |d: Duration| d.as_millis() as u64;
    let next = {
        let q = player.queue();
        let after = q
            .play_order()
            .iter()
            .skip_while(|id| Some(**id) != s.current);
        let next = after.skip(1).find_map(|id| q.get(*id));
        next.map(|e| e.info.display_title()).unwrap_or_default()
    };
    // Radio says what's on in its stream, and its name is the title.
    let station = t.display_title();
    let (title, artist) = match s.live_title.filter(|l| s.live && !l.is_empty()) {
        Some(on) => (on, station),
        None => (station, t.artist.unwrap_or_default()),
    };
    Song {
        title,
        artist,
        album: t.album.unwrap_or_default(),
        next,
        playing: s.state == PlayState::Playing,
        live: s.live,
        at_ms: ms(s.position),
        length_ms: s.duration.map_or(0, ms),
        cover: String::new(),
    }
}

// ----- What goes over -----

fn say_start(c: &Client) -> Result<(), No> {
    post(c, "/api/play/start", &[], ANSWER).map(|_| ())
}

fn send_piece(c: &Client, p: &Piece) -> Result<Took, No> {
    read(&post(c, "/api/play", &p.to_bytes(), SOUND)?)
}

fn send_song(c: &Client, s: &Song) -> Result<Told, No> {
    let body = serde_json::to_vec(s).map_err(|e| No::Never(e.to_string()))?;
    read(&post(c, "/api/play/song", &body, ANSWER)?)
}

fn read<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, No> {
    serde_json::from_slice(body).map_err(|e| No::Never(e.to_string()))
}

fn post(c: &Client, path: &str, body: &[u8], patience: Duration) -> Result<Vec<u8>, No> {
    let (status, answer) = c
        .ask(&format!("POST {path}"), body, patience)
        .map_err(|e| unreached(c, e))?;
    match status {
        200..=299 => Ok(answer),
        428 => Err(No::StartFirst),
        409 => Err(No::Never(ENDED.into())),
        404 => Err(No::Never(format!(
            "{} needs PatinaPlayer 5.1 or newer",
            c.addr()
        ))),
        501 => Err(No::Never(format!(
            "{} doesn't let others play on it. \"Let others play here\" is in its Settings, under Remote control",
            c.addr()
        ))),
        // Its own music may only just be making way for this.
        500 => Err(No::Broken(String::from_utf8(answer).unwrap_or_default())),
        _ => Err(No::Never(match String::from_utf8(answer) {
            Ok(why) if !why.is_empty() => why,
            _ => format!("{} answered {status}", c.addr()),
        })),
    }
}

/// Only what says so is worth another try: a wrong code stays wrong, and
/// each try counts as a guess.
fn unreached(c: &Client, why: String) -> No {
    let slow = why == format!("{} took too long", c.addr());
    if slow || why.starts_with(UNREACHED) {
        No::Unreached(why)
    } else {
        No::Never(why)
    }
}
