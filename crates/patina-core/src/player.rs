//! The core thread. Frontends send it [`Command`]s and read its
//! [`Snapshot`]; it owns the queue, the decoder thread and the output.
//! The TUI, the GUI and MPRIS all talk to this, which is how they stay
//! feature-identical without writing anything twice.

use crate::locks::LockExt;
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, select, unbounded};

use crate::audio::feeder::{self, FeedCmd, FeedMsg, Move, Segment};
use crate::audio::output::exclusive::{self, ExclusiveInfo, ExclusiveOutput};
use crate::audio::output::{self, Backend, BitPerfect, Output, OutputConfig};
use crate::audio::render::Renderer;
use crate::audio::{Shared, SharedRef, gain_to_db, volume_to_gain};
use crate::cast::controller::Outlet;
use crate::queue::{EntryId, Queue, Repeat};
use crate::track::TrackInfo;

mod device_volume;
mod stand_in;
pub use device_volume::DeviceVolume;
use device_volume::Followed;
pub use stand_in::StandIn;

#[cfg(test)]
mod tests;

/// How long nothing may play before the output is closed.
const REST: Duration = Duration::from_secs(30);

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
    /// Songs whose files have new tags: what the queue shows for them.
    NewTags(Vec<TrackInfo>),
    /// Remove several at once, which is much quicker than one by one in a
    /// long queue, and never starts one that's about to go too.
    RemoveEntries(Vec<EntryId>),
    ClearQueue,
    TogglePause,
    Play,
    Pause,
    /// Pause, and let go of the sound card until it plays again: something
    /// else on this device needs it.
    LetGo,
    Stop,
    Next,
    /// Restart the track if more than 3 seconds in, otherwise go back one.
    Back,
    /// Start the sleep timer, or with `None`, turn it off.
    SetSleep(Option<crate::sleep::SleepTimer>),
    Seek(Duration),
    /// The same, if this is still the song. From a remote control, which
    /// can be seconds behind.
    SeekIn(EntryId, Duration),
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
    /// Say how the output is set now.
    TellOutput(Sender<OutputConfig>),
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
    /// That's the device's own media volume, which the device applies: a
    /// phone.
    #[serde(default)]
    pub device_volume: bool,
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
    /// The device's media volume, where that's to be the player's.
    pub device_volume: Option<Arc<dyn DeviceVolume>>,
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
    outlet: Arc<Outlet>,
    /// Set when this handle stands for a player on another device.
    guess: Option<Arc<Mutex<stand_in::Guess>>>,
}

impl Player {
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
        let outlet = core.shared.outlet.clone();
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
            outlet,
            guess: None,
        }
    }

    /// What's going out, for a visualizer. Turn it on while one shows.
    pub fn scope(&self) -> &crate::audio::scope::Scope {
        &self.scope
    }

    /// What goes out, for another device to play.
    pub(crate) fn outlet(&self) -> &Arc<Outlet> {
        &self.outlet
    }

    /// The output as it's set now, command line and all. None from a player
    /// that's on another device, or stuck.
    pub(crate) fn output_config(&self) -> Option<OutputConfig> {
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.cmds.send(Command::TellOutput(tx)).ok()?;
        rx.recv_timeout(Duration::from_secs(1)).ok()
    }

    /// Both are handles to one player.
    pub fn is(&self, other: &Player) -> bool {
        Arc::ptr_eq(&self.snapshot, &other.snapshot)
    }

    pub fn send(&self, cmd: Command) {
        let mut cmd = cmd;
        if let Some(g) = &self.guess {
            let mut s = self.snapshot.locked();
            g.locked().make(&mut s, &cmd);
            // What the person saw it do. Over a bad network it can get
            // there twice, or after somebody else pressed the same.
            cmd = match (cmd, s.state) {
                (Command::TogglePause, PlayState::Playing) => Command::Play,
                (Command::TogglePause, PlayState::Paused) => Command::Pause,
                // By the time it gets there, the next song may be on.
                (Command::Seek(to), _) if s.current.is_some() => s
                    .current
                    .map_or(Command::Seek(to), |id| Command::SeekIn(id, to)),
                (c, _) => c,
            };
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

/// `secs` on from `at`, or back. Within what a Duration takes, however far
/// that is.
fn moved(at: Duration, secs: f64) -> Duration {
    let to = at.as_secs_f64() + secs;
    Duration::from_secs_f64(to.clamp(0.0, f64::from(u32::MAX)))
}

pub type OutputFactory =
    Box<dyn Fn(&OutputConfig, Renderer) -> Result<Box<dyn Output>, String> + Send>;

/// The decoder can open it now. It goes past a song that didn't open the
/// last time, and one on a server that isn't connected, unless that's kept
/// on this device.
fn opens(e: &crate::queue::Entry) -> bool {
    let away = |r: &crate::remote::RemoteRef| {
        let kept = || crate::cache::SongKey::of(r).and_then(|k| crate::cache::stored_file(&k));
        crate::remote::registry().client(&r.server).is_err() && kept().is_none()
    };
    !e.failed && !e.info.remote.as_ref().is_some_and(away)
}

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
    /// The song the decoder was sent to, and where in it. That's what
    /// plays until its segment comes.
    heading: (EntryId, Duration),
    /// Seeks the decoder hasn't taken up yet, and starts and stops. What
    /// it says meanwhile is out of date.
    seeks: usize,
    starts: usize,
    /// The decoder is through the whole queue: what's added to it now is
    /// news to it.
    all_decoded: bool,
    state: PlayState,
    current: Option<EntryId>,
    volume: f64,
    /// The device's media volume, which stands in for `volume` where it
    /// can: see [`Core::on_device`].
    device: Option<Followed>,
    muted: bool,
    /// Turn sound back on once the decoder announces the new segment.
    resume_on_segment: bool,
    /// Paused without an output: see [`Command::LetGo`].
    let_go: bool,
    /// Paused or stopped since.
    quiet_since: Option<Instant>,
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
    /// A song that stopped before its end, for want of the rest of it.
    broke_off: Option<EntryId>,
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
        // With the device's volume to go by, its own is only for playing on
        // another one, and starts at full there.
        let volume = if hooks.device_volume.is_some() {
            1.0
        } else {
            cfg.volume
        };
        shared.volume.store(volume_to_gain(volume));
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
        let core = Self {
            cfg,
            device: hooks.device_volume.map(Followed::new),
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
            heading: (0, Duration::ZERO),
            seeks: 0,
            starts: 0,
            let_go: false,
            quiet_since: None,
            all_decoded: false,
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
            broke_off: None,
        };
        core.store_device_rate();
        core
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
                // Only what plays moves by itself.
                default(if self.state == PlayState::Playing { tick } else { tick * 8 }) => {}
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

    /// The device's media volume is the one that counts. Not while playing
    /// on another device, whose volume is this player's to set, or
    /// bit-perfect.
    fn on_device(&self) -> bool {
        let exclusive = || {
            self.output
                .as_ref()
                .is_some_and(|o| o.exclusive().is_some())
        };
        self.device.as_ref().is_some_and(|d| d.level().is_some())
            && self.cfg.output.cast.is_none()
            && !exclusive()
    }

    /// Where the volume is, for a slider.
    fn volume_shown(&self) -> f64 {
        self.device
            .as_ref()
            .filter(|_| self.on_device())
            .and_then(Followed::level)
            .unwrap_or(self.volume)
    }

    /// What's left for the player to turn down itself, 0 to 1.
    fn slider(&self) -> f64 {
        if self.muted {
            0.0
        } else if self.on_device() {
            1.0
        } else {
            self.volume
        }
    }

    /// The device's volume, as its buttons or another app left it.
    fn follow_device(&mut self) {
        let Some(d) = &mut self.device else { return };
        let told = d.level().is_some();
        d.follow();
        if d.level().is_some() != told {
            self.apply_volume();
        }
    }

    fn apply_volume(&self) {
        let slider = self.slider();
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
            // See [`Core::sleep_at_end`].
            SleepTimer::EndOfSong => false,
        };
        if fire {
            self.fall_asleep();
        }
    }

    fn fall_asleep(&mut self) {
        self.sleep = None;
        self.command(Command::Pause);
        self.emit(Event::SleepEnded);
    }

    /// Pause at the end of the song, if that's when to. For before the song
    /// makes way for the next one: after that, there's another end to wait
    /// for.
    fn sleep_at_end(&mut self) {
        let set = self.sleep == Some(crate::sleep::SleepTimer::EndOfSong);
        if set && self.state == PlayState::Playing && !self.current_is_live() && self.song_ends() {
            self.fall_asleep();
        }
    }

    /// The song playing is just short of its end, or of where a crossfade
    /// into the next one begins, so none of that one plays.
    fn song_ends(&self) -> bool {
        const SHORT: Duration = Duration::from_millis(80);
        let Some(now) = self.segments.front() else {
            return false;
        };
        let mut after = self.segments.iter().skip(1);
        // The same song can have several, when its leveling changed.
        if let Some(next) = after.find(|s| s.entry != now.entry || s.start_pos.is_zero()) {
            let consumed = self.shared.consumed_frames.load(Ordering::Relaxed);
            let short = u64::from(now.rate) * SHORT.as_millis() as u64 / 1000;
            return next.start_frame <= consumed + short;
        }
        // Nothing follows, or it isn't known yet. The length can be off by
        // a little, so it's only gone by here.
        let cross = self.shared.crossfade_ms.load(Ordering::Relaxed);
        let margin = if self.all_decoded { 0 } else { cross };
        let margin = Duration::from_millis(margin.into()).max(SHORT);
        let length = now.info.duration;
        length.is_some_and(|d| self.position() + margin >= d)
    }

    fn set_sleep_gain(&mut self, g: f64) {
        if (g - self.sleep_gain).abs() > 1e-9 {
            self.sleep_gain = g;
            self.apply_volume();
        }
    }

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
        self.store_out_rate();
    }

    /// The rate set for this device's output. It says nothing of another
    /// device, which wouldn't open at it.
    fn store_out_rate(&self) {
        let rate = match self.cfg.output.cast {
            Some(_) => 0,
            None => self.cfg.output.rate,
        };
        self.shared.out_rate.store(rate, Ordering::Relaxed);
    }

    /// Playing on another device failed: back to this one, so the next
    /// play isn't sent there again.
    fn drop_cast(&mut self) {
        if self.cfg.output.cast.take().is_some() {
            self.set_out_cast();
            self.store_bit_perfect();
            self.store_device_rate();
            self.send_feed(FeedCmd::NewRing);
        }
    }

    /// Tell the ways out which of them is used now.
    fn set_out_cast(&self) {
        let cast = self.cfg.output.cast.as_ref();
        let elsewhere = cast.filter(|t| t.has_outlet());
        if cast.is_none() || elsewhere.is_some() {
            crate::cast::end();
        }
        self.shared.outlet.give(elsewhere.map(|t| t.addr.clone()));
    }

    /// The output stopped under us. Most often the device changed: a
    /// Bluetooth headset connected or went away, and Android (or ALSA)
    /// closed the stream. The song stays where it was, paused, on a fresh
    /// output that opens on whatever device is the default now; Play goes
    /// on from there. Stopping, as this used to, sent the song back to its
    /// start. Another device that's gone leaves it here the same way. A
    /// live stream still stops.
    fn output_lost(&mut self, e: String, unheard: Duration) {
        let live = self.current_is_live();
        if live || self.cfg.output.cast.is_some() {
            self.report(format!("output failed: {e}"));
        }
        let keep = self
            .meant()
            .filter(|_| self.state != PlayState::Stopped && !live);
        let Some(cur) = keep else {
            self.drop_cast();
            self.stop();
            return;
        };
        log::info!("output went away ({e}): pausing where it was");
        let pos = self.heard_position().saturating_sub(unheard);
        self.drop_cast();
        self.shared.playing.store(false, Ordering::Relaxed);
        // A new ring, so the decoder opens a new output for it.
        self.send_feed(FeedCmd::NewRing);
        self.start_entry(cur, pos);
        self.resume_on_segment = false;
        self.set_state(PlayState::Paused);
    }

    /// There's no output to be had: the sound card is off, or somebody else
    /// has it. A song that was into it already stays where it was, paused,
    /// and Play tries again.
    fn output_wont_open(&mut self) {
        let pos = self.position();
        let keep = self
            .on_the_way()
            .filter(|_| pos > Duration::ZERO && !self.current_is_live());
        self.drop_cast();
        let Some(cur) = keep else {
            return self.stop();
        };
        self.shared.playing.store(false, Ordering::Relaxed);
        self.resume_on_segment = false;
        self.send_start(None);
        self.clear_segments(cur, pos);
        self.send_feed(FeedCmd::NewRing);
        self.let_go = true;
        self.set_state(PlayState::Paused);
    }

    /// Start the current entry over from where it is, so a changed output
    /// setting takes effect. Paused stays paused.
    fn restart_here(&mut self) {
        self.restart_at(self.heard_position());
    }

    fn restart_at(&mut self, pos: Duration) {
        let Some(cur) = self.meant() else { return };
        if self.state == PlayState::Stopped || self.current_is_live() {
            return;
        }
        self.move_to_entry(cur, pos);
    }

    /// The same for an output that's another one now, which the decoder has
    /// to make a new ring for.
    fn change_output(&mut self, pos: Duration) {
        self.send_feed(FeedCmd::NewRing);
        match (self.meant(), self.state) {
            // Live, so there's no place in it to go on from.
            (Some(id), PlayState::Playing) if self.current_is_live() => {
                self.start_entry(id, Duration::ZERO);
            }
            (Some(_), PlayState::Paused) if self.current_is_live() => self.stop(),
            _ => self.restart_at(pos),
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
        // In this order: see `overtaken` in the feeder.
        self.shared.commands.fetch_add(1, Ordering::SeqCst);
        self.shared.abort_io.store(true, Ordering::SeqCst);
        let _ = self.feed_tx.send(cmd);
    }

    /// The segment that is actually playing, not the newest.
    fn playing(&self) -> Option<&Segment> {
        let consumed = self.shared.consumed_frames.load(Ordering::Relaxed);
        self.segments
            .iter()
            .rev()
            .find(|s| s.start_frame <= consumed)
            .or(self.segments.back())
    }

    fn position(&self) -> Duration {
        let Some(seg) = self.playing() else {
            return self.heading.1;
        };
        let consumed = self.shared.consumed_frames.load(Ordering::Relaxed);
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

    /// Where what's heard is. Another device that plays this keeps some of
    /// the sound ready, and hasn't come as far as was sent to it.
    fn heard_position(&self) -> Duration {
        let behind = self.shared.outlet.behind();
        // While a song still opens, that's where it will start.
        if behind.is_zero() || self.segments.is_empty() {
            return self.position();
        }
        let tempo = self.playing().map_or(1.0, |s| s.tempo);
        self.position().saturating_sub(behind.mul_f64(tempo))
    }

    /// The song the decoder was sent to and hasn't said it's at yet: right
    /// after a seek, or while another song opens. Nothing playing is not
    /// what's going on then, so that's not what to show.
    fn on_the_way(&self) -> Option<EntryId> {
        (self.segments.is_empty() && self.state != PlayState::Stopped).then_some(self.heading.0)
    }

    /// The song that was asked for last: what the buttons are about, also
    /// while it's still opening and the one before is `current`.
    fn meant(&self) -> Option<EntryId> {
        self.on_the_way().or(self.current)
    }

    /// What the queue knows of a song that's still opening, if that's
    /// enough to show it. One with only a file name isn't: lyrics and the
    /// like would be looked up for it without its title.
    fn known(&self, entry: EntryId) -> Option<TrackInfo> {
        let q = self.queue.locked();
        q.get(entry)
            .map(|e| &e.info)
            .filter(|t| {
                let file = t.kind == crate::track::MediaKind::File;
                t.title.is_some() && (t.duration.is_some() || !file)
            })
            .cloned()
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

    /// The decoder is to go on from `pos` in `entry`: what it said so far
    /// is over.
    fn clear_segments(&mut self, entry: EntryId, pos: Duration) {
        self.segments.clear();
        self.marks.clear();
        self.heading = (entry, pos);
        self.all_decoded = false;
        self.broke_off = None;
    }

    /// Send the decoder to `pos` in `entry`, or with no entry, stop it.
    fn send_start(&mut self, start: Option<(EntryId, Duration)>) {
        self.starts += 1;
        self.let_go = false;
        self.send_feed(match start {
            Some((entry, pos)) => FeedCmd::Start { entry, pos },
            None => FeedCmd::Stop,
        });
    }

    fn start_entry(&mut self, entry: EntryId, pos: Duration) {
        self.blank = false;
        if self.state == PlayState::Stopped && self.output.is_none() {
            // The queue had ended, and another device may still be at the
            // end of its last song.
            self.shared.outlet.cut();
        }
        self.fade_out_and_wait();
        self.flush_progress(false);
        self.clear_segments(entry, pos);
        self.live_title = None;
        self.reconnect = None;
        self.resume_on_segment = true;
        self.set_state(PlayState::Playing);
        self.send_start(Some((entry, pos)));
    }

    /// Go to `entry`, and wait there if it was paused.
    fn move_to_entry(&mut self, entry: EntryId, pos: Duration) {
        if self.let_go {
            // It opens there once it plays. Until then somebody else may
            // have the output.
            self.clear_segments(entry, pos);
            if self.current != Some(entry) {
                // Nothing plays, so the decoder won't say it's this one.
                self.current = Some(entry);
                self.reset_listening();
                self.queue.locked().set_current(Some(entry));
                self.emit(Event::TrackChanged(Some(entry)));
            }
            return;
        }
        let paused = self.state == PlayState::Paused;
        self.start_entry(entry, pos);
        if paused {
            self.resume_on_segment = false;
            self.set_state(PlayState::Paused);
        }
    }

    /// The song playing is decoded again from where it is, which drops
    /// whatever the decoder had lined up after it.
    fn decode_again(&mut self, entry: EntryId) {
        let pos = self.heard_position();
        let playing = self.state == PlayState::Playing;
        self.fade_out_and_wait();
        self.clear_segments(entry, pos);
        self.resume_on_segment = playing;
        self.send_start(Some((entry, pos)));
    }

    /// The queue changed. The decoder is a couple of seconds ahead of
    /// what's heard, and further with a crossfade, so it can be into a
    /// song that isn't next any more, or done with a queue that goes on.
    fn check_lined_up(&mut self) {
        if self.state == PlayState::Stopped || self.let_go || self.current_is_live() {
            return;
        }
        let Some(cur) = self.playing().map(|s| s.entry) else {
            return;
        };
        if !self.lined_up_right() {
            self.decode_again(cur);
        }
    }

    /// The song the decoder goes on to after `id`. It goes past ones that
    /// won't open, or are on a server that isn't connected.
    fn plays_after(&self, id: EntryId) -> Option<EntryId> {
        let q = self.queue.locked();
        let next = q.upcoming(id)?;
        if next == id {
            return Some(id);
        }
        // With Repeat All, it can be the only one left that does.
        q.next_where(id, opens)
            .or((q.repeat == Repeat::All).then_some(id))
    }

    /// The decoder has opened `next`, and it's the one to follow `id`:
    /// right after it, or with only songs that won't open in between.
    fn right_after(&self, id: EntryId, next: EntryId) -> bool {
        // Whatever this one is marked as: it did open.
        self.queue.locked().upcoming(id) == Some(next) || self.plays_after(id) == Some(next)
    }

    fn lined_up_right(&self) -> bool {
        let consumed = self.shared.consumed_frames.load(Ordering::Relaxed);
        let heard = self
            .segments
            .iter()
            .rposition(|s| s.start_frame <= consumed)
            .unwrap_or(0);
        let mut segments = self.segments.iter().skip(heard);
        let Some(mut last) = segments.next().map(|s| s.entry) else {
            return true;
        };
        for s in segments {
            // One song can have several, when its leveling changed.
            let same = s.entry == last && !s.start_pos.is_zero();
            if !same && !self.right_after(last, s.entry) {
                return false;
            }
            last = s.entry;
        }
        !(self.all_decoded && self.plays_after(last).is_some())
    }

    /// Take these out of the queue. If the song playing is one of them,
    /// the next one that stays takes over.
    fn remove_entries(&mut self, ids: HashSet<EntryId>) {
        self.update();
        let cur = self.meant();
        let gone = cur.filter(|c| ids.contains(c));
        let next = gone.and_then(|c| self.queue.locked().next_where(c, |e| !ids.contains(&e.id)));
        if !self.queue.locked().remove_all(&ids) {
            return;
        }
        if gone.is_some() {
            self.current = None;
            if self.state != PlayState::Stopped {
                match next {
                    Some(n) => self.move_to_entry(n, Duration::ZERO),
                    None => self.stop(),
                }
            }
            // Until something else plays, there's nothing to show.
            self.blank = next.is_none() || self.state == PlayState::Stopped;
        } else {
            self.check_lined_up();
        }
        self.emit(Event::QueueChanged);
    }

    /// Have the queue go by the song that was asked for, while it still
    /// opens. What's put after the current one would end up before it.
    fn queue_at_meant(&mut self) {
        if let Some(id) = self.on_the_way() {
            let mut q = self.queue.locked();
            if q.contains(id) {
                q.set_current(Some(id));
            }
        }
    }

    /// Nothing more will come out: the queue has played out, or nothing
    /// in it would open.
    fn queue_ended(&mut self) {
        self.shared.playing.store(false, Ordering::Relaxed);
        // Close the output before clearing end-of-queue: the exclusive
        // output plays out what's left in the device when it sees it.
        self.output = None;
        self.shared.end_of_queue.store(false, Ordering::Release);
        // Nothing takes sound out of the ring any more. The next song's
        // start would wait for that.
        self.send_feed(FeedCmd::NewRing);
        self.clear_segments(0, Duration::ZERO);
        self.set_state(PlayState::Stopped);
        // This was its end, whether or not that was seen coming.
        if self.sleep == Some(crate::sleep::SleepTimer::EndOfSong) {
            self.sleep = None;
        }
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
        if self.let_go {
            // It opens there once it plays.
            self.heading.1 = pos;
            return;
        }
        let playing = self.state == PlayState::Playing;
        // Said before the fade: a seek bar let go of would go back to the
        // old place for as long as that takes.
        self.snapshot.locked().position = pos;
        self.fade_out_and_wait();
        let entry = self.playing().map_or(self.heading.0, |s| s.entry);
        self.clear_segments(entry, pos);
        self.resume_on_segment = playing;
        self.seeks += 1;
        self.send_feed(FeedCmd::Seek { entry, pos });
    }

    /// Paused or stopped for a while, it closes the output: an open one
    /// keeps a sound card, and a phone, awake with silence. A station stops
    /// for that: there's no going on from where it was anyway.
    fn rest(&mut self) {
        if self.state == PlayState::Playing || self.output.is_none() {
            self.quiet_since = None;
            return;
        }
        let since = *self.quiet_since.get_or_insert_with(Instant::now);
        if since.elapsed() >= REST && !self.let_go {
            self.let_go();
        }
    }

    /// Pause where it is, and close the output. The song opens again, on a
    /// new one, once it plays.
    fn let_go(&mut self) {
        // Another device's output is in nobody's way here.
        if self.output.is_none() || self.cfg.output.cast.is_some() {
            return;
        }
        if self.current_is_live() {
            self.stop();
        }
        let here = self.meant();
        if let Some(cur) = here.filter(|_| self.state != PlayState::Stopped) {
            // Before the pause, which wouldn't wait for it to go quiet.
            self.fade_out_and_wait();
            self.command(Command::Pause);
            let pos = self.position();
            self.flush_progress(false);
            self.send_start(None);
            self.clear_segments(cur, pos);
            self.let_go = true;
        }
        self.output = None;
        // A new ring, so the decoder opens a new output for the next song.
        self.send_feed(FeedCmd::NewRing);
    }

    fn stop(&mut self) {
        self.fade_out_and_wait();
        self.flush_progress(false);
        self.resume_on_segment = false;
        self.send_start(None);
        self.clear_segments(0, Duration::ZERO);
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
                    let added = q.append(paths);
                    if let Some(&(id, _)) = added.get(start) {
                        q.begin_at(id);
                    }
                    added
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
                    let ids = q.append_tracks(tracks);
                    if let Some(&id) = ids.get(start) {
                        q.begin_at(id);
                    }
                    ids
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
                    self.decode_again(self.segments.front().unwrap().entry);
                }
            }
            Command::AppendTracks(tracks) => {
                self.queue_at_meant();
                self.queue.locked().append_tracks(tracks);
                self.check_lined_up();
                self.emit(Event::QueueChanged);
            }
            Command::PlayNext(tracks) => {
                self.update();
                self.queue_at_meant();
                self.queue.locked().insert_next(tracks);
                self.check_lined_up();
                self.emit(Event::QueueChanged);
            }
            Command::MoveEntry { id, to } => {
                let moved = self.queue.locked().move_to(id, to);
                if moved {
                    self.check_lined_up();
                    self.emit(Event::QueueChanged);
                }
            }
            Command::RemoveEntry(id) => self.remove_entries(HashSet::from([id])),
            Command::NewTags(songs) => {
                self.queue.locked().new_tags(&songs);
                self.emit(Event::QueueChanged);
            }
            Command::RemoveEntries(ids) => self.remove_entries(ids.into_iter().collect()),
            Command::ClearQueue => {
                // Clearing takes away what's coming up. The song playing
                // (or paused) plays to its end, then nothing shows.
                self.update();
                match self.meant().filter(|_| self.state != PlayState::Stopped) {
                    Some(cur) => {
                        self.queue.locked().clear_except(cur);
                        self.check_lined_up();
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
                self.queue_at_meant();
                let added = self.queue.locked().append(paths);
                let _ = self.probe_tx.send(added);
                self.check_lined_up();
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
                PlayState::Paused if self.let_go => {
                    let (entry, pos) = self.heading;
                    self.start_entry(entry, pos);
                }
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
            Command::LetGo => self.let_go(),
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
                let Some(cur) = self.meant() else { return };
                let next = self.queue.locked().step(cur, 1);
                if let Some(n) = next {
                    self.start_entry(n, Duration::ZERO);
                }
            }
            Command::Back => {
                let Some(cur) = self.meant() else { return };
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
            Command::SeekIn(id, pos) => {
                if self.meant() == Some(id) {
                    self.seek(pos);
                }
            }
            Command::SeekBy(secs) => {
                self.seek(moved(self.heard_position(), secs));
            }
            Command::SetVolume(v) => {
                let v = v.clamp(0.0, 1.0);
                if self.on_device()
                    && let Some(d) = &mut self.device
                {
                    d.set(v);
                } else {
                    self.volume = v;
                }
                self.muted = false;
                self.apply_volume();
            }
            Command::SetBitPerfect { mode, device } => {
                self.cfg.output.bit_perfect = mode;
                self.cfg.output.bit_perfect_device = device;
                self.store_bit_perfect();
                self.exclusive_refused = None;
                // Close whatever's open, so the next open goes the new way.
                // A station has nothing to do with it.
                if !self.current_is_live() {
                    self.change_output(self.heard_position());
                }
            }
            Command::SetCast(target) => {
                let group = |t: &Option<crate::cast::Target>| {
                    t.as_ref().is_some_and(crate::output_on::is_group)
                };
                if group(&self.cfg.output.cast) && group(&target) {
                    // One room more or less: the others play on.
                    self.cfg.output.cast = target;
                } else if self.cfg.output.cast != target {
                    // The old one is forgotten below.
                    let pos = self.heard_position();
                    self.cfg.output.cast = target;
                    self.apply_volume();
                    self.set_out_cast();
                    self.store_bit_perfect();
                    self.exclusive_refused = None;
                    self.store_device_rate();
                    self.change_output(pos);
                }
            }
            Command::TellOutput(to) => {
                let _ = to.send(self.cfg.output.clone());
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
                self.change_output(self.heard_position());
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
                self.store_out_rate();
                self.shared
                    .resample_quality
                    .store(resampler.to_u8(), Ordering::Relaxed);
                self.exclusive_refused = None;
                self.change_output(self.heard_position());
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
                self.queue_at_meant();
                let mut q = self.queue.locked();
                let on = !q.shuffle();
                q.set_shuffle(on);
                drop(q);
                self.check_lined_up();
                self.emit(Event::QueueChanged);
            }
            Command::CycleRepeat => {
                let mut q = self.queue.locked();
                q.repeat = q.repeat.cycle();
                q.version += 1;
                drop(q);
                self.check_lined_up();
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
                if self.let_go {
                    // From just before: it opens a new one once it plays.
                    return;
                }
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
                            self.shared.volume.store(volume_to_gain(self.slider()));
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
                            self.change_output(self.heard_position());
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
                        self.output_wont_open();
                    }
                }
            }
            FeedMsg::Segment(_)
            | FeedMsg::Mark { .. }
            | FeedMsg::EndOfQueue
            | FeedMsg::Title { .. }
            | FeedMsg::Reconnecting { .. }
                if self.starts > 0 => {}
            // A live stream doesn't seek, so what it says still holds.
            FeedMsg::Segment(seg) if self.seeks > 0 && !seg.info.is_live() => {}
            FeedMsg::Mark { .. } | FeedMsg::EndOfQueue if self.seeks > 0 => {}
            FeedMsg::Segment(seg) => {
                self.reconnect = None;
                if self.resume_on_segment && self.state == PlayState::Playing {
                    self.shared.playing.store(true, Ordering::Relaxed);
                    self.resume_on_segment = false;
                }
                let before = self.segments.back().map(|s| s.entry);
                let started =
                    seg.start_frame <= self.shared.consumed_frames.load(Ordering::Relaxed);
                self.segments.push_back(seg);
                // The queue changed just as this one opened.
                if let Some(before) = before.filter(|_| started) {
                    let right = self.plays_after(before);
                    if !self
                        .queue
                        .locked()
                        .contains(self.segments.back().unwrap().entry)
                    {
                        match right {
                            Some(n) => self.move_to_entry(n, Duration::ZERO),
                            None => self.stop(),
                        }
                    }
                } else {
                    self.check_lined_up();
                }
            }
            FeedMsg::TakenUp(Move::Seek) => self.seeks -= 1,
            FeedMsg::TakenUp(Move::Song) => self.starts -= 1,
            FeedMsg::TrackError { entry, error } => {
                // One that never opened has nothing to break off.
                if self.segments.iter().any(|s| s.entry == entry) {
                    self.broke_off = Some(entry);
                }
                self.report(error);
            }
            FeedMsg::EndOfQueue => {
                self.all_decoded = true;
                // Not a single song opened, so there's no end to be heard.
                if self.segments.is_empty() && self.state != PlayState::Stopped {
                    self.queue_ended();
                }
            }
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

    /// Whether the song that's over stopped before its end. An episode that
    /// did isn't finished, and keeps its place.
    fn broke_off(&mut self) -> bool {
        self.broke_off
            .take_if(|e| self.current == Some(*e))
            .is_some()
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
        self.follow_device();
        let consumed = self.shared.consumed_frames.load(Ordering::Relaxed);

        self.sleep_at_end();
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
            let natural = self.current.is_some() && !self.broke_off();
            self.flush_progress(natural);
            self.live_title = None;
            self.reset_listening();
            self.current = entry;
            self.queue.locked().set_current(entry);
            self.emit(Event::TrackChanged(entry));
        }

        // Not on its way somewhere else since.
        let settled = self.starts == 0 && self.seeks == 0;
        if settled && self.shared.drained.swap(false, Ordering::AcqRel) {
            let whole = !self.broke_off();
            self.flush_progress(whole);
            self.queue_ended();
        }

        let gone = self.output.as_ref();
        if let Some((e, unheard)) = gone.and_then(|o| Some((o.error()?, o.unheard()))) {
            self.output = None;
            self.output_lost(e, unheard);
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
        self.rest();
        self.run_sleep();
        let (shuffle, repeat) = {
            let q = self.queue.locked();
            (q.shuffle(), q.repeat)
        };
        let volume = self.volume_shown();
        let gain = if self.muted {
            0.0
        } else {
            volume_to_gain(volume)
        };
        let device_volume = self.on_device();
        let shown = self.snapshot.locked().current;
        let coming = self.on_the_way();
        let other = coming
            .filter(|_| coming != shown)
            .and_then(|id| Some((id, self.known(id)?)));
        // Otherwise the song that's up stays, with all that's known about
        // it: it's the same one, or the last one until this one has opened.
        let stays = coming.is_some() && other.is_none();
        let mut snap = self.snapshot.locked();
        snap.state = self.state;
        if let Some((id, info)) = other {
            snap.current = Some(id);
            snap.duration = info.duration;
            snap.track = Some(info);
        } else if !stays {
            snap.current = self.current;
            if self.blank && track.is_none() {
                snap.duration = None;
                snap.track = None;
            } else if track.is_some() || self.state != PlayState::Stopped {
                snap.duration = track.as_ref().and_then(|t| t.duration);
                snap.track = track;
            }
        }
        snap.position = if self.state == PlayState::Stopped {
            Duration::ZERO
        } else {
            self.heard_position()
        };
        snap.volume = volume;
        snap.device_volume = device_volume;
        snap.volume_db = gain_to_db(gain);
        snap.muted = self.muted;
        snap.shuffle = shuffle;
        snap.repeat = repeat;
        snap.buffering = buffering;
        snap.last_error = self.last_error.clone();
        snap.live = snap.track.as_ref().is_some_and(|t| t.is_live());
        snap.live_title = self.live_title.clone();
        snap.reconnect = self.reconnect.clone();
        snap.podcast_tempo = self.shared.podcast_tempo.load();
        snap.podcast_trim = self.shared.podcast_trim.load(Ordering::Relaxed);
        snap.bit_perfect = self.cfg.output.bit_perfect;
        snap.cast = self.cfg.output.cast.clone();
        if !self.let_go {
            // What it goes back to is still what it says while it rests.
            snap.output = self.output.as_ref().map(|o| o.describe());
            snap.exclusive = self.output.as_ref().and_then(|o| o.exclusive());
            snap.volume_locked = snap.exclusive.as_ref().is_some_and(|e| !e.hw_volume);
        }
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
        if !stays {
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
        }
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
