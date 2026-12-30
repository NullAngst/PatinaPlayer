//! The real-time half of the engine. Output backends call
//! [`Renderer::render`] from their audio thread. Nothing in here locks,
//! allocates (after construction) or waits.
//!
//! Stages live here in the order from the design doc: the amp stack, the
//! EQ, the channel tools, then fade and volume, then the true-peak
//! limiter. Leveling, resampling and crossfade run earlier, in the decoder
//! thread.
//!
//! The limiter looks ahead by peeking further into the ring than the block
//! it takes, so it adds no delay and the stream's timing is untouched.

use crate::locks::LockExt;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use rtrb::Consumer;

use super::output::heard::Heard;
use super::{SharedRef, StreamFormat};
use crate::cast::controller::Outlet;
use crate::dsp::EqRt;
use crate::dsp::amp::AmpRt;
use crate::dsp::channel::ChannelRt;
use crate::dsp::limiter::{Limiter, MAX_LOOKAHEAD, TAPS_HALF};

pub struct Renderer {
    ring: Consumer<f64>,
    shared: SharedRef,
    format: StreamFormat,
    /// Interleaved f64 scratch, the result of the last render call.
    buf: Vec<f64>,
    /// Current fade gain, 0.0 to 1.0.
    fade: f64,
    /// Current volume gain, smoothed toward the target per block.
    volume: f64,
    /// Frames the last render call actually took from the ring.
    last_from_ring: usize,
    last_len: usize,
    last_flush: bool,
    eq: EqRt,
    eq_gen: u64,
    amp: AmpRt,
    amp_gen: u64,
    channel: ChannelRt,
    channel_gen: u64,
    limiter: Limiter,
    /// Audio past the block, peeked from the ring for the limiter.
    ahead: Vec<f64>,
    /// See [`Self::set_plain`].
    plain: bool,
}

/// Largest block a backend asks for in one go. PipeWire quanta top out at
/// 8192 frames by default; this leaves headroom for odd configs.
pub const MAX_BLOCK_FRAMES: usize = 16384;

impl Renderer {
    pub fn new(ring: Consumer<f64>, shared: SharedRef, format: StreamFormat) -> Self {
        let volume = shared.volume.load();
        let ch = format.channels as usize;
        let mut eq = EqRt::new(
            ch,
            format.rate,
            (MAX_BLOCK_FRAMES + MAX_LOOKAHEAD + 2 * TAPS_HALF) * ch,
        );
        let eq_gen = shared.eq_gen.load(Ordering::Acquire);
        eq.set(&shared.eq.locked());
        eq.reset();
        let mut amp = AmpRt::new(ch, format.rate);
        let amp_gen = shared.amp_gen.load(Ordering::Acquire);
        amp.set(&shared.amp.locked());
        amp.reset();
        let mut channel = ChannelRt::new(ch, format.rate);
        let channel_gen = shared.channel_gen.load(Ordering::Acquire);
        channel.set(&shared.channel.locked());
        channel.reset();
        Self {
            ring,
            format,
            buf: vec![0.0; MAX_BLOCK_FRAMES * ch],
            fade: 0.0,
            volume,
            last_from_ring: 0,
            last_len: 0,
            last_flush: false,
            eq,
            eq_gen,
            amp,
            amp_gen,
            channel,
            channel_gen,
            limiter: Limiter::new(ch, format.rate, MAX_BLOCK_FRAMES),
            ahead: vec![0.0; (MAX_LOOKAHEAD + 2 * TAPS_HALF) * ch],
            plain: false,
            shared,
        }
    }

    /// Leave the volume and the fades to whoever plays this later on: it
    /// comes at full volume, and stops and goes on at the very sample. The
    /// limiter is on then, since a boosted EQ goes over full scale here
    /// that wouldn't once it's turned down.
    pub fn set_plain(&mut self, on: bool) {
        if self.plain != on {
            self.plain = on;
            self.volume = self.target_volume();
        }
    }

    /// How loud it's meant to be.
    pub fn gain(&self) -> f64 {
        self.shared.volume.load() * self.shared.gain.load()
    }

    fn target_volume(&self) -> f64 {
        if self.plain { 1.0 } else { self.gain() }
    }

    /// The user wants sound: it's not paused.
    pub fn is_on(&self) -> bool {
        self.shared.playing.load(Ordering::Relaxed)
    }

    /// Take the current volume as-is, with no ramp from the old one. For a
    /// renderer that hasn't played anything yet.
    pub fn sync_volume(&mut self) {
        self.volume = self.shared.volume.load();
    }

    /// The block the last [`render`](Self::render) call produced.
    pub fn last_block(&self) -> &[f64] {
        &self.buf[..self.last_len]
    }

    /// There's something to render whether or not anyone wants the sound
    /// yet: the rest of a fade, or a seek the decoder waits to see done.
    pub fn is_urgent(&self) -> bool {
        let s = &*self.shared;
        s.flush_req.load(Ordering::Acquire) != s.flush_ack.load(Ordering::Relaxed)
            || (self.fade > 0.0 && !s.playing.load(Ordering::Relaxed))
    }

    /// The decoder has `frames` frames ready, or no more to come: a block
    /// of that isn't padded. For an output that takes them faster than
    /// they play.
    pub fn has(&self, frames: usize) -> bool {
        let ready = self.ring.slots() / self.format.channels as usize;
        ready >= frames + self.limiter.lookahead()
            || self.shared.end_of_queue.load(Ordering::Acquire)
    }

    /// The output says when the frame after the last block is heard, as
    /// [`now`](super::output::heard::now) tells it.
    pub fn heard(&self, at: i64) {
        if let Some(mut h) = self.shared.heard.try_locked() {
            *h = Some(Heard {
                frame: self.shared.consumed_frames.load(Ordering::Relaxed),
                at,
            });
        }
    }

    /// This was the last there is, and all of it went out.
    pub fn is_done(&self) -> bool {
        self.shared.end_of_queue.load(Ordering::Acquire) && self.ring.slots() == 0
    }

    /// Where the sound leaves for a player controlling this one.
    pub fn outlet(&self) -> Arc<Outlet> {
        self.shared.outlet.clone()
    }

    /// Frames the last [`render`](Self::render) call took from the ring.
    /// The rest of that block was silence.
    pub fn last_from_ring(&self) -> usize {
        self.last_from_ring
    }

    pub fn format(&self) -> StreamFormat {
        self.format
    }

    /// Render `frames` frames. Returns interleaved f64 in [-1, 1].
    /// Asking for more than [`MAX_BLOCK_FRAMES`] gets you that many at most;
    /// call again for the rest. When the ring runs short the block is
    /// padded with silence, which is what a shared device wants.
    pub fn render(&mut self, frames: usize) -> &[f64] {
        let n = self.render_inner(frames, false);
        &self.buf[..n]
    }

    /// Like [`render`](Self::render), but returns only what came out of the
    /// ring: nothing while paused, flushed or starved, and never padding.
    /// The exclusive output uses this, since every sample it writes has to
    /// be the music.
    pub fn render_exact(&mut self, frames: usize) -> &[f64] {
        let n = self.render_inner(frames, true);
        &self.buf[..n]
    }

    /// True if the last render threw the ring away for a seek or stop.
    pub fn last_was_flush(&self) -> bool {
        self.last_flush
    }

    fn render_inner(&mut self, frames: usize, exact: bool) -> usize {
        let ch = self.format.channels as usize;
        let mut frames = frames.min(MAX_BLOCK_FRAMES);
        let shared = &*self.shared;
        if !exact {
            let g = shared.eq_gen.load(Ordering::Acquire);
            if g != self.eq_gen
                && let Some(p) = shared.eq.try_locked()
            {
                // try_lock: if the core is writing right now, the next
                // block picks it up. Never wait on the output thread.
                self.eq.set(&p);
                self.eq_gen = g;
            }
            let g = shared.amp_gen.load(Ordering::Acquire);
            if g != self.amp_gen
                && let Some(p) = shared.amp.try_locked()
            {
                self.amp.set(&p);
                self.amp_gen = g;
            }
            let g = shared.channel_gen.load(Ordering::Acquire);
            if g != self.channel_gen
                && let Some(p) = shared.channel.try_locked()
            {
                self.channel.set(&p);
                self.channel_gen = g;
            }
        }
        self.last_from_ring = 0;
        self.last_flush = false;
        if exact {
            let want_sound = shared.playing.load(Ordering::Relaxed);
            let flushing = shared.flush_req.load(Ordering::Acquire)
                != shared.flush_ack.load(Ordering::Relaxed);
            if !flushing && (want_sound || self.fade > 0.0) {
                // In this order, or music that comes in between is taken
                // for played and thrown away.
                let ending = shared.end_of_queue.load(Ordering::Acquire);
                frames = frames.min(self.ring.slots() / ch);
                if frames == 0 && ending {
                    shared.drained.store(true, Ordering::Release);
                }
            }
        }
        let n = frames * ch;
        self.last_len = n;

        // A pending flush beats everything else: throw the ring away and
        // play silence until the decoder refills it.
        let req = shared.flush_req.load(Ordering::Acquire);
        if req != shared.flush_ack.load(Ordering::Relaxed) {
            let avail = self.ring.slots();
            if let Ok(chunk) = self.ring.read_chunk(avail) {
                chunk.commit_all();
            }
            shared
                .consumed_frames
                .fetch_add((avail / ch) as u64, Ordering::Relaxed);
            shared.flush_ack.store(req, Ordering::Release);
            self.fade = 0.0;
            self.eq.reset();
            self.amp.reset();
            self.channel.reset();
            self.limiter.reset();
            shared.silent.store(true, Ordering::Relaxed);
            self.last_flush = true;
            if exact {
                self.last_len = 0;
                return 0;
            }
            self.buf[..n].fill(0.0);
            return n;
        }

        let want_sound = shared.playing.load(Ordering::Relaxed);
        if !want_sound && self.plain {
            self.fade = 0.0;
        }
        if !want_sound && self.fade <= 0.0 {
            // Paused and fully faded: leave the ring alone so playback
            // resumes at the exact sample it stopped on. Volume jumps
            // straight to its target while silent, so sound starts at the
            // right level instead of ramping from wherever it was.
            self.volume = self.target_volume();
            shared.silent.store(true, Ordering::Relaxed);
            if exact {
                self.last_len = 0;
                return 0;
            }
            self.buf[..n].fill(0.0);
            return n;
        }

        // Pull whole frames only, and peek past them for the limiter.
        let look = if exact {
            0
        } else {
            self.limiter.lookahead() * ch
        };
        // As above: the end first, then what there is.
        let ending = shared.end_of_queue.load(Ordering::Acquire);
        let slots = self.ring.slots() / ch * ch;
        let avail = slots.min(n);
        let peek = slots.min(n + look);
        let mut ahead_len = 0;
        let got = match self.ring.read_chunk(peek) {
            Ok(chunk) => {
                let (a, b) = chunk.as_slices();
                for (i, s) in a.iter().chain(b.iter()).enumerate() {
                    if i < avail {
                        self.buf[i] = *s;
                    } else {
                        self.ahead[i - avail] = *s;
                    }
                }
                ahead_len = peek - avail;
                chunk.commit(avail);
                avail
            }
            Err(_) => 0,
        };
        self.buf[got..n].fill(0.0);
        self.last_from_ring = got / ch;
        shared
            .consumed_frames
            .fetch_add((got / ch) as u64, Ordering::Relaxed);
        if got < n {
            // Asked again, since a flush may have called the end off.
            if !shared.end_of_queue.load(Ordering::Acquire) {
                if want_sound {
                    shared.underrun.store(true, Ordering::Relaxed);
                }
            } else if ending {
                shared.drained.store(true, Ordering::Release);
            }
        }

        // 2. Leveling gain: applied by the decoder thread before the ring,
        //    so it switches at the exact sample one track becomes the next.
        // 3. Transition mixer: crossfade, in the decoder thread too.
        // 4. Amp stack
        // 5. EQ
        // 6. Channel tools
        if !exact {
            self.amp.process(&mut self.buf[..n]);
            self.eq.process(&mut self.buf[..n]);
            self.channel.process(&mut self.buf[..n]);
        }

        // Fade (pause, resume, seek, stop) and 7. Volume, as one gain ramp.
        let fade_ms = if self.plain {
            0
        } else {
            shared.fade_ms.load(Ordering::Relaxed)
        };
        let fade_frames = (f64::from(fade_ms) * self.format.rate as f64 / 1000.0).max(1.0);
        let fade_step = 1.0 / fade_frames;
        let fade_target = if want_sound { 1.0 } else { 0.0 };
        let vol_target = self.target_volume();
        let vol_step = (vol_target - self.volume) / frames.max(1) as f64;

        for f in 0..frames {
            if self.fade < fade_target {
                self.fade = (self.fade + fade_step).min(1.0);
            } else if self.fade > fade_target {
                self.fade = (self.fade - fade_step).max(0.0);
            }
            self.volume += vol_step;
            // Equal-power-ish fade curve: sin² sounds smoother than linear.
            let fg = (self.fade * std::f64::consts::FRAC_PI_2).sin();
            let g = fg * fg * self.volume;
            for s in &mut self.buf[f * ch..(f + 1) * ch] {
                *s *= g;
            }
        }
        self.volume = vol_target;
        shared.silent.store(self.fade <= 0.0, Ordering::Relaxed);

        // 8. Resample                             (milestone 12)
        // 9. True-peak limiter. It sees what's coming through the same EQ
        //    and gain, so it can be down by the time a peak arrives.
        let limit = shared.limiter_on.load(Ordering::Relaxed);
        if !exact && (limit || self.plain) {
            let ahead = &mut self.ahead[..ahead_len];
            // The amp stack bends the waveform and keeps state the look
            // ahead can't borrow, so it's seen here by its level change
            // only. A peak the stack itself makes is still caught, with
            // a shorter ramp.
            let ag = self.amp.static_gain();
            if ag != 1.0 {
                for s in ahead.iter_mut() {
                    *s *= ag;
                }
            }
            self.eq.preview(ahead);
            // The channel tools are small enough to copy: run the look
            // ahead through a copy so the real one doesn't move.
            let mut ct = self.channel.clone();
            ct.process(ahead);
            let fg = (self.fade * std::f64::consts::FRAC_PI_2).sin();
            let g = fg * fg * vol_target;
            if g != 1.0 {
                for s in ahead.iter_mut() {
                    *s *= g;
                }
            }
            let ceiling = if limit {
                shared.limiter_ceiling.load()
            } else {
                1.0
            };
            let gr = self.limiter.process(&mut self.buf[..n], ahead, ceiling);
            if gr > shared.limiter_gr.load() {
                shared.limiter_gr.store(gr);
            }
        }
        // Whatever's left over full scale (limiter off) is clipped, never
        // wrapped.
        for s in &mut self.buf[..n] {
            *s = s.clamp(-1.0, 1.0);
        }
        // 10. Dither and convert happens in the backend for its sample format.

        // A copy for the visualizer, while one's showing.
        if shared.scope.is_on() {
            shared.scope.push(&self.buf[..n], ch, self.format.rate);
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Shared;
    use std::sync::atomic::AtomicUsize;

    fn setup() -> (rtrb::Producer<f64>, Renderer, SharedRef) {
        let fmt = StreamFormat {
            rate: 1000,
            channels: 2,
            mask: 0b11,
        };
        let (p, c) = rtrb::RingBuffer::new(4096);
        let shared = Arc::new(Shared::default());
        shared.fade_ms.store(10, Ordering::Relaxed); // 10 frames at 1 kHz
        (p, Renderer::new(c, shared.clone(), fmt), shared)
    }

    #[test]
    fn paused_does_not_consume() {
        let (mut p, mut r, shared) = setup();
        for _ in 0..200 {
            p.push(0.5).unwrap();
        }
        let out = r.render(50);
        assert!(out.iter().all(|&s| s == 0.0));
        assert_eq!(shared.consumed_frames.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn fade_in_reaches_unity() {
        let (mut p, mut r, shared) = setup();
        for _ in 0..200 {
            p.push(0.5).unwrap();
        }
        shared.playing.store(true, Ordering::Relaxed);
        let out = r.render(50).to_vec();
        assert!(out[0] < 0.1, "starts quiet");
        assert!((out[out.len() - 1] - 0.5).abs() < 1e-9, "ends at unity");
        assert_eq!(shared.consumed_frames.load(Ordering::Relaxed), 50);
    }

    /// For whoever turns it down and fades it later on.
    #[test]
    fn plain_leaves_the_volume_and_the_fades_alone() {
        let (mut p, mut r, shared) = setup();
        for i in 0..200 {
            p.push(f64::from(i) / 1000.0).unwrap();
        }
        shared.volume.store(0.25);
        shared.playing.store(true, Ordering::Relaxed);
        r.set_plain(true);
        assert_eq!(r.gain(), 0.25);
        let mut out = r.render(20).to_vec();
        // Paused, it stops at the sample, and goes on with the next.
        shared.playing.store(false, Ordering::Relaxed);
        assert!(r.is_urgent());
        assert!(r.render(20).iter().all(|&s| s == 0.0));
        assert_eq!(r.last_from_ring(), 0);
        assert!(!r.is_urgent() && shared.silent.load(Ordering::Relaxed));
        shared.playing.store(true, Ordering::Relaxed);
        out.extend(r.render(20));
        for (i, s) in out.iter().enumerate() {
            assert!((s - i as f64 / 1000.0).abs() < 1e-9, "{i}: {s}");
        }
    }

    /// Turned down, a boosted EQ stays under full scale. It has to here too.
    #[test]
    fn plain_doesnt_clip() {
        let (mut p, mut r, shared) = setup();
        shared.limiter_on.store(false, Ordering::Relaxed);
        shared.playing.store(true, Ordering::Relaxed);
        r.set_plain(true);
        for i in 0..1000 {
            p.push((f64::from(i / 2) * 0.3).sin() * 1.8).unwrap();
        }
        let out = r.render(400);
        let full = out.iter().filter(|s| s.abs() >= 1.0).count();
        assert!(full < 5, "{full} samples at full scale");
    }

    #[test]
    fn flush_discards_and_acks() {
        let (mut p, mut r, shared) = setup();
        for _ in 0..200 {
            p.push(0.5).unwrap();
        }
        shared.flush_req.store(1, Ordering::Release);
        r.render(10);
        assert_eq!(shared.flush_ack.load(Ordering::Acquire), 1);
        assert_eq!(shared.consumed_frames.load(Ordering::Relaxed), 100);
        assert_eq!(p.slots(), 4096);
    }

    #[test]
    fn exact_render_never_pads() {
        let (mut p, mut r, shared) = setup();
        shared.fade_ms.store(0, Ordering::Relaxed);
        // Paused: nothing at all.
        for _ in 0..20 {
            p.push(0.25).unwrap();
        }
        assert!(r.render_exact(50).is_empty());
        // Playing with 10 frames in the ring: exactly those 10, untouched.
        shared.playing.store(true, Ordering::Relaxed);
        let out = r.render_exact(50).to_vec();
        assert_eq!(out.len(), 20);
        assert!(out.iter().all(|&s| s == 0.25), "{out:?}");
        // Starved: nothing, and no silence invented.
        assert!(r.render_exact(50).is_empty());
    }

    /// The decoder adds the last of the music and says it's the last while
    /// the output is anywhere in a block, over and over.
    #[test]
    fn the_end_waits_for_the_last_samples() {
        const ROUNDS: usize = 20_000;
        for exact in [false, true] {
            let (mut p, mut r, shared) = setup();
            shared.playing.store(true, Ordering::Relaxed);
            let round = Arc::new(AtomicUsize::new(0));
            let (shared2, round2) = (shared.clone(), round.clone());
            let decoder = std::thread::spawn(move || {
                for i in 1..=ROUNDS {
                    while round2.load(Ordering::Acquire) < i {
                        std::thread::yield_now();
                    }
                    for _ in 0..i % 64 {
                        std::hint::spin_loop();
                    }
                    let mut last = p.write_chunk(20).unwrap();
                    last.as_mut_slices().0.fill(0.5);
                    last.commit_all();
                    shared2.end_of_queue.store(true, Ordering::Release);
                }
            });
            let mut left = 0;
            for i in 1..=ROUNDS {
                round.store(i, Ordering::Release);
                while !shared.drained.swap(false, Ordering::AcqRel) {
                    r.render_inner(50, exact);
                }
                if r.ring.slots() > 0 {
                    left += 1;
                }
                shared.end_of_queue.store(false, Ordering::Release);
                r.render_inner(50, exact);
            }
            decoder.join().unwrap();
            assert_eq!(left, 0, "exact {exact}: over with music left to play");
        }
    }
}
