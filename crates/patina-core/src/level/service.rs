//! The measuring thread. Songs with no ReplayGain from their server or
//! their tags get measured here, once, and the result goes in the index.
//!
//! What it measures, in order: the song playing and the next few in the
//! queue (so they're right before they start), then server songs as they
//! land in the cache, then, if you ask for it, every untagged song in the
//! library. A server song is measured from its cached file, so nothing is
//! downloaded twice. A cached file is checked for ReplayGain tags first,
//! since the server may not have passed them on.
//!
//! While a front end shows one, the songs coming up get their waveform
//! ([`crate::waveform`]) here too, tagged or not: a song that needs both
//! is decoded once.

use crate::locks::LockExt;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};

use super::measure::{MeasureError, measure_file};
use crate::cache::{self, SongKey};
use crate::library::loudness::{LoudRow, song_key};
use crate::library::{Library, tags};
use crate::track::{MediaKind, TrackInfo};
use crate::waveform::{Outline, outline_file};

/// Songs ahead in the queue worth measuring before they play.
pub const AHEAD: usize = 5;
/// And worth a waveform.
pub const WAVES_AHEAD: usize = 3;

#[derive(Debug, Clone, PartialEq)]
pub enum LevelEvent {
    /// A song was measured (or its tags read).
    Measured(Vec<u8>),
    /// A song's waveform is in the index, or it's known to have none.
    Waveform(Vec<u8>),
    /// A whole-library run finished.
    LibraryDone { measured: usize, failed: usize },
}

/// What the thread is up to, for Settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LevelStatus {
    /// Songs waiting.
    pub queued: usize,
    /// A whole-library run is going.
    pub library_run: bool,
    pub measured: usize,
}

enum Cmd {
    /// What's coming up, and whether waveforms are wanted.
    Ahead(Vec<TrackInfo>, bool),
    CacheChanged,
    Library,
    StopLibrary,
}

#[derive(Debug, Clone)]
enum Where {
    File(PathBuf),
    Cached(SongKey),
}

#[derive(Debug, Clone)]
struct Job {
    song: Vec<u8>,
    at: Where,
    /// What it needs: its loudness, its waveform, or both.
    loud: bool,
    wave: bool,
}

pub struct LevelService {
    tx: Option<Sender<Cmd>>,
    events: Receiver<LevelEvent>,
    status: Arc<Mutex<LevelStatus>>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl LevelService {
    pub fn start(db: &Path) -> crate::library::Result<Self> {
        let lib = Library::open(db)?;
        let (tx, rx) = unbounded();
        let (etx, events) = unbounded();
        let status = Arc::new(Mutex::new(LevelStatus::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let mut w = Worker {
            lib,
            rx,
            events: etx,
            status: status.clone(),
            stop: stop.clone(),
            coming: (Vec::new(), false),
            ahead: VecDeque::new(),
            cached: VecDeque::new(),
            library: VecDeque::new(),
            known: HashSet::new(),
            run: None,
        };
        let join = std::thread::Builder::new()
            .name("patina-level".into())
            .spawn(move || w.run())
            .expect("spawn leveling thread");
        Ok(Self {
            tx: Some(tx),
            events,
            status,
            stop,
            join: Some(join),
        })
    }

    fn send(&self, c: Cmd) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(c);
        }
    }

    /// The song playing and what comes next, nearest first. With `waves`,
    /// the first few get their waveform as well.
    pub fn ahead(&self, songs: Vec<TrackInfo>, waves: bool) {
        self.send(Cmd::Ahead(songs, waves));
    }

    /// What's in the cache changed: measure what landed.
    pub fn cache_changed(&self) {
        self.send(Cmd::CacheChanged);
    }

    /// Measure every untagged song in the library, a few a second.
    pub fn measure_library(&self) {
        self.status.locked().library_run = true;
        self.send(Cmd::Library);
    }

    pub fn stop_library(&self) {
        self.send(Cmd::StopLibrary);
    }

    pub fn events(&self) -> &Receiver<LevelEvent> {
        &self.events
    }

    pub fn status(&self) -> LevelStatus {
        self.status.locked().clone()
    }
}

impl Drop for LevelService {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.tx = None;
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

struct Worker {
    lib: Library,
    rx: Receiver<Cmd>,
    events: Sender<LevelEvent>,
    status: Arc<Mutex<LevelStatus>>,
    stop: Arc<AtomicBool>,
    /// The songs coming up as last told, and whether their waveforms are
    /// wanted: gone through again when one of them has been downloaded.
    coming: (Vec<TrackInfo>, bool),
    ahead: VecDeque<Job>,
    cached: VecDeque<Job>,
    library: VecDeque<Job>,
    /// Songs already in the loudness table or with a server gain.
    known: HashSet<Vec<u8>>,
    /// A whole-library run: (measured, failed).
    run: Option<(usize, usize)>,
}

impl Worker {
    fn run(&mut self) {
        self.known = self.lib.loudness_keys().unwrap_or_default();
        if let Ok(k) = self.lib.server_gain_keys() {
            self.known.extend(k);
        }
        loop {
            // Waiting on work: block. Working: just look for news.
            let idle = self.ahead.is_empty() && self.cached.is_empty() && self.library.is_empty();
            let cmd = if idle {
                match self.rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => return,
                }
            } else {
                match self.rx.try_recv() {
                    Ok(c) => Some(c),
                    Err(crossbeam_channel::TryRecvError::Empty) => None,
                    Err(_) => return,
                }
            };
            if self.stop.load(Ordering::Relaxed) {
                return;
            }
            if let Some(c) = cmd {
                self.handle(c);
                continue;
            }
            let (job, from_library) = match self.ahead.pop_front() {
                Some(j) => (j, false),
                None => match self.cached.pop_front() {
                    Some(j) => (j, false),
                    None => match self.library.pop_front() {
                        Some(j) => (j, true),
                        None => continue,
                    },
                },
            };
            self.publish();
            let ok = self.work_on(&job);
            if from_library {
                if let Some(r) = self.run.as_mut() {
                    if ok {
                        r.0 += 1;
                    } else {
                        r.1 += 1;
                    }
                }
                if self.library.is_empty() {
                    self.end_library_run();
                } else {
                    // A library run is background work: leave the
                    // machine some room.
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            self.publish();
        }
    }

    fn publish(&self) {
        let mut s = self.status.locked();
        s.queued = self.ahead.len() + self.cached.len() + self.library.len();
        s.library_run = self.run.is_some();
    }

    fn end_library_run(&mut self) {
        if let Some((measured, failed)) = self.run.take() {
            let _ = self
                .events
                .send(LevelEvent::LibraryDone { measured, failed });
        }
        self.publish();
    }

    fn handle(&mut self, c: Cmd) {
        match c {
            Cmd::Ahead(songs, waves) => {
                self.coming = (songs, waves);
                self.line_up();
            }
            Cmd::CacheChanged => {
                self.line_up();
                let queued: HashSet<Vec<u8>> = self.cached.iter().map(|j| j.song.clone()).collect();
                if let Ok(k) = self.lib.server_gain_keys() {
                    self.known.extend(k);
                }
                for (key, _) in cache::stored_files() {
                    let song = crate::library::song_uri(&key.server, &key.id);
                    if self.known.contains(&song) || queued.contains(&song) {
                        continue;
                    }
                    self.cached.push_back(Job {
                        song,
                        at: Where::Cached(key),
                        loud: true,
                        wave: false,
                    });
                }
            }
            Cmd::Library => {
                self.library = self
                    .lib
                    .unmeasured_files()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|p| Job {
                        song: crate::library::file_uri(&p),
                        at: Where::File(p),
                        loud: true,
                        wave: false,
                    })
                    .collect();
                self.run = Some((0, 0));
                if self.library.is_empty() {
                    self.end_library_run();
                }
            }
            Cmd::StopLibrary => {
                self.library.clear();
                self.end_library_run();
            }
        }
        self.publish();
    }

    /// The songs coming up that need something.
    fn line_up(&mut self) {
        self.ahead.clear();
        let (songs, waves) = &self.coming;
        for (i, info) in songs.iter().take(AHEAD + 1).enumerate() {
            if info.kind != MediaKind::File || info.is_live() {
                continue;
            }
            let Some(song) = song_key(info) else { continue };
            let loud = self.lib.needs_measuring(info).unwrap_or(false);
            let wave = *waves && i <= WAVES_AHEAD && matches!(self.lib.waveform(info), Ok(None));
            if !loud && !wave {
                continue;
            }
            let at = match &info.remote {
                Some(r) => match SongKey::of(r) {
                    Some(k) => Where::Cached(k),
                    None => continue,
                },
                None => Where::File(info.path.clone()),
            };
            self.ahead.push_back(Job {
                song,
                at,
                loud,
                wave,
            });
        }
    }

    /// Do what a song needs, and store what came of it. False if it
    /// couldn't be measured.
    fn work_on(&mut self, job: &Job) -> bool {
        let (file, local) = match &job.at {
            Where::File(p) => (p.clone(), true),
            Where::Cached(k) => match cache::stored_file(k) {
                Some(f) => (f, false),
                // Not downloaded yet: it comes back when it lands.
                None => return true,
            },
        };
        let size = std::fs::metadata(&file).map(|m| m.len()).ok();
        if size.is_none() {
            // Not there now, which says nothing of the song: its drive may
            // be back later.
            return false;
        }
        let mut outline = job.wave.then(Outline::default);
        let mut heard = false;
        let ok =
            !job.loud || self.measure(job, &file, size.filter(|_| local), &mut outline, &mut heard);
        if self.stop.load(Ordering::Relaxed) {
            return false;
        }
        if let Some(o) = outline {
            let points = if heard {
                o.finish()
            } else {
                outline_file(&file, &self.stop)
            };
            self.keep_waveform(job, points, size.filter(|_| local));
        }
        ok
    }

    fn keep_waveform(&self, job: &Job, points: Option<Vec<u8>>, size: Option<u64>) {
        if self.stop.load(Ordering::Relaxed) {
            return;
        }
        // One that can't be made isn't tried again and again.
        let points = points.unwrap_or_default();
        match self.lib.put_waveform(&job.song, &points, size) {
            Ok(()) => {
                let _ = self.events.send(LevelEvent::Waveform(job.song.clone()));
            }
            Err(e) => log::warn!("couldn't store a waveform: {e}"),
        }
    }

    /// Measure one song's loudness. An `outline` hears it too if it has to
    /// be decoded for that, and then `heard` is set.
    fn measure(
        &mut self,
        job: &Job,
        file: &Path,
        size: Option<u64>,
        outline: &mut Option<Outline>,
        heard: &mut bool,
    ) -> bool {
        let mut row = LoudRow {
            song: job.song.clone(),
            lufs: None,
            track_gain: None,
            track_peak: None,
            album_gain: None,
            album_peak: None,
            seconds: None,
            source: "failed".into(),
            size,
        };
        // Tags first: a cached server file may carry them even when the
        // server didn't say, and a loose local file isn't indexed.
        let meta = tags::read(file);
        let ok = match meta.as_ref().and_then(|m| m.rg_track_gain.map(|g| (g, m))) {
            Some((g, m)) => {
                row.track_gain = Some(g);
                row.track_peak = m.rg_track_peak;
                row.album_gain = m.rg_album_gain;
                row.album_peak = m.rg_album_peak;
                row.seconds = m.duration.map(|d| d.as_secs_f64());
                row.source = "tags".into();
                true
            }
            None => match measure_file(file, &self.stop, outline.as_mut()) {
                Ok(m) => {
                    *heard = true;
                    row.lufs = Some(m.lufs);
                    row.track_gain = Some(m.gain());
                    row.track_peak = Some(m.peak);
                    row.seconds = Some(m.seconds);
                    row.source = "measured".into();
                    log::info!(
                        "measured {}: {:.1} LUFS, peak {:.2}",
                        file.display(),
                        m.lufs,
                        m.peak
                    );
                    true
                }
                Err(MeasureError::Stopped) => return false,
                // Cut short while it opened: also that, by another name.
                Err(_) if self.stop.load(Ordering::Relaxed) => return false,
                Err(e) => {
                    log::info!("can't measure {}: {e}", file.display());
                    false
                }
            },
        };
        if let Err(e) = self.lib.put_loudness(&row) {
            log::warn!("couldn't store loudness: {e}");
            return false;
        }
        self.known.insert(job.song.clone());
        self.status.locked().measured += 1;
        let _ = self.events.send(LevelEvent::Measured(job.song.clone()));
        ok
    }
}
