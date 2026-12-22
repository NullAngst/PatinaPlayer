//! A [`Player`] that stands for one on another device, for a front end that
//! controls it: the same handle, with the network at the other end instead
//! of a running core.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};

use super::{Command, Event, PlayState, Player, Snapshot};
use crate::audio::scope::Scope;
use crate::locks::LockExt;
use crate::queue::{EntryId, Queue, QueueNews};
use crate::track::MediaKind;

/// What a stand-in for another device's player shows before that device
/// has answered.
#[derive(Debug, Clone, Copy)]
pub(super) struct Guess {
    /// When the last command went out. Anything asked before this doesn't
    /// know about it yet.
    at: Option<Instant>,
    /// The position last heard (or asked for), and when, to count on from.
    base: (Duration, Instant),
}

/// How long a command has to show in what the other player says.
const SETTLES: Duration = Duration::from_millis(300);

/// The other end of a [`Player`] that stands for one on another device:
/// what its front end sends, and where what's heard back goes.
pub struct StandIn {
    pub commands: Receiver<Command>,
    pub events: Sender<Event>,
    pub scope: Arc<Scope>,
    snapshot: Arc<Mutex<Snapshot>>,
    queue: Arc<Mutex<Queue>>,
    guess: Arc<Mutex<Guess>>,
}

impl StandIn {
    /// What the player over there said, answering a request that went out
    /// at `asked`.
    pub fn heard(&self, mut s: Snapshot, asked: Instant) {
        let mut g = self.guess.locked();
        let mut now = self.snapshot.locked();
        if g.at.is_some_and(|at| asked < at + SETTLES) {
            // From before the last click, or so soon after it that the
            // player may not have got to it: keep what that click did.
            s.volume = now.volume;
            s.muted = now.muted;
            s.state = now.state;
            if s.current == now.current {
                s.position = now.position;
            }
            s.shuffle = now.shuffle;
            s.repeat = now.repeat;
        } else {
            g.base = (s.position, Instant::now());
        }
        let moved = s.current != now.current;
        let current = s.current;
        self.queue.locked().repeat = s.repeat;
        *now = s;
        if moved {
            let _ = self.events.send(Event::TrackChanged(current));
        }
    }

    /// The queue's news, to add to what was heard before or, from a
    /// player that has been started anew, to replace it. What the copy is
    /// up to date with then.
    pub fn heard_queue(&self, news: QueueNews, anew: bool) -> (u64, EntryId) {
        let mut q = self.queue.locked();
        if anew {
            *q = Queue::new();
        }
        q.catch_up(news);
        let _ = self.events.send(Event::QueueChanged);
        (q.version, q.top())
    }

    /// Count the position on while a song plays, so it moves smoothly
    /// between one answer and the next.
    pub fn count_on(&self) {
        let g = self.guess.locked();
        let mut s = self.snapshot.locked();
        if s.state != PlayState::Playing || s.buffering || s.live {
            return;
        }
        // Not far: with the other player gone, it doesn't run on forever.
        let gone = g.base.1.elapsed().min(Duration::from_secs(3));
        let podcast = s
            .track
            .as_ref()
            .is_some_and(|t| t.kind == MediaKind::Podcast);
        let gone = if podcast && s.podcast_tempo > 0.0 {
            gone.mul_f64(s.podcast_tempo)
        } else {
            gone
        };
        let at = g.base.0 + gone;
        s.position = s.duration.map_or(at, |d| at.min(d));
    }
}

impl Guess {
    /// What a command will have done, put up before the answer comes: a
    /// slider being dragged can't wait for a trip over the network.
    pub(super) fn make(&mut self, s: &mut Snapshot, c: &Command) {
        let mut seek = None;
        match c {
            Command::SetVolume(v) => s.volume = *v,
            Command::ToggleMute => s.muted = !s.muted,
            Command::ToggleShuffle => s.shuffle = !s.shuffle,
            Command::CycleRepeat => s.repeat = s.repeat.cycle(),
            Command::Seek(p) => seek = Some(*p),
            Command::SeekBy(d) => {
                seek = Some(Duration::from_secs_f64(
                    (s.position.as_secs_f64() + d).max(0.0),
                ));
            }
            Command::Play => s.state = PlayState::Playing,
            Command::Pause => s.state = PlayState::Paused,
            Command::TogglePause => {
                s.state = match s.state {
                    PlayState::Playing => PlayState::Paused,
                    PlayState::Paused => PlayState::Playing,
                    PlayState::Stopped => PlayState::Stopped,
                }
            }
            _ => return,
        }
        let at = Instant::now();
        self.at = Some(at);
        if let Some(p) = seek {
            s.position = s.duration.map_or(p, |d| p.min(d));
        }
        self.base = (s.position, at);
    }
}

impl Player {
    /// A handle for a player on another device. What it's sent comes out
    /// of the [`StandIn`], and what it shows is what goes in there.
    pub fn stand_in() -> (Player, StandIn) {
        let (cmd_tx, cmd_rx) = unbounded();
        let (ev_tx, ev_rx) = unbounded();
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let queue = Arc::new(Mutex::new(Queue::new()));
        let scope = Arc::new(Scope::default());
        let guess = Arc::new(Mutex::new(Guess {
            at: None,
            base: (Duration::ZERO, Instant::now()),
        }));
        let player = Player {
            cmds: cmd_tx,
            events: ev_rx,
            snapshot: snapshot.clone(),
            queue: queue.clone(),
            scope: scope.clone(),
            outlet: Arc::default(),
            guess: Some(guess.clone()),
        };
        let other = StandIn {
            commands: cmd_rx,
            events: ev_tx,
            scope,
            snapshot,
            queue,
            guess,
        };
        (player, other)
    }
}
