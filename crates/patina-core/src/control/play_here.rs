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
//! - `POST /api/play/song`: a [`Song`]. The answer is a [`Told`].
//! - `POST /api/play/cover?key=`: its cover, as a picture file.
//! - `POST /api/play/end`: done.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::speaker::Speaker;
use crate::audio::AtomicF64;
use crate::audio::output::OutputConfig;
use crate::audio::scope::Scope;
use crate::cast::controller::Piece;
use crate::http_server::Request;
use crate::locks::LockExt;

/// Nothing from whoever plays for this long, and it's gone. It says what
/// it plays more often than that, paused or not.
const GONE: Duration = Duration::from_secs(6);
/// How often a full speaker looks whether it's over.
const LOOK: Duration = Duration::from_millis(100);
/// The biggest cover. They're sent small enough for a screen.
const COVER_MAX: usize = 8 << 20;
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
    Next,
    Previous,
}

/// The answer to a stretch of sound: how many frames to send next.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Took {
    pub frames: usize,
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
    /// The one who plays here, if that's `id`.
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
        if now.guest.as_ref().is_some_and(|g| g.id != id) {
            now.end();
        }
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
        self.speaker(|s| s.play_once(piece))
            .map_err(Refused::Broken)?;
        loop {
            self.now.locked().guest(id)?;
            match self.speaker(|s| s.room()) {
                Ok(frames) => return Ok(Took { frames }),
                Err(_) if stop.load(Ordering::Relaxed) => return Err(Refused::Taken),
                Err(wait) => std::thread::sleep(wait.min(LOOK)),
            }
        }
    }

    fn speaker<T>(&self, f: impl FnOnce(&mut Speaker) -> T) -> T {
        let mut s = self.speaker.locked();
        f(s.get_or_insert_with(|| {
            let cfg = self.output.locked().clone();
            Speaker::new(cfg, self.scope.clone(), self.volume.clone())
        }))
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
        if picture.len() <= COVER_MAX {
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
            Refused::Taken => ("409 Conflict", "somebody else plays there".into()),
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
            rested: false,
            pcm: vec![0; (u64::from(RATE) * ms / 1000 * 4) as usize],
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
