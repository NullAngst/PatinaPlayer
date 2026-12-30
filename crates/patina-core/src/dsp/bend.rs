//! Playing a little faster or slower than the clock says, to catch up with
//! it. Unlike [`super::resample`], which turns a stream of one rate into
//! another, this knows which frame of the source each frame it makes comes
//! from, to a fraction, and can begin anywhere.

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Adjustable, Async, FixedAsync, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

/// Stereo, as everything that's sent to other devices is.
const CH: usize = 2;
const POINTS: usize = 128;
const FINE: usize = 256;
/// How far from the true speed it can go: more than it's ever asked.
const REACH: f64 = 1.01;

pub struct Bend {
    r: Async<f64>,
    /// Output frames for one of the source, at the true speed.
    ratio: f64,
    /// The frames made at a time.
    chunk: usize,
    /// The next source frame to feed, which the filter wants well before
    /// it's played.
    feed: i64,
    /// Where in the source the next frame made is from.
    pos: f64,
    input: Vec<f64>,
}

impl Bend {
    pub fn new(from: u32, to: u32, chunk: usize) -> Result<Self, String> {
        let ratio = f64::from(to) / f64::from(from);
        let p = SincInterpolationParameters {
            sinc_len: POINTS,
            f_cutoff: None,
            interpolation: SincInterpolationType::Linear,
            oversampling_factor: FINE,
            window: WindowFunction::BlackmanHarris2,
        };
        let r = Async::new_sinc(ratio, REACH, &p, chunk, CH, FixedAsync::Output)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            r,
            ratio,
            chunk,
            feed: 0,
            pos: 0.0,
            input: Vec::new(),
        })
    }

    /// Where in the source the next frame made is from.
    pub fn pos(&self) -> f64 {
        self.pos
    }

    /// Go on from `pos`, or the closest it gets, which is within a frame.
    /// `frame` as for [`Self::make`].
    pub fn jump(&mut self, pos: f64, frame: impl Fn(i64) -> [f32; CH]) {
        self.r.reset();
        // The filter needs what came before, too: it runs up to it.
        let pos = pos - self.chunk as f64 / self.ratio;
        // The filter's middle is half its length behind what it's fed, and
        // it takes a step before the first frame.
        let lead = -(POINTS as f64) / 2.0 + 1.0 / FINE as f64 + 1.0 / self.ratio;
        self.feed = (pos - lead).round() as i64;
        self.pos = self.feed as f64 + lead;
        self.make(1.0, frame, &mut Vec::new());
    }

    /// Make the next frames, `speed` times as fast as true, from what
    /// `frame` says each source frame is.
    pub fn make(&mut self, speed: f64, frame: impl Fn(i64) -> [f32; CH], out: &mut Vec<f64>) {
        let rel = (1.0 / speed).clamp(1.0 / REACH, REACH);
        if let Err(e) = self.r.set_resample_ratio_relative(rel, false) {
            log::warn!("resampler: {e}");
        }
        let need = self.r.input_frames_next();
        self.input.clear();
        for i in 0..need as i64 {
            self.input
                .extend(frame(self.feed + i).iter().map(|&s| f64::from(s)));
        }
        self.feed += need as i64;
        self.pos += self.chunk as f64 / (self.ratio * rel);
        let at = out.len();
        out.resize(at + self.chunk * CH, 0.0);
        let input = InterleavedSlice::new(&self.input[..], CH, need).expect("sized to it");
        let mut output =
            InterleavedSlice::new_mut(&mut out[at..], CH, self.chunk).expect("sized to it");
        if let Err(e) = self.r.process_into_buffer(&input, &mut output, None) {
            log::warn!("resampler: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every frame is what the source is at the place it says it's from.
    #[test]
    fn it_knows_where_it_is() {
        for to in [48_000, 44_100, 96_000] {
            let wave = |at: f64| (at * 0.05).sin();
            let mut b = Bend::new(48_000, to, 480).unwrap();
            b.jump(10_000.0, |i| [wave(i as f64) as f32, 0.0]);
            assert!((b.pos() - 10_000.0).abs() <= 1.0, "{}", b.pos());
            for speed in [1.0, 1.0005, 0.9995, 1.002, 1.0] {
                let (from, mut out) = (b.pos(), Vec::new());
                b.make(speed, |i| [wave(i as f64) as f32, 0.0], &mut out);
                assert_eq!(out.len(), 960);
                let step = (b.pos() - from) / 480.0;
                for (i, f) in out.chunks(2).enumerate() {
                    let want = wave(from + i as f64 * step);
                    assert!(
                        (f[0] - want).abs() < 2e-3,
                        "{to} {speed} {i}: {} {want}",
                        f[0]
                    );
                }
            }
        }
    }
}
