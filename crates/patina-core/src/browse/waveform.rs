//! The playing song's waveform, for a seek bar that draws one.
//!
//! They're only made while something shows them: a front end asks for the
//! one it's drawing on every frame or so, here or on a controller, and
//! that asking is what keeps the next few songs' coming.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::Browser;
use crate::library::loudness::song_key;
use crate::player::Snapshot;

/// How long after it was last asked for a waveform is still wanted. A
/// controller with nothing going on asks about once a second.
const WANTED: Duration = Duration::from_secs(8);

#[derive(Default)]
pub(super) struct Waves {
    asked: Option<Instant>,
    /// The song it was last looked up for, and what there was.
    song: Vec<u8>,
    points: Option<Arc<Vec<u8>>>,
}

impl Waves {
    /// Something's showing them, here or on a controller.
    pub fn wanted(&self) -> bool {
        self.asked.is_some_and(|t| t.elapsed() < WANTED)
    }

    /// A song's just been made: look again if it's the one playing.
    pub fn made(&mut self, song: &[u8]) {
        if self.song == song {
            self.song.clear();
        }
    }

    /// On a controller: what the other player has for its song.
    pub fn heard(&mut self, points: Option<Vec<u8>>) {
        self.points = points.map(Arc::new);
    }
}

impl Browser {
    /// The waveform of the song playing in `s`, for
    /// [`crate::waveform::bars`]. None until it's been made, and for a
    /// song that has none: radio, or one still being downloaded.
    pub fn waveform(&mut self, s: &Snapshot) -> Option<Arc<Vec<u8>>> {
        let new = !self.waves.wanted();
        self.waves.asked = Some(Instant::now());
        if new {
            self.feed_level();
        }
        self.known_waveform(s)
    }

    /// The same, for passing on to a controller: it isn't shown here.
    pub(super) fn known_waveform(&mut self, s: &Snapshot) -> Option<Arc<Vec<u8>>> {
        if self.is_far() {
            return self.waves.points.clone();
        }
        let song = s.track.as_ref().and_then(song_key).unwrap_or_default();
        if song != self.waves.song {
            let made = match (&self.lib, &s.track) {
                (Some(lib), Some(t)) => lib.waveform(t).ok().flatten(),
                _ => None,
            };
            self.waves.points = made.filter(|p| !p.is_empty()).map(Arc::new);
            self.waves.song = song;
        }
        self.waves.points.clone()
    }
}
