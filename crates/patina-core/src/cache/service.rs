//! The cache's own thread: one download queue for the song playing, the
//! songs coming up, podcast episodes and pinned songs, in that order.
//!
//! One download runs at a time, so the most urgent one gets the whole
//! line. Something more urgent pauses it (its `.part` stays and resumes
//! later with a range request): the song you just pressed play on always
//! goes first, and the next song in the queue goes ahead of songs further
//! down. A download that nothing wants any more is cancelled and its
//! `.part` removed.

use crate::locks::{LockExt, RwLockExt};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded, unbounded};

use super::fetch::{self, Outcome, Progress, State};
use super::reader::PartReader;
use super::store::{self, Pin, Stored, now};
use super::{CacheConfig, MB, Opening, PrefetchMode, SongKey, Tier};
use crate::library::{LibError, Library};
use crate::remote::{RemoteError, StreamFormat, registry};

mod downloads;
mod episode_queue;
mod holds;
mod pins;
mod planning;
mod replaced;
mod room;
mod startup;
mod status;

/// A size to plan with for a song the index has no size for: about a
/// four-minute FLAC.
const GUESS_SIZE: u64 = 30 * MB;

/// The most queue entries prefetch looks at.
pub const LOOKAHEAD: usize = 1000;

/// How often to ask NetworkManager whether the connection is metered.
const METERED_EVERY: Duration = Duration::from_secs(30);

/// At most this often, a "something changed" while a download moves.
const PROGRESS_EVERY: Duration = Duration::from_millis(500);

pub(super) struct Shared {
    pub index: RwLock<HashMap<SongKey, Stored>>,
    pub cfg: RwLock<CacheConfig>,
    /// Songs pinned for offline, so a song you play that's also pinned
    /// lands in the offline folder, even with the cache turned off.
    pub wanted: RwLock<HashSet<SongKey>>,
    tx: Sender<Cmd>,
    status: Mutex<Status>,
}

/// What can be downloaded.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum JobKey {
    Song(SongKey),
    Episode(i64),
}

/// Why something is downloading. The order is the priority.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum JobKind {
    /// Playing right now.
    Play,
    /// Coming up in the queue.
    Prefetch,
    /// A podcast episode you asked for.
    Episode,
    /// Pinned for offline.
    Offline,
}

impl JobKind {
    pub fn label(self) -> &'static str {
        match self {
            JobKind::Play => "playing",
            JobKind::Prefetch => "up next",
            JobKind::Episode => "episode",
            JobKind::Offline => "offline",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ActiveRow {
    pub key: JobKey,
    pub kind: JobKind,
    pub label: String,
    pub done: u64,
    pub total: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QueueRow {
    pub key: JobKey,
    pub kind: JobKind,
    pub label: String,
    pub paused: bool,
    pub size: Option<u64>,
    /// Why the last try failed; it's tried again later.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PinRow {
    pub pin: Pin,
    /// Server songs it stands for. Local files need no keeping.
    pub songs: usize,
    /// How many of them are in the offline folder.
    pub stored: usize,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum EpisodeState {
    Queued,
    Downloading { done: u64, total: Option<u64> },
    Paused,
}

/// What the Downloads view draws.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    pub cache_bytes: u64,
    pub cache_files: usize,
    pub offline_bytes: u64,
    pub offline_files: usize,
    pub cap: u64,
    pub active: Option<ActiveRow>,
    /// The first couple of hundred waiting downloads, in the order they'll go.
    pub queue: Vec<QueueRow>,
    /// How many are waiting in all.
    pub waiting: usize,
    /// Everything but the playing song is paused.
    pub paused: bool,
    /// The connection is metered and background downloads are holding.
    pub metered_hold: bool,
    pub pins: Vec<PinRow>,
    pub episodes: HashMap<i64, EpisodeState>,
}

#[derive(Debug, Clone)]
pub enum CacheEvent {
    /// Something the Downloads view or the offline marks show changed.
    Changed,
    EpisodeDone(i64),
    Error(String),
    /// A download from this server failed: worth checking it's still there.
    ServerTrouble(String),
}

pub(super) enum PlayStart {
    Stored {
        path: PathBuf,
        original: bool,
    },
    Growing {
        dest: PathBuf,
        part: PathBuf,
        progress: Arc<Progress>,
        url: Option<String>,
        original: bool,
    },
}

enum PlayError {
    /// The server can't be reached or said no: the song can't play.
    Server(String),
    /// Something on this side (a full disk, say): stream it instead.
    Local(String),
}

enum Cmd {
    Play {
        key: SongKey,
        reply: Sender<Result<PlayStart, PlayError>>,
    },
    Upcoming(Vec<SongKey>),
    Touch(SongKey),
    Config(CacheConfig),
    Servers(Vec<String>),
    RenameServer(String, String),
    Pin(Pin),
    Unpin(i64),
    /// The files behind these changed on their servers.
    Replaced(Vec<SongKey>),
    Resync,
    Episode(i64),
    CancelEpisode(i64),
    /// Pause (true) or resume one download, or all of them (None).
    Pause(Option<JobKey>, bool),
    Cancel(JobKey),
    ClearCache,
    Finished {
        run: u64,
        key: JobKey,
        result: Result<Outcome, String>,
        /// Came down as something other than what was asked for.
        swap: Option<Swap>,
    },
    Quit,
}

/// Where things go. Tests point these at a temporary folder.
#[derive(Debug, Clone)]
pub struct Roots {
    pub cache: PathBuf,
    pub offline: PathBuf,
    pub podcasts: PathBuf,
}

impl Default for Roots {
    fn default() -> Self {
        Self {
            cache: super::cache_root(),
            offline: super::offline_root(),
            podcasts: crate::config::offline_dir().join("podcasts"),
        }
    }
}

pub struct CacheService {
    shared: Arc<Shared>,
    events: Receiver<CacheEvent>,
}

impl CacheService {
    /// Start the cache for the servers in the config. The player reaches
    /// it from then on.
    pub fn start(db: &Path, cfg: CacheConfig, servers: Vec<String>) -> Result<Self, LibError> {
        Self::start_at(db, cfg, servers, Roots::default())
    }

    pub fn start_at(
        db: &Path,
        cfg: CacheConfig,
        servers: Vec<String>,
        roots: Roots,
    ) -> Result<Self, LibError> {
        let lib = Library::open(db)?;
        let (tx, rx) = unbounded();
        let (ev_tx, ev_rx) = unbounded();
        let shared = Arc::new(Shared {
            index: RwLock::new(HashMap::new()),
            cfg: RwLock::new(cfg.clone()),
            wanted: RwLock::new(HashSet::new()),
            tx: tx.clone(),
            status: Mutex::new(Status::default()),
        });
        let mut w = Worker {
            shared: shared.clone(),
            lib,
            events: ev_tx,
            tx,
            roots,
            cfg,
            servers: servers.into_iter().collect(),
            playing: None,
            play_open: false,
            upcoming: Vec::new(),
            window: Vec::new(),
            meta: HashMap::new(),
            pins: Vec::new(),
            wanted: Vec::new(),
            pin_songs: HashMap::new(),
            episodes: VecDeque::new(),
            paused: HashSet::new(),
            paused_all: false,
            metered: false,
            metered_checked: None,
            failed: HashMap::new(),
            disk_hold: None,
            trouble: HashMap::new(),
            active: None,
            stopping: HashMap::new(),
            parts: HashMap::new(),
            next_run: 1,
            http: fetch::client(),
            last_progress: Instant::now(),
        };
        w.load();
        std::thread::Builder::new()
            .name("patina-cache".into())
            .spawn(move || w.run(rx))
            .expect("spawn cache thread");
        super::set_handle(Some(shared.clone()));
        Ok(Self {
            shared,
            events: ev_rx,
        })
    }

    pub fn events(&self) -> &Receiver<CacheEvent> {
        &self.events
    }

    pub fn status(&self) -> Status {
        self.shared.status.locked().clone()
    }

    pub fn config(&self) -> CacheConfig {
        self.shared.cfg.read_locked().clone()
    }

    fn send(&self, c: Cmd) {
        let _ = self.shared.tx.send(c);
    }

    pub fn set_config(&self, cfg: CacheConfig) {
        *self.shared.cfg.write_locked() = cfg.clone();
        self.send(Cmd::Config(cfg));
    }

    /// The configured servers. Songs kept for any other server go.
    pub fn set_servers(&self, names: Vec<String>) {
        self.send(Cmd::Servers(names));
    }

    /// A server was renamed: its kept songs and pins follow it.
    pub fn rename_server(&self, old: &str, new: &str) {
        self.send(Cmd::RenameServer(old.into(), new.into()));
    }

    /// Keep these songs, coming up in this order, downloaded ahead.
    pub fn upcoming(&self, songs: Vec<SongKey>) {
        self.send(Cmd::Upcoming(songs));
    }

    pub fn pin(&self, p: Pin) {
        self.send(Cmd::Pin(p));
    }

    pub fn unpin(&self, id: i64) {
        self.send(Cmd::Unpin(id));
    }

    /// The index changed (a sync finished): pins may stand for different
    /// songs now, and a server that came back may let failed downloads go.
    pub fn resync(&self) {
        self.send(Cmd::Resync);
    }

    pub fn download_episode(&self, id: i64) {
        self.shared
            .status
            .locked()
            .episodes
            .insert(id, EpisodeState::Queued);
        self.send(Cmd::Episode(id));
    }

    pub fn cancel_episode(&self, id: i64) {
        self.shared.status.locked().episodes.remove(&id);
        self.send(Cmd::CancelEpisode(id));
    }

    /// Pause or resume one download, or all of them but the song playing.
    pub fn pause(&self, key: Option<JobKey>, pause: bool) {
        self.send(Cmd::Pause(key, pause));
    }

    pub fn cancel(&self, key: JobKey) {
        self.send(Cmd::Cancel(key));
    }

    /// Empty the cache. Pinned songs stay.
    pub fn clear_cache(&self) {
        self.send(Cmd::ClearCache);
    }

    /// Songs in the offline folder and the cache, by key.
    pub fn stored(&self) -> HashMap<SongKey, Tier> {
        self.shared
            .index
            .read_locked()
            .iter()
            .map(|(k, s)| (k.clone(), s.tier))
            .collect()
    }
}

/// The files behind these songs changed on their servers.
pub(super) fn replaced(shared: &Shared, songs: Vec<SongKey>) {
    let _ = shared.tx.send(Cmd::Replaced(songs));
}

impl Drop for CacheService {
    fn drop(&mut self) {
        super::set_handle(None);
        self.send(Cmd::Quit);
    }
}

/// The player's way in: see [`super::open`].
pub(super) fn open(
    shared: &Arc<Shared>,
    key: SongKey,
    duration: Option<Duration>,
    abort: Option<Arc<AtomicBool>>,
) -> Option<Result<Opening, String>> {
    let on_disk = shared
        .index
        .read_locked()
        .get(&key)
        .filter(|s| s.file.is_file())
        .map(|s| (s.file.clone(), s.original));
    if let Some((path, original)) = on_disk {
        let _ = shared.tx.send(Cmd::Touch(key));
        return Some(Ok(Opening::File { path, original }));
    }
    let cache_on = shared.cfg.read_locked().size_mb > 0;
    if !cache_on && !shared.wanted.read_locked().contains(&key) {
        return None;
    }
    let (tx, rx) = bounded(1);
    shared.tx.send(Cmd::Play { key, reply: tx }).ok()?;
    let started = Instant::now();
    let reply = loop {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(r) => break r,
            Err(RecvTimeoutError::Timeout) => {
                if abort.as_ref().is_some_and(|a| a.load(Ordering::Relaxed)) {
                    return Some(Err("interrupted".into()));
                }
                if started.elapsed() > Duration::from_secs(30) {
                    log::warn!("the cache didn't answer; streaming instead");
                    return None;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    };
    let name = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    match reply {
        Ok(PlayStart::Stored { path, original }) => Some(Ok(Opening::File { path, original })),
        Ok(PlayStart::Growing {
            dest,
            part,
            progress,
            url,
            original,
        }) => match PartReader::open(&dest, &part, progress, url, abort) {
            Ok(reader) => Some(Ok(Opening::Growing {
                reader: Box::new(reader.with_duration(duration)),
                name: name(&dest),
                original,
            })),
            Err(e) => {
                log::warn!("can't read the download of {}: {e}", dest.display());
                None
            }
        },
        Err(PlayError::Server(e)) => Some(Err(e)),
        Err(PlayError::Local(e)) => {
            log::warn!("the cache can't take this song ({e}); streaming instead");
            None
        }
    }
}

/// What the index says about a song, for naming its file and planning.
#[derive(Debug, Clone)]
struct Meta {
    path: Option<PathBuf>,
    size: Option<u64>,
    label: String,
}

struct Active {
    run: u64,
    key: JobKey,
    kind: JobKind,
    stop: Arc<AtomicBool>,
    progress: Arc<Progress>,
    dest: PathBuf,
    tier: Tier,
    original: bool,
    format: String,
    url: String,
    label: String,
}

struct Failure {
    retry_at: Instant,
    error: String,
    tries: u32,
    /// The retry time came and a new plan was made for it.
    due: bool,
}

/// Why a download couldn't start.
enum StartError {
    /// The server: away, refusing, or the song is gone.
    Server(String),
    /// This side: a folder that can't be made, a full disk.
    Local(String),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::Server(e) | StartError::Local(e) => f.write_str(e),
        }
    }
}

struct Worker {
    shared: Arc<Shared>,
    lib: Library,
    events: Sender<CacheEvent>,
    tx: Sender<Cmd>,
    roots: Roots,
    cfg: CacheConfig,
    servers: HashSet<String>,
    playing: Option<SongKey>,
    /// The playing song still needs its download. Once it's in (or it
    /// was on disk already), clearing the cache doesn't fetch it again.
    play_open: bool,
    upcoming: Vec<SongKey>,
    /// The part of `upcoming` prefetch keeps, nearest first.
    window: Vec<SongKey>,
    meta: HashMap<SongKey, Meta>,
    pins: Vec<Pin>,
    /// Pinned songs, in pin order.
    wanted: Vec<SongKey>,
    pin_songs: HashMap<i64, Vec<SongKey>>,
    episodes: VecDeque<i64>,
    paused: HashSet<JobKey>,
    paused_all: bool,
    metered: bool,
    metered_checked: Option<Instant>,
    failed: HashMap<JobKey, Failure>,
    /// Nothing but the song playing downloads before this: the disk is full.
    disk_hold: Option<Instant>,
    /// Failures in a row by server, and until when it's left alone.
    trouble: HashMap<String, (u32, Option<Instant>)>,
    active: Option<Active>,
    /// Downloads told to stop that haven't said they have yet.
    stopping: HashMap<JobKey, Active>,
    /// Progress of every download with a `.part` on disk, so a reader and
    /// a resumed download share one.
    parts: HashMap<JobKey, Arc<Progress>>,
    next_run: u64,
    http: reqwest::blocking::Client,
    last_progress: Instant,
}

impl Worker {
    fn emit(&self, e: CacheEvent) {
        let _ = self.events.send(e);
    }
}

/// Remove `.part` files under `root`.
/// What a song's download thread needs to ask the server again.
struct SongJob {
    server: String,
    id: String,
    format: StreamFormat,
    kbps: u32,
    /// The original file was asked for, not a conversion.
    original: bool,
    /// The conversion to ask for when the server fails on the original.
    instead: (StreamFormat, u32),
}

/// A download that came as something other than what was asked for.
#[derive(Debug, Clone, Copy)]
enum Swap {
    /// The original file, for a conversion the server failed on.
    Original,
    /// A conversion, for an original the server failed on.
    Converted(StreamFormat, u32),
}

/// Download a server song. When the server fails on its side (a 5xx)
/// before sending anything, ask once more, a moment later (a conversion
/// with a new session). If it fails again, ask for the song the other
/// way: a conversion comes down as the original, and an original as a
/// conversion. Plex fails on some files one way that it serves fine the
/// other, and the song playing beats it being skipped. Whoever reads the
/// `.part` meanwhile only waits; the caller marks the download failed if
/// it all comes to nothing.
fn download_song(
    http: &reqwest::blocking::Client,
    url: &str,
    dest: &Path,
    resume: bool,
    progress: &Progress,
    stop: &AtomicBool,
    g: &SongJob,
) -> (Result<Outcome, String>, Option<Swap>) {
    let worth_more = |e: &fetch::FetchError| {
        e.server_side() && progress.done() == 0 && !stop.load(Ordering::Relaxed)
    };
    let e = match fetch::try_fetch(http, url, dest, resume, progress, stop) {
        Ok(o) => return (Ok(o), None),
        Err(e) if !worth_more(&e) => return (Err(e.to_string()), None),
        Err(e) => e,
    };
    let Ok(client) = registry().client(&g.server) else {
        return (Err(e.to_string()), None);
    };
    log::info!("{} failed on song {} ({e}); asking again", g.server, g.id);
    std::thread::sleep(Duration::from_secs(1));
    let again = if g.original {
        Ok(url.to_string())
    } else {
        client
            .stream_url_as(&g.id, g.format, g.kbps)
            .map(|(u, _)| u)
    };
    let e = match again {
        Ok(u) => match fetch::try_fetch(http, &u, dest, resume, progress, stop) {
            Ok(o) => return (Ok(o), None),
            Err(e) => e,
        },
        Err(_) => e,
    };
    if !worth_more(&e) {
        return (Err(e.to_string()), None);
    }
    if g.original {
        let (f, kbps) = g.instead;
        log::warn!(
            "{} failed twice on song {}'s file: {e}; downloading it converted to {} {kbps} instead",
            g.server,
            g.id,
            f.as_str()
        );
        return match client.stream_url_as(&g.id, f, kbps) {
            Ok((u, false)) => {
                let r = fetch::try_fetch(http, &u, dest, false, progress, stop);
                fetch::drop_half(dest, progress, r.as_ref().ok());
                match r {
                    Ok(o) => (Ok(o), Some(Swap::Converted(f, kbps))),
                    Err(e2) => (
                        Err(format!("{e}, and a conversion wouldn't come either: {e2}")),
                        None,
                    ),
                }
            }
            _ => (Err(e.to_string()), None),
        };
    }
    let why = client.stream_trouble(&g.id, g.format, g.kbps);
    let because = why
        .as_deref()
        .map(|w| format!(" ({w})"))
        .unwrap_or_default();
    log::warn!(
        "{} couldn't convert song {}: {e}{because}; downloading the original instead",
        g.server,
        g.id
    );
    match client.stream_url_as(&g.id, StreamFormat::Raw, 0) {
        Ok((u, true)) => match fetch::try_fetch(http, &u, dest, false, progress, stop) {
            Ok(o) => (Ok(o), Some(Swap::Original)),
            Err(e2) => (
                Err(format!(
                    "{e}{because}, and the original wouldn't come either: {e2}"
                )),
                None,
            ),
        },
        _ => (Err(format!("{e}{because}")), None),
    }
}

fn remove_parts(root: &Path) {
    let Ok(rd) = std::fs::read_dir(root) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            remove_parts(&p);
            let _ = std::fs::remove_dir(&p);
        } else if p.extension().is_some_and(|x| x == "part") {
            let _ = std::fs::remove_file(&p);
        }
    }
}
