//! Playing on the player that's controlling this one: its remote control
//! is the way there ([`crate::control`]), encrypted like the rest of what
//! the two say.
//!
//! The controller asks for the next stretch of sound as its own sound card
//! gets through the last one, and that's when it's made here. So its clock
//! sets the pace, as a sound card here would. The two never drift apart,
//! and a network that stalls makes the music wait rather than go missing.
//!
//! A controller keeps a few seconds ready, so a network that takes its time
//! isn't heard. What happens here is to be heard at once all the same, so
//! the sound comes with marks for a controller that asks for them
//! ([`Ask::marks`]): that a skip made what it has worthless, that this
//! player is paused, and how loud it's to be. One from before 5.2 doesn't
//! ask, and gets the sound as it always did.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{BLOCK, Pcm, RATE, Target, output_device};
use crate::audio::output::{Output, OutputError, heard};
use crate::audio::render::Renderer;
use crate::locks::LockExt;
use crate::output_on::limits;
use crate::output_on::timeline::{Stamp, Timeline};

/// Bytes in a frame: two channels of 16 bits.
const FRAME: usize = 4;
/// Frames kept after they went out, for when an answer gets lost and the
/// controller asks again, or it let go of what it had during a pause. More
/// than one ever has ready.
const KEPT: usize = RATE as usize * 8;
/// The most it can ask for at once.
const MOST: usize = RATE as usize * 2;
/// How long a controller waits for an answer while there's no sound.
pub const HOLD: Duration = Duration::from_secs(5);
/// How often the output looks for a pause, a skip or an end to it, with
/// nothing asked for.
const LOOK: Duration = Duration::from_millis(20);
/// How long to give the decoder when it's behind.
const DECODE: Duration = Duration::from_millis(5);
/// How long it may be behind before that's said to be a rest. The network
/// isn't to blame for what comes after one.
const BEHIND: Duration = Duration::from_millis(300);
/// How often a waiting answer looks whether the server has stopped.
const STOP_EVERY: Duration = Duration::from_millis(250);

/// Whose the outlet is while it's for several devices at once
/// ([`crate::output_on`]).
pub const GROUP: &str = "output-on";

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
    /// The controller understands marks.
    marks: bool,
    /// Nothing from before this frame is worth playing any more: there was
    /// a skip or a seek.
    cut: u64,
    paused: bool,
    /// How loud this player is, as a gain, for a controller that sees to
    /// it itself.
    gain: f32,
    heard: Option<Heard>,
    /// It's for several devices, each with a place of its own in it: which
    /// frame is heard when.
    group: Option<Timeline>,
    /// Devices that are still connecting, and how long the first sound
    /// waits for them.
    gathering: Option<(usize, Instant)>,
    /// Something else than the player's music goes out: see
    /// [`Outlet::borrow_out`].
    borrowed: bool,
}

/// How far the controller had played, and how much it had still to play.
#[derive(Debug, Clone, Copy)]
struct Heard {
    at: u64,
    left: u64,
    when: Instant,
}

impl Heard {
    /// How far it has by now: it goes on by itself, with what it had.
    fn by_now(self) -> u64 {
        let since = self.when.elapsed().as_secs_f64() * f64::from(RATE);
        self.at + (since as u64).min(self.left)
    }
}

/// How a controller wants its sound.
#[derive(Debug, Clone, Copy)]
pub struct Ask {
    /// With marks. The rest of this is only for those.
    pub marks: bool,
    /// How long to wait for sound when there's none.
    pub hold: Duration,
    /// It knows that this player is paused.
    pub held: bool,
    /// How many frames it has still to play.
    pub left: u64,
}

impl Default for Ask {
    fn default() -> Self {
        Self {
            marks: false,
            hold: HOLD,
            held: false,
            left: 0,
        }
    }
}

impl Ask {
    /// As it's asked for in a request, and [`Self::read`] there.
    pub fn to_query(self) -> String {
        let (hold, held) = (self.hold.as_millis(), u8::from(self.held));
        format!("hold={hold}&held={held}&left={}", self.left)
    }

    /// `number` gives a value by its name, 0 without one: a controller from
    /// before 5.2 says nothing of the kind.
    pub fn read(number: impl Fn(&str) -> u64) -> Self {
        match number("hold") {
            0 => Self::default(),
            ms => Self {
                marks: true,
                hold: Duration::from_millis(ms),
                held: number("held") != 0,
                left: number("left"),
            },
        }
    }
}

/// The marks, in the byte before the sound. One from before 5.2 takes
/// any of them for the first.
mod mark {
    pub const RESTED: u8 = 1;
    pub const CUT: u8 = 2;
    pub const PAUSED: u8 = 4;
    /// Four bytes with the gain come before the sound.
    pub const GAIN: u8 = 8;
    /// A [`Stamp`](super::Stamp) comes before the sound. Only for a device
    /// that said it knows: any other takes it for sound.
    pub const STAMP: u8 = 0x10;
    /// Whoever sends this knows about marks.
    pub const KNOWN: u8 = 0x80;
}

/// A stretch of sound for a controller: 16-bit stereo at [`RATE`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Piece {
    /// Its first frame, counted from the player's start.
    pub start: u64,
    /// Nothing was playing for a while before it, or in it.
    pub rested: bool,
    /// It comes from a player that sends the rest of these.
    pub marked: bool,
    /// What came before it isn't to be played any more.
    pub cut: bool,
    /// Its player is paused after it.
    pub paused: bool,
    /// How loud to play it, and all there is from before.
    pub gain: Option<f32>,
    /// When it's to be heard, for playing in step with other devices.
    pub stamp: Option<Stamp>,
    pub pcm: Vec<u8>,
}

impl Piece {
    /// The frame after its last.
    pub fn end(&self) -> u64 {
        self.start + (self.pcm.len() / FRAME) as u64
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(13 + self.pcm.len());
        out.extend_from_slice(&self.start.to_le_bytes());
        let marks = [
            (self.rested, mark::RESTED),
            (self.cut, mark::CUT),
            (self.paused, mark::PAUSED),
            (self.gain.is_some(), mark::GAIN),
            (self.stamp.is_some(), mark::STAMP),
            (self.marked, mark::KNOWN),
        ];
        out.push(marks.iter().filter(|m| m.0).fold(0, |all, m| all | m.1));
        out.extend(self.gain.iter().flat_map(|g| g.to_le_bytes()));
        if let Some(s) = self.stamp {
            out.extend_from_slice(&s.to_bytes());
        }
        out.extend_from_slice(&self.pcm);
        out
    }

    pub fn from_bytes(b: &[u8]) -> Option<Piece> {
        let (start, b) = b.split_first_chunk::<8>()?;
        let (marks, mut pcm) = b.split_first()?;
        let has = |m: u8| marks & m != 0;
        let mut gain = None;
        if has(mark::GAIN) {
            let (g, rest) = pcm.split_first_chunk::<4>()?;
            // It's multiplied with every sample, whatever was sent.
            let g = f32::from_le_bytes(*g);
            gain = Some(if g.is_finite() {
                g.clamp(0.0, 1.0)
            } else {
                0.0
            });
            pcm = rest;
        }
        let mut stamp = None;
        if has(mark::STAMP) {
            let (s, rest) = pcm.split_first_chunk::<{ Stamp::BYTES }>()?;
            stamp = Some(Stamp::from_bytes(s));
            pcm = rest;
        }
        (pcm.len() % FRAME == 0).then(|| Piece {
            start: u64::from_le_bytes(*start),
            rested: has(mark::RESTED),
            marked: has(mark::KNOWN),
            cut: has(mark::CUT),
            paused: has(mark::PAUSED),
            gain,
            stamp,
            pcm: pcm.to_vec(),
        })
    }
}

impl Outlet {
    /// Whose it is from now on: a controller, by its id, or nobody.
    pub fn give(&self, to: Option<String>) {
        let mut n = self.now.locked();
        if n.to != to {
            let group = to.as_deref() == Some(GROUP);
            *n = Now {
                to,
                group: group.then(Timeline::default),
                marks: group,
                gathering: n.gathering.filter(|_| group),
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
    /// [`Ask::hold`] without any. None if it isn't playing on that one.
    ///
    /// With marks, it also comes back as soon as there's one to pass on.
    pub fn take(
        &self,
        who: &str,
        from: u64,
        frames: usize,
        ask: Ask,
        stop: &AtomicBool,
    ) -> Option<Piece> {
        let until = Instant::now() + ask.hold.min(HOLD);
        let mut n = self.now.locked();
        let mine = |n: &Now| n.to.as_deref() == Some(who);
        if !mine(&n) {
            return None;
        }
        // Someone new, or who missed more than there is: from here on.
        let oldest = n.made - (n.kept.len() / FRAME) as u64;
        let mut start = if (oldest..=n.made).contains(&from) {
            from
        } else {
            // The others are ahead of what's heard, by a few seconds.
            let join = heard::now() + limits::JOIN.as_nanos() as i64;
            let at = n.group.as_ref().and_then(|g| g.frame_at(join));
            at.map_or(n.made, |at| at.clamp(oldest, n.made))
        };
        let group = n.group.is_some();
        if !group {
            n.marks = ask.marks;
        }
        if ask.marks && !group {
            n.heard = Some(Heard {
                at: start.saturating_sub(ask.left),
                left: ask.left.min(KEPT as u64),
                when: Instant::now(),
            });
        }
        let frames = frames.clamp(1, MOST) as u64;
        let mut cut = false;
        loop {
            // Also one from while this waits.
            if ask.marks && from < n.cut && !cut {
                cut = true;
                start = n.cut.max(n.made - (n.kept.len() / FRAME) as u64);
            }
            if n.wanted < start + frames {
                n.wanted = start + frames;
                self.turn.notify_all();
            }
            let news = ask.marks && (cut || n.paused != ask.held);
            if news || n.made >= start + frames || (n.resting && n.made > start) {
                break;
            }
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
        let end = (start + frames).min(n.made);
        Some(Piece {
            start,
            rested: (start..end).contains(&n.rested),
            marked: ask.marks,
            cut,
            paused: ask.marks && n.paused,
            gain: ask.marks.then_some(n.gain),
            stamp: n.group.as_ref().map(Timeline::stamp),
            pcm: n.kept.range(back(start)..back(end)).copied().collect(),
        })
    }

    fn wait<'a>(&self, n: MutexGuard<'a, Now>, up_to: Duration) -> MutexGuard<'a, Now> {
        match self.turn.wait_timeout(n, up_to) {
            Ok((n, _)) => n,
            Err(e) => e.into_inner().0,
        }
    }

    /// How far what's heard is behind what was made. Nothing to speak of
    /// unless whoever plays it says so.
    pub fn behind(&self) -> Duration {
        let n = self.now.locked();
        if let Some(g) = &n.group {
            let at = g.frame_at(heard::now()).unwrap_or(n.made);
            return Duration::from_secs_f64(n.made.saturating_sub(at) as f64 / f64::from(RATE));
        }
        let Some(h) = n.heard else {
            return Duration::ZERO;
        };
        let played = if n.paused { h.at } else { h.by_now() };
        let played = played.max(n.cut);
        Duration::from_secs_f64(n.made.saturating_sub(played) as f64 / f64::from(RATE))
    }

    /// Whoever plays it wants marks.
    fn marks(&self) -> bool {
        self.now.locked().marks
    }

    /// What was made up to now isn't worth playing any more.
    pub(crate) fn cut(&self) {
        let mut n = self.now.locked();
        if !n.marks || n.borrowed {
            return;
        }
        Self::cut_now(&mut n);
        self.turn.notify_all();
    }

    fn cut_now(n: &mut Now) {
        // One frame that never was, so that whoever has everything up to
        // here finds out too.
        n.made += 1;
        n.cut = n.made;
        n.kept.clear();
        if let Some(g) = &mut n.group {
            g.cut();
        }
    }

    /// How it is with this player now.
    fn say(&self, paused: bool, gain: f64) {
        let mut n = self.now.locked();
        n.gain = gain as f32;
        if n.borrowed {
            return;
        }
        if n.paused != paused {
            let made = n.made;
            if let Some(g) = &mut n.group {
                if paused {
                    g.pause(made, heard::now());
                } else {
                    g.resume(heard::now());
                }
            }
            if paused {
                // The clock stops for what's heard, too.
                n.heard = n.heard.map(|h| {
                    let at = h.by_now();
                    Heard {
                        at,
                        left: h.left - (at - h.at),
                        ..h
                    }
                });
            } else if let Some(h) = &mut n.heard {
                h.when = Instant::now();
            }
            n.paused = paused;
            self.turn.notify_all();
        }
    }

    /// Wait a moment for the controller to want more. True if it does.
    fn wanted(&self) -> bool {
        let mut n = self.now.locked();
        if n.made >= n.wanted {
            n = self.wait(n, LOOK);
        }
        if n.borrowed {
            return false;
        }
        if let Some((left, until)) = n.gathering {
            if left > 0 && Instant::now() < until {
                return false;
            }
            n.gathering = None;
        }
        n.made < n.wanted
    }

    fn put(&self, pcm: &[u8]) {
        let n = self.now.locked();
        if n.to.is_none() || n.borrowed {
            return;
        }
        self.add(n, pcm);
    }

    fn add(&self, mut n: MutexGuard<'_, Now>, pcm: &[u8]) {
        let made = n.made;
        if let Some(g) = &mut n.group {
            g.coming(made, heard::now());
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

    // ----- For several devices -----

    /// Hold the first sound until `devices` more are connected, each of
    /// which says so with [`Self::gathered`]. Not for long, though. Said
    /// before the player gets round to playing on them.
    pub(crate) fn gather(&self, devices: usize) {
        let mut n = self.now.locked();
        n.gathering = Some((devices, Instant::now() + limits::GATHER));
    }

    /// Have sound made up to `frame`, or as far as that's allowed.
    pub(crate) fn want(&self, frame: u64) {
        let mut n = self.now.locked();
        let most = n.made + limits::LAG_MAX.as_secs() * u64::from(RATE);
        if n.group.is_some() && n.wanted < frame.min(most) {
            n.wanted = frame.min(most);
            self.turn.notify_all();
        }
    }

    /// One of them is there, or won't be.
    pub(crate) fn gathered(&self) {
        if let Some((left, _)) = &mut self.now.locked().gathering {
            *left = left.saturating_sub(1);
        }
    }

    /// The frame heard at `t`, on this device's clock, and how far there
    /// are frames. None while nothing is.
    pub(crate) fn frame_at(&self, t: i64) -> Option<(u64, u64)> {
        let n = self.now.locked();
        Some((n.group.as_ref()?.frame_at(t)?, n.made))
    }

    /// Send something of one's own to all of them, by [`Self::lend_in`],
    /// instead of the player's music, as loud as `gain`. Or give it back.
    pub(crate) fn borrow_out(&self, on: bool, gain: f64) {
        let mut n = self.now.locked();
        if n.group.is_none() || n.borrowed == on {
            return;
        }
        Self::cut_now(&mut n);
        n.borrowed = on;
        if on {
            // A player that's stopped hasn't said how loud it is.
            n.gain = gain as f32;
        }
        // Back with the player, which says how it is.
        n.paused = !on;
        self.turn.notify_all();
    }

    /// The next stretch of that, if any more is wanted yet. False if not.
    pub(crate) fn lend_in(&self, pcm: &[u8]) -> bool {
        let n = self.now.locked();
        if !n.borrowed || n.made >= n.wanted {
            return false;
        }
        self.add(n, pcm);
        true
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
                let mut behind = None;
                while !stop2.load(Ordering::Relaxed) {
                    // Whoever takes marks sees to the volume and to fading
                    // out, or they'd come as late as what's kept ready.
                    let marks = outlet.marks();
                    renderer.set_plain(marks);
                    // The end of the queue isn't a pause: it plays out.
                    let paused = !renderer.is_on() && !renderer.is_done();
                    outlet.say(paused, renderer.gain());
                    let urgent = renderer.is_urgent();
                    if !urgent && !outlet.wanted() {
                        continue;
                    }
                    if !urgent && !renderer.has(BLOCK) {
                        let since = *behind.get_or_insert_with(Instant::now);
                        if !marks || since.elapsed() >= BEHIND {
                            outlet.rest();
                        }
                        std::thread::sleep(DECODE);
                        continue;
                    }
                    behind = None;
                    let block = pcm.pack(renderer.render(BLOCK), fmt.channels);
                    if renderer.last_was_flush() {
                        outlet.cut();
                    }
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
        let a = o.take("me", 0, 60, Ask::default(), &GO).unwrap();
        assert_eq!((a.start, a.end()), (0, 60));
        assert_eq!(a.pcm, frames(0, 60));
        assert_eq!(o.take("me", 0, 60, Ask::default(), &GO), Some(a));
        o.rest();
        let b = o.take("me", 60, 500, Ask::default(), &GO).unwrap();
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
            let p = o.take("me", from, 10, Ask::default(), &stop).unwrap();
            assert_eq!((p.start, p.pcm.len()), (KEPT as u64 + 10, 0));
        }
        assert_eq!(
            o.take("me", 10, KEPT * 2, Ask::default(), &GO)
                .unwrap()
                .pcm
                .len(),
            MOST * 4
        );
    }

    #[test]
    fn only_the_one_it_plays_on_gets_it() {
        let o = Arc::new(outlet());
        assert!(o.take("other", 0, 10, Ask::default(), &GO).is_none());
        let waiting = {
            let o = o.clone();
            std::thread::spawn(move || o.take("me", 0, 10, Ask::default(), &GO))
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
        assert!(!o.take("me", 5, 5, Ask::default(), &GO).unwrap().rested);
        o.rest();
        assert!(
            !o.take("me", 5, 5, Ask::default(), &GO).unwrap().rested,
            "that's after it"
        );
        o.put(&frames(10, 10));
        assert!(o.take("me", 10, 10, Ask::default(), &GO).unwrap().rested);
        o.put(&frames(20, 10));
        assert!(!o.take("me", 20, 10, Ask::default(), &GO).unwrap().rested);
    }

    /// How a controller that keeps seconds ready asks.
    fn marked(held: bool) -> Ask {
        Ask {
            marks: true,
            hold: Duration::from_millis(100),
            held,
            left: 0,
        }
    }

    #[test]
    fn a_skip_is_told_even_to_who_has_it_all() {
        let o = outlet();
        o.put(&frames(0, 100));
        let a = o.take("me", 0, 100, marked(false), &GO).unwrap();
        assert!(a.marked && !a.cut && a.end() == 100);
        o.cut();
        let b = o.take("me", 100, 10, marked(false), &GO).unwrap();
        assert!(b.cut && b.pcm.is_empty(), "at once, before there's more");
        // That answer got lost.
        o.put(&frames(500, 20));
        let c = o.take("me", 100, 10, marked(false), &GO).unwrap();
        assert!(c.cut && c.start == b.start);
        assert_eq!(c.pcm, frames(500, 10));
        let d = o.take("me", c.end(), 10, marked(false), &GO).unwrap();
        assert!(!d.cut, "said once");
        assert_eq!(d.pcm, frames(510, 10));
        assert_eq!(Piece::from_bytes(&c.to_bytes()), Some(c));
    }

    #[test]
    fn a_pause_is_told_at_once_and_so_is_its_end() {
        let o = Arc::new(outlet());
        o.put(&frames(0, 50));
        o.rest();
        o.say(true, 0.5);
        let a = o.take("me", 0, 100, marked(false), &GO).unwrap();
        assert!(a.paused && a.gain == Some(0.5));
        assert_eq!(a.pcm, frames(0, 50), "with what there still was");
        let waiting = {
            let (o, ask) = (o.clone(), marked(true));
            let ask = Ask { hold: HOLD, ..ask };
            std::thread::spawn(move || (o.take("me", 50, 100, ask, &GO), Instant::now()))
        };
        std::thread::sleep(Duration::from_millis(50));
        assert!(!waiting.is_finished(), "that's not news to it");
        let began = Instant::now();
        o.say(false, 0.5);
        let (b, at) = waiting.join().unwrap();
        assert!(!b.unwrap().paused && at - began < Duration::from_secs(1));
    }

    /// One from before the marks takes any of them for a rest.
    #[test]
    fn who_doesnt_ask_for_marks_gets_none() {
        let o = outlet();
        o.put(&frames(0, 10));
        o.say(true, 0.5);
        o.cut();
        let p = o.take("me", 0, 10, Ask::default(), &GO).unwrap();
        assert_eq!(p.to_bytes()[8] & !mark::RESTED, 0);
        assert_eq!(p.pcm, frames(0, 10));
        assert_eq!(o.behind(), Duration::ZERO, "nothing is known of that");
        let ask = marked(true);
        let said: std::collections::HashMap<_, _> = ask
            .to_query()
            .split('&')
            .filter_map(|p| p.split_once('='))
            .map(|(k, v)| (k.to_string(), v.parse::<u64>().unwrap()))
            .collect();
        let read = Ask::read(|n| said.get(n).copied().unwrap_or(0));
        assert_eq!(format!("{read:?}"), format!("{ask:?}"));
        assert!(!Ask::read(|_| 0).marks);
    }

    #[test]
    fn whats_ready_there_hasnt_been_heard() {
        let o = outlet();
        o.put(&vec![0; RATE as usize * FRAME]);
        let half = u64::from(RATE) / 2;
        let ask = Ask {
            left: half,
            ..marked(false)
        };
        o.take("me", half * 2, 1, ask, &GO).unwrap();
        // It has gone on playing in the 100 ms that took.
        let b = o.behind();
        assert!(
            b > Duration::from_millis(200) && b < Duration::from_millis(450),
            "{b:?}"
        );
        o.say(true, 1.0);
        let b = o.behind();
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(o.behind(), b, "paused");
    }
}
