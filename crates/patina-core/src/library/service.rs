//! The library thread: scans the configured folders on startup, then
//! watches them with inotify and rescans whatever changes. Rescanning a
//! big library on every launch would be slow and pointless, so startup
//! only reads tags for files whose size or modification time changed.

use crate::locks::LockExt;
use std::collections::{BTreeSet, HashMap};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, select, unbounded};
use notify::{RecursiveMode, Watcher};

use super::left_out::LeftOut;
use super::scan::{self, ScanStats, Step};
use super::{Library, Result};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ScanStatus {
    #[serde(with = "crate::control::wire::path")]
    pub root: PathBuf,
    pub done: usize,
    pub total: usize,
}

#[derive(Debug, Clone)]
pub enum LibEvent {
    /// A scan is running. `total` is files whose tags need reading.
    Progress(ScanStatus),
    /// The index changed. Views should re-query.
    Changed(ScanStats),
    /// Startup scan of every root finished.
    Ready,
    Error(String),
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ServiceStatus {
    pub scanning: Option<ScanStatus>,
    /// Bumped whenever the index changes.
    pub version: u64,
    pub ready: bool,
    pub watching: bool,
    pub last_error: Option<String>,
}

/// The folders to index.
#[derive(Debug, Clone, Default)]
pub struct Folders {
    pub roots: Vec<PathBuf>,
    /// The ones inside them to leave out.
    pub left_out: LeftOut,
    /// Look for changes while running.
    pub watch: bool,
}

impl From<&crate::config::LibraryConfig> for Folders {
    fn from(c: &crate::config::LibraryConfig) -> Self {
        Self {
            roots: c.folders.clone(),
            left_out: LeftOut::new(&c.leave_out),
            watch: c.watch,
        }
    }
}

enum Cmd {
    SetFolders(Folders),
    Rescan,
    Quit,
}

pub struct LibraryService {
    tx: Sender<Cmd>,
    events: Receiver<LibEvent>,
    status: Arc<Mutex<ServiceStatus>>,
    cancel: Arc<AtomicBool>,
    db_path: PathBuf,
}

/// How long the folders have to stay quiet before a change is scanned.
/// Copying an album fires hundreds of events; this turns them into one scan.
const DEBOUNCE: Duration = Duration::from_millis(1500);

/// During a long scan, how soon what's been read shows, and how long it
/// takes at most until the next.
const SHOW_FIRST: Duration = Duration::from_secs(2);
const SHOW_LAST: Duration = Duration::from_secs(60);

impl LibraryService {
    pub fn start(db_path: &Path, folders: Folders) -> Result<Self> {
        // Open once here so a broken database fails loudly at startup
        // instead of inside the thread.
        let lib = Library::open(db_path)?;
        let (tx, rx) = unbounded();
        let (ev_tx, ev_rx) = unbounded();
        let status = Arc::new(Mutex::new(ServiceStatus::default()));
        let cancel = Arc::new(AtomicBool::new(false));
        let (st2, c2) = (status.clone(), cancel.clone());
        std::thread::Builder::new()
            .name("patina-library".into())
            .spawn(move || Worker::new(lib, rx, ev_tx, st2, c2).run())
            .expect("spawn library thread");
        let _ = tx.send(Cmd::SetFolders(folders));
        Ok(Self {
            tx,
            events: ev_rx,
            status,
            cancel,
            db_path: db_path.to_path_buf(),
        })
    }

    pub fn events(&self) -> &Receiver<LibEvent> {
        &self.events
    }

    pub fn status(&self) -> ServiceStatus {
        self.status.locked().clone()
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn set_folders(&self, folders: Folders) {
        let _ = self.tx.send(Cmd::SetFolders(folders));
    }

    /// Check every file again (still skips unchanged ones).
    pub fn rescan(&self) {
        let _ = self.tx.send(Cmd::Rescan);
    }
}

impl Drop for LibraryService {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        let _ = self.tx.send(Cmd::Quit);
    }
}

struct Worker {
    lib: Library,
    cmds: Receiver<Cmd>,
    events: Sender<LibEvent>,
    status: Arc<Mutex<ServiceStatus>>,
    cancel: Arc<AtomicBool>,
    roots: Vec<PathBuf>,
    /// The disk each root was on at its last full scan.
    disks: HashMap<PathBuf, u64>,
    watcher: Option<notify::RecommendedWatcher>,
    fs_tx: Sender<notify::Result<notify::Event>>,
    fs_rx: Receiver<notify::Result<notify::Event>>,
    pending: BTreeSet<PathBuf>,
    last_fs_event: Option<Instant>,
}

impl Worker {
    fn new(
        lib: Library,
        cmds: Receiver<Cmd>,
        events: Sender<LibEvent>,
        status: Arc<Mutex<ServiceStatus>>,
        cancel: Arc<AtomicBool>,
    ) -> Self {
        let (fs_tx, fs_rx) = unbounded();
        Self {
            lib,
            cmds,
            events,
            status,
            cancel,
            roots: Vec::new(),
            disks: HashMap::new(),
            watcher: None,
            fs_tx,
            fs_rx,
            pending: BTreeSet::new(),
            last_fs_event: None,
        }
    }

    fn run(mut self) {
        loop {
            let timeout = match self.last_fs_event {
                Some(t) => DEBOUNCE.saturating_sub(t.elapsed()),
                None => Duration::from_secs(3600),
            };
            select! {
                recv(self.cmds) -> cmd => match cmd {
                    Ok(Cmd::Quit) | Err(_) => return,
                    Ok(Cmd::SetFolders(folders)) => self.set_folders(folders),
                    Ok(Cmd::Rescan) => self.full_scan(),
                },
                recv(self.fs_rx) -> ev => {
                    if let Ok(ev) = ev { self.fs_event(ev) }
                },
                default(timeout) => {}
            }
            if self.last_fs_event.is_some_and(|t| t.elapsed() >= DEBOUNCE) {
                self.last_fs_event = None;
                self.scan_pending();
            }
            if self.cancel.load(Ordering::Relaxed) {
                return;
            }
        }
    }

    fn error(&self, msg: String) {
        log::warn!("library: {msg}");
        self.status.locked().last_error = Some(msg.clone());
        let _ = self.events.send(LibEvent::Error(msg));
    }

    fn changed(&self, stats: ScanStats) {
        self.status.locked().version += 1;
        let _ = self.events.send(LibEvent::Changed(stats));
    }

    fn set_folders(&mut self, folders: Folders) {
        let Folders {
            roots,
            left_out,
            watch,
        } = folders;
        self.lib.left_out = left_out;
        // Canonical paths, so a root given as ~/Music/ and one given
        // through a symlink still match what inotify reports.
        let roots: Vec<PathBuf> = roots
            .into_iter()
            .map(|r| std::fs::canonicalize(&r).unwrap_or(r))
            .collect();
        self.roots = roots.clone();
        match scan::sync_sources(&mut self.lib.conn, &roots) {
            Ok(_) => {}
            Err(e) => return self.error(e.to_string()),
        }
        self.changed(ScanStats::default());

        // Watch before scanning, so nothing that changes during a long
        // first scan is missed.
        self.watcher = None;
        self.status.locked().watching = false;
        if watch && !roots.is_empty() {
            let tx = self.fs_tx.clone();
            match notify::recommended_watcher(move |ev| {
                let _ = tx.send(ev);
            }) {
                Ok(mut w) => {
                    let mut ok = true;
                    for r in &roots {
                        if !r.is_dir() {
                            continue;
                        }
                        if let Err(e) = w.watch(r, RecursiveMode::Recursive) {
                            ok = false;
                            self.error(format!(
                                "can't watch {} ({e}). If this is a large library, raise \
                                 fs.inotify.max_user_watches.",
                                r.display()
                            ));
                        }
                    }
                    self.status.locked().watching = ok;
                    self.watcher = Some(w);
                }
                Err(e) => self.error(format!("can't start the folder watcher: {e}")),
            }
        }
        self.full_scan();
    }

    fn full_scan(&mut self) {
        let sources = match self.lib.sources() {
            Ok(s) => s,
            Err(e) => return self.error(e.to_string()),
        };
        self.disks = self
            .roots
            .iter()
            .filter_map(|r| Some((r.clone(), disk(r)?)))
            .collect();
        let mut total = ScanStats::default();
        // Servers sync on their own threads; this is for folders.
        for s in sources
            .into_iter()
            .filter(|s| !crate::remote::is_remote(&s.root))
        {
            if self.cancel.load(Ordering::Relaxed) {
                return;
            }
            // A disconnected drive shouldn't wipe its part of the library.
            // Keep the rows; they'll match again on remount.
            if !s.root.exists() {
                self.error(format!(
                    "{} isn't there right now, keeping its tracks",
                    s.root.display()
                ));
                continue;
            }
            // Its mount point stays behind, empty.
            if s.tracks > 0 && !scan::has_music(&s.root) {
                self.error(format!(
                    "There's no music in {} right now, so its drive may not be mounted. \
                     Keeping its tracks; take the folder out in Settings if they're gone for good",
                    s.root.display()
                ));
                continue;
            }
            match self.scan_one(s.id, &s.root.clone(), &s.root) {
                Ok(st) => total.add(st),
                Err(e) => self.error(e.to_string()),
            }
        }
        {
            let mut st = self.status.locked();
            st.scanning = None;
            st.ready = true;
        }
        if total.changed() {
            self.changed(total);
        }
        let _ = self.events.send(LibEvent::Ready);
    }

    fn scan_one(&mut self, source_id: i64, root: &Path, under: &Path) -> Result<ScanStats> {
        let status = self.status.clone();
        let events = self.events.clone();
        let root_buf = root.to_path_buf();
        let shown = std::cell::Cell::new((Instant::now(), SHOW_FIRST));
        let on = move |step: Step| {
            let (done, total) = match step {
                Step::Read(done, total) => (done, total),
                Step::Stored(stats) => {
                    // Show what's in so far. Views are read again for it,
                    // which takes longer as the library grows, so less and
                    // less often.
                    let (at, wait) = shown.get();
                    if stats.changed() && at.elapsed() >= wait {
                        shown.set((Instant::now(), (wait * 2).min(SHOW_LAST)));
                        status.locked().version += 1;
                        let _ = events.send(LibEvent::Changed(stats));
                    }
                    return;
                }
            };
            let s = ScanStatus {
                root: root_buf.clone(),
                done,
                total,
            };
            let mut st = status.locked();
            if st.scanning.as_ref() != Some(&s) {
                st.scanning = Some(s.clone());
                drop(st);
                if total > 0 {
                    let _ = events.send(LibEvent::Progress(s));
                }
            }
        };
        let stats = scan::scan_tree(
            &mut self.lib.conn,
            source_id,
            under,
            &self.lib.left_out,
            &on,
            &self.cancel,
        )?;
        if stats.unreadable > 0 {
            log::info!(
                "{} files under {} couldn't be read",
                stats.unreadable,
                under.display()
            );
        }
        Ok(stats)
    }

    fn fs_event(&mut self, ev: notify::Result<notify::Event>) {
        use notify::EventKind;
        let ev = match ev {
            Ok(e) => e,
            Err(e) => return self.error(format!("folder watcher: {e}")),
        };
        // Reads and opens change nothing in the index.
        if matches!(ev.kind, EventKind::Access(_)) {
            return;
        }
        for p in &ev.paths {
            self.pending.insert(p.clone());
        }
        // A watcher overflow (too many events at once) means paths were
        // lost; fall back to rescanning every root.
        if ev.need_rescan() {
            for r in self.roots.clone() {
                self.pending.insert(r);
            }
        }
        self.last_fs_event = Some(Instant::now());
    }

    /// True when the root containing `p` still exists, on the disk it was
    /// on: a drive that's gone can leave its mount point, an empty folder.
    fn source_root_present(&self, p: &Path) -> bool {
        self.roots
            .iter()
            .filter(|r| p.starts_with(r))
            .max_by_key(|r| r.as_os_str().len())
            .is_some_and(|r| r.is_dir() && self.disks.get(r).is_none_or(|d| disk(r) == Some(*d)))
    }

    fn scan_pending(&mut self) {
        let pending = std::mem::take(&mut self.pending);
        // Drop paths already covered by an ancestor in the same batch.
        let mut paths: Vec<PathBuf> = Vec::new();
        for p in pending {
            if !paths.iter().any(|a| p.starts_with(a)) {
                paths.push(p);
            }
        }
        let mut total = ScanStats::default();
        for p in paths {
            if !self.source_root_present(&p) {
                // The drive under this path is gone. Same rule as startup:
                // keep the tracks until it comes back.
                continue;
            }
            let source = match scan::source_for(&self.lib.conn, &p) {
                Ok(Some(s)) => s,
                Ok(None) => continue,
                Err(e) => {
                    self.error(e.to_string());
                    continue;
                }
            };
            // A file event for something that isn't audio and isn't in the
            // index (cover.jpg, a .part download) needs no scan.
            if p.is_file()
                && !crate::track::is_audio_file(&p)
                && !scan::is_indexed(&self.lib.conn, &p).unwrap_or(false)
            {
                continue;
            }
            match self.scan_one(source.0, &source.1, &p) {
                Ok(st) => total.add(st),
                Err(e) => self.error(e.to_string()),
            }
        }
        self.status.locked().scanning = None;
        if total.changed() {
            self.changed(total);
        }
    }
}

/// The disk `p` is on.
fn disk(p: &Path) -> Option<u64> {
    std::fs::metadata(p).ok().map(|m| m.dev())
}
