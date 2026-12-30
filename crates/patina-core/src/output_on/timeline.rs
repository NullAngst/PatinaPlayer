//! Which frame is heard when, in every room.
//!
//! Sound is made as a row of numbered frames. A line says that one of them
//! is heard at a certain time, and those after it follow at the usual
//! speed. There's a new line when that breaks off: after a start, a skip, a
//! pause, or when there was nothing to play for a moment.

use super::limits;
use crate::audio::output::heard::{frames, ns};
use crate::cast::RATE;

/// `frame` is heard at `due`, and what comes after it goes on from there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    /// Tells it from the one before. Never 0.
    pub id: u32,
    pub frame: u64,
    /// On the clock of whoever has it, in nanoseconds.
    pub due: i64,
}

impl Line {
    /// When `frame` is heard. It may be one from between two.
    pub fn due_of(&self, frame: f64) -> i64 {
        self.due + ns(frame - self.frame as f64, RATE)
    }

    /// The frame that's heard at `t`. Before the line's first one, too.
    pub fn frame_at(&self, t: i64) -> f64 {
        self.frame as f64 + frames(t - self.due, RATE)
    }
}

/// What goes along with a stretch of sound.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stamp {
    /// None before the first sound.
    pub line: Option<Line>,
    /// Paused: this frame and those after it wait.
    pub stop: Option<u64>,
}

impl Stamp {
    pub const BYTES: usize = 28;

    pub fn to_bytes(self) -> [u8; Self::BYTES] {
        let mut b = [0; Self::BYTES];
        let l = self.line.unwrap_or(Line {
            id: 0,
            frame: 0,
            due: 0,
        });
        b[..4].copy_from_slice(&l.id.to_le_bytes());
        b[4..12].copy_from_slice(&l.frame.to_le_bytes());
        b[12..20].copy_from_slice(&l.due.to_le_bytes());
        b[20..].copy_from_slice(&self.stop.unwrap_or(u64::MAX).to_le_bytes());
        b
    }

    pub fn from_bytes(b: &[u8; Self::BYTES]) -> Stamp {
        let long = |at: usize| u64::from_le_bytes(std::array::from_fn(|i| b[at + i]));
        let id = u32::from_le_bytes(std::array::from_fn(|i| b[i]));
        let stop = long(20);
        Stamp {
            line: (id != 0).then(|| Line {
                id,
                frame: long(4),
                due: long(12) as i64,
            }),
            stop: (stop != u64::MAX).then_some(stop),
        }
    }
}

/// Lengths of time as nanoseconds, to add to a clock's.
fn in_ns(t: std::time::Duration) -> i64 {
    t.as_nanos() as i64
}

#[derive(Debug, Default)]
pub struct Timeline {
    lines: u32,
    line: Option<Line>,
    stop: Option<u64>,
}

impl Timeline {
    fn begin(&mut self, frame: u64, due: i64) {
        self.lines = self.lines.wrapping_add(1).max(1);
        self.line = Some(Line {
            id: self.lines,
            frame,
            due,
        });
    }

    /// Sound is about to come, its first frame being `frame`.
    pub fn coming(&mut self, frame: u64, now: i64) {
        let soon = now + in_ns(limits::TOO_LATE);
        if self.line.is_none_or(|l| l.due_of(frame as f64) < soon) {
            self.begin(frame, now + in_ns(limits::START));
        }
    }

    /// Paused, with frames made up to `made`.
    pub fn pause(&mut self, made: u64, now: i64) {
        self.stop = self.line.map(|l| {
            let at = l.frame_at(now + in_ns(limits::STOP)).max(0.0) as u64;
            at.clamp(l.frame, made.max(l.frame))
        });
    }

    /// Playing again.
    pub fn resume(&mut self, now: i64) {
        if let Some(stop) = self.stop.take() {
            self.begin(stop, now + in_ns(limits::RESUME));
        }
    }

    /// Nothing from before is heard any more.
    pub fn cut(&mut self) {
        self.line = None;
        self.stop = None;
    }

    pub fn stamp(&self) -> Stamp {
        Stamp {
            line: self.line,
            stop: self.stop,
        }
    }

    /// The frame that's heard at `t`, where it stopped if it's paused.
    pub fn frame_at(&self, t: i64) -> Option<u64> {
        let l = self.line?;
        let at = l.frame_at(t).max(l.frame as f64) as u64;
        Some(self.stop.map_or(at, |s| at.min(s)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 1_000_000_000;
    const R: u64 = RATE as u64;

    #[test]
    fn a_line_goes_both_ways() {
        let l = Line {
            id: 1,
            frame: R,
            due: 5 * S,
        };
        assert_eq!(l.due_of(2.0 * R as f64), 6 * S);
        assert_eq!(l.frame_at(4 * S), 0.0);
        assert_eq!(l.frame_at(6 * S), 2.0 * R as f64);
    }

    #[test]
    fn sound_that_keeps_coming_stays_on_one_line() {
        let mut t = Timeline::default();
        t.coming(100, 0);
        let l = t.stamp().line.unwrap();
        assert_eq!((l.frame, l.due), (100, in_ns(limits::START)));
        t.coming(100 + R, S / 2);
        assert_eq!(t.stamp().line, Some(l));
        // It ran dry: what comes now is heard later than it should be.
        t.coming(100 + R, 2 * S);
        let new = t.stamp().line.unwrap();
        assert!(new.id != l.id && new.frame == 100 + R);
    }

    #[test]
    fn a_pause_goes_on_from_where_it_stopped() {
        let mut t = Timeline::default();
        t.coming(0, 0);
        let now = in_ns(limits::START) + S;
        t.pause(10 * R, now);
        let stop = t.stamp().stop.unwrap();
        assert_eq!(stop, R + frames(in_ns(limits::STOP), RATE) as u64);
        assert_eq!(t.frame_at(now + 9 * S), Some(stop));
        t.resume(now + 60 * S);
        let l = t.stamp().line.unwrap();
        assert_eq!(
            (l.frame, l.due),
            (stop, now + 60 * S + in_ns(limits::RESUME))
        );
        assert_eq!(t.stamp().stop, None);
    }

    #[test]
    fn a_skip_while_its_paused_waits_for_sound() {
        let mut t = Timeline::default();
        t.coming(0, 0);
        t.pause(R, 0);
        assert_eq!(t.stamp().stop, Some(0), "nothing was heard yet");
        t.cut();
        t.resume(S);
        assert_eq!(t.stamp(), Stamp::default());
        t.coming(R, 2 * S);
        assert_eq!(t.stamp().line.unwrap().due, 2 * S + in_ns(limits::START));
    }

    #[test]
    fn a_stamp_reads_as_it_was_sent() {
        for s in [
            Stamp::default(),
            Stamp {
                line: Some(Line {
                    id: 7,
                    frame: u64::MAX - 3,
                    due: -12,
                }),
                stop: Some(0),
            },
        ] {
            assert_eq!(Stamp::from_bytes(&s.to_bytes()), s);
        }
    }
}
