//! The sound of another player, played on this device: the one that's
//! controlled from here, or one that plays here ([`super::play_here`]).
//!
//! It arrives in pieces, with a little kept ahead of what's playing for
//! when the network takes its time. The same renderer and outputs play it
//! as play this device's own music, with only this device's volume on the
//! way: the EQ and the rest were applied where it comes from.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use rtrb::Producer;

use crate::audio::output::{self, Output, OutputConfig, OutputError};
use crate::audio::render::Renderer;
use crate::audio::scope::Scope;
use crate::audio::{AtomicF64, Shared, SharedRef, StreamFormat};
use crate::cast::RATE;
use crate::cast::controller::Piece;
use crate::dsp::resample;

const CHANNELS: usize = 2;
/// Sound kept ahead. More when it ran out, up to a limit.
const AHEAD: Duration = Duration::from_millis(300);
const AHEAD_MAX: Duration = Duration::from_secs(2);
/// The ramp at either end, so nothing clicks.
const FADE_MS: u32 = 20;

pub(super) struct Speaker {
    cfg: OutputConfig,
    scope: Arc<Scope>,
    volume: Arc<AtomicF64>,
    ahead: Duration,
    /// Open while there's sound, so a pause lets the sound card rest.
    open: Option<Open>,
    /// The frame that comes next.
    next: u64,
    /// Why the output doesn't open, so the log says it once.
    broken: Option<String>,
}

struct Open {
    ring: Producer<f64>,
    shared: SharedRef,
    out: Box<dyn Output>,
    rate: u32,
    /// For a sound card that doesn't take [`RATE`].
    resample: Option<resample::Stream>,
    buf: Vec<f64>,
}

impl Speaker {
    /// `volume` is a gain, which can change as it plays.
    pub fn new(cfg: OutputConfig, scope: Arc<Scope>, volume: Arc<AtomicF64>) -> Self {
        Self {
            // On this device, wherever its own music goes.
            cfg: OutputConfig { cast: None, ..cfg },
            scope,
            volume,
            ahead: AHEAD,
            open: None,
            next: 0,
            broken: None,
        }
    }

    /// How many frames to fetch now, or how long to wait before asking
    /// again: half of what's kept ahead goes at a time.
    pub fn room(&self) -> Result<usize, Duration> {
        // One that went away plays nothing more: the next piece opens another.
        let plays = self.open.as_ref().filter(|o| o.out.error().is_none());
        let left = plays.map_or(Duration::ZERO, Open::left);
        match left.checked_sub(self.ahead / 2) {
            Some(wait) if !wait.is_zero() => Err(wait),
            _ => Ok(((self.ahead - left).as_secs_f64() * f64::from(RATE)) as usize),
        }
    }

    /// Use another output from here on.
    pub fn set_output(&mut self, cfg: OutputConfig) {
        let now = &self.cfg;
        let same = (now.backend, &now.device, now.buffer_ms, now.resampler)
            == (cfg.backend, &cfg.device, cfg.buffer_ms, cfg.resampler);
        self.cfg = OutputConfig { cast: None, ..cfg };
        if !same {
            self.open = None;
        }
    }

    /// [`Self::play`], unless it came before: its sender didn't hear that
    /// it had.
    pub fn play_once(&mut self, p: &Piece) -> Result<(), String> {
        if !p.pcm.is_empty() && p.end() <= self.next {
            return Ok(());
        }
        self.play(p)
    }

    pub fn play(&mut self, p: &Piece) -> Result<(), String> {
        // Unplugged, perhaps. The next one opens whatever there is now.
        if let Some(e) = self.open.as_ref().and_then(|o| o.out.error()) {
            log::info!("remote control: the output went away: {e}");
            self.open = None;
        }
        if p.pcm.is_empty() {
            // Paused, and for long enough to have played what there was.
            self.open = None;
            // What the network needed before a pause, it may not need now.
            self.ahead = (self.ahead * 2 / 3).max(AHEAD);
            return Ok(());
        }
        let late = self.open.as_ref().is_some_and(|o| o.left().is_zero());
        if late && !p.rested && p.start == self.next {
            self.ahead = (self.ahead * 3 / 2).min(AHEAD_MAX);
            log::info!("remote control: sound came late, keeping {:?}", self.ahead);
        }
        let open = match &mut self.open {
            Some(o) => o,
            None => match Open::new(&self.cfg, &self.scope, &self.volume) {
                Ok(open) => {
                    self.broken = None;
                    self.open.insert(open)
                }
                Err(why) => {
                    if self.broken.as_ref() != Some(&why) {
                        log::warn!("can't play what another device sends: {why}");
                        self.broken = Some(why.clone());
                    }
                    return Err(why);
                }
            },
        };
        open.push(&p.pcm);
        // Only now: a piece that didn't play is sent again.
        self.next = p.end();
        Ok(())
    }
}

impl Open {
    fn new(
        cfg: &OutputConfig,
        scope: &Arc<Scope>,
        volume: &Arc<AtomicF64>,
    ) -> Result<Open, String> {
        match Self::at(cfg, scope, volume, RATE) {
            Err(OutputError::Rate { got, .. }) => Self::at(cfg, scope, volume, got),
            r => r,
        }
        .map_err(|e| e.to_string())
    }

    fn at(
        cfg: &OutputConfig,
        scope: &Arc<Scope>,
        volume: &Arc<AtomicF64>,
        rate: u32,
    ) -> Result<Open, OutputError> {
        let resample = (rate != RATE)
            .then(|| resample::Stream::new(RATE, rate, CHANNELS as u16, cfg.resampler))
            .transpose()
            .map_err(OutputError::Cast)?;
        let format = StreamFormat {
            rate,
            channels: CHANNELS as u16,
            mask: 0b11,
        };
        // Twice the most that's kept: there's always room.
        let most = AHEAD_MAX.as_secs() as usize * 2 * rate as usize * CHANNELS;
        let (ring, rx) = rtrb::RingBuffer::new(most);
        let shared = Arc::new(Shared {
            playing: AtomicBool::new(true),
            fade_ms: AtomicU32::new(FADE_MS),
            limiter_on: AtomicBool::new(false),
            scope: scope.clone(),
            volume: volume.clone(),
            ..Shared::default()
        });
        let out = output::open(cfg, Renderer::new(rx, shared.clone(), format))?;
        Ok(Open {
            ring,
            shared,
            out,
            rate,
            resample,
            buf: Vec::new(),
        })
    }

    /// How much is still to play.
    fn left(&self) -> Duration {
        let samples = self.ring.buffer().capacity() - self.ring.slots();
        Duration::from_secs_f64((samples / CHANNELS) as f64 / f64::from(self.rate))
    }

    fn push(&mut self, pcm: &[u8]) {
        self.buf.clear();
        let samples = pcm.as_chunks().0.iter();
        self.buf
            .extend(samples.map(|&b| f64::from(i16::from_le_bytes(b)) / 32768.0));
        let mut resampled = Vec::new();
        let samples = match &mut self.resample {
            Some(r) => {
                r.push(&self.buf, &mut resampled);
                &resampled
            }
            None => &self.buf,
        };
        let n = samples.len().min(self.ring.slots() / CHANNELS * CHANNELS);
        if let Ok(chunk) = self.ring.write_chunk_uninit(n) {
            chunk.fill_from_iter(samples.iter().copied());
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.shared.playing.store(false, Ordering::Relaxed);
        let until = Instant::now() + Duration::from_millis(u64::from(FADE_MS) * 3);
        while !self.shared.silent.load(Ordering::Relaxed) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::output::Backend;

    fn speaker() -> Speaker {
        let cfg = OutputConfig {
            backend: Backend::Null,
            ..Default::default()
        };
        Speaker::new(cfg, Arc::default(), Arc::new(AtomicF64::new(1.0)))
    }

    fn piece(start: u64, time: Duration) -> Piece {
        Piece {
            start,
            rested: false,
            pcm: vec![0; (time.as_millis() * u128::from(RATE) / 1000) as usize * 4],
        }
    }

    #[test]
    fn it_fetches_as_it_plays() {
        let mut s = speaker();
        let all = s.room().expect("nothing is here yet");
        assert_eq!(all, (AHEAD.as_secs_f64() * f64::from(RATE)) as usize);
        let first = piece(0, AHEAD);
        s.play(&first).unwrap();
        let wait = s.room().expect_err("there's plenty");
        assert!(wait <= AHEAD / 2 && wait > AHEAD / 4, "{wait:?}");
        std::thread::sleep(wait + Duration::from_millis(30));
        let more = s.room().expect("half of it is gone");
        assert!(more >= all / 2 && more < all, "{more} of {all}");
        // Nothing to play for a while: the sound card rests.
        s.play(&piece(first.end(), Duration::ZERO)).unwrap();
        assert!(s.open.is_none());
    }

    /// A sound card somebody else has, say.
    #[test]
    fn a_piece_that_didnt_play_isnt_taken_for_one_that_did() {
        let cfg = OutputConfig {
            backend: Backend::Alsa,
            device: Some("no-such-card".into()),
            ..Default::default()
        };
        let mut s = Speaker::new(cfg, Arc::default(), Arc::new(AtomicF64::new(1.0)));
        let p = piece(0, AHEAD);
        assert!(s.play_once(&p).is_err());
        assert!(s.play_once(&p).is_err(), "it still doesn't play");
    }

    #[test]
    fn this_devices_volume_changes_as_it_plays() {
        let mut s = speaker();
        s.volume.store(0.5);
        s.play(&piece(0, AHEAD)).unwrap();
        let at = |s: &Speaker| s.open.as_ref().unwrap().shared.volume.load();
        assert_eq!(at(&s), 0.5);
        s.volume.store(0.0);
        assert_eq!(at(&s), 0.0);
    }

    #[test]
    fn more_is_kept_after_running_out() {
        let short = Duration::from_millis(30);
        let run_out = || std::thread::sleep(Duration::from_millis(120));
        let mut s = speaker();
        let a = piece(0, short);
        s.play(&a).unwrap();
        run_out();
        // After a pause it's not the network's doing.
        let mut b = piece(a.end(), short);
        b.rested = true;
        s.play(&b).unwrap();
        assert_eq!(s.ahead, AHEAD);
        let mut at = b.end();
        for _ in 0..8 {
            run_out();
            let p = piece(at, short);
            s.play(&p).unwrap();
            at = p.end();
        }
        assert_eq!(s.ahead, AHEAD_MAX);
    }
}
