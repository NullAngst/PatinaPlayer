//! The core thread. Frontends send it [`Command`]s and read its
//! [`Snapshot`]; it owns the queue, the decoder thread and the output.
//! The TUI, the GUI and MPRIS all talk to this, which is how they stay
//! feature-identical without writing anything twice.

use crate::locks::LockExt;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, select, unbounded};

use crate::audio::feeder::{self, FeedCmd, FeedMsg, Segment};
use crate::audio::output::exclusive::{self, ExclusiveInfo, ExclusiveOutput};
use crate::audio::output::{self, Backend, BitPerfect, Output, OutputConfig};
use crate::audio::render::Renderer;
use crate::audio::{Shared, SharedRef, gain_to_db, volume_to_gain};
use crate::queue::{EntryId, Queue, Repeat};
use crate::track::TrackInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum PlayState {
    #[default]
    Stopped,
    Playing,
    Paused,
}

#[derive(Debug, Clone)]
pub enum Command {
    /// Replace the queue with files (tags read in the background) and
    /// start playing the one at index `start`.
    SetQueue {
        paths: Vec<PathBuf>,
        start: usize,
    },
    /// Add files to the end of the queue.
    Append(Vec<PathBuf>),
    /// Replace the queue with tracks whose tags are known (from the
    /// library) and start at index `start`.
    SetQueueTracks {
        tracks: Vec<TrackInfo>,
        start: usize,
        /// Where in that track to begin, for resuming a podcast episode.
        pos: Duration,
    },
    AppendTracks(Vec<TrackInfo>),
    /// Replace the queue and play it from the top, either in the given
    /// order (shuffle off) or shuffled (shuffle on). Leaves shuffle set that
    /// way, so toggling it later flips between the two.
    PlayAll {
        tracks: Vec<TrackInfo>,
        shuffle: bool,
    },
    /// Insert right after the current track.
    PlayNext(Vec<TrackInfo>),
    /// Play this queue entry from the start.
    PlayEntry(EntryId),
    /// Move an entry to a new position in play order.
    MoveEntry {
        id: EntryId,
        to: usize,
    },
    /// Remove an entry. Removing the playing track moves on to the next.
    RemoveEntry(EntryId),
    ClearQueue,
    TogglePause,
    Play,
    Pause,
    Stop,
    Next,
    /// Restart the track if more than 3 seconds in, otherwise go back one.
    Back,
    /// Start the sleep timer, or with `None`, turn it off.
    SetSleep(Option<crate::sleep::SleepTimer>),
    Seek(Duration),
    /// Relative seek in seconds, negative goes back.
    SeekBy(f64),
    /// Volume slider position, 0.0 to 1.0.
    SetVolume(f64),
    ToggleMute,
    ToggleShuffle,
    CycleRepeat,
    /// Fade length for pause, resume, seek and stop. 0 turns fades off.
    SetFadeMs(u32),
    /// Bit-perfect mode and device. A local file playing now switches over
    /// at once, from where it is.
    SetBitPerfect {
        mode: BitPerfect,
        device: Option<String>,
    },
    /// Output backend, device and buffer. The output reopens at once.
    SetOutput {
        backend: Backend,
        device: Option<String>,
        buffer_ms: u32,
    },
    /// Output rate (0 follows the source), resampler quality, sample
    /// format and dither. The output reopens at once, from where it was.
    SetOutputFormat {
        rate: u32,
        resampler: crate::dsp::resample::Quality,
        format: output::SampleFormat,
        dither: bool,
    },
    /// Crossfade length, 0 to 12000 ms. From the next song on.
    SetCrossfade(u32),
    /// Play on another device, or back on this one (None). The output
    /// reopens at once, from where it was.
    SetCast(Option<crate::cast::Target>),
    /// Podcast speed (0.5 to 3, pitch kept) and silence trimming. Takes
    /// effect at once on a playing episode.
    SetPodcastPlayback {
        tempo: f64,
        trim_silence: bool,
    },
    /// Leveling settings. The playing track's gain follows within a
    /// couple of seconds (what's already decoded plays out).
    SetLeveling(crate::level::LevelConfig),
    /// A mix is playing, or stopped: Smart leveling treats a mix like
    /// shuffle.
    SetMixing(bool),
    /// EQ settings, as the renderer runs them. Heard within one output
    /// block.
    SetEq(Box<crate::dsp::EqParams>),
    /// The amp stack, as the renderer runs it. Knobs glide; heard within
    /// one output block.
    SetAmp(Box<crate::dsp::amp::AmpParams>),
    /// Channel tools: mono, width, crossfeed, balance. They glide; heard
    /// within one output block.
    SetChannel(crate::dsp::channel::ChannelParams),
    /// The true-peak limiter: on or off, and its ceiling in dBTP.
    SetLimiter {
        on: bool,
        ceiling_db: f64,
    },
    Quit,
}

#[derive(Debug, Clone)]
pub enum Event {
    TrackChanged(Option<EntryId>),
    StateChanged(PlayState),
    QueueChanged,
    Error(String),
    /// The last track in the queue finished.
    Finished,
    /// A live stream's now-playing title changed.
    NowPlaying(String),
    /// A track was listened to long enough to count as a play.
    Played(PathBuf),
    /// A song listened to long enough to scrobble: half of it or four
    /// minutes, and longer than 30 seconds. Never a podcast or radio.
    /// `started` is when it began, Unix seconds.
    Scrobble {
        info: Box<TrackInfo>,
        started: i64,
    },
    /// The sleep timer ran out and paused playback.
    SleepEnded,
}

/// What the frontends draw. Cloned out on every read; it's small.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    pub state: PlayState,
    pub current: Option<EntryId>,
    pub track: Option<TrackInfo>,
    pub position: Duration,
    pub duration: Option<Duration>,
    /// Slider position, 0.0 to 1.0.
    pub volume: f64,
    #[serde(with = "crate::control::wire::decibels")]
    pub volume_db: f64,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// Output device in use, "PipeWire" or "ALSA default f32".
    pub output: Option<String>,
    /// Playing but the ring ran dry.
    pub buffering: bool,
    pub last_error: Option<String>,
    /// Playing a live stream: no duration, no seeking.
    pub live: bool,
    /// Now-playing title from the stream (radio).
    pub live_title: Option<String>,
    /// Set while a dropped stream is waiting to reconnect.
    pub reconnect: Option<Reconnect>,
    /// Podcast playback speed and trimming, as currently set.
    pub podcast_tempo: f64,
    pub podcast_trim: bool,
    pub bit_perfect: BitPerfect,
    /// Set while the exclusive output is playing.
    pub exclusive: Option<ExclusiveInfo>,
    /// Why bit-perfect was wanted for this track but isn't happening.
    pub bit_perfect_refused: Option<String>,
    /// Volume can't move: exclusive output on a DAC with no volume control.
    pub volume_locked: bool,
    /// The leveling gain on what's playing, and where it came from.
    pub level: Option<LevelView>,
    /// Where the sound is going, for per-device EQ. Kept from the last
    /// output while nothing is open.
    pub output_device: Option<crate::eq::OutputDevice>,
    /// The device it's playing on, when that's another one.
    pub cast: Option<crate::cast::Target>,
    /// How hard the limiter worked lately, in dB of gain reduction. Held
    /// for a moment after it lets go, so it can be seen.
    #[serde(with = "crate::control::wire::decibels")]
    pub limiting_db: f64,
    /// The playing song is resampled, from this rate to that one.
    pub resample: Option<(u32, u32)>,
    /// The sleep timer, while it's set.
    pub sleep: Option<crate::sleep::SleepTimer>,
}

/// The leveling gain for the bottom bar: "-4.2 dB album".
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LevelView {
    #[serde(with = "crate::control::wire::decibels")]
    pub gain_db: f64,
    pub source: crate::level::Source,
}

impl LevelView {
    /// "-4.2 dB album", or "leveling off (bit-perfect)".
    pub fn text(&self) -> String {
        use crate::level::Source;
        match self.source {
            Source::Off => "leveling off".into(),
            Source::BitPerfect => "leveling off (bit-perfect)".into(),
            s => format!("{:+.1} dB {}", self.gain_db, s.label()),
        }
    }

    /// Just the number, for a narrow bar: "-4.2 dB", "-6.0 dB?" while
    /// it's a guess.
    pub fn short(&self) -> String {
        use crate::level::Source;
        match self.source {
            Source::Off | Source::BitPerfect => String::new(),
            Source::Fallback => format!("{:+.1} dB?", self.gain_db),
            Source::Live => format!("~{:+.1} dB", self.gain_db),
            _ => format!("{:+.1} dB", self.gain_db),
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Reconnect {
    pub attempt: u32,
    #[serde(with = "crate::control::wire::instant")]
    pub at: Instant,
    pub error: String,
}

#[derive(Debug, Clone)]
pub struct PlayerConfig {
    pub output: OutputConfig,
    pub volume: f64,
    pub fade_ms: u32,
    pub podcast_tempo: f64,
    pub podcast_trim: bool,
    pub leveling: crate::level::LevelConfig,
    pub eq: crate::dsp::EqParams,
    pub amp: crate::dsp::amp::AmpParams,
    pub channel: crate::dsp::channel::ChannelParams,
    pub limiter_on: bool,
    /// dBTP, -6 to 0.
    pub limiter_ceiling_db: f64,
}

impl Default for PlayerConfig {
    fn default() -> Self {
        Self {
            output: OutputConfig::default(),
            volume: 0.8,
            fade_ms: 100,
            podcast_tempo: 1.0,
            podcast_trim: false,
            leveling: crate::level::LevelConfig::default(),
            eq: crate::dsp::EqParams::default(),
            amp: crate::dsp::amp::AmpParams::default(),
            channel: crate::dsp::channel::ChannelParams::default(),
            limiter_on: true,
            limiter_ceiling_db: -1.0,
        }
    }
}

/// Called when a track has been listened to for half its length or four
/// minutes, whichever comes first. Counts real listening: time skipped by
/// seeking forward doesn't count.
pub type PlayedHook = Box<dyn Fn(&TrackInfo) + Send>;

/// Called with a podcast episode's position while it plays (every few
/// seconds, and when it stops or changes), and `finished` once it's done.
pub type ProgressHook = Box<dyn Fn(&TrackInfo, Duration, bool) + Send>;

#[derive(Default)]
pub struct Hooks {
    pub played: Option<PlayedHook>,
    pub progress: Option<ProgressHook>,
    /// Replaces the output backend, for tests that capture the audio.
    pub output: Option<OutputFactory>,
}

/// Handle to the running core. Cheap to clone.
#[derive(Clone)]
pub struct Player {
    cmds: Sender<Command>,
    events: Receiver<Event>,
    snapshot: Arc<Mutex<Snapshot>>,
    queue: Arc<Mutex<Queue>>,
    scope: Arc<crate::audio::scope::Scope>,
    /// Set when this handle stands for a player on another device.
    guess: Option<Arc<Mutex<Guess>>>,
}

/// What a stand-in for another device's player shows before that device
/// has answered.
#[derive(Debug, Clone, Copy)]
struct Guess {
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
    pub scope: Arc<crate::audio::scope::Scope>,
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
    pub fn heard_queue(
        &self,
        news: crate::queue::QueueNews,
        anew: bool,
    ) -> (u64, crate::queue::EntryId) {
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
            .is_some_and(|t| t.kind == crate::track::MediaKind::Podcast);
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
    fn make(&mut self, s: &mut Snapshot, c: &Command) {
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
        let scope = Arc::new(crate::audio::scope::Scope::default());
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

    pub fn spawn(cfg: PlayerConfig) -> Self {
        Self::spawn_with(cfg, Hooks::default())
    }

    pub fn spawn_with(cfg: PlayerConfig, hooks: Hooks) -> Self {
        let (cmd_tx, cmd_rx) = unbounded();
        let (ev_tx, ev_rx) = unbounded();
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let queue = Arc::new(Mutex::new(Queue::new()));
        let core = Core::new(cfg, hooks, cmd_rx, ev_tx, snapshot.clone(), queue.clone());
        let scope = core.shared.scope.clone();
        std::thread::Builder::new()
            .name("patina-core".into())
            .spawn(move || core.run())
            .expect("spawn core thread");
        Self {
            cmds: cmd_tx,
            events: ev_rx,
            snapshot,
            queue,
            scope,
            guess: None,
        }
    }

    /// What's going out, for a visualizer. Turn it on while one shows.
    pub fn scope(&self) -> &crate::audio::scope::Scope {
        &self.scope
    }

    pub fn send(&self, cmd: Command) {
        if let Some(g) = &self.guess {
            g.locked().make(&mut self.snapshot.locked(), &cmd);
        }
        let _ = self.cmds.send(cmd);
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.locked().clone()
    }

    /// Locked view of the queue, for drawing. Keep the guard short.
    pub fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.locked()
    }

    pub fn events(&self) -> &Receiver<Event> {
        &self.events
    }
}

pub type OutputFactory =
    Box<dyn Fn(&OutputConfig, Renderer) -> Result<Box<dyn Output>, String> + Send>;

struct Core {
    cfg: PlayerConfig,
    factory: Option<OutputFactory>,
    played_hook: Option<PlayedHook>,
    progress_hook: Option<ProgressHook>,
    /// The podcast episode being tracked for resume, its last position,
    /// and when it was last reported.
    progress: Option<(TrackInfo, Duration, Instant)>,
    marks: VecDeque<(u64, Duration)>,
    live_title: Option<String>,
    reconnect: Option<Reconnect>,
    /// Listening time on the current track, and whether it was counted.
    listened: Duration,
    counted: bool,
    last_pos: Option<Duration>,
    seg_start: Option<u64>,
    cmds: Receiver<Command>,
    events: Sender<Event>,
    snapshot: Arc<Mutex<Snapshot>>,
    queue: Arc<Mutex<Queue>>,
    shared: SharedRef,
    feed_tx: Sender<FeedCmd>,
    feed_rx: Receiver<FeedMsg>,
    output: Option<Box<dyn Output>>,
    segments: VecDeque<Segment>,
    state: PlayState,
    current: Option<EntryId>,
    volume: f64,
    muted: bool,
    /// Turn sound back on once the decoder announces the new segment.
    resume_on_segment: bool,
    last_error: Option<String>,
    probe_tx: Sender<Vec<(u64, PathBuf)>>,
    /// The reason the last exclusive open failed, while that track plays.
    exclusive_refused: Option<String>,
    last_device: Option<crate::eq::OutputDevice>,
    /// The limiter's deepest reduction lately, and when it was seen.
    limit_hold: (f64, Instant),
    /// Show nothing in the snapshot (no track, no length) until something
    /// plays again. Set when the queue is cleared.
    blank: bool,
    /// The sleep timer, and how far its fade has brought the volume down
    /// (1.0 is not at all).
    sleep: Option<crate::sleep::SleepTimer>,
    sleep_gain: f64,
}

impl Core {
    fn new(
        cfg: PlayerConfig,
        hooks: Hooks,
        cmds: Receiver<Command>,
        events: Sender<Event>,
        snapshot: Arc<Mutex<Snapshot>>,
        queue: Arc<Mutex<Queue>>,
    ) -> Self {
        let shared: SharedRef = Arc::new(Shared::default());
        shared.fade_ms.store(cfg.fade_ms, Ordering::Relaxed);
        shared.volume.store(volume_to_gain(cfg.volume));
        shared
            .podcast_tempo
            .store(cfg.podcast_tempo.clamp(0.5, 3.0));
        shared
            .podcast_trim
            .store(cfg.podcast_trim, Ordering::Relaxed);
        shared
            .bit_perfect
            .store(cfg.output.bit_perfect.to_u8(), Ordering::Relaxed);
        shared.level.set(&cfg.leveling);
        shared.set_eq(cfg.eq);
        shared.set_amp(cfg.amp);
        shared.set_channel(cfg.channel);
        shared.limiter_on.store(cfg.limiter_on, Ordering::Relaxed);
        shared.out_rate.store(cfg.output.rate, Ordering::Relaxed);
        shared
            .resample_quality
            .store(cfg.output.resampler.to_u8(), Ordering::Relaxed);
        shared
            .crossfade_ms
            .store(cfg.output.crossfade_ms.min(12_000), Ordering::Relaxed);
        shared
            .limiter_ceiling
            .store(10f64.powf(cfg.limiter_ceiling_db.clamp(-6.0, 0.0) / 20.0));
        let (feed_tx, feed_cmd_rx) = unbounded();
        let (feed_msg_tx, feed_rx) = unbounded();
        feeder::spawn(shared.clone(), queue.clone(), feed_cmd_rx, feed_msg_tx);
        let probe_tx = spawn_prober(queue.clone(), events.clone());
        let volume = cfg.volume;
        Self {
            cfg,
            factory: hooks.output,
            played_hook: hooks.played,
            progress_hook: hooks.progress,
            progress: None,
            marks: VecDeque::new(),
            live_title: None,
            reconnect: None,
            listened: Duration::ZERO,
            counted: false,
            last_pos: None,
            seg_start: None,
            cmds,
            events,
            snapshot,
            queue,
            shared,
            feed_tx,
            feed_rx,
            output: None,
            segments: VecDeque::new(),
            state: PlayState::Stopped,
            current: None,
            volume,
            muted: false,
            resume_on_segment: false,
            last_error: None,
            probe_tx,
            exclusive_refused: None,
            last_device: None,
            limit_hold: (0.0, Instant::now()),
            blank: false,
            sleep: None,
            sleep_gain: 1.0,
        }
    }

    fn run(mut self) {
        let tick = Duration::from_millis(30);
        loop {
            select! {
                recv(self.cmds) -> cmd => match cmd {
                    Ok(Command::Quit) | Err(_) => break,
                    Ok(c) => self.command(c),
                },
                recv(self.feed_rx) -> msg => {
                    if let Ok(m) = msg { self.feed_msg(m) }
                },
                default(tick) => {}
            }
            self.update();
        }
        self.fade_out_and_wait();
        self.flush_progress(false);
        self.send_feed(FeedCmd::Quit);
        self.output = None;
    }

    fn emit(&self, e: Event) {
        let _ = self.events.send(e);
    }

    fn set_state(&mut self, s: PlayState) {
        if self.state != s {
            self.state = s;
            self.emit(Event::StateChanged(s));
        }
    }

    fn apply_volume(&self) {
        let slider = if self.muted { 0.0 } else { self.volume };
        if let Some(o) = self.output.as_ref().filter(|o| o.exclusive().is_some()) {
            // Bit-perfect: the samples go out at unity. The DAC's own mixer
            // does the volume if it has one; otherwise volume stays at
            // 100% (mute still mutes).
            o.set_hw_volume(slider);
            self.shared.volume.store(if self.muted { 0.0 } else { 1.0 });
            return;
        }
        self.shared
            .volume
            .store(volume_to_gain(slider) * self.sleep_gain);
    }

    /// Run the sleep timer: bring the volume down over its last stretch,
    /// then pause. Called every tick.
    fn run_sleep(&mut self) {
        use crate::sleep::{FADE, SleepTimer};
        let Some(timer) = self.sleep else {
            self.set_sleep_gain(if self.state == PlayState::Playing {
                1.0
            } else {
                self.sleep_gain
            });
            return;
        };
        if self.state != PlayState::Playing {
            // Paused or stopped by hand: nothing to fade. A time that
            // passes meanwhile is simply over.
            if timer.remaining().is_some_and(|r| r.is_zero()) {
                self.sleep = None;
            }
            return;
        }
        let fire = match timer {
            SleepTimer::At(_) => {
                let left = timer.remaining().unwrap_or_default();
                // Bit-perfect doesn't touch the samples, so no fade there.
                let exclusive = self
                    .output
                    .as_ref()
                    .is_some_and(|o| o.exclusive().is_some());
                if left < FADE && !exclusive {
                    self.set_sleep_gain(crate::sleep::fade_gain(left));
                }
                left.is_zero()
            }
            SleepTimer::EndOfSong => {
                if self.current_is_live() {
                    false
                } else {
                    let length = self.segments.front().and_then(|s| s.info.duration);
                    // Stop just short of the end, or where a crossfade into
                    // the next song would begin, so none of it plays.
                    let cross = Duration::from_millis(u64::from(
                        self.shared.crossfade_ms.load(Ordering::Relaxed),
                    ));
                    let margin = cross.max(Duration::from_millis(80));
                    length.is_some_and(|d| self.position() + margin >= d)
                }
            }
        };
        if fire {
            self.sleep = None;
            self.command(Command::Pause);
            self.emit(Event::SleepEnded);
        }
    }

    fn set_sleep_gain(&mut self, g: f64) {
        if (g - self.sleep_gain).abs() > 1e-9 {
            self.sleep_gain = g;
            self.apply_volume();
        }
    }

    /// Start the current entry over from where it is, so a changed output
    /// setting takes effect. Paused stays paused.
    /// Bit-perfect as set, except while playing on another device, which
    /// takes 48 kHz whatever the source.
    fn store_bit_perfect(&self) {
        let mode = if self.cfg.output.cast.is_some() {
            BitPerfect::Off
        } else {
            self.cfg.output.bit_perfect
        };
        self.shared
            .bit_perfect
            .store(mode.to_u8(), Ordering::Relaxed);
    }

    /// What a newly chosen output plays at: anything, found out when it
    /// opens, except another device, which always takes the cast rate.
    /// Knowing that up front saves opening the first song twice.
    fn store_device_rate(&self) {
        let rate = if self.cfg.output.cast.is_some() {
            crate::cast::RATE
        } else {
            0
        };
        self.shared.device_rate.store(rate, Ordering::Relaxed);
    }

    /// Playing on another device failed: back to this one, so the next
    /// play isn't sent there again.
    fn drop_cast(&mut self) {
        if self.cfg.output.cast.take().is_some() {
            crate::cast::end();
            self.store_bit_perfect();
            self.store_device_rate();
            self.send_feed(FeedCmd::NewRing);
        }
    }

    /// The output stopped under us. Most often the device changed: a
    /// Bluetooth headset connected or went away, and Android (or ALSA)
    /// closed the stream. The song stays where it was, paused, on a fresh
    /// output that opens on whatever device is the default now; Play goes
    /// on from there. Stopping, as this used to, sent the song back to its
    /// start. A live stream, or playing on another device, still stops.
    fn output_lost(&mut self, e: String) {
        let keep = self.current.filter(|_| {
            self.state != PlayState::Stopped
                && !self.current_is_live()
                && self.cfg.output.cast.is_none()
        });
        let Some(cur) = keep else {
            self.report(format!("output failed: {e}"));
            self.drop_cast();
            self.stop();
            return;
        };
        log::info!("output went away ({e}): pausing where it was");
        let pos = self.position();
        self.shared.playing.store(false, Ordering::Relaxed);
        // A new ring, so the decoder opens a new output for it.
        self.send_feed(FeedCmd::NewRing);
        self.start_entry(cur, pos);
        self.resume_on_segment = false;
        self.set_state(PlayState::Paused);
    }

    fn restart_here(&mut self) {
        let Some(cur) = self.current else { return };
        if self.state == PlayState::Stopped || self.current_is_live() {
            return;
        }
        let pos = self.position();
        let paused = self.state == PlayState::Paused;
        self.start_entry(cur, pos);
        if paused {
            self.resume_on_segment = false;
            self.set_state(PlayState::Paused);
        }
    }

    /// Ramp the output down and wait for it to go quiet, so the next
    /// thing that happens to the stream doesn't pop.
    fn fade_out_and_wait(&self) {
        let was = self.shared.playing.swap(false, Ordering::Relaxed);
        if !was || self.output.is_none() {
            return;
        }
        let fade = self.shared.fade_ms.load(Ordering::Relaxed) as u64;
        let deadline = Instant::now() + Duration::from_millis(fade + 60);
        while !self.shared.silent.load(Ordering::Relaxed) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Tell the decoder something, cutting short any network read it's
    /// stuck in so it hears about it now.
    fn send_feed(&self, cmd: FeedCmd) {
        self.shared.abort_io.store(true, Ordering::Relaxed);
        let _ = self.feed_tx.send(cmd);
    }

    fn position(&self) -> Duration {
        let Some(seg) = self.segments.back() else {
            return Duration::ZERO;
        };
        let consumed = self.shared.consumed_frames.load(Ordering::Relaxed);
        // Use the segment that is actually playing, not the newest.
        let seg = self
            .segments
            .iter()
            .rev()
            .find(|s| s.start_frame <= consumed)
            .unwrap_or(seg);
        let rate = seg.rate.max(1) as f64;
        // Filtered playback: start from the newest mark already played.
        if seg.marked
            && let Some(&(at, pos)) = self
                .marks
                .iter()
                .rev()
                .find(|(at, _)| *at <= consumed && *at >= seg.start_frame)
        {
            let frames = consumed - at;
            return pos + Duration::from_secs_f64(frames as f64 / rate * seg.tempo);
        }
        let frames = consumed.saturating_sub(seg.start_frame);
        seg.start_pos + Duration::from_secs_f64(frames as f64 / rate * seg.tempo)
    }

    /// Report the tracked podcast episode's position, and forget it.
    fn flush_progress(&mut self, finished: bool) {
        if let Some((info, pos, _)) = self.progress.take()
            && let Some(h) = &self.progress_hook
        {
            let done = finished
                || info.duration.is_some_and(|d| {
                    pos + Duration::from_secs(30) >= d
                        || pos.as_secs_f64() >= d.as_secs_f64() * 0.95
                });
            h(&info, pos, done);
        }
    }

    fn clear_segments(&mut self) {
        self.segments.clear();
        self.marks.clear();
    }

    fn start_entry(&mut self, entry: EntryId, pos: Duration) {
        self.blank = false;
        self.fade_out_and_wait();
        self.flush_progress(false);
        self.clear_segments();
        self.live_title = None;
        self.reconnect = None;
        self.resume_on_segment = true;
        self.set_state(PlayState::Playing);
        self.send_feed(FeedCmd::Start { entry, pos });
    }

    fn current_is_live(&self) -> bool {
        self.segments.front().is_some_and(|s| s.info.is_live()) || self.reconnect.is_some()
    }

    fn seek(&mut self, pos: Duration) {
        if self.state == PlayState::Stopped {
            if let Some(cur) = self.current {
                self.start_entry(cur, pos);
            }
            return;
        }
        if self.current_is_live() {
            return;
        }
        let pos = match self.snapshot.locked().duration {
            Some(d) => pos.min(d.saturating_sub(Duration::from_millis(250))),
            None => pos,
        };
        let playing = self.state == PlayState::Playing;
        self.fade_out_and_wait();
        self.clear_segments();
        self.resume_on_segment = playing;
        self.send_feed(FeedCmd::Seek(pos));
    }

    fn stop(&mut self) {
        self.fade_out_and_wait();
        self.flush_progress(false);
        self.resume_on_segment = false;
        self.send_feed(FeedCmd::Stop);
        self.clear_segments();
        self.live_title = None;
        self.reconnect = None;
        self.set_state(PlayState::Stopped);
    }

    fn command(&mut self, cmd: Command) {
        match cmd {
            Command::SetQueue { paths, start } => {
                self.stop();
                let added = {
                    let mut q = self.queue.locked();
                    q.clear();
                    q.append(paths)
                };
                let _ = self.probe_tx.send(added.clone());
                self.emit(Event::QueueChanged);
                if let Some(&(id, _)) = added.get(start) {
                    self.start_entry(id, Duration::ZERO);
                }
            }
            Command::PlayAll { tracks, shuffle } => {
                self.stop();
                let first = {
                    let mut q = self.queue.locked();
                    q.clear();
                    q.set_shuffle(shuffle);
                    q.append_tracks(tracks);
                    q.at(0).map(|e| e.id)
                };
                self.emit(Event::QueueChanged);
                if let Some(id) = first {
                    self.start_entry(id, Duration::ZERO);
                }
            }
            Command::SetQueueTracks { tracks, start, pos } => {
                self.stop();
                let ids = {
                    let mut q = self.queue.locked();
                    q.clear();
                    q.append_tracks(tracks)
                };
                self.emit(Event::QueueChanged);
                if let Some(&id) = ids.get(start) {
                    self.start_entry(id, pos);
                }
            }
            Command::SetPodcastPlayback {
                tempo,
                trim_silence,
            } => {
                let tempo = tempo.clamp(0.5, 3.0);
                let changed = (self.shared.podcast_tempo.load() - tempo).abs() > 1e-3
                    || self.shared.podcast_trim.load(Ordering::Relaxed) != trim_silence;
                self.shared.podcast_tempo.store(tempo);
                self.shared
                    .podcast_trim
                    .store(trim_silence, Ordering::Relaxed);
                // A playing episode is reopened where it is, so the change
                // is heard now rather than two seconds of buffer later.
                let podcast = self
                    .segments
                    .front()
                    .is_some_and(|s| s.info.kind == crate::track::MediaKind::Podcast);
                if changed && podcast && self.state != PlayState::Stopped {
                    let pos = self.position();
                    let entry = self.segments.front().unwrap().entry;
                    let playing = self.state == PlayState::Playing;
                    self.fade_out_and_wait();
                    self.clear_segments();
                    self.resume_on_segment = playing;
                    self.send_feed(FeedCmd::Start { entry, pos });
                }
            }
            Command::AppendTracks(tracks) => {
                self.queue.locked().append_tracks(tracks);
                self.emit(Event::QueueChanged);
            }
            Command::PlayNext(tracks) => {
                self.queue.locked().insert_next(tracks);
                self.emit(Event::QueueChanged);
            }
            Command::MoveEntry { id, to } => {
                if self.queue.locked().move_to(id, to) {
                    self.emit(Event::QueueChanged);
                }
            }
            Command::RemoveEntry(id) => {
                let next = {
                    let q = self.queue.locked();
                    (self.current == Some(id)).then(|| q.step(id, 1)).flatten()
                };
                let was_current = self.current == Some(id);
                if !self.queue.locked().remove(id) {
                    return;
                }
                if was_current && self.state != PlayState::Stopped {
                    match next {
                        Some(n) => self.start_entry(n, Duration::ZERO),
                        None => self.stop(),
                    }
                }
                if was_current {
                    self.current = None;
                }
                self.emit(Event::QueueChanged);
            }
            Command::ClearQueue => {
                // Clearing takes away what's coming up. The song playing
                // (or paused) plays to its end, then nothing shows.
                match self.current.filter(|_| self.state != PlayState::Stopped) {
                    Some(cur) => {
                        self.queue.locked().clear_except(cur);
                        // The decoder may already be into the next song
                        // (gapless, or a crossfade lined up). Back to this
                        // one, from where it is, so that one never plays.
                        if self.segments.iter().any(|s| s.entry != cur) {
                            let pos = self.position();
                            let playing = self.state == PlayState::Playing;
                            self.fade_out_and_wait();
                            self.clear_segments();
                            self.resume_on_segment = playing;
                            self.send_feed(FeedCmd::Start { entry: cur, pos });
                        }
                    }
                    None => {
                        self.stop();
                        self.queue.locked().clear();
                        self.current = None;
                        self.blank = true;
                    }
                }
                self.emit(Event::QueueChanged);
            }
            Command::Append(paths) => {
                let added = self.queue.locked().append(paths);
                let _ = self.probe_tx.send(added);
                self.emit(Event::QueueChanged);
            }
            Command::PlayEntry(id) => {
                if self.queue.locked().contains(id) {
                    self.start_entry(id, Duration::ZERO);
                }
            }
            Command::TogglePause => match self.state {
                PlayState::Playing => self.command(Command::Pause),
                _ => self.command(Command::Play),
            },
            Command::Play => match self.state {
                PlayState::Paused => {
                    self.shared.playing.store(true, Ordering::Relaxed);
                    self.set_state(PlayState::Playing);
                }
                PlayState::Stopped => {
                    let first = {
                        let q = self.queue.locked();
                        self.current
                            .filter(|&c| q.contains(c))
                            .or_else(|| q.first())
                    };
                    if let Some(e) = first {
                        self.start_entry(e, Duration::ZERO);
                    }
                }
                PlayState::Playing => {}
            },
            Command::Pause => {
                if self.state == PlayState::Playing {
                    // Save the episode position on pause too.
                    if let Some((info, pos, _)) = &self.progress
                        && let Some(h) = &self.progress_hook
                    {
                        h(info, *pos, false);
                    }
                    self.shared.playing.store(false, Ordering::Relaxed);
                    self.resume_on_segment = false;
                    self.set_state(PlayState::Paused);
                }
            }
            Command::Stop => self.stop(),
            Command::SetSleep(t) => {
                if t == Some(crate::sleep::SleepTimer::EndOfSong) && self.current_is_live() {
                    self.report("a live stream has no end: pick a time for the sleep timer".into());
                    return;
                }
                self.sleep = t;
                if self.state == PlayState::Playing {
                    // A new timer, or none: the volume goes back up now.
                    self.set_sleep_gain(1.0);
                }
            }
            Command::Next => {
                let Some(cur) = self.current else { return };
                let next = self.queue.locked().step(cur, 1);
                if let Some(n) = next {
                    self.start_entry(n, Duration::ZERO);
                }
            }
            Command::Back => {
                let Some(cur) = self.current else { return };
                if self.state != PlayState::Stopped && self.position() > Duration::from_secs(3) {
                    self.seek(Duration::ZERO);
                    return;
                }
                let prev = self.queue.locked().step(cur, -1);
                match prev {
                    Some(p) => self.start_entry(p, Duration::ZERO),
                    None => self.seek(Duration::ZERO),
                }
            }
            Command::Seek(pos) => self.seek(pos),
            Command::SeekBy(secs) => {
                let now = self.position().as_secs_f64();
                self.seek(Duration::from_secs_f64((now + secs).max(0.0)));
            }
            Command::SetVolume(v) => {
                self.volume = v.clamp(0.0, 1.0);
                self.muted = false;
                self.apply_volume();
            }
            Command::SetBitPerfect { mode, device } => {
                self.cfg.output.bit_perfect = mode;
                self.cfg.output.bit_perfect_device = device;
                self.store_bit_perfect();
                self.exclusive_refused = None;
                // Close whatever's open, so the next open goes the new way.
                self.restart_here();
            }
            Command::SetCast(target) => {
                if self.cfg.output.cast != target {
                    self.cfg.output.cast = target;
                    if self.cfg.output.cast.is_none() {
                        crate::cast::end();
                    }
                    self.store_bit_perfect();
                    self.exclusive_refused = None;
                    self.store_device_rate();
                    self.send_feed(FeedCmd::NewRing);
                    self.restart_here();
                }
            }
            Command::SetLeveling(c) => {
                let was_off = self.shared.level.mode() == crate::level::LevelMode::Off;
                self.cfg.leveling = c.clone();
                self.shared.level.set(&c);
                // Auto bit-perfect goes on and off with leveling.
                let now_off = c.mode == crate::level::LevelMode::Off;
                if was_off != now_off && self.cfg.output.bit_perfect == BitPerfect::Auto {
                    self.exclusive_refused = None;
                    self.restart_here();
                }
            }
            Command::SetEq(p) => {
                let before = self.shared.dsp_active();
                self.shared.set_eq(*p);
                // Auto bit-perfect goes on and off with what changes the
                // sound.
                if before != self.shared.dsp_active()
                    && self.cfg.output.bit_perfect == BitPerfect::Auto
                {
                    self.exclusive_refused = None;
                    self.restart_here();
                }
            }
            Command::SetAmp(p) => {
                let before = self.shared.dsp_active();
                self.shared.set_amp(*p);
                if before != self.shared.dsp_active()
                    && self.cfg.output.bit_perfect == BitPerfect::Auto
                {
                    self.exclusive_refused = None;
                    self.restart_here();
                }
            }
            Command::SetChannel(p) => {
                let before = self.shared.dsp_active();
                self.shared.set_channel(p);
                if before != self.shared.dsp_active()
                    && self.cfg.output.bit_perfect == BitPerfect::Auto
                {
                    self.exclusive_refused = None;
                    self.restart_here();
                }
            }
            Command::SetLimiter { on, ceiling_db } => {
                self.shared.limiter_on.store(on, Ordering::Relaxed);
                self.shared
                    .limiter_ceiling
                    .store(10f64.powf(ceiling_db.clamp(-6.0, 0.0) / 20.0));
            }
            Command::SetMixing(on) => {
                let l = &self.shared.level;
                if l.mixing.swap(on, Ordering::Relaxed) != on {
                    l.generation.fetch_add(1, Ordering::Release);
                }
            }
            Command::SetOutput {
                backend,
                device,
                buffer_ms,
            } => {
                self.cfg.output.backend = backend;
                self.cfg.output.device = device;
                self.cfg.output.buffer_ms = buffer_ms.clamp(50, 1000);
                // A new device may take any rate.
                self.store_device_rate();
                self.send_feed(FeedCmd::NewRing);
                self.restart_here();
            }
            Command::SetOutputFormat {
                rate,
                resampler,
                format,
                dither,
            } => {
                let o = &mut self.cfg.output;
                o.rate = rate;
                o.resampler = resampler;
                o.format = format;
                o.dither = dither;
                self.shared.out_rate.store(rate, Ordering::Relaxed);
                self.shared
                    .resample_quality
                    .store(resampler.to_u8(), Ordering::Relaxed);
                self.exclusive_refused = None;
                self.send_feed(FeedCmd::NewRing);
                self.restart_here();
            }
            Command::SetCrossfade(ms) => {
                let ms = ms.min(12_000);
                let before = self.shared.dsp_active();
                self.cfg.output.crossfade_ms = ms;
                self.shared.crossfade_ms.store(ms, Ordering::Relaxed);
                if before != self.shared.dsp_active()
                    && self.cfg.output.bit_perfect == BitPerfect::Auto
                {
                    self.exclusive_refused = None;
                    self.restart_here();
                }
            }
            Command::ToggleMute => {
                self.muted = !self.muted;
                self.apply_volume();
            }
            Command::ToggleShuffle => {
                let mut q = self.queue.locked();
                let on = !q.shuffle();
                q.set_shuffle(on);
                drop(q);
                self.emit(Event::QueueChanged);
            }
            Command::CycleRepeat => {
                let mut q = self.queue.locked();
                q.repeat = q.repeat.cycle();
                q.version += 1;
            }
            Command::SetFadeMs(ms) => self.shared.fade_ms.store(ms.min(2000), Ordering::Relaxed),
            Command::Quit => {}
        }
    }

    fn feed_msg(&mut self, msg: FeedMsg) {
        match msg {
            FeedMsg::Open {
                format,
                consumer,
                exclusive,
            } => {
                self.output = None;
                if exclusive.is_some() {
                    // Unity from the very first sample. A renderer ramps
                    // from the volume it was made with.
                    self.shared.volume.store(if self.muted { 0.0 } else { 1.0 });
                }
                let mut renderer = Renderer::new(consumer, self.shared.clone(), format);
                if let Some(depth) = exclusive {
                    match ExclusiveOutput::try_start(
                        &self.cfg.output,
                        depth,
                        renderer,
                        self.shared.clone(),
                    ) {
                        Ok(o) => {
                            log::info!(
                                "bit-perfect output: {} for {}",
                                o.describe(),
                                exclusive::describe(depth, format.rate)
                            );
                            self.exclusive_refused = None;
                            self.output = Some(Box::new(o));
                            self.apply_volume();
                            return;
                        }
                        Err(refused) => {
                            let (reason, r) = *refused;
                            // Never quietly: say why, then play through the
                            // shared output so the music doesn't stop.
                            let msg = format!(
                                "Bit-perfect unavailable for {}: {reason}",
                                exclusive::describe(depth, format.rate)
                            );
                            if self.exclusive_refused.as_deref() != Some(msg.as_str()) {
                                self.emit(Event::Error(msg.clone()));
                            }
                            self.exclusive_refused = Some(msg);
                            renderer = r;
                            let slider = if self.muted { 0.0 } else { self.volume };
                            self.shared.volume.store(volume_to_gain(slider));
                            renderer.sync_volume();
                        }
                    }
                }
                let res = match &self.factory {
                    Some(f) => f(&self.cfg.output, renderer),
                    None => match output::open(&self.cfg.output, renderer) {
                        Err(output::OutputError::Rate { device, want, got })
                            if got != 0
                                && self.shared.device_rate.load(Ordering::Relaxed) != got =>
                        {
                            // The device has a rate of its own: resample to
                            // it from here on, and start again where we were.
                            log::info!("{device} can't play {want} Hz, resampling to {got} Hz");
                            self.shared.device_rate.store(got, Ordering::Relaxed);
                            self.send_feed(FeedCmd::NewRing);
                            self.restart_here();
                            return;
                        }
                        r => r.map_err(|e| e.to_string()),
                    },
                };
                match res {
                    Ok(o) => {
                        log::info!(
                            "output open: {} at {} Hz, {} ch",
                            o.describe(),
                            format.rate,
                            format.channels
                        );
                        self.output = Some(o);
                        self.apply_volume();
                    }
                    Err(e) => {
                        self.report(format!("can't open output: {e}"));
                        self.drop_cast();
                        self.stop();
                    }
                }
            }
            FeedMsg::Segment(seg) => {
                self.reconnect = None;
                if self.resume_on_segment && self.state == PlayState::Playing {
                    self.shared.playing.store(true, Ordering::Relaxed);
                    self.resume_on_segment = false;
                }
                self.segments.push_back(seg);
            }
            FeedMsg::Flushed => {}
            FeedMsg::TrackError { error, .. } => self.report(error),
            FeedMsg::EndOfQueue => {}
            FeedMsg::Title { entry, title } => {
                if self.segments.front().is_some_and(|s| s.entry == entry) {
                    self.live_title = Some(title.clone());
                    self.emit(Event::NowPlaying(title));
                }
            }
            FeedMsg::Reconnecting {
                attempt,
                wait,
                error,
                ..
            } => {
                self.reconnect = Some(Reconnect {
                    attempt,
                    at: Instant::now() + wait,
                    error,
                });
            }
            FeedMsg::Mark { at_frame, pos } => {
                self.marks.push_back((at_frame, pos));
                let consumed = self.shared.consumed_frames.load(Ordering::Relaxed);
                // Keep the newest played mark and everything ahead of it.
                while self.marks.len() > 2 && self.marks[1].0 <= consumed {
                    self.marks.pop_front();
                }
            }
        }
    }

    fn report(&mut self, msg: String) {
        log::warn!("{msg}");
        self.last_error = Some(msg.clone());
        self.emit(Event::Error(msg));
    }

    fn reset_listening(&mut self) {
        self.listened = Duration::ZERO;
        self.counted = false;
        self.last_pos = None;
    }

    /// Add up time actually heard. A jump of more than two seconds between
    /// ticks is a seek, not listening.
    fn count_listening(&mut self, pos: Duration, track: Option<&TrackInfo>) {
        if let Some(last) = self.last_pos
            && pos > last
            && pos - last < Duration::from_secs(2)
        {
            self.listened += pos - last;
        }
        self.last_pos = Some(pos);
        let Some(info) = track else { return };
        if self.counted {
            return;
        }
        let threshold = info
            .duration
            .map(|d| (d / 2).min(Duration::from_secs(240)))
            .unwrap_or(Duration::from_secs(240));
        if self.listened >= threshold && !threshold.is_zero() {
            self.counted = true;
            if let Some(h) = &self.played_hook {
                h(info);
            }
            // After the hook, so anything that reloads on this event sees
            // the new count.
            self.emit(Event::Played(info.path.clone()));
            let long_enough = info.duration.is_none_or(|d| d > Duration::from_secs(30));
            if info.kind == crate::track::MediaKind::File && long_enough {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                self.emit(Event::Scrobble {
                    info: Box::new(info.clone()),
                    started: now - pos.as_secs() as i64,
                });
            }
        }
    }

    /// Runs every tick: work out what's playing and refresh the snapshot.
    fn update(&mut self) {
        let consumed = self.shared.consumed_frames.load(Ordering::Relaxed);

        // Drop segments that are fully behind the play head.
        while self.segments.len() > 1 && self.segments[1].start_frame <= consumed {
            self.segments.pop_front();
        }
        let playing_seg = self
            .segments
            .front()
            .filter(|s| s.start_frame <= consumed || self.segments.len() == 1);
        let entry = playing_seg.map(|s| s.entry);
        let seg_info = playing_seg.map(|s| (s.start_frame, s.start_pos.is_zero()));
        // A segment that starts a track from zero is a fresh listen, which
        // also covers Repeat One playing the same entry again.
        if let Some((start, from_zero)) = seg_info {
            if from_zero && Some(start) != self.seg_start {
                self.reset_listening();
            }
            self.seg_start = Some(start);
        }
        if entry.is_some() && entry != self.current {
            // Natural end of a podcast episode (gapless hand-off).
            let natural = self.current.is_some();
            self.flush_progress(natural);
            self.live_title = None;
            self.reset_listening();
            self.current = entry;
            self.queue.locked().set_current(entry);
            self.emit(Event::TrackChanged(entry));
        }

        if self.shared.drained.swap(false, Ordering::AcqRel) {
            self.flush_progress(true);
            self.shared.playing.store(false, Ordering::Relaxed);
            // Close the output before clearing end-of-queue: the exclusive
            // output plays out what's left in the device when it sees it.
            self.output = None;
            self.shared.end_of_queue.store(false, Ordering::Release);
            self.segments.clear();
            self.set_state(PlayState::Stopped);
            // The last song of a cleared queue: it goes, and nothing shows.
            let ended = {
                let mut q = self.queue.locked();
                match q.ending() {
                    Some(id) if self.current == Some(id) => {
                        q.remove(id);
                        q.set_current(None);
                        true
                    }
                    _ => false,
                }
            };
            if ended {
                self.current = None;
                self.blank = true;
                self.emit(Event::QueueChanged);
            }
            self.emit(Event::Finished);
        }

        if let Some(e) = self.output.as_ref().and_then(|o| o.error()) {
            self.output = None;
            self.output_lost(e);
        }

        let buffering =
            self.shared.underrun.swap(false, Ordering::Relaxed) && self.state == PlayState::Playing;
        let position = self.position();
        let track = self.segments.front().map(|s| s.info.clone());
        let playing_level = self
            .segments
            .front()
            .filter(|_| self.state != PlayState::Stopped)
            .map(|s| s.level);
        if self.state == PlayState::Playing {
            self.count_listening(position, track.as_ref());
        } else {
            self.last_pos = None;
        }
        if let Some(info) = track
            .as_ref()
            .filter(|t| t.kind == crate::track::MediaKind::Podcast)
            && self.state != PlayState::Stopped
            && !self.segments.is_empty()
        {
            let now = Instant::now();
            let last = self.progress.as_ref().map(|p| p.2).unwrap_or(now);
            self.progress = Some((info.clone(), position, last));
            if now.duration_since(last) >= Duration::from_secs(5) {
                if let Some(h) = &self.progress_hook {
                    h(info, position, false);
                }
                if let Some(p) = &mut self.progress {
                    p.2 = now;
                }
            }
        }
        self.run_sleep();
        let (shuffle, repeat) = {
            let q = self.queue.locked();
            (q.shuffle(), q.repeat)
        };
        let gain = if self.muted {
            0.0
        } else {
            volume_to_gain(self.volume)
        };
        let mut snap = self.snapshot.locked();
        snap.state = self.state;
        snap.current = self.current;
        if self.blank && track.is_none() {
            snap.duration = None;
            snap.track = None;
        } else if track.is_some() || self.state != PlayState::Stopped {
            snap.duration = track.as_ref().and_then(|t| t.duration);
            snap.track = track;
        }
        snap.position = if self.state == PlayState::Stopped {
            Duration::ZERO
        } else {
            position
        };
        snap.volume = self.volume;
        snap.volume_db = gain_to_db(gain);
        snap.muted = self.muted;
        snap.shuffle = shuffle;
        snap.repeat = repeat;
        snap.output = self.output.as_ref().map(|o| o.describe());
        snap.buffering = buffering;
        snap.last_error = self.last_error.clone();
        snap.live = snap.track.as_ref().is_some_and(|t| t.is_live());
        snap.live_title = self.live_title.clone();
        snap.reconnect = self.reconnect.clone();
        snap.podcast_tempo = self.shared.podcast_tempo.load();
        snap.podcast_trim = self.shared.podcast_trim.load(Ordering::Relaxed);
        snap.bit_perfect = self.cfg.output.bit_perfect;
        snap.cast = self.cfg.output.cast.clone();
        snap.exclusive = self.output.as_ref().and_then(|o| o.exclusive());
        snap.volume_locked = snap.exclusive.as_ref().is_some_and(|e| !e.hw_volume);
        if let Some(d) = self.output.as_ref().and_then(|o| o.device()) {
            self.last_device = Some(d);
        }
        snap.output_device = self.last_device.clone();
        let gr = self.shared.limiter_gr.load();
        self.shared.limiter_gr.store(0.0);
        let now = Instant::now();
        if gr >= self.limit_hold.0
            || now.duration_since(self.limit_hold.1) > Duration::from_millis(1500)
        {
            self.limit_hold = (gr, now);
        }
        snap.limiting_db = self.limit_hold.0;
        snap.sleep = self.sleep;
        snap.resample = self
            .segments
            .front()
            .filter(|_| self.state != PlayState::Stopped)
            .and_then(|s| s.resample);
        snap.level = playing_level.map(|l| LevelView {
            gain_db: if l.source == crate::level::Source::Live {
                self.shared.level.live_db.load()
            } else {
                l.gain_db
            },
            source: l.source,
        });
        snap.bit_perfect_refused = if snap.exclusive.is_none()
            && self.cfg.output.bit_perfect != BitPerfect::Off
            && snap
                .track
                .as_ref()
                .is_some_and(|t| t.kind == crate::track::MediaKind::File)
        {
            self.exclusive_refused.clone()
        } else {
            None
        };
    }
}

/// Reads tags for newly queued files in the background, so a big folder
/// shows up instantly and fills in its titles a moment later.
fn spawn_prober(queue: Arc<Mutex<Queue>>, events: Sender<Event>) -> Sender<Vec<(u64, PathBuf)>> {
    let (tx, rx) = unbounded::<Vec<(u64, PathBuf)>>();
    std::thread::Builder::new()
        .name("patina-probe".into())
        .spawn(move || {
            for batch in rx {
                let mut last_emit = Instant::now();
                for (id, path) in batch {
                    let info =
                        TrackInfo::probe(&path).unwrap_or_else(|_| TrackInfo::unprobed(&path));
                    queue.locked().set_info(id, info);
                    if last_emit.elapsed() > Duration::from_millis(100) {
                        let _ = events.send(Event::QueueChanged);
                        last_emit = Instant::now();
                    }
                }
                let _ = events.send(Event::QueueChanged);
            }
        })
        .expect("spawn probe thread");
    tx
}
