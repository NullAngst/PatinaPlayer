//! Folder scanning. One function, [`scan_tree`], handles everything: a
//! whole root on startup, a single new folder, a changed file, or a path
//! that was deleted. It compares what's on disk under a path with what the
//! index has under that path, reads tags only for new or changed files,
//! and deletes rows for files that are gone.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension, params};

use super::left_out::LeftOut;
use super::moved::{self, Moves};
use super::tags::{self, TrackMeta, album_key, normalize_genre};
use super::{Result, bytes_path, now_secs, path_bytes, subtree_range};
use crate::file_facts;
use crate::track::is_audio_file;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScanStats {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    /// Files that looked like audio but neither lofty nor FFmpeg could read.
    pub unreadable: usize,
}

impl ScanStats {
    pub fn changed(&self) -> bool {
        self.added + self.updated + self.removed > 0
    }
    pub fn add(&mut self, o: ScanStats) {
        self.added += o.added;
        self.updated += o.updated;
        self.removed += o.removed;
        self.unreadable += o.unreadable;
    }
}

/// Make the sources table match the configured roots. Roots that were
/// removed from the config take their tracks with them.
pub fn sync_sources(conn: &mut Connection, roots: &[PathBuf]) -> Result<Vec<(i64, PathBuf)>> {
    let tx = conn.transaction()?;
    let existing: Vec<(i64, PathBuf)> = {
        let mut st = tx.prepare("SELECT id, root FROM sources WHERE kind = 'local'")?;
        st.query_map([], |r| Ok((r.get(0)?, bytes_path(r.get(1)?))))?
            .collect::<rusqlite::Result<_>>()?
    };
    for root in roots {
        tx.execute(
            "INSERT INTO sources (kind, root) VALUES ('local', ?1) ON CONFLICT(root) DO NOTHING",
            [path_bytes(root)],
        )?;
    }
    let before: Vec<&PathBuf> = existing.iter().map(|(_, r)| r).collect();
    hand_over(&tx, roots, &before)?;
    let mut dropped: Vec<PathBuf> = Vec::new();
    for (id, root) in &existing {
        if !roots.contains(root) {
            moved::remember(&tx, "source_id", id)?;
            dropped.extend(
                tx.prepare("SELECT path FROM tracks WHERE source_id = ?1")?
                    .query_map([id], |r| Ok(bytes_path(r.get(0)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?,
            );
            tx.execute("DELETE FROM sources WHERE id = ?1", [id])?;
        }
    }
    if !dropped.is_empty() {
        // The files may be in one of the other folders by now.
        let mut moves = Moves::default();
        let mut touched = HashSet::new();
        for p in &dropped {
            touched.extend(moved::find_new(&tx, p, &mut moves)?);
        }
        rebuild_albums(&tx, &touched)?;
        moved::finish(&tx, &moves)?;
        // Albums whose tracks all went with the source.
        tx.execute(
            "DELETE FROM albums WHERE key NOT IN (SELECT DISTINCT album_key FROM tracks)",
            [],
        )?;
        tx.execute(
            "DELETE FROM album_genres WHERE album_key NOT IN (SELECT key FROM albums)",
            [],
        )?;
    }
    let out = {
        let mut st =
            tx.prepare("SELECT id, root FROM sources WHERE kind = 'local' ORDER BY root")?;
        st.query_map([], |r| Ok((r.get(0)?, bytes_path(r.get(1)?))))?
            .collect::<rusqlite::Result<_>>()?
    };
    tx.commit()?;
    Ok(out)
}

/// With one library folder inside another, a song belongs to the innermost
/// it's in, so taking the outer one out, or its scan, leaves the rest alone.
fn hand_over(conn: &Connection, roots: &[PathBuf], before: &[&PathBuf]) -> Result<()> {
    let all = || roots.iter().chain(before.iter().copied());
    let nested = |r: &PathBuf| all().any(|o| o != r && (o.starts_with(r) || r.starts_with(o)));
    let mut nested: Vec<&PathBuf> = roots.iter().filter(|r| nested(r)).collect();
    nested.sort_by_key(|r| r.components().count());
    for root in nested {
        let (lo, hi) = subtree_range(root);
        conn.execute(
            "UPDATE tracks SET source_id = (SELECT id FROM sources WHERE root = ?1) \
             WHERE path >= ?2 AND path < ?3",
            params![path_bytes(root), lo, hi],
        )?;
    }
    Ok(())
}

/// The library folders inside `under`. Each is scanned on its own, and may
/// be on a drive that isn't there now.
fn roots_inside(conn: &Connection, under: &Path) -> Result<Vec<PathBuf>> {
    let mut st = conn.prepare_cached("SELECT root FROM sources WHERE kind = 'local'")?;
    let mut all: Vec<PathBuf> = st
        .query_map([], |r| Ok(bytes_path(r.get(0)?)))?
        .collect::<rusqlite::Result<_>>()?;
    all.retain(|r| r != under && r.starts_with(under));
    Ok(all)
}

struct OnDisk {
    path: PathBuf,
    mtime: i64,
    size: i64,
    file_id: Option<String>,
}

/// What a walk through the folders found.
#[derive(Default)]
struct Walk {
    files: Vec<OnDisk>,
    /// Folders that are there but couldn't be read (no permission, a disk
    /// or network error). What's in them isn't known, so it isn't gone.
    unread: Vec<PathBuf>,
}

/// Audio files at or under `path`. Hidden folders, symlinked ones, the
/// ones that are left out and the library folders `inside` are skipped; the
/// second keeps a loop in the tree from hanging the scan.
fn walk(path: &Path, left_out: &LeftOut, inside: &[PathBuf], out: &mut Walk, cancel: &AtomicBool) {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    if cancel.load(Ordering::Relaxed) {
        return;
    }
    let mut unread = |e: std::io::Error| {
        if !matches!(e.kind(), NotFound | NotADirectory) {
            log::warn!("library: can't read {}: {e}", path.display());
            out.unread.push(path.to_path_buf());
        }
    };
    let lmeta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) => return unread(e),
    };
    if lmeta.is_dir() {
        let entries: std::io::Result<Vec<_>> = std::fs::read_dir(path).and_then(Iterator::collect);
        let entries = match entries {
            Ok(v) => v,
            Err(e) => return unread(e),
        };
        for e in entries {
            let p = e.path();
            // Tags being saved when the power went. The song is whole.
            if crate::atomic_write::left_behind(&p) {
                log::info!("library: removing {}", p.display());
                let _ = std::fs::remove_file(&p);
                continue;
            }
            // Only a folder can be left out, so a song isn't by its name.
            let out_too = || e.file_type().is_ok_and(|t| t.is_dir()) && left_out.folder(&p);
            if !is_hidden(&p) && !inside.contains(&p) && !out_too() {
                walk(&p, left_out, inside, out, cancel);
            }
        }
    } else if is_audio_file(path) {
        // Follow a symlinked file to its target's size and time.
        match std::fs::metadata(path) {
            Ok(m) if m.is_file() => out.files.push(OnDisk {
                path: path.to_path_buf(),
                mtime: file_facts::changed_at(&m),
                size: m.len() as i64,
                file_id: moved::file_id(path, &m),
            }),
            Ok(_) => {}
            Err(e) => unread(e),
        }
    }
}

fn is_hidden(p: &Path) -> bool {
    p.file_name()
        .is_some_and(|n| n.as_encoded_bytes().starts_with(b"."))
        || crate::system::get().hidden.is_some_and(|hides| hides(p))
}

/// Whether a walk through `root` wouldn't get to `under`: it's hidden, like
/// a drive's trash, or in a folder that is, or in a symlinked one.
fn passed_by(root: &Path, under: &Path) -> bool {
    under
        .ancestors()
        .take_while(|p| *p != root)
        .any(|p| is_hidden(p) || (p != under && p.is_symlink()))
}

/// Whether there's any music under `dir`, stopping at the first file.
pub fn has_music(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    let shown = entries.flatten().filter(|e| !is_hidden(&e.path()));
    let (dirs, files): (Vec<_>, Vec<_>) =
        shown.partition(|e| e.file_type().is_ok_and(|t| t.is_dir()));
    files.iter().any(|e| is_audio_file(&e.path())) || dirs.iter().any(|e| has_music(&e.path()))
}

struct Known {
    mtime: i64,
    size: i64,
    album_key: String,
    file_id: Option<String>,
}

/// What a scan reports as it goes.
#[derive(Debug, Clone, Copy)]
pub enum Step {
    /// How many files' tags are read, of how many that need it.
    Read(usize, usize),
    /// Some of them are in the index now: everything so far.
    Stored(ScanStats),
}

/// Files stored in one go, at most, and how long they wait for that.
const BATCH: usize = 500;
const STORE_EVERY: Duration = Duration::from_secs(2);
/// How often the count goes out.
const TELL_EVERY: Duration = Duration::from_millis(100);

/// Bring the index in line with the disk at or under `under`, which sits
/// inside source `source_id`. `under` may no longer exist, in which case
/// everything indexed below it is removed. So is what's in a folder that's
/// left out.
pub fn scan_tree(
    conn: &mut Connection,
    source_id: i64,
    under: &Path,
    left_out: &LeftOut,
    on: &dyn Fn(Step),
    cancel: &AtomicBool,
) -> Result<ScanStats> {
    let mut stats = ScanStats::default();

    let mut found = Walk::default();
    let root: PathBuf =
        conn.query_row("SELECT root FROM sources WHERE id = ?1", [source_id], |r| {
            Ok(bytes_path(r.get(0)?))
        })?;
    // A song that changed may be named here, and be in one of those.
    let inside = roots_inside(conn, under)?;
    let disk = || file_facts::disk(&root);
    let before = disk();
    if !left_out.covers(&root, under) && !passed_by(&root, under) {
        walk(under, left_out, &inside, &mut found, cancel);
    }
    if disk() != before {
        // Unplugged halfway. What wasn't found is on it, not gone.
        log::warn!("library: {} went away during the scan", root.display());
        return Ok(stats);
    }
    let Walk {
        files: on_disk,
        unread,
    } = found;
    if cancel.load(Ordering::Relaxed) {
        return Ok(stats);
    }

    let known: HashMap<PathBuf, Known> = {
        let (lo, hi) = subtree_range(under);
        let mut st = conn.prepare_cached(
            "SELECT path, mtime, size, album_key, file_id FROM tracks \
             WHERE path = ?1 OR (path >= ?2 AND path < ?3)",
        )?;
        st.query_map(params![path_bytes(under), lo, hi], |r| {
            Ok((
                bytes_path(r.get(0)?),
                Known {
                    mtime: r.get(1)?,
                    size: r.get(2)?,
                    album_key: r.get(3)?,
                    file_id: r.get(4)?,
                },
            ))
        })?
        .filter(|r| match r {
            Ok((p, _)) => !inside.iter().any(|i| p.starts_with(i)),
            Err(_) => true,
        })
        .collect::<rusqlite::Result<_>>()?
    };

    let seen: HashSet<&Path> = on_disk.iter().map(|f| f.path.as_path()).collect();
    let gone: Vec<&PathBuf> = known
        .keys()
        .filter(|p| !seen.contains(p.as_path()) && !unread.iter().any(|d| p.starts_with(d)))
        .collect();
    let todo: Vec<&OnDisk> = on_disk
        .iter()
        .filter(|f| match known.get(&f.path) {
            Some(k) => k.mtime != f.mtime || k.size != f.size,
            None => true,
        })
        .collect();

    // Read tags in parallel, and store them here as they come. A first
    // scan of a big library takes a while: what's been read shows as it
    // goes, and is kept if the app is closed halfway.
    let total = todo.len();
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let stop = || cancel.load(Ordering::Relaxed) || failed.load(Ordering::Relaxed);
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .clamp(1, 8)
        .min(total.max(1));
    let now = now_secs();
    // Reading waits when storing falls behind.
    let (tx, rx) = crossbeam_channel::bounded(BATCH);
    on(Step::Read(0, total));
    std::thread::scope(|s| {
        for _ in 0..workers {
            let tx = tx.clone();
            s.spawn(|| {
                let tx = tx;
                while !stop() {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(f) = todo.get(i) else { return };
                    if tx.send((*f, tags::read(&f.path))).is_err() {
                        return;
                    }
                }
            });
        }
        drop(tx);
        let (mut done, mut told, mut stored) = (0, Instant::now(), Instant::now());
        let mut batch = Vec::new();
        let mut store = |batch: &mut Vec<_>| -> Result<()> {
            let st = store(conn, source_id, now, std::mem::take(batch), &known)?;
            stats.add(st);
            on(Step::Stored(stats));
            Ok(())
        };
        let mut run = || -> Result<()> {
            for read in &rx {
                batch.push(read);
                done += 1;
                if told.elapsed() >= TELL_EVERY {
                    told = Instant::now();
                    on(Step::Read(done, total));
                }
                if batch.len() >= BATCH || stored.elapsed() >= STORE_EVERY {
                    store(&mut batch)?;
                    stored = Instant::now();
                }
            }
            if !batch.is_empty() {
                store(&mut batch)?;
            }
            Ok(())
        };
        let res = run();
        // Couldn't store: the workers stop, once what they have is taken.
        failed.store(res.is_err(), Ordering::Relaxed);
        rx.iter().for_each(drop);
        res
    })?;
    on(Step::Read(total, total));
    if cancel.load(Ordering::Relaxed) {
        return Ok(stats);
    }

    let tx = conn.transaction()?;
    let mut touched: HashSet<String> = HashSet::new();
    let mut moves = Moves::default();
    for p in &gone {
        moved::remember(&tx, "path", path_bytes(p))?;
        tx.prepare_cached("DELETE FROM tracks WHERE path = ?1")?
            .execute([path_bytes(p)])?;
        touched.insert(known[*p].album_key.clone());
        stats.removed += 1;
    }
    // Once they're all out, so none of them is taken for another's new place.
    for p in &gone {
        touched.extend(moved::find_new(&tx, p, &mut moves)?);
    }
    // Which file on the disk each one is, for songs indexed before that was
    // kept, or put back from a backup.
    for f in &on_disk {
        if known.get(&f.path).is_some_and(|k| k.file_id != f.file_id) {
            tx.prepare_cached("UPDATE tracks SET file_id = ?2 WHERE path = ?1")?
                .execute(params![path_bytes(&f.path), f.file_id])?;
        }
    }
    rebuild_albums(&tx, &touched)?;
    moved::finish(&tx, &moves)?;
    tx.execute(
        "UPDATE sources SET last_scan = ?2 WHERE id = ?1",
        params![source_id, now],
    )?;
    tx.commit()?;
    Ok(stats)
}

/// Put files whose tags were read in the index, and their albums.
fn store(
    conn: &mut Connection,
    source_id: i64,
    now: i64,
    batch: Vec<(&OnDisk, Option<TrackMeta>)>,
    known: &HashMap<PathBuf, Known>,
) -> Result<ScanStats> {
    let mut stats = ScanStats::default();
    let mut touched: HashSet<String> = HashSet::new();
    let mut moves = Moves::default();
    let tx = conn.transaction()?;
    for (f, meta) in batch {
        let Some(meta) = meta else {
            // Unreadable. A file that's still being copied lands here too;
            // the watcher sees the next write and tries again. Keep any
            // older row rather than dropping a track over a bad read.
            stats.unreadable += 1;
            continue;
        };
        let dir = f.path.parent().unwrap_or(Path::new("/"));
        let key = album_key(&meta, dir);
        let filename = f
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let genre_text = (!meta.genres.is_empty()).then(|| meta.genres.join("; "));
        let id: i64 = tx.query_row(
            "INSERT INTO tracks (source_id, path, dir, filename, mtime, size, title, artist, \
               album_artist, album, album_key, track_no, disc_no, year, genre, duration_ms, codec, \
               sample_rate, bits, channels, kbps, lossless, rg_track_gain, rg_track_peak, \
               rg_album_gain, rg_album_peak, added_at, bpm, composer, grouping, category, comment, \
               file_id) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, \
               ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33) \
             ON CONFLICT(path) DO UPDATE SET source_id = excluded.source_id, dir = excluded.dir, \
               filename = excluded.filename, mtime = excluded.mtime, size = excluded.size, \
               title = excluded.title, artist = excluded.artist, album_artist = excluded.album_artist, \
               album = excluded.album, album_key = excluded.album_key, track_no = excluded.track_no, \
               disc_no = excluded.disc_no, year = excluded.year, genre = excluded.genre, \
               duration_ms = excluded.duration_ms, codec = excluded.codec, \
               sample_rate = excluded.sample_rate, bits = excluded.bits, channels = excluded.channels, \
               kbps = excluded.kbps, lossless = excluded.lossless, \
               rg_track_gain = excluded.rg_track_gain, rg_track_peak = excluded.rg_track_peak, \
               rg_album_gain = excluded.rg_album_gain, rg_album_peak = excluded.rg_album_peak, \
               bpm = excluded.bpm, composer = excluded.composer, grouping = excluded.grouping, \
               category = excluded.category, comment = excluded.comment, file_id = excluded.file_id \
             RETURNING id",
            params![
                source_id,
                path_bytes(&f.path),
                path_bytes(dir),
                filename,
                f.mtime,
                f.size,
                meta.title,
                meta.artist,
                meta.album_artist,
                meta.album,
                key,
                meta.track_no,
                meta.disc_no,
                meta.year,
                genre_text,
                meta.duration.map(|d| d.as_millis() as i64),
                meta.codec,
                meta.sample_rate,
                meta.bits,
                meta.channels,
                meta.kbps,
                meta.lossless as i64,
                meta.rg_track_gain,
                meta.rg_track_peak,
                meta.rg_album_gain,
                meta.rg_album_peak,
                now,
                meta.bpm,
                meta.composer,
                meta.grouping,
                meta.category,
                meta.comment,
                f.file_id,
            ],
            |r| r.get(0),
        )?;
        tx.execute("DELETE FROM track_genres WHERE track_id = ?1", [id])?;
        for g in &meta.genres {
            tx.execute(
                "INSERT OR IGNORE INTO track_genres (track_id, genre_norm, genre) VALUES (?1, ?2, ?3)",
                params![id, normalize_genre(g), g],
            )?;
        }
        match known.get(&f.path) {
            Some(k) => {
                stats.updated += 1;
                touched.insert(k.album_key.clone());
                moves.album(&k.album_key, &key);
            }
            None => stats.added += 1,
        }
        touched.insert(key);
        // Changed ones too: a file that's still being copied is first seen
        // half done, and only looks like the old one once it's whole.
        moved::find_old(&tx, &f.path, &mut moves)?;
    }
    rebuild_albums(&tx, &touched)?;
    moved::finish(&tx, &moves)?;
    tx.commit()?;
    Ok(stats)
}

struct AlbumTrack {
    album: Option<String>,
    album_artist: Option<String>,
    artist: Option<String>,
    year: Option<i32>,
    genre: Option<String>,
    duration_ms: i64,
    added_at: i64,
    play_count: i64,
    dir: PathBuf,
    lossless: bool,
}

fn most_common<'a>(items: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for s in items {
        match counts.iter_mut().find(|(k, _)| *k == s) {
            Some((_, n)) => *n += 1,
            None => counts.push((s, 1)),
        }
    }
    // Ties go to the first seen, which is the first track in order.
    let mut best: Option<(&str, usize)> = None;
    for &(s, n) in &counts {
        if best.is_none_or(|(_, b)| n > b) {
            best = Some((s, n));
        }
    }
    best.map(|(s, _)| s.to_string())
}

/// Recompute album rows for these keys from their tracks.
pub fn rebuild_albums(conn: &Connection, keys: &HashSet<String>) -> Result<()> {
    let mut st = conn.prepare_cached(
        "SELECT album, album_artist, artist, year, genre, COALESCE(duration_ms, 0), added_at, \
         play_count, dir, lossless FROM tracks WHERE album_key = ?1 ORDER BY disc_no, track_no",
    )?;
    for key in keys {
        let tracks: Vec<AlbumTrack> = st
            .query_map([key], |r| {
                Ok(AlbumTrack {
                    album: r.get(0)?,
                    album_artist: r.get(1)?,
                    artist: r.get(2)?,
                    year: r.get(3)?,
                    genre: r.get(4)?,
                    duration_ms: r.get(5)?,
                    added_at: r.get(6)?,
                    play_count: r.get(7)?,
                    dir: bytes_path(r.get(8)?),
                    lossless: r.get::<_, i64>(9)? != 0,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;

        conn.execute("DELETE FROM album_genres WHERE album_key = ?1", [key])?;
        if tracks.is_empty() {
            conn.execute("DELETE FROM albums WHERE key = ?1", [key])?;
            continue;
        }

        let dir = tags::album_dir(&tracks[0].dir).to_path_buf();
        let name =
            most_common(tracks.iter().filter_map(|t| t.album.as_deref())).unwrap_or_else(|| {
                dir.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Unknown album".into())
            });
        let artist = most_common(tracks.iter().filter_map(|t| t.album_artist.as_deref()))
            .or_else(|| {
                let artists: HashSet<String> = tracks
                    .iter()
                    .filter_map(|t| t.artist.as_deref().map(tags::fold))
                    .collect();
                match artists.len() {
                    0 => None,
                    1 => most_common(tracks.iter().filter_map(|t| t.artist.as_deref())),
                    _ => Some("Various Artists".into()),
                }
            })
            .unwrap_or_else(|| "Unknown artist".into());
        let year = tracks.iter().filter_map(|t| t.year).min();
        let first_genres: Vec<&str> = tracks
            .iter()
            .filter_map(|t| t.genre.as_deref())
            .filter_map(|g| g.split("; ").next())
            .collect();
        let genre = most_common(first_genres.into_iter());

        conn.execute(
            "INSERT INTO albums (key, name, artist, year, genre, track_count, duration_ms, \
               added_at, play_count, dir, lossless) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) \
             ON CONFLICT(key) DO UPDATE SET name = excluded.name, artist = excluded.artist, \
               year = excluded.year, genre = excluded.genre, track_count = excluded.track_count, \
               duration_ms = excluded.duration_ms, added_at = excluded.added_at, \
               play_count = excluded.play_count, dir = excluded.dir, lossless = excluded.lossless",
            params![
                key,
                name,
                artist,
                year,
                genre,
                tracks.len() as i64,
                tracks.iter().map(|t| t.duration_ms).sum::<i64>(),
                tracks.iter().map(|t| t.added_at).min().unwrap_or(0),
                tracks.iter().map(|t| t.play_count).sum::<i64>(),
                path_bytes(&dir),
                tracks.iter().all(|t| t.lossless) as i64,
            ],
        )?;
        // Album genres: every genre any track on it carries.
        conn.execute(
            "INSERT OR IGNORE INTO album_genres (album_key, genre_norm) \
             SELECT DISTINCT ?1, g.genre_norm FROM track_genres g \
             JOIN tracks t ON t.id = g.track_id WHERE t.album_key = ?1",
            [key],
        )?;
    }
    Ok(())
}

/// Read files that this app changed into the index again. Their music is the
/// same, so what was measured of it stays.
pub fn read_again(lib: &mut super::Library, files: &[PathBuf]) -> Result<()> {
    let cancel = AtomicBool::new(false);
    for f in files {
        let Some((source, _)) = source_for(&lib.conn, f)? else {
            continue;
        };
        // Gone since: the next scan sees to that.
        let Ok(meta) = std::fs::metadata(f) else {
            continue;
        };
        // Changed twice within a second, to the same size, it would look
        // like it hadn't been.
        lib.conn.execute(
            "UPDATE tracks SET mtime = 0 WHERE path = ?1",
            [path_bytes(f)],
        )?;
        let size = meta.len() as i64;
        for table in ["loudness", "waveforms"] {
            lib.conn.execute(
                &format!("UPDATE {table} SET size = ?2 WHERE song = ?1 AND size IS NOT NULL"),
                params![super::file_uri(f), size],
            )?;
        }
        scan_tree(&mut lib.conn, source, f, &lib.left_out, &|_| {}, &cancel)?;
    }
    Ok(())
}

/// Which configured source a path belongs to.
pub fn source_for(conn: &Connection, path: &Path) -> Result<Option<(i64, PathBuf)>> {
    let mut st = conn.prepare_cached("SELECT id, root FROM sources WHERE kind = 'local'")?;
    let rows: Vec<(i64, PathBuf)> = st
        .query_map([], |r| Ok((r.get(0)?, bytes_path(r.get(1)?))))?
        .collect::<rusqlite::Result<_>>()?;
    // Deepest root wins when roots nest.
    Ok(rows
        .into_iter()
        .filter(|(_, root)| path.starts_with(root))
        .max_by_key(|(_, root)| root.as_os_str().len()))
}

/// Does the index know this exact path?
pub fn is_indexed(conn: &Connection, path: &Path) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM tracks WHERE path = ?1",
            [path_bytes(path)],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}
