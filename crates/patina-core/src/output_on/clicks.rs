//! Test clicks: one a second in every room at once, for setting the delays
//! by ear. The music makes way for them.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::cast::RATE;
use crate::cast::controller::Outlet;

/// Made at a time: 20 ms, so a second is a whole number of them.
const BLOCK: usize = 960;
/// How long a click is, and how high. Short and high, two of them are told
/// apart when they're a few milliseconds from one.
const LENGTH: usize = RATE as usize / 125;
const PITCH: f64 = 2500.0;

pub(super) struct Clicks {
    outlet: Arc<Outlet>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Clicks {
    pub fn new(outlet: Arc<Outlet>, gain: f64) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (o, s) = (outlet.clone(), stop.clone());
        let thread = std::thread::Builder::new()
            .name("patina-clicks".into())
            .spawn(move || {
                let mut at = 0;
                while !s.load(Ordering::Relaxed) {
                    // Over and over: the player may still be on its way to
                    // the rooms.
                    o.borrow_out(true, gain);
                    if o.lend_in(&block(at)) {
                        at += BLOCK;
                    } else {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
            });
        Self {
            outlet,
            stop,
            thread: thread.ok(),
        }
    }
}

impl Drop for Clicks {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.outlet.borrow_out(false, 0.0);
    }
}

/// The frames from `at` on, as they're sent: 16-bit stereo.
fn block(at: usize) -> Vec<u8> {
    let frames = (at..at + BLOCK).map(|i| i % RATE as usize);
    let samples = frames.map(|i| {
        if i >= LENGTH {
            return 0;
        }
        let fade = (1.0 - i as f64 / LENGTH as f64).powi(3);
        let turn = std::f64::consts::TAU * PITCH * i as f64 / f64::from(RATE);
        (turn.cos() * fade * 20_000.0) as i16
    });
    samples
        .flat_map(|s| [s.to_le_bytes(); 2])
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_a_second() {
        let all: Vec<u8> = (0..150).flat_map(|i| block(i * BLOCK)).collect();
        let loud = |f: &&[u8]| i16::from_le_bytes([f[0], f[1]]).abs() > 15_000;
        let frames: Vec<&[u8]> = all.chunks(4).collect();
        let starts: Vec<usize> = (0..frames.len())
            .filter(|&i| {
                loud(&frames[i])
                    && (i == 0 || !frames[i.saturating_sub(500)..i].iter().any(|f| loud(f)))
            })
            .collect();
        assert_eq!(starts, [0, 48_000, 96_000]);
    }
}
