//! Cover art for the GUI, loaded on worker threads and handed to Slint on
//! the UI thread. Images are cached by source and size, with a cap so a big
//! album grid doesn't hold every cover in memory forever.
//!
//! Requests are taken newest first: scrolling quickly through thousands of
//! albums asks for every cover it passes, and the ones on screen when it
//! stops should load first, not after all the ones that went by. Requests
//! that pile up past a limit are dropped, oldest first, and asked for
//! again if their rows come back on screen.

use patina_core::control::Picture;
use patina_core::control::link::Link;
use patina_core::locks::LockExt;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use crossbeam_channel::{Receiver, unbounded};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// What to find art for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Req {
    /// A track: its embedded picture, else a cover in its folder.
    Track(PathBuf),
    /// A folder: a cover image inside it, else the cover of an album there.
    Dir(PathBuf),
    /// An artist's picture, by name: from their folder or a server,
    /// else the cover of one of their albums.
    Artist(String),
}

impl Req {
    /// The same, as it's asked of another player.
    fn picture(&self) -> Picture {
        match self {
            Req::Track(p) => Picture::Track(p.clone()),
            Req::Dir(p) => Picture::Dir(p.clone()),
            Req::Artist(n) => Picture::Artist(n.clone()),
        }
    }

    /// Whether a cover saved for the album in `dir` is what this shows.
    fn under(&self, dir: &Path) -> bool {
        match self {
            Req::Track(p) if patina_core::station_art::is_station(p) => p == dir,
            Req::Track(p) => p.parent().is_some_and(|d| {
                d.starts_with(dir) || patina_core::library::tags::album_dir(d) == dir
            }),
            // The folders above may be showing it too.
            Req::Dir(d) => {
                d.starts_with(dir)
                    || dir.starts_with(d)
                    || patina_core::library::tags::album_dir(d) == dir
            }
            // Whose album it is isn't known here, and loading an artist's
            // picture again is quick.
            Req::Artist(_) => true,
        }
    }
}

/// Grid tiles and list thumbnails.
pub const THUMB: u32 = 192;
/// The album header and the bottom bar.
pub const LARGE: u32 = 400;
/// The playing song's cover on a screen with small pixels, where it's drawn
/// up to 500 wide and each of those is two or three.
pub const HUGE: u32 = 1200;

/// Most memory the decoded images take, in bytes. About 900 thumbnails, or
/// 200 large ones.
const KEEP: usize = 128 << 20;
/// Most requests waiting at once; older ones beyond it are dropped.
const WAITING: usize = 300;

type Key = (Req, u32);

/// What was found, or an error when that couldn't be told, to ask again.
type Done = (Key, Result<Option<SharedPixelBuffer<Rgba8Pixel>>, String>);

/// Requests waiting, newest at the back.
struct Waiting {
    keys: Mutex<VecDeque<Key>>,
    ready: Condvar,
    /// The cache is gone: nobody waits for these any more.
    over: AtomicBool,
}

thread_local! {
    /// Each worker's own connection to the library, for finding an
    /// artist's folder and servers.
    static LIB: std::cell::RefCell<Option<patina_core::library::Library>> =
        const { std::cell::RefCell::new(None) };
}

fn with_library<T>(f: impl FnOnce(&patina_core::library::Library) -> Option<T>) -> Option<T> {
    LIB.with(|l| {
        let mut l = l.borrow_mut();
        if l.is_none() {
            *l = patina_core::library::Library::open(&patina_core::config::library_db_path()).ok();
        }
        f(l.as_ref()?)
    })
}

/// An image as it's kept, or that there is none.
struct Kept {
    img: Option<Image>,
    /// When it was last drawn, to let go of the ones that weren't for the
    /// longest.
    used: u64,
}

impl Kept {
    fn bytes(&self) -> usize {
        let size = self.img.as_ref().map(Image::size).unwrap_or_default();
        size.width as usize * size.height as usize * 4
    }
}

pub struct ArtCache {
    images: HashMap<Key, Kept>,
    /// Counts up with every use.
    clock: u64,
    pending: HashSet<Key>,
    waiting: Arc<Waiting>,
    rx: Receiver<Done>,
}

impl Drop for ArtCache {
    fn drop(&mut self) {
        // Under the lock, so a worker about to wait can't miss it.
        let mut q = self.waiting.keys.locked();
        q.clear();
        self.waiting.over.store(true, Ordering::Relaxed);
        drop(q);
        self.waiting.ready.notify_all();
    }
}

impl ArtCache {
    /// The covers of this device's library, or with `link`, of the player
    /// being controlled.
    pub fn new(link: Option<Arc<Link>>) -> Self {
        let waiting = Arc::new(Waiting {
            keys: Mutex::new(VecDeque::new()),
            ready: Condvar::new(),
            over: AtomicBool::new(false),
        });
        let (done_tx, rx) = unbounded::<Done>();
        // Two workers: enough to keep up with scrolling, few enough that a
        // first visit to a huge album grid doesn't hog the disk, here or
        // on the player being controlled.
        for n in 0..2 {
            let link = link.clone();
            let waiting = waiting.clone();
            let done = done_tx.clone();
            std::thread::Builder::new()
                .name(format!("patina-art-{n}"))
                .spawn(move || {
                    loop {
                        let key = {
                            let mut q = waiting.keys.locked();
                            loop {
                                if waiting.over.load(Ordering::Relaxed) {
                                    return;
                                }
                                if let Some(k) = q.pop_back() {
                                    break k;
                                }
                                q = waiting.ready.wait(q).unwrap();
                            }
                        };
                        let img = match (&link, &key.0) {
                            (Some(l), r) => l.picture(&r.picture(), key.1),
                            (None, Req::Track(p)) => Ok(patina_core::art::load(p, key.1)),
                            (None, Req::Dir(d)) => Ok(patina_core::art::load_dir(d, key.1)
                                .or_else(|| {
                                    with_library(|lib| patina_core::stand_in::folder(lib, d, key.1))
                                })),
                            (None, Req::Artist(name)) => Ok(with_library(|lib| {
                                patina_core::artist_art::load(lib, name, key.1)
                            })),
                        };
                        let buf = img.map(|i| {
                            i.map(|i| {
                                SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                                    i.as_raw(),
                                    i.width(),
                                    i.height(),
                                )
                            })
                        });
                        if done.send((key, buf)).is_err() {
                            return;
                        }
                    }
                })
                .expect("spawn art worker");
        }
        Self {
            images: HashMap::new(),
            clock: 0,
            pending: HashSet::new(),
            waiting,
            rx,
        }
    }

    /// The image if it's ready. Queues a load if it isn't known yet.
    pub fn get(&mut self, req: Req, size: u32) -> Option<Image> {
        let key = (req, size);
        self.clock += 1;
        if let Some(kept) = self.images.get_mut(&key) {
            kept.used = self.clock;
            return kept.img.clone();
        }
        if self.pending.insert(key.clone()) {
            let mut q = self.waiting.keys.locked();
            q.push_back(key);
            while q.len() > WAITING {
                if let Some(old) = q.pop_front() {
                    // Not loading after all: asked for again when it shows.
                    self.pending.remove(&old);
                }
            }
            drop(q);
            self.waiting.ready.notify_one();
        }
        None
    }

    /// Asked for and still loading, so a placeholder can shimmer
    /// instead of showing "no cover".
    pub fn loading(&self, req: &Req, size: u32) -> bool {
        self.pending.contains(&(req.clone(), size))
    }

    /// Take finished loads. True if anything new arrived.
    pub fn collect(&mut self) -> bool {
        let mut any = false;
        while let Ok((key, buf)) = self.rx.try_recv() {
            // Forgotten while it loaded (a new cover chosen): asked again.
            if !self.pending.remove(&key) {
                continue;
            }
            let Ok(buf) = buf else { continue };
            self.clock += 1;
            let kept = Kept {
                img: buf.map(Image::from_rgba8),
                used: self.clock,
            };
            self.images.insert(key, kept);
            any = true;
        }
        if any {
            self.let_go();
        }
        any
    }

    /// Over the limit, drop the images not drawn for the longest.
    fn let_go(&mut self) {
        let mut total: usize = self.images.values().map(Kept::bytes).sum();
        if total <= KEEP {
            return;
        }
        let mut oldest: Vec<(u64, Key)> = self
            .images
            .iter()
            .map(|(k, kept)| (kept.used, k.clone()))
            .collect();
        oldest.sort_unstable_by_key(|(used, _)| *used);
        // A bit further than needed, so this isn't done for every cover.
        for (_, k) in oldest {
            if total <= KEEP / 8 * 7 {
                break;
            }
            total -= self.images.remove(&k).map_or(0, |kept| kept.bytes());
        }
    }

    /// A new picture was chosen for an artist: forget theirs, so it's
    /// loaded again.
    pub fn forget_artist(&mut self, name: &str) {
        let hit =
            |r: &Req| matches!(r, Req::Artist(n) if n.trim().eq_ignore_ascii_case(name.trim()));
        self.images.retain(|k, _| !hit(&k.0));
        self.pending.retain(|k| !hit(&k.0));
    }

    /// A new cover was chosen for the album in `dir`: forget what was
    /// loaded for it, so it's loaded again.
    pub fn forget_under(&mut self, dir: &Path) {
        self.images.retain(|k, _| !k.0.under(dir));
        self.pending.retain(|k| !k.0.under(dir));
    }
}
