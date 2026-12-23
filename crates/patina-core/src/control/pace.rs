//! When a controller asks the player it controls what's new: often while
//! things happen, seldom when nothing does.

use std::time::{Duration, Instant};

use super::Reply;
use crate::PlayState;
use crate::queue::EntryId;

/// How soon to ask what's new after something was done, when its effects
/// come in.
const SOON: Duration = Duration::from_millis(40);
/// At the most for a moment after that, or after something changed by
/// itself, which seldom comes alone.
pub(super) const AGAIN: Duration = Duration::from_millis(200);
const MOMENT: Duration = Duration::from_secs(1);
/// And with nothing going on.
pub(super) const EVERY: Duration = Duration::from_secs(1);
/// At the most, if the answers are slow to come.
const SELDOM: Duration = Duration::from_secs(5);

/// When to ask what's new. Right after something was done, and then less
/// and less often as nothing comes of it.
#[derive(Default)]
pub(super) struct Pace {
    wait: Duration,
    /// When something was last done from here.
    did: Option<Instant>,
    /// What was playing.
    playing: (PlayState, Option<EntryId>),
    /// When that ends: the next song shows on time this way.
    ends: Option<Instant>,
    /// When it's time. Not until the copy here has taken in the last
    /// answer: asking again would only bring the same. So a window that
    /// isn't drawing (a phone in a pocket) asks nothing at all.
    pub at: Option<Instant>,
}

impl Pace {
    /// Something was done from here.
    pub fn done(&mut self) {
        self.did = Some(Instant::now());
        self.wait = SOON;
    }

    /// `r` came in, after `took`.
    pub fn heard(&mut self, r: &Reply, took: Duration) {
        let s = &r.snap;
        let playing = (s.state, s.current);
        let news = r.is_news() || playing != self.playing;
        let lately = self.did.is_some_and(|t| t.elapsed() < MOMENT);
        let most = if news || lately { AGAIN } else { EVERY };
        // A list that takes a second to come isn't fetched again and
        // again while a scan changes it.
        self.wait = (self.wait * 3 / 2)
            .min(most)
            .max(took * 2)
            .clamp(SOON, SELDOM);
        self.playing = playing;
        self.ends = match s.duration {
            Some(d) if s.state == PlayState::Playing => {
                let left = d.saturating_sub(s.position).saturating_add(SOON);
                Instant::now().checked_add(left)
            }
            _ => None,
        };
    }

    /// The copy here is up to date with what was heard.
    pub fn caught_up(&mut self, more: bool) {
        let now = Instant::now();
        let next = now + if more { Duration::ZERO } else { self.wait };
        let ends = self.ends.filter(|e| *e > now);
        self.at = Some(ends.map_or(next, |e| e.min(next)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An answer with nothing new in it, `left` before the song ends.
    fn quiet(left: Option<Duration>) -> Reply {
        let mut r = Reply::default();
        if left.is_some() {
            r.snap.state = PlayState::Playing;
            r.snap.duration = left;
        }
        r
    }

    /// How long until it asks again.
    fn next(p: &mut Pace) -> Duration {
        p.caught_up(false);
        p.at.unwrap().saturating_duration_since(Instant::now())
    }

    #[test]
    fn it_asks_less_and_less_until_something_happens() {
        let mut p = Pace::default();
        p.done();
        assert!(next(&mut p) <= SOON);
        for _ in 0..8 {
            p.heard(&quiet(None), Duration::ZERO);
        }
        assert_eq!(p.wait, AGAIN, "it could still come");
        p.did = Instant::now().checked_sub(MOMENT);
        let mut asked = 0;
        while p.wait < EVERY {
            p.heard(&quiet(None), Duration::ZERO);
            asked += 1;
            assert!(asked < 10, "still {:?}", p.wait);
        }
        // Something new, over and over: a scan.
        let news = Reply {
            notes: vec![(1, crate::browse::Note::Info("hi".into()))],
            ..Reply::default()
        };
        for _ in 0..5 {
            p.heard(&news, Duration::ZERO);
            assert_eq!(p.wait, AGAIN);
        }
        // And slow to come.
        p.heard(&news, Duration::from_secs(1));
        assert_eq!(p.wait, Duration::from_secs(2));
        p.done();
        assert_eq!(p.wait, SOON);
    }

    #[test]
    fn it_asks_when_the_song_ends() {
        let mut p = Pace {
            wait: EVERY,
            playing: (PlayState::Playing, None),
            ..Pace::default()
        };
        p.heard(&quiet(Some(EVERY / 2)), Duration::ZERO);
        let t = next(&mut p);
        assert!(t > EVERY / 4 && t < EVERY * 3 / 4, "{t:?}");
        // Once it has ended there's nothing to wait for.
        p.ends = Some(Instant::now());
        assert!(next(&mut p) > EVERY * 3 / 4);
    }

    #[test]
    fn it_waits_for_the_copy_and_never_spins() {
        let mut p = Pace::default();
        assert!(p.at.is_none());
        p.heard(&quiet(None), Duration::ZERO);
        assert!(p.at.is_none(), "not taken in yet");
        assert!(p.wait >= SOON);
        p.caught_up(true);
        assert!(p.at.is_some_and(|t| t <= Instant::now()));
    }
}
