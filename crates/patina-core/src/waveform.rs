//! A song's waveform, as the seek bar draws it: how loud each part of the
//! song is, start to end, as [`POINTS`] numbers.
//!
//! It takes decoding the whole song, so it's made once, in the background
//! ([`crate::level::LevelService`]), and kept in the library's database.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::audio::decoder::{OpenOptions, Source};

/// Numbers kept for a song. More than a seek bar has room for.
pub const POINTS: usize = 256;
/// Frames in a chunk, to begin with.
const CHUNK: usize = 1024;
/// Chunks held at once. Past this, every two become one: a ten hour mix
/// takes no more room than a song.
const MAX_CHUNKS: usize = 8192;
/// The quietest a part is drawn, so there's always something to click.
const LEAST: f32 = 0.06;
/// Under 1 lifts the quiet parts: a song that's loud at the end still has
/// a shape before that.
const LIFT: f32 = 0.75;

/// Takes a song's samples as they're decoded and works out its waveform.
/// How long the song is doesn't have to be known.
pub struct Outline {
    /// The mean square of each chunk.
    chunks: Vec<f32>,
    size: usize,
    sum: f64,
    frames: usize,
}

impl Default for Outline {
    fn default() -> Self {
        Self {
            chunks: Vec::with_capacity(MAX_CHUNKS),
            size: CHUNK,
            sum: 0.0,
            frames: 0,
        }
    }
}

impl Outline {
    pub fn add(&mut self, interleaved: &[f64], channels: u16) {
        let ch = usize::from(channels.max(1));
        for f in interleaved.chunks_exact(ch) {
            self.sum += f.iter().map(|s| s * s).sum::<f64>() / ch as f64;
            self.frames += 1;
            if self.frames == self.size {
                self.close_chunk();
            }
        }
    }

    fn close_chunk(&mut self) {
        self.chunks.push((self.sum / self.frames as f64) as f32);
        (self.sum, self.frames) = (0.0, 0);
        if self.chunks.len() == MAX_CHUNKS {
            self.chunks = self
                .chunks
                .as_chunks::<2>()
                .0
                .iter()
                .map(|[a, b]| (a + b) / 2.0)
                .collect();
            self.size *= 2;
        }
    }

    /// The waveform, or None for a song with nothing in it. The loudest
    /// part is 255.
    pub fn finish(mut self) -> Option<Vec<u8>> {
        if self.frames > 0 {
            self.close_chunk();
        }
        let parts = stretch(&self.chunks, POINTS);
        let top = parts.iter().copied().fold(0.0, f32::max);
        if !top.is_finite() || top <= 0.0 {
            return None;
        }
        let loud = |p: f32| ((p / top).sqrt() * 255.0).round() as u8;
        Some(parts.into_iter().map(loud).collect())
    }
}

/// `v` as `n` numbers: the mean of what falls in each, or the nearest one
/// when there are more places than numbers.
fn stretch(v: &[f32], n: usize) -> Vec<f32> {
    if v.is_empty() {
        return Vec::new();
    }
    (0..n)
        .map(|i| {
            let from = i * v.len() / n;
            let to = ((i + 1) * v.len() / n).clamp(from + 1, v.len());
            v[from..to].iter().sum::<f32>() / (to - from) as f32
        })
        .collect()
}

/// Decode a file and work out its waveform. `stop` ends it early. None if
/// it can't be read, or there's no sound in it.
pub fn outline_file(path: &Path, stop: &Arc<AtomicBool>) -> Option<Vec<u8>> {
    let opts = OpenOptions {
        abort: Some(stop.clone()),
        ..Default::default()
    };
    let mut src = Source::open_file(path, opts).ok()?;
    let mut outline = Outline::default();
    let mut buf = Vec::with_capacity(32768);
    loop {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        buf.clear();
        // One that breaks off partway has a waveform up to there.
        match src.decode_into(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => outline.add(&buf, src.format().channels),
        }
    }
    outline.finish()
}

/// A waveform as `n` bars to draw, each 0 to 1.
pub fn bars(points: &[u8], n: usize) -> Vec<f32> {
    let v: Vec<f32> = points.iter().map(|&p| f32::from(p) / 255.0).collect();
    let v = stretch(&v, n);
    v.into_iter().map(|p| p.powf(LIFT).max(LEAST)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone in stereo at each of these levels, a second of each.
    fn outline(levels: &[f64]) -> Outline {
        let mut o = Outline::default();
        for l in levels {
            let tone = (0..48_000).map(|i| l * (f64::from(i) * 0.05).sin());
            // In pieces, as a decoder gives them.
            let samples: Vec<f64> = tone.flat_map(|s| [s, s]).collect();
            samples.chunks(1234 * 2).for_each(|c| o.add(c, 2));
        }
        o
    }

    #[test]
    fn it_follows_how_loud_the_song_is() {
        let w = outline(&[0.1, 0.8, 0.4]).finish().unwrap();
        assert_eq!(w.len(), POINTS);
        let at = |part: f64| f64::from(w[(part * POINTS as f64) as usize]) / 255.0;
        assert!((at(0.16) - 0.125).abs() < 0.02, "{}", at(0.16));
        assert!((at(0.5) - 1.0).abs() < 0.02, "{}", at(0.5));
        assert!((at(0.84) - 0.5).abs() < 0.02, "{}", at(0.84));
    }

    #[test]
    fn a_long_one_takes_no_more_room() {
        let mut o = Outline::default();
        let quiet = vec![0.1; 96_000];
        let loud = vec![0.5; 96_000];
        // Past where chunks are joined, twice.
        for i in 0..200 {
            o.add(if i < 100 { &quiet } else { &loud }, 1);
        }
        assert!(o.chunks.capacity() <= MAX_CHUNKS);
        let w = o.finish().unwrap();
        assert_eq!((w[10], w[POINTS - 10]), (51, 255));
    }

    #[test]
    fn a_short_one_and_a_silent_one() {
        let mut o = Outline::default();
        o.add(&[0.5; 100], 1);
        assert_eq!(o.finish(), Some(vec![255; POINTS]));
        assert_eq!(Outline::default().finish(), None);
        assert_eq!(outline(&[0.0]).finish(), None);
    }

    #[test]
    fn bars_for_any_width() {
        let w: Vec<u8> = (0..=255).collect();
        for n in [1, 7, 60, 97, 400] {
            let b = bars(&w, n);
            assert_eq!(b.len(), n);
            assert!(b.iter().all(|h| (LEAST..=1.0).contains(h)));
            assert!(b.is_sorted());
        }
        assert!(bars(&w, 0).is_empty());
        assert!(bars(&[], 9).is_empty());
    }
}
