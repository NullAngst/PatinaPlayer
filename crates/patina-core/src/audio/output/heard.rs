//! When the sound an output is given comes out of the speakers.
//!
//! An output holds on to sound before it's heard: its own buffer, the
//! mixer's, the sound card's. To play in step with other devices, that has
//! to be known. So each output says, as it takes a block, when the frame
//! after it will be heard ([`super::super::render::Renderer::heard`]).
//!
//! What comes after that, a TV or a receiver that takes its time with the
//! sound, no output can see.

use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// Times are counted from here, so they fit in a number that can be sent.
static BASE: LazyLock<Instant> = LazyLock::new(Instant::now);

/// This device's clock, in nanoseconds since the app started.
pub fn now() -> i64 {
    BASE.elapsed().as_nanos() as i64
}

/// A time as `now` gives it, from one on the system's monotonic clock,
/// which is how the system's audio says it.
#[cfg(unix)]
#[cfg_attr(
    not(any(feature = "pipewire", target_os = "android")),
    allow(dead_code)
)]
pub(crate) fn from_monotonic(ns: i64) -> i64 {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    now() + (ns - (t.tv_sec * 1_000_000_000 + t.tv_nsec))
}

/// Nanoseconds that `frames` last at `rate`.
pub fn ns(frames: f64, rate: u32) -> i64 {
    (frames * 1e9 / f64::from(rate.max(1))) as i64
}

/// And the other way round.
pub fn frames(ns: i64, rate: u32) -> f64 {
    ns as f64 * f64::from(rate) / 1e9
}

/// What an output said last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heard {
    /// Frames it had taken by then, silence it made up itself left out.
    pub frame: u64,
    /// When the one after those is heard, as [`now`] tells it.
    pub at: i64,
}

impl Heard {
    /// When `frame` is heard, if nothing runs dry.
    pub fn of(self, frame: u64, rate: u32) -> i64 {
        self.at + ns(frame as f64 - self.frame as f64, rate)
    }

    /// Said so long ago that the output has likely stopped.
    pub fn is_old(self) -> bool {
        now() - self.at > Duration::from_secs(2).as_nanos() as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn the_systems_clock_and_this_one_agree() {
        let t = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
        let sys = t.tv_sec * 1_000_000_000 + t.tv_nsec;
        assert!((from_monotonic(sys) - now()).abs() < 5_000_000);
        assert!((from_monotonic(sys + 1_000_000_000) - now() - 1_000_000_000).abs() < 5_000_000);
    }

    #[test]
    fn it_goes_on_by_itself() {
        let h = Heard { frame: 1000, at: 5 };
        assert_eq!(h.of(1000, 48_000), 5);
        assert_eq!(h.of(49_000, 48_000), 1_000_000_005);
        assert_eq!(h.of(0, 1000), 5 - 1_000_000_000);
    }
}
