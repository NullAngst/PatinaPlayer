//! Playing another device's sound here at the very time it's meant to be
//! heard, so that several devices play as one ([`crate::output_on`]).
//!
//! The sound comes with a [`Line`]: this frame is heard at that time. A
//! thread here keeps the output's ring filled just ahead of what it takes.
//! For each bit it adds, it works out when that will leave the speakers,
//! from what the output says ([`heard`]), and which frame is due then. A
//! little off, it plays a touch faster or slower until it's right: no two
//! sound cards run at quite the same speed. Far off, it jumps, with a short
//! fade.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rtrb::Producer;

use crate::audio::output::heard::{self, Heard, ns};
use crate::audio::output::{self, Output, OutputConfig, OutputError};
use crate::audio::render::Renderer;
use crate::audio::scope::Scope;
use crate::audio::{AtomicF64, Shared, SharedRef, StreamFormat};
use crate::cast::RATE;
use crate::cast::controller::Piece;
use crate::dsp::bend::Bend;
use crate::locks::LockExt;
use crate::output_on::limits;
use crate::output_on::timeline::Line;

const CHANNELS: usize = 2;
/// Made at a time: 10 ms, more or less.
const CHUNK: usize = 480;
/// How often the ring is looked at.
const TICK: Duration = Duration::from_millis(5);
/// How many of the last looks at where it is count, a second's worth, and
/// how few will do.
const LOOKS: usize = 100;
const LOOKS_MIN: usize = 20;
/// Sound kept after it was played, for a pause that stopped a little later
/// here than it was meant to.
const KEPT: u64 = RATE as u64;
/// The ring holds more than there ever is in it.
const RING: usize = RATE as usize * 4;
/// With nothing to play for this long, the output closes. Longer than a
/// pause usually is, since opening it again takes a moment.
const REST: Duration = Duration::from_secs(30);
/// How long an output has to say when it's heard, before it's guessed.
const SILENT_OUTPUT: Duration = Duration::from_millis(1000);
/// At the start of a line. It's likely the start of a song.
const FADE_START: Duration = Duration::from_millis(3);
/// How long to wait before opening an output that wouldn't.
const REOPEN: Duration = Duration::from_millis(500);

type Frame = [f32; CHANNELS];

/// A row of frames, the first one numbered.
#[derive(Debug, Default)]
struct Row {
    first: u64,
    frames: VecDeque<Frame>,
}

impl Row {
    fn end(&self) -> u64 {
        self.first + self.frames.len() as u64
    }

    fn get(&self, i: i64) -> Frame {
        let at = i.checked_sub_unsigned(self.first).unwrap_or(-1);
        let at = usize::try_from(at).ok();
        at.and_then(|at| self.frames.get(at))
            .copied()
            .unwrap_or([0.0; 2])
    }

    fn drop_before(&mut self, frame: u64) {
        let n = frame
            .saturating_sub(self.first)
            .min(self.frames.len() as u64);
        self.frames.drain(..n as usize);
        self.first += n;
    }
}

/// What's there to play, and when.
#[derive(Debug)]
struct Score {
    row: Row,
    /// What a skip made worthless, for fading out of it.
    old: Option<Row>,
    lines: VecDeque<Line>,
    stop: Option<u64>,
    paused: Option<Instant>,
    /// The frame that comes next. None until the first has come.
    next: Option<u64>,
    /// How far it has played.
    at: u64,
    ahead: Duration,
    /// It ran out in the middle of a line.
    dry: Option<u32>,
    gain: f64,
    /// Off from where it should be, once that's known.
    off: Option<i64>,
    /// The output can't say when it's heard.
    guessed: bool,
    broken: Option<String>,
}

impl Default for Score {
    fn default() -> Self {
        Self {
            row: Row::default(),
            old: None,
            lines: VecDeque::new(),
            stop: None,
            paused: None,
            next: None,
            at: 0,
            ahead: limits::AHEAD,
            dry: None,
            gain: 1.0,
            off: None,
            guessed: false,
            broken: None,
        }
    }
}

impl Score {
    fn take(&mut self, p: &Piece) {
        let Some(stamp) = p.stamp else { return };
        if p.cut {
            let old = std::mem::take(&mut self.row);
            self.old.get_or_insert(old);
            self.lines.clear();
        }
        if let Some(g) = p.gain {
            self.gain = f64::from(g);
        }
        self.stop = stamp.stop;
        if p.paused != self.paused.is_some() {
            self.paused = p.paused.then(Instant::now);
        }
        if let Some(l) = stamp.line {
            self.follow(l, p.start);
        }
        let start = match self.next {
            Some(next) if p.start <= next && !p.cut => next,
            _ => p.start,
        };
        if start != self.row.end() || self.row.frames.is_empty() {
            // Begun, or some was missed.
            self.row = Row {
                first: start,
                ..Row::default()
            };
        }
        let pcm = p.pcm.as_chunks::<4>().0;
        let known = (start - p.start).min(pcm.len() as u64) as usize;
        self.row.frames.extend(pcm[known..].iter().map(|f| {
            let s = |a: u8, b: u8| f32::from(i16::from_le_bytes([a, b])) / 32768.0;
            [s(f[0], f[1]), s(f[2], f[3])]
        }));
        self.next = Some(start.max(p.end()));
        if pcm.len() > known
            && let Some(id) = self.dry.take()
            && self.lines.back().is_some_and(|l| l.id == id)
        {
            self.ahead = (self.ahead * 3 / 2).min(limits::AHEAD_MAX);
            log::info!("in step: sound came late, keeping {:?}", self.ahead);
        }
    }

    fn follow(&mut self, l: Line, coming: u64) {
        let due = l.due_of(coming as f64).saturating_sub(heard::now());
        // Paused, the line it stopped on is as old as the pause is long.
        if self.stop.is_none() && due.saturating_abs() > limits::FARTHEST.as_nanos() as i64 {
            return log::warn!("in step: a time that can't be right");
        }
        match self.lines.iter_mut().find(|k| k.id == l.id) {
            // The clocks are known a little better, or its delay was set.
            Some(known) => *known = l,
            None => {
                self.lines.retain(|k| k.frame < l.frame);
                self.lines.push_back(l);
            }
        }
    }

    /// How much there still is to play.
    fn left(&self) -> u64 {
        self.row.end().saturating_sub(self.at.max(self.row.first))
    }

    /// The line `pos` is on.
    fn line_of(&self, pos: f64) -> Option<Line> {
        let on = |l: &&Line| l.frame as f64 <= pos + 1.0;
        self.lines.iter().rev().find(on).copied()
    }

    /// The first frame after `pos` that isn't simply the next one: it's
    /// paused there, another line begins, or there are no more.
    fn limit(&self, pos: f64) -> u64 {
        let next = self.lines.iter().find(|l| l.frame as f64 > pos + 1.0);
        let next = next.map_or(u64::MAX, |l| l.frame);
        next.min(self.stop.unwrap_or(u64::MAX)).min(self.row.end())
    }

    /// Where to begin for sound that's heard at `t`: after so many
    /// nanoseconds, with that frame, and whether that begins a line.
    fn begins(&self, t: i64) -> Option<(i64, f64, bool)> {
        if self.stop.is_some() || self.paused.is_some() {
            return None;
        }
        let now = self.lines.iter().rposition(|l| l.due <= t);
        if let Some(i) = now {
            let at = self.lines[i].frame_at(t);
            let next = self.lines.get(i + 1);
            if next.is_none_or(|n| at < n.frame as f64) {
                let first = self.row.first as f64;
                if at < first {
                    return Some((self.lines[i].due_of(first) - t, first, false));
                }
                return (at < self.row.end() as f64).then_some((0, at, false));
            }
        }
        let l = self.lines.get(now.map_or(0, |i| i + 1))?;
        let there = (self.row.first..self.row.end()).contains(&l.frame);
        there.then(|| (l.due - t, l.frame as f64, true))
    }

    /// Let go of what's played.
    fn tidy(&mut self, pos: f64) {
        self.at = pos.max(0.0) as u64;
        self.row.drop_before(self.at.saturating_sub(KEPT));
        while self.lines.len() > 1 && self.lines[1].frame + KEPT < self.at {
            self.lines.pop_front();
        }
    }
}

/// Makes what goes to the output.
struct Hand {
    bend: Bend,
    rate: u32,
    playing: bool,
    /// Frames of the fade in there are to go, of how many.
    fade: (usize, usize),
    /// How late it was, the last times it looked.
    late: VecDeque<i64>,
    /// Its sound card runs that much too slow.
    drift: f64,
}

impl Hand {
    fn new(rate: u32) -> Result<Self, String> {
        Ok(Self {
            bend: Bend::new(RATE, rate, CHUNK)?,
            rate,
            playing: false,
            fade: (0, 1),
            late: VecDeque::new(),
            drift: 0.0,
        })
    }

    fn fade_of(&self, t: Duration) -> usize {
        ((t.as_secs_f64() * f64::from(self.rate)) as usize).max(1)
    }

    /// The median of the last looks, which a stray one doesn't move.
    fn median(&self) -> Option<i64> {
        if self.late.len() < LOOKS_MIN {
            return None;
        }
        let mut all: Vec<i64> = self.late.iter().copied().collect();
        let mid = all.len() / 2;
        Some(*all.select_nth_unstable(mid).1)
    }

    /// Add the next bit to `out`, whose first frame is heard at `t`.
    fn make(&mut self, s: &mut Score, t: i64, out: &mut Vec<f64>) {
        if let Some(old) = s.old.take()
            && self.playing
        {
            self.fade_out(&old, out);
            return self.quiet(s);
        }
        if !self.playing {
            return self.begin(s, t, out);
        }
        let pos = self.bend.pos();
        let limit = s.limit(pos) as f64;
        let line = s.line_of(pos).filter(|_| limit > pos);
        let Some(line) = line else {
            self.fade_out(&s.row, out);
            return self.quiet(s);
        };
        let late = t - line.due_of(pos);
        if self.late.len() == LOOKS {
            self.late.pop_front();
        }
        self.late.push_back(late);
        let median = self.median();
        let last = self.late.iter().rev().take(5);
        let lost = last.clone().count() == 5 && last.clone().all(|l| l.abs() > limits::JUMP_NOW_NS);
        let off = self.late.len() >= LOOKS / 2 && median.is_some_and(|m| m.abs() > limits::JUMP_NS);
        if lost || off {
            log::info!("in step: off by {} ms, jumping", late / 1_000_000);
            self.fade_out(&s.row, out);
            return self.quiet(s);
        }
        s.off = median.or(s.off);
        let from = out.len();
        let speed = self.speed(median);
        self.bend.make(speed, |i| s.row.get(i), out);
        self.fade_in(&mut out[from..]);
        let end = self.bend.pos();
        if end >= limit {
            // It ends in here.
            let step = (end - pos) / CHUNK as f64;
            let last = ((limit - pos) / step) as usize;
            let fade = self.fade_of(limits::FADE).min(last.max(1));
            for (i, f) in out[from..].chunks_mut(CHANNELS).enumerate() {
                let g = last.saturating_sub(i).min(fade) as f64 / fade as f64;
                f.iter_mut().for_each(|x| *x *= g);
            }
            if s.row.end() as f64 <= limit && s.paused.is_none() {
                s.dry = Some(line.id);
            }
            s.tidy(limit);
            return self.quiet(s);
        }
        s.tidy(end);
    }

    /// How fast to play, being that late.
    fn speed(&mut self, late: Option<i64>) -> f64 {
        let Some(late) = late else {
            return 1.0 + self.drift;
        };
        let secs = late as f64 / 1e9;
        let most = limits::BEND;
        let took = CHUNK as f64 / f64::from(self.rate);
        self.drift = (self.drift + secs * 0.02 * took).clamp(-most * 0.8, most * 0.8);
        let now = if late.abs() < limits::FINE_NS {
            0.0
        } else {
            secs / 2.0
        };
        1.0 + (self.drift + now).clamp(-most, most)
    }

    fn begin(&mut self, s: &mut Score, t: i64, out: &mut Vec<f64>) {
        let begins = s.begins(t).map(|(wait, at, fresh)| {
            let wait = (heard::frames(wait, self.rate).round() as i64).max(0);
            (wait as usize, at, fresh)
        });
        let Some((wait, at, fresh)) = begins.filter(|b| b.0 < CHUNK) else {
            out.resize(out.len() + CHUNK * CHANNELS, 0.0);
            return;
        };
        out.resize(out.len() + wait * CHANNELS, 0.0);
        self.playing = true;
        self.late.clear();
        let fade = self.fade_of(if fresh { FADE_START } else { limits::FADE });
        self.fade = (fade, fade);
        let from = out.len();
        let speed = 1.0 + self.drift;
        // Nothing from before the line's first frame.
        let first = if fresh { at as i64 } else { i64::MIN };
        let row = &s.row;
        let get = |i: i64| if i < first { [0.0; 2] } else { row.get(i) };
        self.bend.jump(at, get);
        self.bend.make(speed, get, out);
        self.fade_in(&mut out[from..]);
        s.tidy(self.bend.pos());
    }

    fn fade_in(&mut self, out: &mut [f64]) {
        let (left, of) = &mut self.fade;
        for f in out.chunks_mut(CHANNELS) {
            if *left == 0 {
                break;
            }
            let g = 1.0 - *left as f64 / *of as f64;
            f.iter_mut().for_each(|x| *x *= g);
            *left -= 1;
        }
    }

    /// The next bit, going silent.
    fn fade_out(&mut self, row: &Row, out: &mut Vec<f64>) {
        let from = out.len();
        let fade = self.fade_of(limits::FADE);
        while out.len() - from < fade * CHANNELS {
            self.bend.make(1.0, |i| row.get(i), out);
        }
        for (i, f) in out[from..].chunks_mut(CHANNELS).enumerate() {
            let g = fade.saturating_sub(i) as f64 / fade as f64;
            f.iter_mut().for_each(|x| *x *= g);
        }
    }

    fn quiet(&mut self, s: &mut Score) {
        self.playing = false;
        self.late.clear();
        if s.paused.is_none() {
            s.off = None;
        }
    }
}

/// The output, and its ring.
struct Open {
    ring: Producer<f64>,
    shared: SharedRef,
    out: Box<dyn Output>,
    hand: Hand,
    rate: u32,
    /// Frames put in the ring so far.
    put: u64,
    since: Instant,
    /// What the output said last, and the most it took in one go.
    heard: Option<Heard>,
    block: u64,
    buffer: Duration,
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
        let hand = Hand::new(rate).map_err(OutputError::Cast)?;
        let format = StreamFormat {
            rate,
            channels: CHANNELS as u16,
            mask: 0b11,
        };
        let (ring, rx) = rtrb::RingBuffer::new(RING * CHANNELS);
        let shared = Arc::new(Shared {
            playing: AtomicBool::new(true),
            fade_ms: AtomicU32::new(1),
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
            hand,
            rate,
            put: 0,
            since: Instant::now(),
            heard: None,
            block: 0,
            buffer: Duration::from_millis(cfg.buffer_ms.into()),
        })
    }

    /// When the next frame put in the ring is heard, and whether that's
    /// only a guess. None while it can't be said yet.
    fn when(&mut self) -> Option<(i64, bool)> {
        let said = *self.shared.heard.locked();
        if let Some(h) = said {
            if let Some(before) = self.heard.filter(|b| b.frame < h.frame) {
                self.block = self.block.max(h.frame - before.frame);
            }
            self.heard = Some(h);
            return Some((h.of(self.put, self.rate), false));
        }
        (self.since.elapsed() > SILENT_OUTPUT).then(|| {
            let ring = ns(self.in_ring() as f64, self.rate);
            (heard::now() + ring + self.buffer.as_nanos() as i64, true)
        })
    }

    fn in_ring(&self) -> usize {
        (self.ring.buffer().capacity() - self.ring.slots()) / CHANNELS
    }

    /// Frames the ring is short of.
    fn short(&self) -> bool {
        let ready = (limits::READY.as_secs_f64() * f64::from(self.rate)) as usize;
        let most = RING - 4 * CHUNK;
        self.in_ring() < ready.max(self.block as usize * 3 / 2).min(most)
    }

    fn put(&mut self, samples: &[f64]) {
        let n = samples.len().min(self.ring.slots() / CHANNELS * CHANNELS);
        if let Ok(chunk) = self.ring.write_chunk_uninit(n) {
            chunk.fill_from_iter(samples.iter().copied());
        }
        self.put += (n / CHANNELS) as u64;
    }

    /// Fill the ring up.
    fn fill(&mut self, score: &Mutex<Score>, buf: &mut Vec<f64>) {
        while self.short() {
            buf.clear();
            match self.when() {
                Some((t, guessed)) => {
                    let mut s = score.locked();
                    s.guessed = guessed;
                    self.shared.gain.store(s.gain);
                    self.hand.make(&mut s, t, buf);
                }
                // Something has to go through before it can say.
                None => buf.resize(CHUNK * CHANNELS, 0.0),
            }
            self.put(buf);
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.shared.fade_ms.store(20, Ordering::Relaxed);
        self.shared.playing.store(false, Ordering::Relaxed);
        let until = Instant::now() + Duration::from_millis(80);
        while !self.shared.silent.load(Ordering::Relaxed) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// What it's playing on, and whether that has changed.
struct Where {
    cfg: Mutex<OutputConfig>,
    moved: AtomicBool,
    stop: AtomicBool,
}

pub(crate) struct InStep {
    score: Arc<Mutex<Score>>,
    on: Arc<Where>,
    thread: Option<JoinHandle<()>>,
}

fn fit(cfg: OutputConfig) -> OutputConfig {
    OutputConfig {
        cast: None,
        in_step: true,
        buffer_ms: limits::OUTPUT_MS,
        ..cfg
    }
}

impl InStep {
    pub fn new(cfg: OutputConfig, scope: Arc<Scope>, volume: Arc<AtomicF64>) -> Self {
        let score = Arc::new(Mutex::new(Score::default()));
        let on = Arc::new(Where {
            cfg: Mutex::new(fit(cfg)),
            moved: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        });
        let (score2, on2) = (score.clone(), on.clone());
        let thread = std::thread::Builder::new()
            .name("patina-in-step".into())
            .spawn(move || run(&score2, &on2, &scope, &volume));
        if let Err(e) = &thread {
            score.locked().broken = Some(e.to_string());
        }
        Self {
            score,
            on,
            thread: thread.ok(),
        }
    }

    pub fn set_output(&self, cfg: OutputConfig) {
        let cfg = fit(cfg);
        let mut now = self.on.cfg.locked();
        if *now != cfg {
            *now = cfg;
            self.on.moved.store(true, Ordering::Relaxed);
        }
    }

    pub fn play(&self, p: &Piece) -> Result<(), String> {
        let mut s = self.score.locked();
        if let Some(why) = &s.broken {
            return Err(why.clone());
        }
        s.take(p);
        Ok(())
    }

    /// The frame to ask for next.
    pub fn next(&self) -> u64 {
        self.score.locked().next.unwrap_or(u64::MAX)
    }

    pub fn is_paused(&self) -> bool {
        self.score.locked().paused.is_some()
    }

    pub fn left_frames(&self) -> u64 {
        self.score.locked().left()
    }

    /// Sound to keep ahead.
    pub fn ahead(&self) -> Duration {
        self.score.locked().ahead
    }

    /// How late it is, in microseconds, or early below 0. None while it
    /// isn't known, or the output can't say.
    pub fn off_us(&self) -> Option<i32> {
        let s = self.score.locked();
        let off = s.off.filter(|_| !s.guessed)? / 1000;
        Some(off.clamp(i32::MIN.into(), i32::MAX.into()) as i32)
    }

    /// The output here can't say when its sound comes out.
    pub fn is_guessed(&self) -> bool {
        self.score.locked().guessed
    }
}

impl Drop for InStep {
    fn drop(&mut self) {
        self.on.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(score: &Mutex<Score>, on: &Where, scope: &Arc<Scope>, volume: &Arc<AtomicF64>) {
    let mut open: Option<Open> = None;
    let mut buf = Vec::new();
    let mut quiet: Option<Instant> = None;
    let mut failed: Option<Instant> = None;
    while !on.stop.load(Ordering::Relaxed) {
        if on.moved.swap(false, Ordering::Relaxed) {
            open = None;
            failed = None;
        }
        if let Some(e) = open.as_ref().and_then(|o| o.out.error()) {
            log::info!("in step: the output went away: {e}");
            open = None;
        }
        let idle = {
            let s = score.locked();
            s.lines.is_empty() || s.paused.is_some()
        };
        if !idle {
            quiet = None;
        } else if quiet.get_or_insert_with(Instant::now).elapsed() >= REST {
            open = None;
        }
        let wanted = !idle || quiet.is_some_and(|q| q.elapsed() < REST);
        if open.is_none() && wanted && failed.is_none_or(|t| t.elapsed() >= REOPEN) {
            let (cfg, gain) = (on.cfg.locked().clone(), score.locked().gain);
            match Open::new(&cfg, scope, volume, gain) {
                Ok(o) => {
                    open = Some(o);
                    failed = None;
                    score.locked().broken = None;
                }
                Err(why) => {
                    if failed.is_none() {
                        log::warn!("can't play what another device sends: {why}");
                    }
                    failed = Some(Instant::now());
                    score.locked().broken = Some(why);
                }
            }
        }
        if let Some(o) = &mut open {
            o.fill(score, &mut buf);
        }
        std::thread::sleep(TICK);
    }
}

#[cfg(test)]
#[path = "in_step_tests.rs"]
mod tests;
