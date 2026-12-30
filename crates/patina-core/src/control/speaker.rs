//! The sound of another player, played on this device: the one that's
//! controlled from here, or one that plays here ([`super::play_here`]).
//!
//! It arrives in pieces, with some kept ahead of what's playing for when
//! the network takes its time: Wi-Fi stops for a second or two now and
//! then. The same renderer and outputs play it as play this device's own
//! music, with only the volume on the way: the EQ and the rest were applied
//! where it comes from.
//!
//! With seconds kept ahead, a skip or a pause over there would come late.
//! So the sound comes with marks ([`Piece`]), and is dropped, held or
//! turned down here the moment one says so. A player from before 5.2
//! sends none, and then less is kept.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use rtrb::Producer;

use super::in_step::InStep;
use crate::audio::output::{self, Output, OutputConfig, OutputError};
use crate::audio::render::Renderer;
use crate::audio::scope::Scope;
use crate::audio::{AtomicF64, Shared, SharedRef, StreamFormat};
use crate::cast::RATE;
use crate::cast::controller::Piece;
use crate::dsp::resample;

const CHANNELS: usize = 2;
/// Sound kept ahead. More when it nearly ran out, up to a limit. It isn't
/// less again after: a network that was slow once will be again.
const AHEAD: Duration = Duration::from_millis(1500);
const AHEAD_MAX: Duration = Duration::from_secs(4);
/// The same for a player that sends no marks.
const AHEAD_PLAIN: Duration = Duration::from_millis(600);
const AHEAD_PLAIN_MAX: Duration = Duration::from_secs(2);
/// How much has to be missing from that before more is asked for. A skip or
/// a pause shows in the answers, so this is how late those come.
const STEP: Duration = Duration::from_millis(200);
/// The most to ask for at once, so an answer that gets lost is a small one.
const MOST: Duration = Duration::from_secs(1);
/// And with nothing here yet: it plays the sooner.
const FIRST: Duration = Duration::from_millis(400);
/// What an output's ring holds: more than there ever is.
const RING_SECONDS: usize = 6;
/// Paused, or with nothing to play for this long, the output closes, so
/// the sound card can rest.
const REST: Duration = Duration::from_secs(5);
/// How long the output has to throw away what it had.
const DROP: Duration = Duration::from_millis(150);
/// The ramp at either end, so nothing clicks.
const FADE_MS: u32 = 20;

pub(crate) struct Speaker {
    cfg: OutputConfig,
    scope: Arc<Scope>,
    volume: Arc<AtomicF64>,
    ahead: Duration,
    /// There was that much once, so running low is the network's doing.
    filled: bool,
    /// Whoever sends this sends marks too.
    marks: bool,
    /// Open while there's sound, so a pause lets the sound card rest.
    open: Option<Open>,
    /// The frame that comes next.
    next: u64,
    /// The last one there is, for when what there was from `next` on was
    /// let go of during a pause: it's asked for again after.
    let_go: Option<u64>,
    paused: Option<Instant>,
    /// Since when there's been nothing to play.
    quiet: Option<Instant>,
    /// How loud whoever sends this wants it.
    gain: f64,
    /// Why the output doesn't open, so the log says it once.
    broken: Option<String>,
    /// Whoever sends this says when each frame is to be heard. That one
    /// does all of the above then, in its own way.
    step: Option<InStep>,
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
            ahead: AHEAD_PLAIN,
            filled: false,
            marks: false,
            open: None,
            next: 0,
            let_go: None,
            paused: None,
            quiet: None,
            gain: 1.0,
            broken: None,
            step: None,
        }
    }

    /// Begin with whatever plays now, rather than with the first frame.
    pub fn wherever_it_is(mut self) -> Self {
        self.next = u64::MAX;
        self
    }

    /// The frame to ask for next.
    pub fn next(&self) -> u64 {
        if let Some(s) = &self.step {
            return s.next();
        }
        self.let_go.unwrap_or(self.next)
    }

    /// Whoever sends this sends marks too.
    pub fn marks(&self) -> bool {
        self.marks || self.step.is_some()
    }

    pub fn is_paused(&self) -> bool {
        if let Some(s) = &self.step {
            return s.is_paused();
        }
        self.paused.is_some()
    }

    /// How far it is from being heard when it's meant to, in microseconds:
    /// late, or early below 0. None unless that's known.
    pub fn off_us(&self) -> Option<i32> {
        self.step.as_ref().and_then(InStep::off_us)
    }

    /// It's to play in step, and its output can't say when it's heard.
    pub fn is_guessed(&self) -> bool {
        self.step.as_ref().is_some_and(InStep::is_guessed)
    }

    /// How much there still is to play.
    pub fn left(&self) -> Duration {
        if let Some(s) = &self.step {
            return Duration::from_secs_f64(s.left_frames() as f64 / f64::from(RATE));
        }
        // One that went away plays nothing more: the next piece opens another.
        let plays = self.open.as_ref().filter(|o| o.out.error().is_none());
        plays.map_or(Duration::ZERO, Open::left)
    }

    /// The same in frames of what's sent.
    pub fn left_frames(&self) -> u64 {
        frames(self.left()) as u64
    }

    /// How many frames to fetch now, or how long to wait before asking
    /// again.
    pub fn room(&self) -> Result<usize, Duration> {
        let left = self.left();
        let ahead = self.step.as_ref().map_or(self.ahead, InStep::ahead);
        let short = ahead.saturating_sub(left);
        if self.is_paused() {
            // Always worth asking: the answer waits until there's news.
            return Ok(frames(short.clamp(STEP, MOST)));
        }
        if left.is_zero() {
            return Ok(frames(FIRST));
        }
        match STEP.checked_sub(short) {
            Some(wait) if !wait.is_zero() => Err(wait),
            _ => Ok(frames(short.min(MOST))),
        }
    }

    /// Use another output from here on.
    pub fn set_output(&mut self, cfg: OutputConfig) {
        if let Some(s) = &self.step {
            s.set_output(cfg.clone());
        }
        let now = &self.cfg;
        let same = (now.backend, &now.device, now.buffer_ms, now.resampler)
            == (cfg.backend, &cfg.device, cfg.buffer_ms, cfg.resampler);
        self.cfg = OutputConfig { cast: None, ..cfg };
        if !same {
            self.close();
        }
    }

    /// [`Self::play`], unless it came before: its sender didn't hear that
    /// it had.
    pub fn play_once(&mut self, p: &Piece) -> Result<(), String> {
        let next = self.step.as_ref().map_or(self.next, InStep::next);
        if !p.pcm.is_empty() && next != u64::MAX && p.end() <= next {
            return Ok(());
        }
        self.play(p)
    }

    pub fn play(&mut self, p: &Piece) -> Result<(), String> {
        if p.stamp.is_some() {
            if self.step.is_none() {
                self.close();
                let (cfg, scope) = (self.cfg.clone(), self.scope.clone());
                self.step = Some(InStep::new(cfg, scope, self.volume.clone()));
            }
            let step = self.step.as_ref().expect("made just now");
            return step.play(p);
        }
        self.step = None;
        // Unplugged, perhaps. The next one opens whatever there is now.
        if let Some(e) = self.open.as_ref().and_then(|o| o.out.error()) {
            log::info!("remote control: the output went away: {e}");
            self.close();
            if self.next < p.start {
                // What that one hadn't played comes first.
                return Ok(());
            }
        }
        if p.marked && !self.marks {
            self.marks = true;
            self.ahead = AHEAD;
        }
        if p.cut {
            self.forget();
        }
        if let Some(g) = p.gain {
            self.gain = f64::from(g);
            if let Some(o) = &self.open {
                o.shared.gain.store(self.gain);
            }
        }
        if self.let_go.is_some() {
            if p.paused {
                self.let_go = Some(p.end());
            } else {
                // It plays again: first what it had before the pause.
                self.let_go = None;
                self.paused = None;
            }
            return Ok(());
        }
        if p.pcm.is_empty() {
            self.nothing(p);
            return Ok(());
        }
        self.watch(p);
        self.quiet = None;
        self.push(p)?;
        // Only now: a piece that didn't play is sent again.
        self.next = p.end();
        self.pause(p.paused);
        self.filled |= self.left() >= self.ahead * 3 / 4;
        Ok(())
    }

    fn push(&mut self, p: &Piece) -> Result<(), String> {
        let open = match &mut self.open {
            Some(o) => o,
            None => match Open::new(&self.cfg, &self.scope, &self.volume, self.gain) {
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
        Ok(())
    }

    /// Keep more ahead if `p` only just made it.
    fn watch(&mut self, p: &Piece) {
        let late = self.open.is_some() && self.left() < self.ahead / 4;
        let most = if self.marks {
            AHEAD_MAX
        } else {
            AHEAD_PLAIN_MAX
        };
        let network = self.filled && !p.rested && !p.cut && !self.is_paused();
        if late && network && p.start == self.next && self.ahead < most {
            self.ahead = (self.ahead * 3 / 2).min(most);
            self.filled = false;
            log::info!("remote control: sound came late, keeping {:?}", self.ahead);
        }
    }

    /// There's no sound at the moment.
    fn nothing(&mut self, p: &Piece) {
        if self.next == u64::MAX || p.end() > self.next {
            self.next = p.end();
        }
        self.pause(p.paused);
        if self.paused.is_some_and(|t| t.elapsed() >= REST) {
            return self.close();
        }
        if self.is_paused() || !self.left().is_zero() {
            self.quiet = None;
            return;
        }
        self.filled = false;
        let since = *self.quiet.get_or_insert_with(Instant::now);
        // Without marks, this answer took that long to come.
        if !self.marks || since.elapsed() >= REST {
            self.open = None;
        }
    }

    fn pause(&mut self, on: bool) {
        if on != self.is_paused() {
            self.paused = on.then(Instant::now);
            if let Some(o) = &self.open {
                o.shared.playing.store(!on, Ordering::Relaxed);
            }
        }
    }

    /// Close the output. What it hadn't played is fetched again, unless
    /// whoever sends it keeps nothing for that.
    fn close(&mut self) {
        let left = self.open.take().map_or(Duration::ZERO, |o| o.left());
        let left = frames(left) as u64;
        self.filled = false;
        if self.marks && self.next != u64::MAX {
            let end = self.next;
            self.next = end.saturating_sub(left);
            self.let_go = self.is_paused().then_some(end);
        }
    }

    /// Nothing that came up to now is to be heard any more.
    fn forget(&mut self) {
        self.let_go = None;
        self.filled = false;
        if self
            .open
            .as_ref()
            .is_some_and(|o| !o.forget(self.is_paused()))
        {
            self.open = None;
        }
    }
}

/// How many frames of what's sent that is.
fn frames(t: Duration) -> usize {
    (t.as_secs_f64() * f64::from(RATE)) as usize
}

impl Open {
    fn new(
        cfg: &OutputConfig,
        scope: &Arc<Scope>,
        volume: &Arc<AtomicF64>,
        gain: f64,
    ) -> Result<Open, String> {
        match Self::at(cfg, scope, volume, gain, RATE) {
            Err(OutputError::Rate { got, .. }) => Self::at(cfg, scope, volume, gain, got),
            r => r,
        }
        .map_err(|e| e.to_string())
    }

    fn at(
        cfg: &OutputConfig,
        scope: &Arc<Scope>,
        volume: &Arc<AtomicF64>,
        gain: f64,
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
        let (ring, rx) = rtrb::RingBuffer::new(RING_SECONDS * rate as usize * CHANNELS);
        let shared = Arc::new(Shared {
            playing: AtomicBool::new(true),
            fade_ms: AtomicU32::new(FADE_MS),
            limiter_on: AtomicBool::new(false),
            scope: scope.clone(),
            volume: volume.clone(),
            gain: AtomicF64::new(gain),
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

    /// Throw away what's still to play, without a click. False if the
    /// output doesn't get to it.
    fn forget(&self, paused: bool) -> bool {
        let s = &self.shared;
        self.go_quiet();
        let asked = s.flush_req.fetch_add(1, Ordering::AcqRel) + 1;
        let until = Instant::now() + DROP;
        while s.flush_ack.load(Ordering::Acquire) != asked {
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        s.playing.store(!paused, Ordering::Relaxed);
        true
    }

    fn go_quiet(&self) {
        self.shared.playing.store(false, Ordering::Relaxed);
        let until = Instant::now() + Duration::from_millis(u64::from(FADE_MS) * 3);
        while !self.shared.silent.load(Ordering::Relaxed) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(2));
        }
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
        self.go_quiet();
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
            pcm: vec![0; frames(time) * 4],
            ..Default::default()
        }
    }

    /// From a player that sends marks.
    fn marked(start: u64, time: Duration) -> Piece {
        Piece {
            marked: true,
            ..piece(start, time)
        }
    }

    const MS: Duration = Duration::from_millis(1);

    /// Send it what it asks for until it's full.
    fn fill(s: &mut Speaker) {
        s.play(&marked(0, FIRST)).unwrap();
        while let Ok(n) = s.room() {
            let time = Duration::from_secs_f64(n as f64 / f64::from(RATE));
            s.play(&marked(s.next(), time)).unwrap();
        }
    }

    #[test]
    fn it_fetches_a_little_at_a_time() {
        let mut s = speaker();
        assert_eq!(s.room(), Ok(frames(FIRST)));
        fill(&mut s);
        assert!(s.left() > AHEAD - STEP && s.left() <= AHEAD);
        let wait = s.room().expect_err("there's plenty");
        assert!(wait <= STEP, "{wait:?}");
        std::thread::sleep(wait + 30 * MS);
        let more = s.room().expect("some of it is gone");
        assert!(more >= frames(STEP) && more < frames(STEP * 3), "{more}");
    }

    /// A player from before the marks: its pauses come as late as there's
    /// sound ready, so that's less.
    #[test]
    fn less_is_kept_without_marks() {
        let mut s = speaker();
        let first = piece(0, FIRST);
        s.play(&first).unwrap();
        assert_eq!(s.ahead, AHEAD_PLAIN);
        // Nothing to play for a while: the sound card rests.
        s.play(&piece(first.end(), Duration::ZERO)).unwrap();
        s.play(&piece(first.end(), Duration::ZERO)).unwrap();
        std::thread::sleep(FIRST + 50 * MS);
        s.play(&piece(first.end(), Duration::ZERO)).unwrap();
        assert!(s.open.is_none());
        assert_eq!(s.next(), first.end());
    }

    #[test]
    fn after_a_skip_nothing_old_is_heard() {
        let mut s = speaker();
        fill(&mut s);
        let mut p = marked(s.next() + 1, Duration::ZERO);
        p.cut = true;
        s.play(&p).unwrap();
        assert!(s.left().is_zero());
        assert!(s.open.is_some(), "it needn't open again");
        p = marked(p.end(), FIRST);
        s.play(&p).unwrap();
        std::thread::sleep(50 * MS);
        assert!(s.left() < FIRST, "it plays");
        assert_eq!(s.next(), p.end());
    }

    #[test]
    fn a_pause_loses_nothing() {
        let mut s = speaker();
        fill(&mut s);
        let mut pause = marked(s.next(), Duration::ZERO);
        pause.paused = true;
        s.play(&pause).unwrap();
        std::thread::sleep(50 * MS);
        let left = s.left();
        std::thread::sleep(50 * MS);
        assert_eq!(s.left(), left, "it stands still");
        assert!(s.room().is_ok(), "it still asks what's new");

        // A long one: the output closes.
        s.paused = s.paused.and_then(|t| t.checked_sub(REST));
        s.play(&pause).unwrap();
        assert!(s.open.is_none());
        assert_eq!(s.next(), pause.end(), "there's nothing to ask for yet");
        s.play(&pause).unwrap();
        // Going on, it asks for what it hadn't played.
        s.play(&marked(pause.end(), Duration::ZERO)).unwrap();
        assert!(!s.is_paused());
        let again = pause.end() - s.next();
        assert_eq!(again, frames(left) as u64);
        s.play(&marked(s.next(), FIRST)).unwrap();
        std::thread::sleep(50 * MS);
        assert!(s.left() < FIRST, "it plays");
    }

    #[test]
    fn its_as_loud_as_the_other_player_says() {
        let mut s = speaker();
        let mut p = marked(0, FIRST);
        p.gain = Some(0.25);
        s.play(&p).unwrap();
        let at = |s: &Speaker| s.open.as_ref().unwrap().shared.gain.load();
        assert_eq!(at(&s), 0.25);
        let mut p = marked(p.end(), Duration::ZERO);
        p.gain = Some(1.0);
        s.play(&p).unwrap();
        assert_eq!(at(&s), 1.0, "for what's here already, too");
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
        let p = piece(0, FIRST);
        assert!(s.play_once(&p).is_err());
        assert!(s.play_once(&p).is_err(), "it still doesn't play");
    }

    #[test]
    fn this_devices_volume_changes_as_it_plays() {
        let mut s = speaker();
        s.volume.store(0.5);
        s.play(&piece(0, FIRST)).unwrap();
        let at = |s: &Speaker| s.open.as_ref().unwrap().shared.volume.load();
        assert_eq!(at(&s), 0.5);
        s.volume.store(0.0);
        assert_eq!(at(&s), 0.0);
    }

    #[test]
    fn more_is_kept_after_running_low() {
        let mut s = speaker();
        fill(&mut s);
        assert!(s.filled);
        std::thread::sleep(AHEAD - 200 * MS);
        // After a pause it's not the network's doing.
        let mut p = marked(s.next(), 10 * MS);
        p.rested = true;
        s.play(&p).unwrap();
        assert_eq!(s.ahead, AHEAD);
        s.play(&marked(s.next(), 10 * MS)).unwrap();
        assert_eq!(s.ahead, AHEAD * 3 / 2, "it needn't be heard first");
        s.play(&marked(s.next(), 10 * MS)).unwrap();
        assert_eq!(s.ahead, AHEAD * 3 / 2, "it had no time to fill up");
        for _ in 0..8 {
            s.filled = true;
            s.play(&marked(s.next(), 10 * MS)).unwrap();
        }
        assert_eq!(s.ahead, AHEAD_MAX);
    }
}
