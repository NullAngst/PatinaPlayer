//! Others playing on this device: their sound comes out here, and what
//! it's from is kept for a screen to show.
//!
//! The one who plays sends a stretch of sound, and the answer, which says
//! how much more to send, waits until there's room for that. So this
//! device's sound card sets the pace, as it does for sound that's fetched
//! ([`super::speaker`]). What song it is comes on the side, and the way
//! back takes the buttons pressed here: a TV has a remote.
//!
//! One at a time, and whoever comes last has it: walking up to a speaker
//! with a phone shouldn't take finding out who left theirs connected.
//!
//! - `POST /api/play/start`: play here from now on.
//! - `POST /api/play`: a [`Piece`] of sound. The answer is a [`Took`].
//! - `POST /api/play/clock`: what time it is here, for playing in step with
//!   other devices. The answer is a [`Told`](clock::Told).
//! - `POST /api/play/song`: a [`Song`]. The answer is a [`Told`].
//! - `POST /api/play/cover?key=`: its cover, as a picture file.
//! - `POST /api/play/end`: done.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::speaker::Speaker;
use crate::audio::AtomicF64;
use crate::audio::output::{OutputConfig, heard};
use crate::audio::scope::Scope;
use crate::cast::controller::Piece;
use crate::http_server::Request;
use crate::locks::LockExt;
use crate::output_on::clock;

/// Nothing from whoever plays for this long, and it's gone. It says what
/// it plays more often than that, paused or not.
/// Longer than Wi-Fi takes to come back, and the one who plays to notice.
const GONE: Duration = Duration::from_secs(15);
/// How often a full speaker looks whether it's over.
const LOOK: Duration = Duration::from_millis(100);
/// The biggest cover. They're sent small enough for a screen.
const COVER_MAX: usize = 8 << 20;
/// The longest key a cover has. Ours are 16 characters.
const KEY_MAX: usize = 64;
/// How long a speaker may stay full before its output is taken for stuck:
/// longer than all it ever keeps.
const STUCK: Duration = Duration::from_secs(8);
/// What whoever played here hears once they don't any more.
pub(crate) const ENDED: &str = "it was ended there, or somebody else plays there now";
/// Button presses kept for whoever plays, which asks twice a second.
const PRESSES_MAX: usize = 16;

/// What's playing, for the screen of the device it comes out of.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// What comes after it.
    pub next: String,
    pub playing: bool,
    /// Radio: it has no length and no place in it.
    pub live: bool,
    pub at_ms: u64,
    pub length_ms: u64,
    /// Tells its cover from others. Empty for none.
    pub cover: String,
}

/// A button pressed on this device, for whoever plays here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Press {
    Toggle,
    /// These two for whoever says which it's to be: it may be that already.
    Play,
    Pause,
    Next,
    Previous,
}

/// The answer to a stretch of sound: how many frames to send next.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Took {
    pub frames: usize,
    /// It understands the marks in a [`Piece`]. One from before 5.2
    /// doesn't say.
    #[serde(default)]
    pub marks: bool,
    /// The frame to go on from. Not the one after the last when that has
    /// to be sent again: what's ready is let go of in a long pause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<u64>,
    /// How many frames it has still to play.
    #[serde(default)]
    pub left: u64,
    /// What was pressed here since. Sound is sent far more often than the
    /// song, so a pause gets there sooner.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub presses: Vec<Press>,
    /// Playing in step: how late it is, in microseconds, or early below 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_us: Option<i32>,
    /// Its output can't say when it's heard, so nobody knows how late.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guessed: bool,
}

/// The answer to a [`Song`].
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Told {
    /// Its cover isn't here yet.
    pub cover: bool,
    pub presses: Vec<Press>,
}

/// Why someone's sound isn't played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Somebody else plays here now, or it was ended here.
    Taken,
    /// Nobody does: start first.
    NotStarted,
    /// The output here doesn't work.
    Broken(String),
}

/// Who plays here, and what.
#[derive(Debug, Clone, PartialEq)]
pub struct Playing {
    pub name: String,
    pub song: Song,
    /// Where in the song it is by now.
    pub at: Duration,
}

struct Guest {
    id: String,
    name: String,
    last: Instant,
    song: Song,
    heard: Instant,
    presses: Vec<Press>,
}

#[derive(Default)]
struct Now {
    guest: Option<Guest>,
    /// The last few who had it before, and don't get it back by going on
    /// as if nothing happened.
    past: Vec<String>,
    cover: Option<(String, Arc<Vec<u8>>)>,
}

impl Now {
    /// Whether that's `id`. Waiting for the speaker says nothing of
    /// whether they're still there, so this doesn't count as hearing from
    /// them.
    fn still(&self, id: &str) -> Result<(), Refused> {
        match &self.guest {
            Some(g) if g.id == id => Ok(()),
            None if !self.past.iter().any(|p| p == id) => Err(Refused::NotStarted),
            _ => Err(Refused::Taken),
        }
    }

    /// The one who plays here, if that's `id`, now that they're heard from.
    fn guest(&mut self, id: &str) -> Result<&mut Guest, Refused> {
        let past = self.past.iter().any(|p| p == id);
        match &mut self.guest {
            Some(g) if g.id == id => {
                g.last = Instant::now();
                Ok(g)
            }
            None if !past => Err(Refused::NotStarted),
            _ => Err(Refused::Taken),
        }
    }

    fn end(&mut self) {
        if let Some(g) = self.guest.take() {
            self.past.push(g.id);
            let over = self.past.len().saturating_sub(PRESSES_MAX);
            self.past.drain(..over);
        }
        self.cover = None;
    }
}

/// Plays what others send to this device.
pub struct Receiver {
    now: Mutex<Now>,
    speaker: Mutex<Option<Speaker>>,
    output: Mutex<OutputConfig>,
    scope: Arc<Scope>,
    volume: Arc<AtomicF64>,
    /// Goes up when who plays, or what, changes.
    changes: AtomicU64,
}

impl Receiver {
    pub fn new(output: OutputConfig) -> Self {
        Self {
            now: Mutex::default(),
            speaker: Mutex::default(),
            output: Mutex::new(output),
            scope: Arc::default(),
            volume: Arc::new(AtomicF64::new(1.0)),
            changes: AtomicU64::new(0),
        }
    }

    // ----- For this device -----

    /// Use another output from now on.
    pub fn set_output(&self, cfg: OutputConfig) {
        *self.output.locked() = cfg.clone();
        if let Some(s) = &mut *self.speaker.locked() {
            s.set_output(cfg);
        }
    }

    /// This device's own volume, as a gain, on top of whoever plays.
    pub fn set_volume(&self, gain: f64) {
        self.volume.store(gain);
    }

    /// What goes out, for a visualizer.
    pub fn scope(&self) -> &Arc<Scope> {
        &self.scope
    }

    /// Who plays here now. Also notices when they're gone.
    pub fn playing(&self) -> Option<Playing> {
        let mut now = self.now.locked();
        if now.guest.as_ref()?.last.elapsed() >= GONE {
            // Only out of touch, perhaps: it may start again.
            now.guest = None;
            now.cover = None;
            drop(now);
            self.hush();
            return None;
        }
        let g = now.guest.as_ref()?;
        let since = if g.song.playing {
            g.heard.elapsed()
        } else {
            Duration::ZERO
        };
        let mut at = Duration::from_millis(g.song.at_ms) + since;
        if g.song.length_ms > 0 {
            at = at.min(Duration::from_millis(g.song.length_ms));
        }
        Some(Playing {
            name: g.name.clone(),
            song: g.song.clone(),
            at,
        })
    }

    /// The playing song's cover, as a picture file, by its key.
    pub fn cover(&self) -> Option<(String, Arc<Vec<u8>>)> {
        self.now.locked().cover.clone()
    }

    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::Relaxed)
    }

    /// A button here, for whoever plays.
    pub fn press(&self, p: Press) {
        if let Some(g) = &mut self.now.locked().guest
            && g.presses.len() < PRESSES_MAX
        {
            g.presses.push(p);
        }
    }

    /// Have whoever plays here stop.
    pub fn show_out(&self) {
        self.now.locked().end();
        self.hush();
    }

    /// The speaker goes quiet, and lets go of the sound card.
    fn hush(&self) {
        *self.speaker.locked() = None;
        self.changes.fetch_add(1, Ordering::Relaxed);
    }

    // ----- For whoever plays -----

    /// `id`, called `name`, plays here from now on, whoever did before.
    pub fn start(&self, id: &str, name: &str) {
        let mut now = self.now.locked();
        if let Some(g) = now.guest.as_mut().filter(|g| g.id == id) {
            // Both of its threads found out that it has to start over. What
            // the other one has sent since stays.
            g.last = Instant::now();
            return;
        }
        now.end();
        now.past.retain(|p| p != id);
        now.guest = Some(Guest {
            id: id.into(),
            name: name.into(),
            last: Instant::now(),
            song: Song::default(),
            heard: Instant::now(),
            presses: Vec::new(),
        });
        drop(now);
        self.hush();
        log::info!("{name} plays here");
    }

    /// Play `piece`, and wait until there's room for more.
    pub fn sound(&self, id: &str, piece: &Piece, stop: &AtomicBool) -> Result<Took, Refused> {
        self.now.locked().guest(id)?;
        self.speaker(id, |s| s.play_once(piece))?
            .map_err(Refused::Broken)?;
        let until = Instant::now() + STUCK;
        loop {
            let how = |s: &mut Speaker| {
                let frames = s.room()?;
                Ok::<_, Duration>(Took {
                    frames,
                    marks: true,
                    next: Some(s.next()),
                    left: s.left_frames(),
                    presses: Vec::new(),
                    off_us: s.off_us(),
                    guessed: s.is_guessed(),
                })
            };
            match self.speaker(id, how)? {
                Ok(took) => {
                    let presses = std::mem::take(&mut self.now.locked().guest(id)?.presses);
                    return Ok(Took { presses, ..took });
                }
                // Another server may be about to take over from this one.
                Err(_) if stop.load(Ordering::Relaxed) => return Err(Refused::NotStarted),
                Err(_) if Instant::now() >= until => {
                    // The next piece opens the output anew.
                    self.hush();
                    return Err(Refused::Broken("the output there has stopped".into()));
                }
                Err(wait) => std::thread::sleep(wait.min(LOOK)),
            }
        }
    }

    /// Do something with the speaker, if `id` still plays here.
    fn speaker<T>(&self, id: &str, f: impl FnOnce(&mut Speaker) -> T) -> Result<T, Refused> {
        let mut s = self.speaker.locked();
        // Looked at with the speaker locked. Whoever plays next hushes it
        // first, so what's late from the last one never gets to it.
        self.now.locked().still(id)?;
        Ok(f(s.get_or_insert_with(|| {
            let cfg = self.output.locked().clone();
            Speaker::new(cfg, self.scope.clone(), self.volume.clone())
        })))
    }

    pub fn song(&self, id: &str, song: Song) -> Result<Told, Refused> {
        let mut now = self.now.locked();
        let have = now.cover.as_ref().is_some_and(|(k, _)| *k == song.cover);
        let g = now.guest(id)?;
        let told = Told {
            cover: !song.cover.is_empty() && !have,
            presses: std::mem::take(&mut g.presses),
        };
        // Its place in the song moves by itself.
        let same = Song {
            at_ms: g.song.at_ms,
            ..song.clone()
        } == g.song;
        g.song = song;
        g.heard = Instant::now();
        if g.song.cover.is_empty() {
            now.cover = None;
        }
        if !same {
            self.changes.fetch_add(1, Ordering::Relaxed);
        }
        Ok(told)
    }

    pub fn take_cover(&self, id: &str, key: &str, picture: Vec<u8>) -> Result<(), Refused> {
        let mut now = self.now.locked();
        now.guest(id)?;
        if picture.len() <= COVER_MAX && key.len() <= KEY_MAX {
            now.cover = Some((key.into(), Arc::new(picture)));
            self.changes.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    }

    /// `id` is done.
    pub fn end(&self, id: &str) {
        let mut now = self.now.locked();
        if now.guest.as_ref().is_some_and(|g| g.id == id) {
            now.guest = None;
            now.cover = None;
            drop(now);
            self.hush();
        }
    }

    /// Do what the one called `name`, with the code, asks.
    pub(super) fn answer(
        &self,
        req: Request,
        (id, name): (&str, &str),
        stop: &AtomicBool,
    ) -> Result<serde_json::Value, (&'static str, String)> {
        let came = heard::now();
        let bad = |why: &str| ("400 Bad Request", why.to_string());
        let r = match req.path.as_str() {
            "/api/play/start" => {
                self.start(id, name);
                Ok(serde_json::json!({ "ok": true }))
            }
            "/api/play" => {
                let piece = Piece::from_bytes(&req.body).ok_or_else(|| bad("that isn't sound"))?;
                self.sound(id, &piece, stop).map(|t| serde_json::json!(t))
            }
            "/api/play/clock" => Ok(serde_json::json!(clock::Told::now(came))),
            "/api/play/song" => {
                let song =
                    serde_json::from_slice::<Song>(&req.body).map_err(|e| bad(&e.to_string()))?;
                self.song(id, song.tidy()).map(|t| serde_json::json!(t))
            }
            "/api/play/cover" => {
                let key = req.param("key").and_then(|k| String::from_utf8(k).ok());
                let key = key.ok_or_else(|| bad("whose cover?"))?;
                self.take_cover(id, &key, req.body)
                    .map(|()| serde_json::json!({ "ok": true }))
            }
            "/api/play/end" => {
                self.end(id);
                Ok(serde_json::json!({ "ok": true }))
            }
            _ => return Err(("404 Not Found", String::new())),
        };
        r.map_err(|no| match no {
            Refused::Taken => ("409 Conflict", ENDED.into()),
            Refused::NotStarted => ("428 Precondition Required", "start first".into()),
            Refused::Broken(why) => ("500 Internal Server Error", why),
        })
    }
}

impl Song {
    /// Fit for one line each on a screen, whatever was in the tags.
    fn tidy(mut self) -> Self {
        for s in [
            &mut self.title,
            &mut self.artist,
            &mut self.album,
            &mut self.next,
        ] {
            let words = s.split(|c: char| c.is_whitespace() || c.is_control());
            let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
            *s = words.join(" ").chars().take(300).collect();
        }
        if self.cover.len() > KEY_MAX {
            self.cover.clear();
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::output::Backend;
    use crate::cast::RATE;

    fn receiver() -> Receiver {
        Receiver::new(OutputConfig {
            backend: Backend::Null,
            ..Default::default()
        })
    }

    fn piece(start: u64, ms: u64) -> Piece {
        Piece {
            start,
            pcm: vec![0; (u64::from(RATE) * ms / 1000 * 4) as usize],
            ..Default::default()
        }
    }

    static GO: AtomicBool = AtomicBool::new(false);

    #[test]
    fn it_paces_whoever_plays() {
        let r = receiver();
        assert_eq!(r.sound("a", &piece(0, 10), &GO), Err(Refused::NotStarted));
        r.start("a", "PC");
        let first = r.sound("a", &piece(0, 0), &GO).unwrap().frames as u64;
        assert!(first > 0, "nothing is here yet");
        let began = Instant::now();
        let mut at = 0;
        let mut want = first;
        while at < u64::from(RATE) {
            let p = piece(at, want * 1000 / u64::from(RATE));
            at = p.end();
            want = r.sound("a", &p, &GO).unwrap().frames as u64;
        }
        let took = began.elapsed();
        assert!(
            took > Duration::from_millis(600) && took < Duration::from_millis(1600),
            "a second of sound took {took:?}"
        );
    }

    /// Both of its threads find out at once that it has to start over.
    #[test]
    fn starting_twice_loses_nothing() {
        let r = receiver();
        r.start("a", "PC");
        r.sound("a", &piece(0, 400), &GO).unwrap();
        r.press(Press::Pause);
        r.start("a", "PC");
        let took = r.sound("a", &piece(0, 0), &GO).unwrap();
        assert_eq!(took.presses, [Press::Pause]);
        assert!(took.left > 0 && took.next == Some(u64::from(RATE) * 2 / 5));
    }

    #[test]
    fn the_last_to_come_has_it() {
        let r = receiver();
        r.start("a", "PC");
        r.start("b", "Phone");
        assert_eq!(r.playing().unwrap().name, "Phone");
        assert_eq!(r.sound("a", &piece(0, 0), &GO), Err(Refused::Taken));
        // The first one leaving doesn't end what the second plays.
        r.end("a");
        assert!(r.playing().is_some());
        // It can come back, by starting anew.
        r.start("a", "PC");
        assert!(r.sound("a", &piece(0, 0), &GO).is_ok());
        r.show_out();
        assert_eq!(r.playing(), None);
        assert_eq!(r.song("a", Song::default()), Err(Refused::Taken));
    }

    #[test]
    fn the_screen_hears_what_plays() {
        let r = receiver();
        r.start("a", "PC");
        let song = Song {
            title: "One".into(),
            playing: true,
            at_ms: 1_000,
            length_ms: 60_000,
            cover: "k".into(),
            ..Default::default()
        };
        let was = r.changes();
        let told = r.song("a", song.clone()).unwrap();
        assert!(told.cover && told.presses.is_empty());
        assert!(r.changes() > was);
        r.take_cover("a", "k", vec![1, 2, 3]).unwrap();
        r.press(Press::Next);
        // Further on in the same song: nothing to draw anew.
        let was = r.changes();
        let on = Song {
            at_ms: 2_000,
            ..song.clone()
        };
        let told = r.song("a", on).unwrap();
        assert_eq!(told.presses, [Press::Next]);
        assert!(!told.cover, "it's here");
        assert_eq!(r.changes(), was);
        assert!(r.song("a", song).unwrap().presses.is_empty(), "said once");
        std::thread::sleep(Duration::from_millis(30));
        assert!(r.playing().unwrap().at > Duration::from_millis(1_020));
    }

    #[test]
    fn a_title_stays_on_its_line() {
        let s = Song {
            title: "A\nB\u{1b}[2J".into(),
            ..Default::default()
        };
        assert_eq!(s.tidy().title, "A B [2J");
    }
}
