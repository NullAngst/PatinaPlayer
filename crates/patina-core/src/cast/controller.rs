//! Playing on the player that's controlling this one: its remote control
//! is the way there ([`crate::control`]), encrypted like the rest of what
//! the two say.
//!
//! The controller asks for the next stretch of sound as its own sound card
//! gets through the last one, and that's when it's made here. So its clock
//! sets the pace, as a sound card here would. The two never drift apart,
//! and a network that stalls makes the music wait rather than go missing.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{BLOCK, Pcm, RATE, Target, output_device};
use crate::audio::output::{Output, OutputError};
use crate::audio::render::Renderer;
use crate::locks::LockExt;

/// Bytes in a frame: two channels of 16 bits.
const FRAME: usize = 4;
/// Frames kept after they went out, for when an answer gets lost and the
/// controller asks again. Also the most it can ask for at once.
const KEPT: usize = RATE as usize * 2;
/// How long a controller waits for an answer while there's no sound.
pub const HOLD: Duration = Duration::from_secs(5);
/// How often the output looks for a pause, a skip or an end to it, with
/// nothing asked for.
const LOOK: Duration = Duration::from_millis(20);
/// How long to give the decoder when it's behind.
const DECODE: Duration = Duration::from_millis(5);
/// How often a waiting answer looks whether the server has stopped.
const STOP_EVERY: Duration = Duration::from_millis(250);

/// Where the sound leaves for a controller. The player's output fills it
/// and the remote control server empties it.
#[derive(Debug, Default)]
pub struct Outlet {
    now: Mutex<Now>,
    turn: Condvar,
}

#[derive(Debug, Default)]
struct Now {
    /// The controller it's for, by its id, while it plays on one.
    to: Option<String>,
    /// Frames made so far, and the last of them.
    made: u64,
    kept: VecDeque<u8>,
    /// How far the controller wants it.
    wanted: u64,
    /// There's nothing to play: paused, stopped, or still reading.
    resting: bool,
    /// The frame that came after the last rest.
    rested: u64,
}

/// A stretch of sound for a controller: 16-bit stereo at [`RATE`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// Its first frame, counted from the player's start.
    pub start: u64,
    /// Nothing was playing for a while before it, or in it.
    pub rested: bool,
    pub pcm: Vec<u8>,
}

impl Piece {
    /// The frame after its last.
    pub fn end(&self) -> u64 {
        self.start + (self.pcm.len() / FRAME) as u64
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(9 + self.pcm.len());
        out.extend_from_slice(&self.start.to_le_bytes());
        out.push(u8::from(self.rested));
        out.extend_from_slice(&self.pcm);
        out
    }

    pub fn from_bytes(b: &[u8]) -> Option<Piece> {
        let (start, b) = b.split_first_chunk::<8>()?;
        let (rested, pcm) = b.split_first()?;
        (pcm.len() % FRAME == 0).then(|| Piece {
            start: u64::from_le_bytes(*start),
            rested: *rested != 0,
            pcm: pcm.to_vec(),
        })
    }
}

impl Outlet {
    /// Whose it is from now on: a controller, by its id, or nobody.
    pub fn give(&self, to: Option<String>) {
        let mut n = self.now.locked();
        if n.to != to {
            *n = Now {
                to,
                made: n.made,
                wanted: n.made,
                rested: n.made,
                resting: true,
                ..Now::default()
            };
            self.turn.notify_all();
        }
    }

    /// The next `frames` frames from `from` on for the controller `who`,
    /// once they're made. Less if the sound stops there, and nothing after
    /// [`HOLD`] without any. None if it isn't playing on that one.
    pub fn take(&self, who: &str, from: u64, frames: usize, stop: &AtomicBool) -> Option<Piece> {
        let until = Instant::now() + HOLD;
        let mut n = self.now.locked();
        let mine = |n: &Now| n.to.as_deref() == Some(who);
        if !mine(&n) {
            return None;
        }
        // Someone new, or who missed more than there is: from here on.
        let oldest = n.made - (n.kept.len() / FRAME) as u64;
        let start = if (oldest..=n.made).contains(&from) {
            from
        } else {
            n.made
        };
        let end = start + frames.clamp(1, KEPT) as u64;
        n.wanted = n.wanted.max(end);
        self.turn.notify_all();
        while n.made < end && !(n.resting && n.made > start) {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() || stop.load(Ordering::Relaxed) {
                break;
            }
            n = self.wait(n, left.min(STOP_EVERY));
            if !mine(&n) {
                return None;
            }
        }
        // Counted from the end: what's before may have been let go.
        let back = |at: u64| n.kept.len().saturating_sub((n.made - at) as usize * FRAME);
        let end = end.min(n.made);
        Some(Piece {
            start,
            rested: (start..end).contains(&n.rested),
            pcm: n.kept.range(back(start)..back(end)).copied().collect(),
        })
    }

    fn wait<'a>(&self, n: MutexGuard<'a, Now>, up_to: Duration) -> MutexGuard<'a, Now> {
        match self.turn.wait_timeout(n, up_to) {
            Ok((n, _)) => n,
            Err(e) => e.into_inner().0,
        }
    }

    /// Wait a moment for the controller to want more. True if it does.
    fn wanted(&self) -> bool {
        let mut n = self.now.locked();
        if n.made >= n.wanted {
            n = self.wait(n, LOOK);
        }
        n.made < n.wanted
    }

    fn put(&self, pcm: &[u8]) {
        let mut n = self.now.locked();
        if n.to.is_none() {
            return;
        }
        n.kept.extend(pcm);
        n.made += (pcm.len() / FRAME) as u64;
        let over = n.kept.len().saturating_sub(KEPT * FRAME);
        n.kept.drain(..over);
        n.resting = false;
        if n.made >= n.wanted {
            self.turn.notify_all();
        }
    }

    /// Nothing to play for now.
    fn rest(&self) {
        let mut n = self.now.locked();
        if !n.resting {
            (n.resting, n.rested) = (true, n.made);
            self.turn.notify_all();
        }
    }
}

/// The player's output while it plays on a controller.
pub struct ControllerOutput {
    target: Target,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ControllerOutput {
    pub fn start(target: &Target, mut renderer: Renderer) -> Result<Self, OutputError> {
        let fmt = renderer.format();
        if fmt.rate != RATE {
            return Err(OutputError::Rate {
                device: target.name.clone(),
                want: fmt.rate,
                got: RATE,
            });
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (stop2, outlet) = (stop.clone(), renderer.outlet());
        let thread = std::thread::Builder::new()
            .name("patina-cast-controller".into())
            .spawn(move || {
                let mut pcm = Pcm::default();
                while !stop2.load(Ordering::Relaxed) {
                    let urgent = renderer.is_urgent();
                    if !urgent && !outlet.wanted() {
                        continue;
                    }
                    if !urgent && !renderer.has(BLOCK) {
                        outlet.rest();
                        std::thread::sleep(DECODE);
                        continue;
                    }
                    let block = pcm.pack(renderer.render(BLOCK), fmt.channels);
                    if renderer.last_from_ring() > 0 {
                        outlet.put(block);
                    } else {
                        outlet.rest();
                        std::thread::sleep(LOOK);
                    }
                }
                outlet.rest();
            })
            .map_err(|e| OutputError::Cast(e.to_string()))?;
        Ok(Self {
            target: target.clone(),
            stop,
            thread: Some(thread),
        })
    }
}

impl Output for ControllerOutput {
    fn describe(&self) -> String {
        self.target.describe()
    }
    fn error(&self) -> Option<String> {
        None
    }
    fn device(&self) -> Option<crate::eq::OutputDevice> {
        Some(output_device(&self.target))
    }
}

impl Drop for ControllerOutput {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static GO: AtomicBool = AtomicBool::new(false);

    /// `n` frames, each with its number in it.
    fn frames(from: u32, n: u32) -> Vec<u8> {
        (from..from + n).flat_map(u32::to_le_bytes).collect()
    }

    fn outlet() -> Outlet {
        let o = Outlet::default();
        o.give(Some("me".into()));
        o
    }

    #[test]
    fn what_was_lost_is_there_to_ask_for_again() {
        let o = outlet();
        o.put(&frames(0, 100));
        let a = o.take("me", 0, 60, &GO).unwrap();
        assert_eq!((a.start, a.end()), (0, 60));
        assert_eq!(a.pcm, frames(0, 60));
        assert_eq!(o.take("me", 0, 60, &GO), Some(a));
        o.rest();
        let b = o.take("me", 60, 500, &GO).unwrap();
        assert_eq!(b.pcm, frames(60, 40), "all there is");
        assert_eq!(Piece::from_bytes(&b.to_bytes()), Some(b));
    }

    #[test]
    fn someone_new_starts_where_it_is_now() {
        let o = outlet();
        o.put(&frames(0, KEPT as u32 + 10));
        o.rest();
        // Longer ago than is kept, and from another run of the player.
        for from in [5, u64::MAX] {
            let stop = AtomicBool::new(true);
            let p = o.take("me", from, 10, &stop).unwrap();
            assert_eq!((p.start, p.pcm.len()), (KEPT as u64 + 10, 0));
        }
        assert_eq!(o.take("me", 10, KEPT * 2, &GO).unwrap().pcm.len(), KEPT * 4);
    }

    #[test]
    fn only_the_one_it_plays_on_gets_it() {
        let o = Arc::new(outlet());
        assert!(o.take("other", 0, 10, &GO).is_none());
        let waiting = {
            let o = o.clone();
            std::thread::spawn(move || o.take("me", 0, 10, &GO))
        };
        std::thread::sleep(Duration::from_millis(50));
        o.give(Some("other".into()));
        assert!(waiting.join().unwrap().is_none(), "told at once");
        o.give(None);
        o.put(&frames(0, 10));
        assert_eq!(o.now.locked().made, 0, "nobody to make it for");
    }

    #[test]
    fn a_rest_is_told_apart_from_a_slow_network() {
        let o = outlet();
        o.put(&frames(0, 10));
        assert!(!o.take("me", 5, 5, &GO).unwrap().rested);
        o.rest();
        assert!(!o.take("me", 5, 5, &GO).unwrap().rested, "that's after it");
        o.put(&frames(10, 10));
        assert!(o.take("me", 10, 10, &GO).unwrap().rested);
        o.put(&frames(20, 10));
        assert!(!o.take("me", 20, 10, &GO).unwrap().rested);
    }
}
