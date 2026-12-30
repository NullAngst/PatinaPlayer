//! A Chromecast, a DLNA renderer or a snapserver as one of the rooms.
//!
//! None of them can be told when to play. They take a stream, and play it
//! as long after as they like. So each is fed that much ahead of the
//! others: what a Chromecast gets now is what the other rooms play in three
//! seconds. How much that is comes from how far it says it has come
//! ([`crate::cast::ear`]), and from whoever listens, with the delay.
//!
//! What it has can't be taken back. After a skip or a pause it's muted
//! until the new sound gets through to its speakers.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use super::limits;
use crate::audio::output::heard::{self, ns};
use crate::cast::controller::{Ask, GROUP, Outlet, Piece};
use crate::cast::ear::{Ear, Place};
use crate::cast::{Kind, RATE, Session, Target};
use crate::control::play_there::Step;

/// Sent at a time: 20 ms.
const BLOCK: usize = 960;
/// Further than this from where it should be, it's moved.
const FAR: f64 = RATE as f64 / 10.0;
/// Sound that isn't there after this long won't be: radio can't be fetched
/// ahead of time.
const LIVE: i64 = 2_500_000_000;
/// How many times it says where it is before that's believed.
const TIMES: usize = 5;
/// The least it has to be off to be moved for it. A jump is heard.
const WORTH: i64 = 60_000_000;
/// The same for one that only counts whole seconds.
const WORTH_WHOLE: i64 = 700_000_000;

pub(super) struct Stream {
    stop: Arc<AtomicBool>,
    session: Arc<Session>,
    thread: Option<JoinHandle<()>>,
}

impl Stream {
    pub fn new(t: &Target, outlet: Arc<Outlet>, step: Arc<Step>) -> Result<Self, String> {
        let session = Session::start(t, "PatinaPlayer")?;
        let stop = Arc::new(AtomicBool::new(false));
        let (s2, stop2, t) = (session.clone(), stop.clone(), t.clone());
        let thread = std::thread::Builder::new()
            .name("patina-stream".into())
            .spawn(move || run(&s2, &outlet, &step, &t, &stop2))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            stop,
            session,
            thread: Some(thread),
        })
    }

    pub fn over(&self) -> Option<String> {
        self.session.error()
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.session.end();
    }
}

/// How long it takes from sending a frame to hearing it.
struct Lag {
    ns: AtomicI64,
    said: VecDeque<i64>,
}

impl Lag {
    fn new(kind: Kind) -> Self {
        let first = match kind {
            Kind::Chromecast => limits::LAG_CHROMECAST,
            Kind::Dlna => limits::LAG_DLNA,
            _ => limits::LAG_SNAPCAST,
        };
        Self {
            ns: AtomicI64::new(first.as_nanos() as i64),
            said: VecDeque::new(),
        }
    }

    fn now(&self) -> i64 {
        self.ns.load(Ordering::Relaxed)
    }

    /// It's at `p`, with `sent` frames sent to it by now.
    fn hear(&mut self, p: Place, sent: u64) {
        let since = heard::now() - p.at;
        let played = p.secs + if p.whole { 0.5 } else { 0.0 } + since as f64 / 1e9;
        let lag = ns(sent as f64, RATE) - (played * 1e9) as i64;
        let most = limits::LAG_MAX.as_nanos() as i64;
        if !(0..=most).contains(&lag) {
            return;
        }
        if self.said.len() == TIMES {
            self.said.pop_front();
        }
        self.said.push_back(lag);
        let mut all: Vec<i64> = self.said.iter().copied().collect();
        all.sort_unstable();
        let median = all[all.len() / 2];
        let worth = if p.whole { WORTH_WHOLE } else { WORTH };
        if self.said.len() == TIMES && (median - self.now()).abs() > worth {
            log::info!(
                "output on: it plays {} ms after it's sent",
                median / 1_000_000
            );
            self.ns.store(median, Ordering::Relaxed);
        }
    }
}

/// Which frames to send, one block after the other.
#[derive(Default)]
struct Feed {
    /// The next one, while there's music.
    at: Option<u64>,
    /// When the sound that's right now gets through, and what was there
    /// before is over.
    clean: i64,
    gain: f64,
    /// Since when what should go out isn't there.
    short: Option<i64>,
}

impl Feed {
    /// The next block, for sound that's heard `lead` after `now`.
    fn next(&mut self, outlet: &Outlet, now: i64, lead: i64) -> Option<Piece> {
        let look = |from: u64, frames: usize| {
            let ask = Ask {
                marks: true,
                hold: Duration::ZERO,
                held: false,
                left: 0,
            };
            outlet.take(GROUP, from, frames, ask, &AtomicBool::new(false))
        };
        let state = look(self.at.unwrap_or(u64::MAX), 1)?;
        let line = state.stamp.and_then(|s| s.line);
        let Some(line) = line.filter(|_| !state.paused) else {
            self.quiet(now, lead);
            return None;
        };
        if state.cut {
            self.quiet(now, lead);
        }
        let should = line.frame_at(now + lead);
        if should < line.frame as f64 {
            // The next song isn't due there yet.
            self.quiet(now, lead);
            return None;
        }
        let should = should as u64;
        outlet.want(should + BLOCK as u64);
        let (_, made) = outlet.frame_at(now)?;
        let off = |at: u64| (at as f64 - should as f64).abs() > FAR;
        if self.at.is_none_or(off) {
            if should < made {
                if self.at.is_some() {
                    self.quiet(now, lead);
                }
                self.at = Some(should);
                self.short = None;
            } else if now - *self.short.get_or_insert(now) > LIVE && self.at.is_none() {
                // As late as it has to be.
                self.at = Some(made.saturating_sub(BLOCK as u64));
            }
        }
        let at = self.at?;
        let p = look(at, BLOCK)?;
        self.at = Some(p.end().max(at));
        Some(p)
    }

    /// Nothing goes out now. What did before is still to be heard there.
    fn quiet(&mut self, now: i64, lead: i64) {
        self.at = None;
        self.short = None;
        self.clean = now + lead;
    }

    /// A block of `p` as loud as it's to be, or of silence.
    fn block(&mut self, p: Option<&Piece>, gain: f64) -> Vec<u8> {
        let mut out = vec![0; BLOCK * 4];
        let pcm = p.map_or(&[][..], |p| &p.pcm);
        let from = std::mem::replace(&mut self.gain, gain);
        let samples = pcm.as_chunks::<2>().0.iter();
        for (i, (s, o)) in samples.zip(out.as_chunks_mut::<2>().0).enumerate() {
            let g = from + (gain - from) * (i / 2) as f64 / BLOCK as f64;
            *o = ((f64::from(i16::from_le_bytes(*s)) * g) as i16).to_le_bytes();
        }
        out
    }
}

fn run(session: &Session, outlet: &Outlet, step: &Step, t: &Target, stop: &AtomicBool) {
    let ear = Ear::to(t);
    let mut lag = Lag::new(t.kind);
    let mut feed = Feed::default();
    let block = ns(BLOCK as f64, RATE);
    let mut next = heard::now();
    while !stop.load(Ordering::Relaxed) {
        let now = heard::now();
        if let (Some(p), Some(sent)) = (ear.place(), session.how_far_in()) {
            lag.hear(p, sent);
        }
        let lead = (lag.now() - step.delay.load(Ordering::Relaxed)).max(0);
        let p = session
            .ready()
            .then(|| feed.next(outlet, next, lead))
            .flatten();
        let loud = p.as_ref().and_then(|p| p.gain).map(f64::from);
        let gain = loud.map_or(feed.gain, |g| g * step.gain.load());
        session.push(&feed.block(p.as_ref(), gain));
        // Not when it only just began: there's nothing old in there.
        ear.mute(now < feed.clean && session.how_far_in().is_some());
        next += block;
        let wait = next - heard::now();
        if wait > 0 {
            std::thread::sleep(Duration::from_nanos(wait as u64));
        } else if wait < -200_000_000 {
            // The computer slept.
            next = heard::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = 1_000_000_000;

    #[test]
    fn it_learns_how_late_a_device_is() {
        let mut l = Lag::new(Kind::Chromecast);
        for i in 0..TIMES as u64 {
            // It has played one second less than two of what it got.
            let sent = (10 + i) * u64::from(RATE);
            let p = Place {
                secs: (10 + i) as f64 - 1.8,
                at: heard::now(),
                whole: false,
            };
            l.hear(p, sent);
        }
        assert!((l.now() - 1_800_000_000).abs() < 5_000_000, "{}", l.now());
        // A place that can't be is no place.
        for _ in 0..TIMES {
            let p = Place {
                secs: 900.0,
                at: heard::now(),
                whole: false,
            };
            l.hear(p, 48_000);
        }
        assert!((l.now() - 1_800_000_000).abs() < 5_000_000);
    }

    /// What's sent is what the others play that much later.
    #[test]
    fn it_gets_the_sound_early() {
        let o = Outlet::default();
        o.give(Some(GROUP.into()));
        o.borrow_out(true, 1.0);
        let mut f = Feed::default();
        let made = |o: &Outlet| while o.lend_in(&vec![1; BLOCK * 4]) {};
        o.want(2);
        made(&o);
        let t = heard::now();
        let lead = 3 * S;
        let first = f.next(&o, t, lead);
        assert!(first.is_none(), "it isn't made yet");
        made(&o);
        let p = f.next(&o, t, lead).unwrap();
        let line = p.stamp.unwrap().line.unwrap();
        let heard_at = line.due_of(p.start as f64);
        assert!((heard_at - t - lead).abs() < S / 1000, "{}", heard_at - t);
        assert_eq!(p.pcm.len(), BLOCK * 4);
        let on = f.next(&o, t + ns(BLOCK as f64, RATE), lead).unwrap();
        assert_eq!(on.start, p.end(), "one after the other");
        // Skipped: nothing until the next song is due there.
        o.borrow_out(false, 0.0);
        assert!(f.next(&o, t + S, lead).is_none());
        assert_eq!(f.clean, t + S + lead);
    }

    #[test]
    fn its_as_loud_as_its_set() {
        let mut f = Feed::default();
        let p = Piece {
            pcm: 10_000i16.to_le_bytes().repeat(BLOCK * 2),
            ..Piece::default()
        };
        f.block(Some(&p), 0.5);
        let b = f.block(Some(&p), 0.5);
        assert!(
            b.as_chunks()
                .0
                .iter()
                .all(|s| i16::from_le_bytes(*s) == 5000)
        );
        assert!(f.block(None, 0.5).iter().all(|b| *b == 0));
    }
}
