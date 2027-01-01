//! What's still on its way through a device's buffer. An output that
//! closes with the end of a song in there lets it play out; one that
//! closes on a pause or after a seek needn't wait for silence, or for
//! music nobody wants any more.

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::audio::render::Renderer;

/// Frames of silence handed to the device since the last sound. Counted on
/// the output thread and read on the one that closes the device.
pub struct Tail(AtomicUsize);

/// Nothing worth waiting for.
const NONE: usize = usize::MAX;

impl Default for Tail {
    fn default() -> Self {
        Self::new()
    }
}

impl Tail {
    pub fn new() -> Self {
        Self(AtomicUsize::new(NONE))
    }

    /// The device was handed the block the renderer last made.
    pub fn sent(&self, r: &Renderer) {
        if r.last_was_flush() {
            self.0.store(NONE, Ordering::Relaxed);
        } else {
            self.count(r.last_block(), r.format().channels as usize);
        }
    }

    fn count(&self, block: &[f64], ch: usize) {
        let silent = match block.iter().rposition(|s| *s != 0.0) {
            Some(i) => block.len() / ch - 1 - i / ch,
            None => self
                .0
                .load(Ordering::Relaxed)
                .saturating_add(block.len() / ch),
        };
        self.0.store(silent, Ordering::Relaxed);
    }

    /// Whether a device that holds this many frames still has sound in it.
    pub fn left(&self, buffer: usize) -> bool {
        self.0.load(Ordering::Relaxed) < buffer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Shared, StreamFormat};
    use std::sync::Arc;

    #[test]
    fn the_end_of_a_song_is_left_until_silence_has_filled_the_buffer() {
        let t = Tail::new();
        assert!(!t.left(100));
        t.count(&[0.5; 20], 2);
        assert!(t.left(100));
        // Six frames of the ten, then silence.
        let mut b = [0.5; 20];
        b[12..].fill(0.0);
        t.count(&b, 2);
        assert!(t.left(5) && !t.left(4));
        t.count(&[0.0; 40], 2);
        assert!(t.left(25) && !t.left(24));
    }

    #[test]
    fn what_a_seek_threw_away_is_not_waited_for() {
        let fmt = StreamFormat {
            rate: 1000,
            channels: 2,
            mask: 0b11,
        };
        let (mut p, c) = rtrb::RingBuffer::new(256);
        let shared = Arc::new(Shared::default());
        shared.fade_ms.store(0, Ordering::Relaxed);
        shared.playing.store(true, Ordering::Relaxed);
        let mut r = Renderer::new(c, shared.clone(), fmt);
        for _ in 0..200 {
            p.push(0.5).unwrap();
        }
        let t = Tail::new();
        r.render(50);
        t.sent(&r);
        assert!(t.left(100));
        shared.flush_req.fetch_add(1, Ordering::Release);
        r.render(50);
        t.sent(&r);
        assert!(!t.left(100));
    }
}
