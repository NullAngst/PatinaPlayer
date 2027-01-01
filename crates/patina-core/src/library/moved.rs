//! Files that were moved or renamed. To the index that looks like one song
//! gone and another one new, so this puts the two together: the song at its
//! new place gets the old one's plays, rating, playlist entries, history,
//! loudness and the date it was added.
//!
//! What's known about a song is kept when its file goes away, since the two
//! halves of a move can be seen in either order, or days apart: files moved
//! while the app was closed, a drive that was sorted on another computer, a
//! folder taken out of Settings and put back somewhere else.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{Result, bytes_path, file_uri, now_secs, path_bytes};

/// Which file this is on its disk, whatever it's called: its inode and when
/// it was made. The time keeps an inode that's used again for another file
/// from passing for the old one. None where the disk doesn't tell.
pub fn file_id(path: &Path, m: &std::fs::Metadata) -> Option<String> {
    let made = m.created().ok()?;
    let made = made.duration_since(std::time::UNIX_EPOCH).ok()?;
    let number = crate::file_facts::number(path, m)?;
    Some(format!("{number}-{}", made.as_nanos()))
}

/// A song as it was, for finding it again.
struct Song {
    path: Vec<u8>,
    filename: String,
    size: i64,
    file_id: Option<String>,
    duration_ms: Option<i64>,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    track_no: Option<i64>,
    album_key: String,
    added_at: i64,
    play_count: i64,
    last_played: Option<i64>,
}

/// The columns `gone` and `tracks` share.
const COLS: &str = "path, filename, size, file_id, duration_ms, title, artist, album, track_no, \
     album_key, added_at, play_count, last_played";

impl Song {
    fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            path: r.get(0)?,
            filename: r.get(1)?,
            size: r.get(2)?,
            file_id: r.get(3)?,
            duration_ms: r.get(4)?,
            title: r.get(5)?,
            artist: r.get(6)?,
            album: r.get(7)?,
            track_no: r.get(8)?,
            album_key: r.get(9)?,
            added_at: r.get(10)?,
            play_count: r.get(11)?,
            last_played: r.get(12)?,
        })
    }

    fn path(&self) -> PathBuf {
        bytes_path(self.path.clone())
    }

    /// How sure it is that `o`, already known to be the same recording, is
    /// this one: copies are told apart by what they and their folder are
    /// called.
    fn likeness(&self, o: &Song) -> usize {
        let folder = |s: &Song| {
            s.path()
                .parent()
                .and_then(|d| d.file_name().map(Into::into))
        };
        let (a, b): (Option<std::ffi::OsString>, _) = (folder(self), folder(o));
        2 * usize::from(self.filename == o.filename) + usize::from(a == b)
    }
}

/// The moves found so far, for what belongs to whole albums and folders.
#[derive(Default)]
pub struct Moves {
    /// Album keys: the one a song had, and the one it has now.
    albums: HashSet<(String, String)>,
    files: Vec<(PathBuf, PathBuf)>,
    /// Songs that got an old one's plays already. Two copies that both
    /// moved each keep their own.
    taken: HashSet<Vec<u8>>,
}

impl Moves {
    /// A song that's on another album than before, by its tags.
    pub fn album(&mut self, old: &str, new: &str) {
        if old != new {
            self.albums.insert((old.to_string(), new.to_string()));
        }
    }
}

/// Keep what's known about the songs `which` picks from `tracks`, before
/// they're taken out of it. Only local ones: servers know their own songs.
pub fn remember(conn: &Connection, which: &str, arg: impl rusqlite::ToSql) -> Result<()> {
    conn.prepare_cached(&format!(
        "INSERT OR REPLACE INTO gone ({COLS}, gone_at) SELECT {COLS}, ?2 FROM tracks \
         WHERE remote_id IS NULL AND {which} = ?1"
    ))?
    .execute(params![arg, now_secs()])?;
    Ok(())
}

/// The songs in `table` that are the same recording as `s`: the same file
/// on the same disk, or the same size, length and tags. Files with no title
/// need the same name too, since two untagged WAVs of the same length can
/// have everything else in common.
fn same_song(conn: &Connection, table: &str, s: &Song) -> Result<Vec<Song>> {
    let local = if table == "tracks" {
        "remote_id IS NULL AND"
    } else {
        ""
    };
    let sql = format!(
        "SELECT {COLS} FROM {table} WHERE {local} path != ?1 AND (file_id = ?2 OR \
           (size = ?3 AND duration_ms IS ?4 AND title IS ?5 AND artist IS ?6 AND album IS ?7 \
            AND track_no IS ?8 AND (title IS NOT NULL OR filename = ?9)))"
    );
    let mut st = conn.prepare_cached(&sql)?;
    let rows = st.query_map(
        params![
            s.path,
            s.file_id,
            s.size,
            s.duration_ms,
            s.title,
            s.artist,
            s.album,
            s.track_no,
            s.filename
        ],
        Song::from_row,
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn song_at(conn: &Connection, table: &str, path: &Path) -> Result<Option<Song>> {
    Ok(conn
        .prepare_cached(&format!("SELECT {COLS} FROM {table} WHERE path = ?1"))?
        .query_row([path_bytes(path)], Song::from_row)
        .optional()?)
}

/// `path` just left the index, and was kept with [`remember`]. If the song
/// is in the index somewhere else, that's where it went.
pub fn find_new(conn: &Connection, path: &Path, moves: &mut Moves) -> Result<Option<String>> {
    let Some(old) = song_at(conn, "gone", path)? else {
        return Ok(None);
    };
    let found = same_song(conn, "tracks", &old)?
        .into_iter()
        .max_by_key(|s| (!moves.taken.contains(&s.path), old.likeness(s)));
    match found {
        // Out of the index and still there: a folder that isn't in the
        // library any more. The other one is a copy.
        Some(_) if path.exists() => Ok(None),
        Some(new) => {
            hand_over(conn, &old, &new, moves)?;
            Ok(Some(new.album_key))
        }
        None => Ok(None),
    }
}

/// A new or changed file at `path` is in the index now. If it's a song that
/// went away earlier, it's that one again.
pub fn find_old(conn: &Connection, path: &Path, moves: &mut Moves) -> Result<()> {
    let Some(new) = song_at(conn, "tracks", path)? else {
        return Ok(());
    };
    // Back where it was. Everything kept by path is still there.
    if let Some(old) = song_at(conn, "gone", path)? {
        return add_plays(conn, &old, &new);
    }
    let old = same_song(conn, "gone", &new)?
        .into_iter()
        .filter(|s| !s.path().exists())
        .max_by_key(|s| new.likeness(s));
    match old {
        Some(old) => hand_over(conn, &old, &new, moves),
        None => Ok(()),
    }
}

/// The counts and dates, and `old` isn't gone any more.
fn add_plays(conn: &Connection, old: &Song, new: &Song) -> Result<()> {
    conn.prepare_cached(
        "UPDATE tracks SET added_at = MIN(added_at, ?2), play_count = play_count + ?3, \
         last_played = NULLIF(MAX(COALESCE(last_played, 0), COALESCE(?4, 0)), 0) WHERE path = ?1",
    )?
    .execute(params![
        new.path,
        old.added_at,
        old.play_count,
        old.last_played
    ])?;
    conn.prepare_cached("DELETE FROM gone WHERE path = ?1")?
        .execute([&old.path])?;
    Ok(())
}

/// Everything of `old`'s is `new`'s now. What `new` has of its own stays.
fn hand_over(conn: &Connection, old: &Song, new: &Song, moves: &mut Moves) -> Result<()> {
    add_plays(conn, old, new)?;
    let (from, to) = (old.path(), new.path());
    let uris = params![file_uri(&from), file_uri(&to)];
    for sql in [
        "UPDATE plays SET song = ?2 WHERE song = ?1",
        // A playlist that has it at both places keeps one.
        "DELETE FROM playlist_items WHERE uri = ?1 AND playlist_id IN \
           (SELECT playlist_id FROM playlist_items WHERE uri = ?2)",
        "UPDATE playlist_items SET uri = ?2 WHERE uri = ?1",
        "UPDATE OR IGNORE loudness SET song = ?2 WHERE song = ?1",
        "UPDATE OR IGNORE waveforms SET song = ?2 WHERE song = ?1",
    ] {
        conn.prepare_cached(sql)?.execute(uris)?;
    }
    for table in ["loudness", "waveforms"] {
        conn.prepare_cached(&format!("DELETE FROM {table} WHERE song = ?1"))?
            .execute([file_uri(&from)])?;
    }
    rename_key(conn, "song_ratings", "path", &old.path, &new.path)?;
    log::info!("library: {} is now {}", from.display(), to.display());
    moves.album(&old.album_key, &new.album_key);
    moves.files.push((from, to));
    moves.taken.insert(new.path.clone());
    Ok(())
}

/// Give a row its new key, unless there's one with that key already.
fn rename_key<K: rusqlite::ToSql>(
    conn: &Connection,
    table: &str,
    col: &str,
    old: &K,
    new: &K,
) -> Result<()> {
    conn.prepare_cached(&format!(
        "UPDATE OR IGNORE {table} SET {col} = ?2 WHERE {col} = ?1"
    ))?
    .execute(params![old, new])?;
    conn.prepare_cached(&format!("DELETE FROM {table} WHERE {col} = ?1"))?
        .execute([old])?;
    Ok(())
}

/// Once the albums are right: ratings and favorites of albums and folders
/// that are now called something else. Only when nothing's left of the old
/// one, so one song moved off an album doesn't take the album's rating
/// along.
pub fn finish(conn: &Connection, moves: &Moves) -> Result<()> {
    for (old, new) in &moves.albums {
        let left = conn
            .prepare_cached("SELECT 1 FROM tracks WHERE album_key = ?1 LIMIT 1")?
            .exists([old])?;
        if !left {
            rename_key(conn, "album_ratings", "key", old, new)?;
            rename_favorite(conn, "album", old.as_bytes(), new.as_bytes())?;
        }
    }
    for (old, new) in renamed_folders(&moves.files) {
        rename_favorite(conn, "folder", &path_bytes(&old), &path_bytes(&new))?;
        let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
        conn.execute(
            "UPDATE favorites SET label = ?3 WHERE kind = 'folder' AND key = ?1 AND label = ?2",
            params![path_bytes(&new), name(&old), name(&new)],
        )?;
        crate::cover::folder_moved(&old, &new);
    }
    Ok(())
}

fn rename_favorite(conn: &Connection, kind: &str, old: &[u8], new: &[u8]) -> Result<()> {
    conn.prepare_cached("UPDATE OR IGNORE favorites SET key = ?3 WHERE kind = ?1 AND key = ?2")?
        .execute(params![kind, old, new])?;
    conn.prepare_cached("DELETE FROM favorites WHERE kind = ?1 AND key = ?2")?
        .execute(params![kind, old])?;
    Ok(())
}

/// The folders that moved, from the files that did: each one a file was
/// in, and the ones above it as far as they moved along. A folder that's
/// still there didn't move, and one whose files went to several places
/// didn't become any of them.
fn renamed_folders(files: &[(PathBuf, PathBuf)]) -> Vec<(PathBuf, PathBuf)> {
    let mut to: HashMap<PathBuf, Option<PathBuf>> = HashMap::new();
    for (old, new) in files {
        let (mut old, mut new) = (old.parent(), new.parent());
        while let (Some(o), Some(n)) = (old, new) {
            if o == n {
                break;
            }
            match to.get_mut(o) {
                Some(seen) if seen.as_deref() == Some(n) => {}
                Some(seen) => *seen = None,
                None => {
                    let moved = !o.exists() && n.is_dir();
                    to.insert(o.to_path_buf(), moved.then(|| n.to_path_buf()));
                }
            }
            if o.file_name() != n.file_name() {
                break;
            }
            (old, new) = (o.parent(), n.parent());
        }
    }
    to.into_iter().filter_map(|(o, n)| Some((o, n?))).collect()
}
