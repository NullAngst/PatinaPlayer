//! The decoder thread. Opens tracks, decodes them back to back into the
//! ring, and moves straight on to the next queue entry at end of file.
//! That straight hand-off is what makes playback gapless: the last sample
//! of one track and the first sample of the next sit next to each other
//! in the ring, with nothing in between.
//!
//! When the next track has a different sample rate, what happens depends
//! on the join. The next song on the same album (or a crossfade) keeps the
//! ring's rate and is resampled to it, so the join stays gapless. Any other
//! join lets the ring drain and opens a new one, and a new output stream,
//! at the new rate: a short gap between albums, and the source rate kept.
//! A fixed output rate resamples everything to that rate, always gapless.
//! A different channel layout always takes a new ring.
//!
//! Crossfade holds back the last few seconds of each song instead of
//! pushing them. At the end of the song, if the next one qualifies, those
//! seconds are mixed into the start of the next with an equal-power curve.
//! If it doesn't (the next song on the same album, a podcast, a station),
//! they go out as they are and nothing is lost. A skip by hand never
//! crossfades: it flushes the ring and starts the new song at once.
//!
//! Radio is the exception to "end of stream means next track". A live
//! stream that ends or errors is reconnected with backoff, trying each of
//! the station's mirrors in turn, until it plays again or you stop it.

use crate::locks::LockExt;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use rtrb::{Consumer, Producer, RingBuffer};

use super::decoder::{OpenOptions, Source};
use super::output::BitPerfect;
use super::{Depth, SharedRef, StreamFormat};
use crate::dsp::resample::{self, Quality};
use crate::level::{self, Level, LevelMode, LiveNorm};
use crate::queue::{EntryId, Queue};
use crate::track::{Location, MediaKind, TrackInfo};

#[derive(Debug)]
pub enum FeedCmd {
    /// Start playing queue entry `entry` at `pos`.
    Start {
        entry: EntryId,
        pos: Duration,
    },
    /// Go to `pos` in `entry`, the song that's playing.
    Seek {
        entry: EntryId,
        pos: Duration,
    },
    /// Stop decoding and empty the ring.
    Stop,
    /// Open a new ring (and so a new output) at the next track, even if
    /// the format is the same. For output settings that changed.
    NewRing,
    Quit,
}

/// What a [`FeedMsg::TakenUp`] answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    /// To another song, or to nothing.
    Song,
    /// To another place in the song that's playing.
    Seek,
}

/// Where a track starts in the stream of frames the renderer consumes.
#[derive(Debug, Clone)]
pub struct Segment {
    pub entry: EntryId,
    /// Value of `consumed_frames` at which this track's first frame plays.
    pub start_frame: u64,
    /// Track position of that first frame (non-zero after a seek).
    pub start_pos: Duration,
    pub rate: u32,
    /// Source seconds per output second. 1 except for sped-up podcasts.
    pub tempo: f64,
    /// Position comes from [`FeedMsg::Mark`]s rather than frame counting,
    /// since silence trimming makes the mapping uneven.
    pub marked: bool,
    pub info: TrackInfo,
    /// The leveling gain this track plays at.
    pub level: Level,
    /// Resampled from this rate to that one, if it is.
    pub resample: Option<(u32, u32)>,
}

#[allow(clippy::large_enum_variant)] // a few messages a second at most
pub enum FeedMsg {
    /// A new ring at a new format. The core opens an output for it.
    Open {
        format: StreamFormat,
        consumer: Consumer<f64>,
        /// Play this ring through the bit-perfect output, for a source of
        /// this depth. None is the normal shared output.
        exclusive: Option<Depth>,
    },
    Segment(Segment),
    /// A Start, Stop or Seek was taken up. What was sent before this is
    /// about where things were, not where they're going.
    TakenUp(Move),
    TrackError {
        entry: EntryId,
        error: String,
    },
    /// Every queued track has been decoded.
    EndOfQueue,
    /// A live stream's now-playing title changed.
    Title {
        entry: EntryId,
        title: String,
    },
    /// A live stream dropped; the next try is in `wait`.
    Reconnecting {
        entry: EntryId,
        attempt: u32,
        wait: Duration,
        error: String,
    },
    /// Source position at a point in the ring, for filtered playback.
    Mark {
        at_frame: u64,
        pos: Duration,
    },
}

pub fn spawn(
    shared: SharedRef,
    queue: Arc<Mutex<Queue>>,
    cmds: Receiver<FeedCmd>,
    msgs: Sender<FeedMsg>,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("patina-decoder".into())
        .spawn(move || Feeder::new(shared, queue, cmds, msgs).run())
        .expect("spawn decoder thread")
}

/// A live stream waiting to be reconnected.
struct Retry {
    entry: EntryId,
    attempt: u32,
    at: Instant,
}

struct Feeder {
    shared: SharedRef,
    queue: Arc<Mutex<Queue>>,
    cmds: Receiver<FeedCmd>,
    msgs: Sender<FeedMsg>,
    source: Option<Source>,
    /// Where the open source's download reader leaves why a read failed,
    /// for a server song playing from its download.
    read_why: Option<crate::cache::reader::Why>,
    entry: EntryId,
    /// What the queue says about the open entry, with the technical fields
    /// filled in from the stream.
    entry_info: TrackInfo,
    ring: Option<Producer<f64>>,
    format: Option<StreamFormat>,
    /// The open ring plays bit-perfect, for this depth.
    exclusive: Option<Depth>,
    /// Frames pushed into the ring, in `consumed_frames` coordinates.
    written: u64,
    /// Decoded samples not yet in the ring.
    pending: Vec<f64>,
    pending_off: usize,
    stashed: Option<FeedCmd>,
    retry: Option<Retry>,
    /// When the stream was opened, and which reconnect the next one is.
    live_since: Option<(Instant, u32)>,
    last_title_poll: Instant,
    last_mark: u64,
    /// The current segment: first ring frame, track position there, rate.
    seg: (u64, Duration, u32),
    /// Leveling for the open track, and the settings generation it was
    /// worked out under.
    level: Level,
    level_gen: u64,
    gain: Gain,
    /// Decoded, levelled samples at the source format, on their way
    /// through the resampler into `pending`.
    dec: Vec<f64>,
    /// Source rate to ring rate, when they differ.
    rs: Option<resample::Stream>,
    /// Frames at the end of `pending` held back for a crossfade.
    hold: usize,
    /// The previous song's tail, being mixed into this one's start.
    xf: Option<Xfade>,
}

/// The end of one song fading out under the start of the next.
struct Xfade {
    tail: Vec<f64>,
    /// Samples of the tail already mixed.
    pos: usize,
    ch: usize,
}

impl Xfade {
    /// Mix the tail into `buf`, which starts where the last call ended.
    /// Equal power: the outgoing song follows cos, the incoming sin.
    fn mix(&mut self, buf: &mut [f64]) {
        let frames = (self.tail.len() / self.ch).max(1) as f64;
        for f in buf.chunks_exact_mut(self.ch) {
            if self.pos >= self.tail.len() {
                return;
            }
            let t = (self.pos / self.ch) as f64 / frames * std::f64::consts::FRAC_PI_2;
            let (a, b) = (t.cos(), t.sin());
            for (i, s) in f.iter_mut().enumerate() {
                *s = self.tail[self.pos + i] * a + *s * b;
            }
            self.pos += self.ch;
        }
    }

    fn done(&self) -> bool {
        self.pos >= self.tail.len()
    }

    /// The incoming song ended before the fade did: the rest of the tail
    /// fades out over silence.
    fn rest(&mut self, out: &mut Vec<f64>) {
        let start = out.len();
        out.resize(start + self.tail.len() - self.pos, 0.0);
        self.mix(&mut out[start..]);
    }
}

/// Applies the leveling gain to decoded samples on their way into the
/// ring: a fixed gain (ramped when a setting changes mid-track, so it
/// doesn't click), or the live normalizer.
#[derive(Default)]
struct Gain {
    /// Linear gain on the last sample.
    cur: f64,
    target: f64,
    /// Frames left in a ramp from `cur` to `target`.
    ramp: usize,
    live: Option<LiveNorm>,
}

/// A gain change mid-track glides over this long.
const RAMP_MS: usize = 50;

impl Gain {
    fn process(&mut self, buf: &mut [f64], fmt: StreamFormat) {
        if let Some(n) = self.live.as_mut() {
            n.process(buf);
            return;
        }
        let ch = (fmt.channels as usize).max(1);
        if self.ramp == 0 {
            if self.cur != 1.0 {
                for s in buf.iter_mut() {
                    *s *= self.cur;
                }
            }
            return;
        }
        let step = (self.target - self.cur) / self.ramp as f64;
        for f in buf.chunks_exact_mut(ch) {
            if self.ramp > 0 {
                self.cur += step;
                self.ramp -= 1;
                if self.ramp == 0 {
                    self.cur = self.target;
                }
            }
            for s in f {
                *s *= self.cur;
            }
        }
    }
}

/// Longest we wait for the renderer to acknowledge a flush. If the output
/// is wedged, we stop waiting and start a fresh ring instead.
const FLUSH_TIMEOUT: Duration = Duration::from_millis(500);

/// How many skips in a row before giving up on a queue full of broken files.
const MAX_CONSECUTIVE_ERRORS: usize = 25;

/// How many songs in a row on a server that isn't connected before
/// playback stops. They fail in a millisecond each, so skipping on would
/// run through a whole queue of them (and it's not the songs' fault).
const MAX_AWAY_IN_A_ROW: usize = 3;

/// A stream that lasts this long is all right again.
const STEADY: Duration = Duration::from_secs(30);

/// How long this entry is. The library or the server knows best, except
/// about episodes: the feed doesn't know of the ads put into the file on
/// its way here, and an episode is heard once you're near its end.
fn length_of(info: &TrackInfo, src: &Source) -> Option<Duration> {
    let own = src.info().duration;
    if info.kind == MediaKind::Podcast && !src.length_guessed() {
        return own.or(info.duration);
    }
    info.duration.or(own)
}

/// Reconnect backoff: 1, 2, 4, 8, 16, then every 30 s.
fn backoff(attempt: u32) -> Duration {
    Duration::from_secs((1u64 << attempt.saturating_sub(1).min(5)).min(30))
}

/// The reason a download's reader gave for its last failed read.
fn read_reason(w: &crate::cache::reader::Why) -> Option<String> {
    w.lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
        .map(|r| format!("reading the download failed: {r}"))
}

impl Feeder {
    fn new(
        shared: SharedRef,
        queue: Arc<Mutex<Queue>>,
        cmds: Receiver<FeedCmd>,
        msgs: Sender<FeedMsg>,
    ) -> Self {
        Self {
            shared,
            queue,
            cmds,
            msgs,
            source: None,
            read_why: None,
            entry: 0,
            entry_info: TrackInfo::default(),
            ring: None,
            format: None,
            exclusive: None,
            written: 0,
            pending: Vec::with_capacity(32768),
            pending_off: 0,
            stashed: None,
            retry: None,
            live_since: None,
            last_title_poll: Instant::now(),
            last_mark: 0,
            seg: (0, Duration::ZERO, 0),
            level: Level::OFF,
            level_gen: 0,
            gain: Gain {
                cur: 1.0,
                target: 1.0,
                ..Default::default()
            },
            dec: Vec::with_capacity(32768),
            rs: None,
            hold: 0,
            xf: None,
        }
    }

    fn next_cmd(&mut self) -> Result<Option<FeedCmd>, ()> {
        if let Some(c) = self.stashed.take() {
            return Ok(Some(c));
        }
        if self.source.is_some() {
            return match self.cmds.try_recv() {
                Ok(c) => Ok(Some(c)),
                Err(TryRecvError::Empty) => Ok(None),
                Err(TryRecvError::Disconnected) => Err(()),
            };
        }
        // Nothing open: wait for a command, or until a reconnect is due.
        match &self.retry {
            Some(r) => {
                let wait = r.at.saturating_duration_since(Instant::now());
                match self.cmds.recv_timeout(wait) {
                    Ok(c) => Ok(Some(c)),
                    Err(RecvTimeoutError::Timeout) => Ok(None),
                    Err(RecvTimeoutError::Disconnected) => Err(()),
                }
            }
            None => self.cmds.recv().map(Some).map_err(|_| ()),
        }
    }

    fn run(mut self) {
        loop {
            let Ok(cmd) = self.next_cmd() else { return };
            if let Some(cmd) = cmd {
                let overtaken = self.overtaken();
                match cmd {
                    FeedCmd::Quit => return,
                    FeedCmd::NewRing => self.format = None,
                    FeedCmd::Stop => {
                        self.retry = None;
                        self.flush();
                        self.source = None;
                        let _ = self.msgs.send(FeedMsg::TakenUp(Move::Song));
                    }
                    FeedCmd::Start { entry, pos } => {
                        self.retry = None;
                        self.flush();
                        self.source = None;
                        let _ = self.msgs.send(FeedMsg::TakenUp(Move::Song));
                        if overtaken {
                            // A seek in this song may be what comes next.
                            self.entry = entry;
                            continue;
                        }
                        self.open_from(entry, pos, false);
                    }
                    // Whatever comes next flushes.
                    FeedCmd::Seek { .. } if overtaken => {
                        let _ = self.msgs.send(FeedMsg::TakenUp(Move::Seek));
                    }
                    FeedCmd::Seek { entry, pos } => {
                        // It may be into the next song already.
                        let here = self.entry == entry;
                        let live = here && self.source.as_ref().is_some_and(|s| s.is_live());
                        if !live {
                            self.flush();
                        }
                        let _ = self.msgs.send(FeedMsg::TakenUp(Move::Seek));
                        if live {
                            continue;
                        }
                        // Without a ring, when the output was stuck, it
                        // takes opening the song to get another.
                        let on = here && self.ring.is_some() && self.ring_fits();
                        if on && self.source.as_mut().is_some_and(|s| s.seek(pos).is_ok()) {
                            self.announce(pos);
                        } else {
                            self.source = None;
                            self.open_from(entry, pos, false);
                        }
                    }
                }
                continue;
            }

            if self.source.is_some() {
                self.pump();
            } else if let Some(r) = &self.retry
                && Instant::now() >= r.at
            {
                let (entry, attempt) = (r.entry, r.attempt);
                self.reconnect(entry, attempt);
            }
        }
    }

    /// A command was just taken up, and means "now": the abort the core
    /// raised for it goes, so the next network read isn't cut short. True if
    /// another one waits. Every start and seek is followed by one that
    /// makes up for it, so opening a song for this one is time lost, and on
    /// a slow server a lot of it. The abort goes first: a command sent after
    /// the count is looked at raises it again.
    fn overtaken(&self) -> bool {
        self.shared.abort_io.store(false, Ordering::SeqCst);
        self.shared.commands.fetch_sub(1, Ordering::SeqCst) > 1
    }

    /// Ask the renderer to drop everything in the ring and wait for it.
    fn flush(&mut self) {
        self.pending.clear();
        self.pending_off = 0;
        self.xf = None;
        if let Some(r) = self.rs.as_mut() {
            r.reset();
        }
        self.shared.end_of_queue.store(false, Ordering::Release);
        self.shared.drained.store(false, Ordering::Release);
        if self.ring.as_ref().is_some_and(|r| r.is_abandoned()) {
            // Its output is closed. The next song gets another anyway.
            self.ring = None;
            self.format = None;
        }
        if self.ring.is_none() {
            return;
        }
        let token = self.shared.flush_req.load(Ordering::Relaxed) + 1;
        self.shared.flush_req.store(token, Ordering::Release);
        let deadline = Instant::now() + FLUSH_TIMEOUT;
        while self.shared.flush_ack.load(Ordering::Acquire) != token {
            if Instant::now() > deadline {
                log::warn!("output didn't acknowledge flush, starting a new ring");
                // Mark it acknowledged so a future renderer doesn't flush
                // the new ring on its first call.
                self.shared.flush_ack.store(token, Ordering::Release);
                self.ring = None;
                self.format = None;
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        self.written = self.shared.consumed_frames.load(Ordering::Acquire);
    }

    /// Open `entry` at `pos`, skipping forward past files that won't open.
    /// `join` is a song following on from the one that just ended.
    fn open_from(&mut self, mut entry: EntryId, pos: Duration, join: bool) {
        let mut pos = pos;
        let mut away = 0;
        for _ in 0..MAX_CONSECUTIVE_ERRORS {
            match self.open(entry, pos, 1, join) {
                Opened::Yes | Opened::Interrupted => return,
                Opened::Retrying => return,
                Opened::No => away = 0,
                Opened::Away(server) => {
                    away += 1;
                    if away >= MAX_AWAY_IN_A_ROW {
                        log::info!(
                            "{away} songs in a row on {server}, which isn't connected; stopping"
                        );
                        let _ = self.msgs.send(FeedMsg::TrackError {
                            entry,
                            error: format!(
                                "Stopped: {server} isn't connected, and the next songs are on it. They'll play once it's back."
                            ),
                        });
                        break;
                    }
                }
            }
            pos = Duration::ZERO;
            match self.queue.locked().step(entry, 1) {
                Some(next) => entry = next,
                None => break,
            }
        }
        self.finish_queue();
    }

    fn open_options(&self, info: &TrackInfo) -> OpenOptions {
        let podcast = info.kind == MediaKind::Podcast;
        OpenOptions {
            live: info.is_live(),
            tempo: if podcast {
                self.shared.podcast_tempo.load()
            } else {
                1.0
            },
            trim_silence: podcast && self.shared.podcast_trim.load(Ordering::Relaxed),
            abort: Some(self.shared.abort_io.clone()),
        }
    }

    /// Open a radio station: resolve its URL, then try each stream.
    fn open_station(&self, info: &TrackInfo) -> Result<Source, String> {
        let url = info.url.clone().ok_or("station has no URL")?;
        // A Snapcast stream: listened to as a snapclient, not fetched.
        if crate::snapclient::is_url(&url) {
            let (reader, name) = crate::snapclient::open(&url, self.shared.abort_io.clone())?;
            return Source::open_stream(reader, name, self.open_options(info))
                .map_err(|e| e.to_string());
        }
        let resolved = crate::radio::resolve_until(&url, &self.shared.abort_io)
            .ok_or("interrupted")?
            .map_err(|e| e.to_string())?;
        let mut last = String::new();
        for s in &resolved.streams {
            if self.shared.abort_io.load(Ordering::Relaxed) {
                return Err("interrupted".into());
            }
            match Source::open_with(s, self.open_options(info)) {
                Ok(src) => return Ok(src),
                Err(e) => {
                    log::info!("mirror {s} failed: {e}");
                    last = e.to_string();
                }
            }
        }
        Err(format!("no stream answered ({last})"))
    }

    /// Open one entry. Sends the Segment (and a new ring if needed).
    /// `attempt` numbers the reconnect a failure here would schedule.
    fn open(&mut self, entry: EntryId, pos: Duration, attempt: u32, join: bool) -> Opened {
        // Whatever was held back for a crossfade: it's this join's or
        // nobody's.
        let held = std::mem::take(&mut self.hold);
        let Some(info) = self.queue.locked().get(entry).map(|e| e.info.clone()) else {
            return Opened::No;
        };
        let label = info
            .url
            .clone()
            .unwrap_or_else(|| info.path.display().to_string());
        // Whether this is the file as it sits on disk (or as the server
        // has it, untouched), which is what bit-perfect needs.
        let mut original = info.kind == MediaKind::File;
        let mut why: Option<crate::cache::reader::Why> = None;
        let mut kept = false;
        let opened = if info.is_live() {
            self.open_station(&info)
        } else if let Some(r) = &info.remote {
            // A server song: from the cache if it's kept or can be (it
            // plays from its download as that runs), else straight from
            // the server. The URL carries a login, so it's made now.
            let opts = self.open_options(&info);
            match crate::cache::open_for(r, info.duration, opts.abort.clone()) {
                Some(Ok(crate::cache::Opening::File { path, original: o })) => {
                    original &= o;
                    kept = true;
                    Source::open_file(&path, opts).map_err(|e| e.to_string())
                }
                Some(Ok(crate::cache::Opening::Growing {
                    reader,
                    name,
                    original: o,
                })) => {
                    original &= o;
                    // When the download fails, the decoder only sees a read
                    // error ("I/O error"); the download and the reader know
                    // the reason.
                    let progress = reader.progress();
                    let slot = reader.why();
                    why = Some(slot.clone());
                    match Source::open_reader(reader, &name, opts) {
                        // No room to keep it: the server still has it.
                        Err(_) if progress.disk_failed() => crate::remote::registry()
                            .stream(r)
                            .map_err(|e| e.to_string())
                            .and_then(|(url, raw)| {
                                original &= raw;
                                Source::open_with(&url, self.open_options(&info))
                                    .map_err(|e| e.to_string())
                            }),
                        r => r.map_err(|e| match progress.error() {
                            Some(w) => format!("couldn't download it: {w}"),
                            None => read_reason(&slot).unwrap_or_else(|| e.to_string()),
                        }),
                    }
                }
                Some(Err(e)) => Err(e),
                None => crate::remote::registry()
                    .stream(r)
                    .map_err(|e| e.to_string())
                    .and_then(|(url, raw)| {
                        original &= raw;
                        Source::open_with(&url, opts).map_err(|e| e.to_string())
                    }),
            }
        } else {
            let opts = self.open_options(&info);
            match info.location() {
                Some(Location::File(p)) => Source::open_file(p, opts).map_err(|e| e.to_string()),
                Some(Location::Url(u)) => Source::open_with(u, opts).map_err(|e| e.to_string()),
                None => Err("nothing to open".into()),
            }
        };
        let mut src = match opened {
            Ok(s) => s,
            // Cut short by a newer command (another tap, a skip, a stop).
            // FFmpeg reports a probe stopped halfway as whatever it made
            // of the bytes it had: "Invalid data", "End of file", "no
            // audio stream". None of that is the song's fault, so it's not
            // marked failed, not reported, and not skipped past. A Seek
            // that comes next reopens this entry, so it becomes the one
            // open.
            Err(_) if self.shared.abort_io.load(Ordering::Relaxed) => {
                self.entry = entry;
                return Opened::Interrupted;
            }
            Err(e) if info.is_live() => {
                // A station that doesn't answer gets retried, not skipped.
                self.schedule_retry(entry, attempt, e);
                return Opened::Retrying;
            }
            Err(e) => {
                // A server that isn't connected: nothing's wrong with the
                // song, so it isn't marked as one that won't play. Unless
                // it's kept here, and then its file won't open.
                if let Some(r) = info.remote.as_ref().filter(|_| !kept)
                    && crate::remote::registry().client(&r.server).is_err()
                {
                    log::warn!("{label}: {e}");
                    return Opened::Away(r.server.clone());
                }
                self.queue.locked().mark_failed(entry);
                let _ = self.msgs.send(FeedMsg::TrackError {
                    entry,
                    error: format!("{label}: {e}"),
                });
                return Opened::No;
            }
        };
        if pos > Duration::ZERO
            && let Err(e) = src.seek(pos)
        {
            // From the start then, and saying so.
            log::warn!("can't start {label} at {pos:?}: {e}");
            drop(src);
            return self.open(entry, Duration::ZERO, attempt, join);
        }

        // Local files: the file's own tags are the truth. Streams: keep
        // what the queue knows (station name, episode title) and take the
        // technical fields from the stream.
        let merged = match info.kind {
            MediaKind::File if info.remote.is_none() => {
                let mut i = src.info().clone();
                i.kind = MediaKind::File;
                i
            }
            _ => {
                let s = src.info();
                TrackInfo {
                    codec: s.codec.clone(),
                    sample_rate: s.sample_rate,
                    channels: s.channels,
                    bits: s.bits,
                    kbps: s.kbps.or(info.kbps),
                    lossless: s.lossless,
                    duration: length_of(&info, &src).filter(|_| !info.is_live()),
                    album: info.album.clone().or_else(|| s.album.clone()),
                    ..info.clone()
                }
            }
        };
        if merged.is_live() {
            self.live_since = Some((Instant::now(), attempt));
        }
        self.queue.locked().opened(entry, merged.clone());

        let fmt = src.format();
        // Bit-perfect is for local files played as they are: never radio,
        // never a sped-up or trimmed podcast.
        let mode = BitPerfect::from_u8(self.shared.bit_perfect.load(Ordering::Relaxed));
        let dsp = self.shared.dsp_active();
        let exclusive =
            (mode.wanted(dsp) && original && src.source_position().is_none()).then(|| src.depth());

        // The join: crossfade into this song, and keep the ring's rate?
        let shared_out = exclusive.is_none() && self.exclusive.is_none();
        let same_layout = self
            .format
            .is_some_and(|f| f.channels == fmt.channels && f.mask == fmt.mask);
        let prev = &self.entry_info;
        let follows = level::follows_on(prev, &merged);
        let xfade = join
            && held > 0
            && shared_out
            && same_layout
            && !follows
            && crossfades(prev)
            && crossfades(&merged);
        let keep = join && shared_out && same_layout && (xfade || follows);
        let ring_fmt = if exclusive.is_some() {
            fmt
        } else {
            let mut r = fmt;
            r.rate = self.fixed_rate().unwrap_or(match self.format {
                Some(f) if keep => f.rate,
                _ => fmt.rate,
            });
            r
        };
        // The next song on at the same rates carries on through the same
        // resampler, exactly as if it were one long song. Anything else
        // ends the old stream here.
        let carry_on = join
            && !xfade
            && self.format == Some(ring_fmt)
            && self.exclusive == exclusive
            && self.rs.as_ref().is_some_and(|r| {
                r.from == fmt.rate && r.to == ring_fmt.rate && r.channels() == fmt.channels as usize
            });
        if !carry_on && let Some(mut r) = self.rs.take() {
            r.finish(&mut self.pending);
        }
        if xfade {
            let ch = fmt.channels.max(1) as usize;
            let n = (self.pending.len() - self.pending_off).min(held * ch);
            let tail = self.pending.split_off(self.pending.len() - n);
            self.xf = Some(Xfade { tail, pos: 0, ch });
        } else {
            self.xf = None;
        }

        if self.format != Some(ring_fmt) || self.exclusive != exclusive {
            if !self.drain_ring() {
                // A command arrived while draining; it's stashed and wins.
                return Opened::Interrupted;
            }
            self.exclusive = exclusive;
            self.new_ring(ring_fmt);
        }
        if !carry_on {
            self.rs = self.resampler(fmt, ring_fmt.rate);
        }
        self.entry = entry;
        self.entry_info = merged;
        self.source = Some(src);
        self.read_why = why;
        self.last_mark = 0;
        self.hold = self.track_hold();
        self.set_level(true);
        self.announce(pos);
        Opened::Yes
    }

    /// The rate every track goes out at, if one is set: yours, or the
    /// device's.
    fn fixed_rate(&self) -> Option<u32> {
        [&self.shared.out_rate, &self.shared.device_rate]
            .iter()
            .map(|a| a.load(Ordering::Relaxed))
            .find(|&r| r != 0)
    }

    /// A resampler from the source format to `rate`, if they differ.
    fn resampler(&self, src: StreamFormat, rate: u32) -> Option<resample::Stream> {
        if src.rate == rate || src.rate == 0 {
            return None;
        }
        let q = Quality::from_u8(self.shared.resample_quality.load(Ordering::Relaxed));
        match resample::Stream::new(src.rate, rate, src.channels, q) {
            Ok(r) => Some(r),
            Err(e) => {
                log::error!("can't resample {} to {rate} Hz: {e}", src.rate);
                None
            }
        }
    }

    /// Frames to hold back at the end of the open song, for a crossfade
    /// into the next.
    fn track_hold(&self) -> usize {
        let ms = self.shared.crossfade_ms.load(Ordering::Relaxed).min(12_000) as usize;
        match self.format {
            Some(f) if ms > 0 && self.exclusive.is_none() && crossfades(&self.entry_info) => {
                f.rate as usize * ms / 1000
            }
            _ => 0,
        }
    }

    /// Samples in `pending` free to go into the ring.
    fn pushable(&self) -> usize {
        let ch = self.format.map(|f| f.channels as usize).unwrap_or(1);
        (self.pending.len() - self.pending_off).saturating_sub(self.hold * ch)
    }

    /// The decoded samples in `dec` through the resampler into `pending`,
    /// and the crossfade mixed in.
    fn convert(&mut self) {
        let start = self.pending.len();
        match self.rs.as_mut() {
            Some(r) => r.push(&self.dec, &mut self.pending),
            None => self.pending.extend_from_slice(&self.dec),
        }
        self.dec.clear();
        self.mix_from(start);
    }

    fn mix_from(&mut self, start: usize) {
        if let Some(x) = self.xf.as_mut() {
            x.mix(&mut self.pending[start..]);
            if x.done() {
                self.xf = None;
            }
        }
    }

    /// The song ended in the middle of a crossfade (it was shorter than
    /// the fade): its last samples out of the resampler, and the rest of
    /// the outgoing tail over silence. Otherwise the resampler stays open
    /// until the next song is known, in case it carries on through it.
    fn finish_track(&mut self) {
        if self.xf.is_none() {
            return;
        }
        if let Some(mut r) = self.rs.take() {
            let start = self.pending.len();
            r.finish(&mut self.pending);
            self.mix_from(start);
        }
        if let Some(mut x) = self.xf.take() {
            x.rest(&mut self.pending);
        }
    }

    /// The ring frame the next decoded sample will play at: what's
    /// pushed, what's pending, and what the resampler still owes.
    fn write_point(&self) -> u64 {
        self.written + self.pushable_frames_all() + self.rs.as_ref().map_or(0, |r| r.owed())
    }

    fn schedule_retry(&mut self, entry: EntryId, attempt: u32, error: String) {
        let wait = backoff(attempt);
        log::info!("stream dropped ({error}), retry {attempt} in {wait:?}");
        let _ = self.msgs.send(FeedMsg::Reconnecting {
            entry,
            attempt,
            wait,
            error,
        });
        self.retry = Some(Retry {
            entry,
            attempt,
            at: Instant::now() + wait,
        });
    }

    /// The number of the reconnect a stream that just ended needs. One that
    /// played for a while starts over; one that ends at once each time is
    /// asked less and less.
    fn next_attempt(&self) -> u32 {
        match self.live_since {
            Some((at, attempt)) if at.elapsed() < STEADY => attempt,
            _ => 1,
        }
    }

    fn reconnect(&mut self, entry: EntryId, attempt: u32) {
        self.retry = None;
        if !self.queue.locked().contains(entry) {
            return;
        }
        if let Opened::Yes = self.open(entry, Duration::ZERO, attempt + 1, false) {
            log::info!("stream back after {attempt} attempt(s)");
        }
    }

    fn announce(&mut self, pos: Duration) {
        let Some(src) = &self.source else { return };
        let marked = src.source_position().is_some();
        let tempo = if self.entry_info.kind == MediaKind::Podcast {
            self.shared.podcast_tempo.load().clamp(0.5, 3.0)
        } else {
            1.0
        };
        let start_frame = self.write_point();
        let rate = self.format.map(|f| f.rate).unwrap_or(src.format().rate);
        self.seg = (start_frame, pos, rate);
        let _ = self.msgs.send(FeedMsg::Segment(Segment {
            entry: self.entry,
            start_frame,
            start_pos: pos,
            rate,
            tempo,
            marked,
            info: self.entry_info.clone(),
            level: self.level,
            resample: self.rs.as_ref().map(|r| (r.from, r.to)),
        }));
    }

    /// Work out the open track's leveling gain. `start` is a new track,
    /// which takes its gain from its first sample; otherwise the gain
    /// glides there.
    fn set_level(&mut self, start: bool) {
        self.level_gen = self.shared.level.generation.load(Ordering::Acquire);
        let Some(fmt) = self.source.as_ref().map(|s| s.format()) else {
            return;
        };
        let cfg = self.shared.level.get();
        let info = &self.entry_info;
        let stream = info.is_live() || info.kind == MediaKind::Podcast;
        let bit_perfect = self.exclusive.is_some();
        let album_in_order = cfg.mode == LevelMode::Smart
            && !stream
            && !self.shared.level.mixing.load(Ordering::Relaxed)
            && {
                let q = self.queue.locked();
                let near = |d| {
                    q.step(self.entry, d)
                        .and_then(|id| q.get(id))
                        .map(|e| e.info.clone())
                };
                let (prev, next) = (near(-1), near(1));
                !q.shuffle() && level::album_in_order(prev.as_ref(), info, next.as_ref())
            };
        let gains = if cfg.mode == LevelMode::Off || stream || bit_perfect {
            level::Gains::default()
        } else {
            level::lookup::gains(info)
        };
        let lv = level::resolve(
            &cfg,
            &gains,
            level::Context {
                stream,
                album_in_order,
                bit_perfect,
            },
        );
        let was_live = self.level.live && !start;
        self.level = lv;
        if lv.live {
            match self.gain.live.as_mut().filter(|_| was_live) {
                // Already following this stream: keep its gain, take the
                // new target.
                Some(n) => n.set_target(cfg.target),
                None => {
                    let from = if start {
                        lv.gain_db
                    } else {
                        level::lin_to_db(self.gain.cur)
                    };
                    self.gain.live = LiveNorm::new(fmt.channels, fmt.rate, from, cfg.target);
                    if let Some(n) = &self.gain.live {
                        self.shared.level.live_db.store(n.gain_db());
                    }
                }
            }
            return;
        }
        let lin = lv.linear();
        if let Some(n) = self.gain.live.take() {
            self.gain.cur = level::db_to_lin(n.gain_db());
        }
        self.gain.target = lin;
        if start {
            self.gain.cur = lin;
            self.gain.ramp = 0;
        } else {
            self.gain.ramp = fmt.rate as usize * RAMP_MS / 1000;
        }
    }

    /// Tell the core the gain changed mid-track, for the bottom bar. A
    /// segment at the current write point, same track, same position line.
    fn announce_level(&mut self) {
        let pos = self.position_at(self.write_point());
        if self
            .source
            .as_ref()
            .is_some_and(|s| s.source_position().is_some())
        {
            // Filtered playback keeps its position from marks; a new
            // segment would reset it. The bar catches up next track.
            return;
        }
        self.announce(pos);
    }

    /// Wait until the renderer has played everything in the current ring.
    /// Returns false if a command arrived first.
    fn drain_ring(&mut self) -> bool {
        if self.ring.is_none() {
            return true;
        }
        // Push what's left of the previous track first, held back or not.
        self.hold = 0;
        if !self.push_pending_blocking() {
            return false;
        }
        loop {
            let consumed = self.shared.consumed_frames.load(Ordering::Acquire);
            if consumed >= self.written {
                return true;
            }
            if let Ok(c) = self.cmds.try_recv() {
                self.stashed = Some(c);
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn new_ring(&mut self, fmt: StreamFormat) {
        let (prod, cons) = RingBuffer::new(fmt.ring_capacity());
        self.ring = Some(prod);
        self.format = Some(fmt);
        self.written = self.shared.consumed_frames.load(Ordering::Acquire);
        let _ = self.msgs.send(FeedMsg::Open {
            format: fmt,
            consumer: cons,
            exclusive: self.exclusive,
        });
    }

    /// Decode a chunk if needed and push what fits. Sleeps a little when
    /// the ring is full so this thread doesn't spin.
    fn pump(&mut self) {
        let live = self.source.as_ref().is_some_and(|s| s.is_live());
        if live && self.last_title_poll.elapsed() > Duration::from_millis(500) {
            self.last_title_poll = Instant::now();
            if let Some(title) = self.source.as_mut().unwrap().poll_title() {
                let _ = self.msgs.send(FeedMsg::Title {
                    entry: self.entry,
                    title,
                });
            }
        }
        if self.pushable() == 0 {
            // Drop what went into the ring. What's held back moves to the
            // front, but not each time: with a long crossfade it's
            // megabytes.
            if self.pending_off * 2 >= self.pending.len() {
                self.pending.drain(..self.pending_off);
                self.pending_off = 0;
            }
            self.dec.clear();
            let res = self.source.as_mut().unwrap().decode_into(&mut self.dec);
            match res {
                Ok(0) if live => {
                    self.source = None;
                    self.schedule_retry(self.entry, self.next_attempt(), "stream ended".into());
                    return;
                }
                Ok(0) => {
                    self.finish_track();
                    self.next_track();
                    return;
                }
                Ok(_) => {
                    if self.source.as_mut().unwrap().take_format_change() {
                        self.follow_format_change();
                    }
                    if self.shared.level.generation.load(Ordering::Acquire) != self.level_gen {
                        // A setting changed: this track's gain too, from
                        // here on (what's already in the ring plays out).
                        self.set_level(false);
                        self.announce_level();
                    }
                    if let Some(fmt) = self.source.as_ref().map(|s| s.format()) {
                        self.gain.process(&mut self.dec, fmt);
                        if let Some(n) = &self.gain.live {
                            self.shared.level.live_db.store(n.gain_db());
                        }
                    }
                    self.convert();
                }
                // A command cut the read short; it's next in line and
                // decides what happens to this source.
                Err(_) if self.shared.abort_io.load(Ordering::Relaxed) => return,
                Err(e) if live => {
                    self.source = None;
                    self.schedule_retry(self.entry, self.next_attempt(), e.to_string());
                    return;
                }
                // A server song that breaks off in its last couple of
                // seconds has ended: what follows the music is the server's
                // filler or the end of a length it guessed, not a fault in
                // the song. It ends like any other song, with no error.
                Err(e) if self.at_server_end() => {
                    log::info!("server song ended with junk after the music ({e})");
                    self.finish_track();
                    self.next_track();
                    return;
                }
                Err(e) => {
                    let label = self
                        .entry_info
                        .url
                        .clone()
                        .unwrap_or_else(|| self.entry_info.path.display().to_string());
                    // A read that failed under FFmpeg shows as "I/O error";
                    // the download's reader says what it was.
                    let e = self
                        .read_why
                        .as_ref()
                        .and_then(read_reason)
                        .unwrap_or_else(|| e.to_string());
                    log::warn!("decode error in {label}: {e}");
                    let _ = self.msgs.send(FeedMsg::TrackError {
                        entry: self.entry,
                        error: format!("{label}: {e}"),
                    });
                    self.next_track();
                    return;
                }
            }
        }
        if self.push_pending() == 0 {
            // The ring is full, with seconds to go. A command wakes it.
            if self.stashed.is_some() {
                std::thread::sleep(Duration::from_millis(10));
            } else if let Ok(c) = self.cmds.recv_timeout(Duration::from_millis(50)) {
                self.stashed = Some(c);
            }
        } else {
            self.mark();
        }
    }

    /// Decoding has reached the last two seconds of a server song, by the
    /// length the server gave for it. Servers round that to the second.
    fn at_server_end(&self) -> bool {
        let info = &self.entry_info;
        if info.remote.is_none() || info.kind != MediaKind::File {
            return false;
        }
        let Some(len) = info.duration.filter(|d| !d.is_zero()) else {
            return false;
        };
        self.position_at(self.write_point()) + Duration::from_secs(2) >= len
    }

    /// The stream switched rate or channels. What's in the ring plays out in
    /// the old format, then a new ring and output take the new one, and the
    /// track carries on from where it was.
    fn follow_format_change(&mut self) {
        let Some(fmt) = self.source.as_ref().map(|s| s.format()) else {
            return;
        };
        // The freshly decoded samples (in `dec`) are already in the new
        // format. What the old resampler holds belongs to the old one.
        if let Some(r) = self.rs.as_mut() {
            r.finish(&mut self.pending);
        }
        self.xf = None;
        let exclusive = self.exclusive.is_some();
        let ring_rate = self.fixed_rate().filter(|_| !exclusive).unwrap_or(fmt.rate);
        if let Some(cur) = self.format
            && cur.rate == ring_rate
            && cur.channels == fmt.channels
            && cur.mask == fmt.mask
        {
            // Resampled to a fixed rate: only the resampler changes, and
            // the ring carries on without a gap.
            self.rs = self.resampler(fmt, ring_rate);
            self.entry_info.sample_rate = fmt.rate;
            self.queue
                .locked()
                .set_info(self.entry, self.entry_info.clone());
            return;
        }
        let pos = self.position_at(self.written + self.pushable_frames_all());
        if !self.drain_ring() {
            return;
        }
        let mut ring = fmt;
        ring.rate = ring_rate;
        self.new_ring(ring);
        self.rs = self.resampler(fmt, ring_rate);
        self.hold = self.track_hold();
        if let Some(n) = self
            .gain
            .live
            .as_ref()
            .and_then(|n| n.reformat(fmt.channels, fmt.rate))
        {
            self.gain.live = Some(n);
        }
        self.entry_info.sample_rate = fmt.rate;
        self.entry_info.channels = fmt.channels;
        self.queue
            .locked()
            .set_info(self.entry, self.entry_info.clone());
        // Announced with nothing pending, so the segment starts at the
        // first of the fresh samples, still in `dec`.
        self.announce(pos);
    }

    /// Whether the ring takes what this source sends now. A file can change
    /// format halfway, and be cut short by a seek before the ring did.
    fn ring_fits(&self) -> bool {
        let (Some(src), Some(ring)) = (self.source.as_ref().map(|s| s.format()), self.format)
        else {
            return false;
        };
        let rate = self.rs.as_ref().map_or(ring.rate, |r| r.from);
        (rate, ring.channels) == (src.rate, src.channels)
    }

    /// Frames in `pending`, held back or not.
    fn pushable_frames_all(&self) -> u64 {
        let ch = self.format.map(|f| f.channels as u64).unwrap_or(1);
        (self.pending.len() - self.pending_off) as u64 / ch
    }

    /// Track position of ring frame `frame`, from the current segment.
    fn position_at(&self, frame: u64) -> Duration {
        let (start, pos, rate) = self.seg;
        if rate == 0 {
            return pos;
        }
        pos + Duration::from_secs_f64(frame.saturating_sub(start) as f64 / rate as f64)
    }

    /// For filtered playback, tell the core where in the source the audio
    /// just pushed ends. A few marks a second keeps the position honest.
    fn mark(&mut self) {
        let Some(pos) = self.source.as_ref().and_then(|s| s.source_position()) else {
            return;
        };
        let rate = self.format.map(|f| f.rate as u64).unwrap_or(44100);
        if self.pushable() > 0 || self.written < self.last_mark + rate / 4 {
            return;
        }
        self.last_mark = self.written;
        let _ = self.msgs.send(FeedMsg::Mark {
            at_frame: self.written,
            pos,
        });
    }

    /// Push as much pending audio as fits. Returns samples pushed.
    fn push_pending(&mut self) -> usize {
        let left = self.pushable();
        let Some(ring) = self.ring.as_mut() else {
            self.pending_off += left;
            return 0;
        };
        let ch = self.format.map(|f| f.channels as usize).unwrap_or(1);
        // Whole frames only, so the renderer never sees half a frame.
        let n = (ring.slots().min(left) / ch) * ch;
        if n == 0 {
            return 0;
        }
        let mut chunk = ring.write_chunk_uninit(n).expect("slots checked");
        let src = &self.pending[self.pending_off..self.pending_off + n];
        let (a, b) = chunk.as_mut_slices();
        for (d, s) in a.iter_mut().zip(src) {
            d.write(*s);
        }
        for (d, s) in b.iter_mut().zip(&src[a.len()..]) {
            d.write(*s);
        }
        // SAFETY: every slot in both slices was just written.
        unsafe { chunk.commit_all() };
        self.pending_off += n;
        self.written += (n / ch) as u64;
        n
    }

    fn push_pending_blocking(&mut self) -> bool {
        while self.pushable() > 0 {
            if self.push_pending() == 0 {
                if let Ok(c) = self.cmds.try_recv() {
                    self.stashed = Some(c);
                    return false;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        true
    }

    /// End of the current file: move straight on to whatever's next.
    fn next_track(&mut self) {
        let next = self.queue.locked().upcoming(self.entry);
        self.source = None;
        match next {
            Some(n) => self.open_from(n, Duration::ZERO, true),
            None => self.finish_queue(),
        }
    }

    fn finish_queue(&mut self) {
        self.source = None;
        self.hold = 0;
        if let Some(mut r) = self.rs.take() {
            r.finish(&mut self.pending);
        }
        // Everything decoded is either in the ring or in pending. Pending
        // has to go in before the renderer may call it done.
        if self.ring.is_some() && !self.push_pending_blocking() {
            return;
        }
        self.shared.end_of_queue.store(true, Ordering::Release);
        let _ = self.msgs.send(FeedMsg::EndOfQueue);
    }
}

/// Songs crossfade; stations and podcast episodes don't.
fn crossfades(info: &TrackInfo) -> bool {
    info.kind == MediaKind::File && !info.is_live()
}

enum Opened {
    Yes,
    No,
    /// A server song whose server isn't connected right now.
    Away(String),
    /// A live stream that didn't answer; a retry is scheduled.
    Retrying,
    /// A command arrived while opening, or while waiting for the old ring
    /// to drain.
    Interrupted,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second of silence.
    fn wav(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
        let (rate, len) = (44_100u32, 88_200u32);
        let mut b = Vec::new();
        b.extend(b"RIFF");
        b.extend((36 + len).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend([1, 0, 1, 0]);
        b.extend(rate.to_le_bytes());
        b.extend((rate * 2).to_le_bytes());
        b.extend([2, 0, 16, 0]);
        b.extend(b"data");
        b.extend(len.to_le_bytes());
        b.resize(b.len() + len as usize, 0);
        let p = dir.join(name);
        std::fs::write(&p, b).unwrap();
        p
    }

    struct Rig {
        shared: SharedRef,
        cmds: Sender<FeedCmd>,
        waiting: Option<Receiver<FeedCmd>>,
        ids: Vec<EntryId>,
        queue: Arc<Mutex<Queue>>,
        _dir: tempfile::TempDir,
    }

    impl Rig {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let songs = ["a.wav", "b.wav"].map(|n| wav(dir.path(), n));
            let mut q = Queue::new();
            let ids = q.append(songs.to_vec()).iter().map(|(id, _)| *id).collect();
            let (cmds, rx) = crossbeam_channel::unbounded();
            Self {
                shared: SharedRef::default(),
                cmds,
                waiting: Some(rx),
                ids,
                queue: Arc::new(Mutex::new(q)),
                _dir: dir,
            }
        }

        fn send(&self, c: FeedCmd) {
            self.shared.commands.fetch_add(1, Ordering::SeqCst);
            self.shared.abort_io.store(true, Ordering::SeqCst);
            self.cmds.send(c).unwrap();
        }

        fn start(&mut self) -> Receiver<FeedMsg> {
            let (tx, rx) = crossbeam_channel::unbounded();
            let cmds = self.waiting.take().unwrap();
            spawn(self.shared.clone(), self.queue.clone(), cmds, tx);
            rx
        }
    }

    /// What it says until it's quiet.
    fn said(msgs: &Receiver<FeedMsg>) -> Vec<FeedMsg> {
        std::iter::from_fn(|| msgs.recv_timeout(Duration::from_secs(2)).ok()).collect()
    }

    #[test]
    fn a_seek_with_a_stuck_output_gets_a_new_one() {
        let mut r = Rig::new();
        let msgs = r.start();
        r.send(FeedCmd::Start {
            entry: r.ids[0],
            pos: Duration::ZERO,
        });
        let first = said(&msgs);
        // Kept, and never played from: nobody says the flush is done.
        assert!(first.iter().any(|m| matches!(m, FeedMsg::Open { .. })));
        r.send(FeedCmd::Seek {
            entry: r.ids[0],
            pos: Duration::from_millis(500),
        });
        let then = said(&msgs);
        assert!(
            then.iter().any(|m| matches!(m, FeedMsg::Open { .. })),
            "the rest of the song goes nowhere"
        );
    }

    #[test]
    fn a_song_that_was_skipped_already_isnt_opened() {
        let mut r = Rig::new();
        for entry in [r.ids[0], r.ids[1]] {
            r.send(FeedCmd::Start {
                entry,
                pos: Duration::ZERO,
            });
        }
        let said = said(&r.start());
        let taken = said.iter().filter(|m| matches!(m, FeedMsg::TakenUp(_)));
        assert_eq!(taken.count(), 2);
        let opened = said.iter().find_map(|m| match m {
            FeedMsg::Segment(s) => Some(s.entry),
            _ => None,
        });
        assert_eq!(opened, Some(r.ids[1]));
    }

    #[test]
    fn backoff_grows_then_caps() {
        let s: Vec<u64> = (1..=8).map(|a| backoff(a).as_secs()).collect();
        assert_eq!(s, vec![1, 2, 4, 8, 16, 30, 30, 30]);
    }
}
