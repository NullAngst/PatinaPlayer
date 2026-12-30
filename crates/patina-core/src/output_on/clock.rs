//! What time it is on another device.
//!
//! Every device counts from a start of its own, so a time said by one means
//! nothing to another until the difference is known. That's asked for the
//! way NTP does: the question goes out at one time here and the answer
//! comes back at another, and in between the other end says when it got the
//! one and sent the other. If both ways took as long, the middle of the two
//! pairs is the same moment.
//!
//! They rarely take quite as long. But when the whole trip was short, there
//! wasn't much room for that, so the quickest of the last few counts.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use super::limits;
use crate::audio::output::heard;
use crate::random;

/// The answer to a clock check.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Told {
    /// Another one after the app over there started again: its clock then
    /// did too.
    pub clock: String,
    pub got: i64,
    pub sent: i64,
}

impl Told {
    /// This device's, for a question that came at `got`.
    pub fn now(got: i64) -> Told {
        static CLOCK: std::sync::LazyLock<String> = std::sync::LazyLock::new(random::hex::<8>);
        Told {
            clock: CLOCK.clone(),
            got,
            sent: heard::now(),
        }
    }
}

/// How many checks count.
const LAST: usize = 10;
/// How fast it follows what they say.
const FOLLOW: f64 = 0.25;
/// And how fast it learns how far the two drift apart.
const LEARN: f64 = 0.03;
/// Further off than this, it was wrong before, and doesn't creep there.
const WRONG: f64 = 5e6;

#[derive(Debug, Clone, Copy)]
struct Check {
    at: i64,
    offset: i64,
    trip: i64,
}

impl Check {
    /// How far off it can be by `now`.
    fn doubt(&self, now: i64) -> i64 {
        self.trip / 2 + (now - self.at) / 1_000_000 * limits::DRIFT_NS / 1000
    }
}

/// What's known of another device's clock.
#[derive(Debug, Default)]
pub struct Clock {
    id: String,
    checks: VecDeque<Check>,
    /// Theirs less ours at that time, and how fast that grows.
    known: Option<(i64, f64)>,
    drift: f64,
}

impl Clock {
    /// Asked at `asked`, `told` came back at `back`.
    pub fn checked(&mut self, asked: i64, told: &Told, back: i64) {
        if told.clock != self.id {
            *self = Clock {
                id: told.clock.clone(),
                ..Clock::default()
            };
        }
        // Halved apart, since the sum may not fit.
        let offset = (told.got - asked) / 2 + (told.sent - back) / 2;
        let trip = (back - asked) - (told.sent - told.got);
        if trip < 0 {
            return;
        }
        if self.checks.len() == LAST {
            self.checks.pop_front();
        }
        self.checks.push_back(Check {
            at: back,
            offset,
            trip,
        });
        let best = self.checks.iter().min_by_key(|c| c.doubt(back));
        let Some(best) = best.copied() else { return };
        let (at, was) = match self.known {
            Some(k) if self.checks.len() > 3 => k,
            // Hardly anything is known yet: the best is the best.
            _ => {
                self.known = Some((back, best.offset as f64));
                return;
            }
        };
        let secs = (back - at) as f64 / 1e9;
        let guess = was + self.drift * secs;
        let says = best.offset as f64 + self.drift * (back - best.at) as f64 / 1e9;
        let off = says - guess;
        if off.abs() > WRONG {
            self.drift = 0.0;
            self.known = Some((back, best.offset as f64));
            return;
        }
        if secs > 0.2 {
            let most = 2.0 * limits::DRIFT_NS as f64;
            self.drift = (self.drift + off * LEARN / secs).clamp(-most, most);
        }
        self.known = Some((back, guess + off * FOLLOW));
    }

    /// What time it is there when it's `t` here. None before the first
    /// check.
    pub fn there(&self, t: i64) -> Option<i64> {
        let (at, offset) = self.known?;
        let since = (heard::now() - at) as f64 / 1e9;
        Some(t + (offset + self.drift * since.clamp(0.0, 60.0)) as i64)
    }

    /// Nothing is known any more.
    pub fn forget(&mut self) {
        *self = Clock::default();
    }

    /// The shortest trip lately, in microseconds: what's known is off by
    /// half of it at most.
    pub fn trip_us(&self) -> Option<i64> {
        self.checks.iter().map(|c| c.trip / 1000).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: i64 = 1_000_000;
    const S: i64 = 1000 * MS;

    /// Their clock when ours says `t`, `ppm` faster.
    fn theirs(t: i64, ppm: i64) -> i64 {
        t + 123 * S + t / 1_000_000 * ppm
    }

    fn check(c: &mut Clock, t: i64, there: i64, back: i64, ppm: i64) {
        let told = Told {
            clock: "a".into(),
            got: theirs(t + there, ppm),
            sent: theirs(t + there + MS / 10, ppm),
        };
        c.checked(t, &told, t + there + MS / 10 + back);
    }

    /// What it knows, at the time of its last check.
    fn off(c: &Clock, ppm: i64) -> i64 {
        let (at, offset) = c.known.unwrap();
        offset as i64 - (theirs(at, ppm) - at)
    }

    #[test]
    fn an_even_trip_tells_it_exactly() {
        let mut c = Clock::default();
        assert_eq!(c.there(0), None);
        check(&mut c, 0, 3 * MS, 3 * MS, 0);
        assert!(off(&c, 0).abs() <= 1);
    }

    /// Wi-Fi: mostly quick, now and then not, and never even.
    #[test]
    fn slow_trips_dont_count() {
        for ppm in [0, 80, -80] {
            let mut c = Clock::default();
            let mut dice: i64 = 11;
            let mut worst = 0;
            for i in 0..600 {
                dice = (dice * 1_103_515_245 + 12_345) % (1 << 31);
                let there = MS + dice % (2 * MS);
                let back = MS + if dice % 5 == 0 { 40 * MS } else { dice % MS };
                check(&mut c, i * S, there, back, ppm);
                if i > 60 {
                    worst = worst.max(off(&c, ppm).abs());
                }
            }
            assert!(worst < MS, "{ppm}: {worst} ns off");
        }
    }

    #[test]
    fn an_app_that_started_again_has_another_clock() {
        let mut c = Clock::default();
        for i in 0..20 {
            check(&mut c, i * S, MS, MS, 0);
        }
        let told = Told {
            clock: "b".into(),
            got: 5,
            sent: 5,
        };
        c.checked(20 * S, &told, 20 * S + 2);
        let off = c.known.unwrap().1 as i64 - (5 - 20 * S - 1);
        assert!(off.abs() <= 1, "{off}");
    }
}
