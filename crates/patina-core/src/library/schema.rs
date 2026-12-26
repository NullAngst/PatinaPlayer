//! Database layout and migrations. Bump `VERSION` and add a step to
//! `migrate` for every schema change; never edit an old step.

use rusqlite::Connection;

pub const VERSION: i64 = 15;

/// Paths and dirs are stored as BLOBs of their raw bytes, since Linux
/// filenames don't have to be UTF-8 and a lossy copy can't be opened.
const V1: &str = r#"
CREATE TABLE sources (
    id          INTEGER PRIMARY KEY,
    kind        TEXT NOT NULL,          -- 'local' now, 'subsonic' later
    root        BLOB NOT NULL UNIQUE,
    last_scan   INTEGER
);

CREATE TABLE tracks (
    id            INTEGER PRIMARY KEY,
    source_id     INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    path          BLOB NOT NULL UNIQUE,
    dir           BLOB NOT NULL,
    filename      TEXT NOT NULL,
    mtime         INTEGER NOT NULL,
    size          INTEGER NOT NULL,
    title         TEXT,
    artist        TEXT,
    album_artist  TEXT,
    album         TEXT,
    album_key     TEXT NOT NULL,
    track_no      INTEGER,
    disc_no       INTEGER,
    year          INTEGER,
    genre         TEXT,
    duration_ms   INTEGER,
    codec         TEXT,
    sample_rate   INTEGER,
    bits          INTEGER,
    channels      INTEGER,
    kbps          INTEGER,
    lossless      INTEGER NOT NULL DEFAULT 0,
    rg_track_gain REAL,
    rg_track_peak REAL,
    rg_album_gain REAL,
    rg_album_peak REAL,
    added_at      INTEGER NOT NULL,
    play_count    INTEGER NOT NULL DEFAULT 0,
    last_played   INTEGER
);
CREATE INDEX tracks_dir ON tracks(dir);
CREATE INDEX tracks_album ON tracks(album_key);
CREATE INDEX tracks_artist ON tracks(artist COLLATE NOCASE);
CREATE INDEX tracks_source ON tracks(source_id);

-- One row per genre per track. A track tagged "Blues Rock; Post-Grunge"
-- gets two. genre_norm is the matching form: lowercase, hyphenated.
CREATE TABLE track_genres (
    track_id    INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    genre_norm  TEXT NOT NULL,
    genre       TEXT NOT NULL,
    PRIMARY KEY (track_id, genre_norm)
);
CREATE INDEX track_genres_norm ON track_genres(genre_norm);

-- Derived from tracks after every scan. Never edited directly.
CREATE TABLE albums (
    key           TEXT PRIMARY KEY,
    name          TEXT NOT NULL,
    artist        TEXT NOT NULL,
    year          INTEGER,
    genre         TEXT,
    track_count   INTEGER NOT NULL,
    duration_ms   INTEGER NOT NULL,
    added_at      INTEGER NOT NULL,
    play_count    INTEGER NOT NULL,
    dir           BLOB NOT NULL,
    lossless      INTEGER NOT NULL
);
CREATE INDEX albums_artist ON albums(artist COLLATE NOCASE);

CREATE TABLE album_genres (
    album_key   TEXT NOT NULL,
    genre_norm  TEXT NOT NULL,
    PRIMARY KEY (album_key, genre_norm)
);
CREATE INDEX album_genres_norm ON album_genres(genre_norm);

CREATE TABLE playlists (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);

-- Items point at tracks by URI rather than row id, so a playlist survives
-- a rescan that re-creates rows. Local files are "file:" plus the path
-- bytes; Subsonic songs get their own scheme later.
CREATE TABLE playlist_items (
    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    pos         INTEGER NOT NULL,
    uri         BLOB NOT NULL,
    PRIMARY KEY (playlist_id, pos)
);
"#;

/// Podcasts. Feed URLs live in the config; this caches what the feeds
/// said, plus your listening state, which the feeds can't know.
const V2: &str = r#"
CREATE TABLE podcasts (
    id           INTEGER PRIMARY KEY,
    feed_url     TEXT NOT NULL UNIQUE,
    title        TEXT,
    author       TEXT,
    description  TEXT,
    image_url    TEXT,
    link         TEXT,
    last_fetch   INTEGER,
    last_error   TEXT
);

CREATE TABLE episodes (
    id            INTEGER PRIMARY KEY,
    podcast_id    INTEGER NOT NULL REFERENCES podcasts(id) ON DELETE CASCADE,
    guid          TEXT NOT NULL,
    title         TEXT NOT NULL,
    published     INTEGER,
    duration_ms   INTEGER,
    audio_url     TEXT NOT NULL,
    mime          TEXT,
    size          INTEGER,
    description   TEXT,
    position_ms   INTEGER NOT NULL DEFAULT 0,
    played        INTEGER NOT NULL DEFAULT 0,
    download_path BLOB,
    UNIQUE (podcast_id, guid)
);
CREATE INDEX episodes_podcast ON episodes(podcast_id, published);
"#;

/// Music servers. Their songs sit in `tracks` like local ones, under
/// `server://<name>/...` paths, with the server's own ids beside them.
const V3: &str = r#"
ALTER TABLE tracks ADD COLUMN remote_id TEXT;
ALTER TABLE tracks ADD COLUMN remote_album TEXT;
ALTER TABLE tracks ADD COLUMN cover_id TEXT;
CREATE INDEX tracks_remote ON tracks(source_id, remote_id);
CREATE INDEX tracks_remote_album ON tracks(source_id, remote_album);

-- What each server album looked like at the last sync, so the next one
-- only fetches albums that changed.
CREATE TABLE remote_albums (
    source_id   INTEGER NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
    album_id    TEXT NOT NULL,
    sig         TEXT NOT NULL,
    PRIMARY KEY (source_id, album_id)
);

-- Server playlists are copied here so they browse offline. Local ones
-- have no source. Their items are "server://<name>#<song id>".
ALTER TABLE playlists ADD COLUMN source_id INTEGER REFERENCES sources(id) ON DELETE CASCADE;
ALTER TABLE playlists ADD COLUMN remote_id TEXT;
ALTER TABLE playlists ADD COLUMN remote_sig TEXT;
ALTER TABLE playlists ADD COLUMN readonly INTEGER NOT NULL DEFAULT 0;
"#;

/// The track cache and pinned offline files. Server songs are kept by
/// server name and song id, so a re-sync that rewrites paths keeps them.
const V4: &str = r#"
CREATE TABLE cached (
    server      TEXT NOT NULL,
    song_id     TEXT NOT NULL,
    tier        TEXT NOT NULL,          -- 'cache' or 'offline'
    file        BLOB NOT NULL,
    size        INTEGER NOT NULL,
    -- The file as the server has it, not converted: bit-perfect can apply.
    original    INTEGER NOT NULL,
    -- 'raw', or what it was converted to, like 'opus:192'.
    format      TEXT NOT NULL,
    added_at    INTEGER NOT NULL,
    last_used   INTEGER NOT NULL,
    PRIMARY KEY (server, song_id)
);
CREATE INDEX cached_lru ON cached(tier, last_used);

-- What you pinned for offline. Resolved to songs again after every sync,
-- so a playlist or an artist that grows gets its new songs too.
CREATE TABLE pins (
    id          INTEGER PRIMARY KEY,
    kind        TEXT NOT NULL,          -- album, artist, track-artist, playlist, folder, song
    key         BLOB NOT NULL,
    name        TEXT NOT NULL,
    added_at    INTEGER NOT NULL,
    UNIQUE (kind, key)
);
"#;

/// Saved mixes. What a mix starts from, and the similar artists or songs
/// found for it at the time, so it plays the same way offline.
const V5: &str = r#"
CREATE TABLE mixes (
    id          INTEGER PRIMARY KEY,
    kind        TEXT NOT NULL,          -- genre, artist or track
    name        TEXT NOT NULL,
    seed        TEXT NOT NULL,          -- JSON
    similar     TEXT NOT NULL,          -- JSON
    created_at  INTEGER NOT NULL
);
"#;

/// Loudness for leveling, by song: our own EBU R128 measurements, and
/// ReplayGain tags read from cached server files the server didn't report.
/// Keyed like playlist items ("file:" plus the path, or a server song's
/// URI), so a rescan or a re-sync that rewrites rows keeps them.
const V6: &str = r#"
CREATE TABLE loudness (
    song         BLOB PRIMARY KEY,
    lufs         REAL,                  -- measured integrated loudness
    track_gain   REAL,                  -- ReplayGain 2 dB; NULL if it failed
    track_peak   REAL,
    album_gain   REAL,                  -- only from tags
    album_peak   REAL,
    seconds      REAL,
    source       TEXT NOT NULL,         -- 'measured', 'tags' or 'failed'
    size         INTEGER,               -- file size then: a changed file is measured again
    measured_at  INTEGER NOT NULL
);
"#;

/// Last.fm: scrobbles waiting to be sent (offline, or Last.fm down), with
/// the time each play started, and the songs you love.
const V7: &str = r#"
CREATE TABLE scrobbles (
    id            INTEGER PRIMARY KEY,
    artist        TEXT NOT NULL,
    track         TEXT NOT NULL,
    album         TEXT,
    album_artist  TEXT,
    track_no      INTEGER,
    duration      INTEGER,
    played_at     INTEGER NOT NULL,     -- when the play started, Unix seconds
    tries         INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE loves (
    artist      TEXT NOT NULL COLLATE NOCASE,
    track       TEXT NOT NULL COLLATE NOCASE,
    loved_at    INTEGER NOT NULL,
    PRIMARY KEY (artist, track)
);
"#;

/// Ratings and favorites. Ratings are kept by path (songs) and album key,
/// which a rescan or a re-sync keeps. `dirty` marks a change a server
/// hasn't heard yet; a server song's rating of 0 with `dirty` set is a
/// rating taken away, waiting to be sent. Favorites are starred folders,
/// albums and artists in your order. `server` is set on ones that came
/// from, or went to, a server's starred list; `removed` keeps an unstar
/// until that server has heard it.
const V8: &str = r#"
CREATE TABLE song_ratings (
    path        BLOB PRIMARY KEY,
    stars       INTEGER NOT NULL,
    rated_at    INTEGER NOT NULL,
    dirty       INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE album_ratings (
    key         TEXT PRIMARY KEY,
    stars       INTEGER NOT NULL,
    rated_at    INTEGER NOT NULL,
    dirty       INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE favorites (
    id          INTEGER PRIMARY KEY,
    kind        TEXT NOT NULL,          -- 'folder', 'album' or 'artist'
    key         BLOB NOT NULL,          -- folder path, album key, artist name
    label       TEXT NOT NULL,
    pos         INTEGER NOT NULL,
    added_at    INTEGER NOT NULL,
    server      TEXT,
    dirty       INTEGER NOT NULL DEFAULT 0,
    removed     INTEGER NOT NULL DEFAULT 0,
    UNIQUE (kind, key)
);
"#;

/// Listening history, smart playlists and the ListenBrainz queue. A play
/// is kept by the song's URI, like playlist items, so a rescan or a
/// re-sync that rewrites rows keeps the history. Smart playlists are a
/// query, run again every time they're opened, so they never go stale.
const V9: &str = r#"
CREATE TABLE plays (
    id          INTEGER PRIMARY KEY,
    song        BLOB NOT NULL,
    played_at   INTEGER NOT NULL
);
CREATE INDEX plays_time ON plays(played_at);

CREATE TABLE smart_playlists (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL,
    query       TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);

CREATE TABLE lb_listens (
    id            INTEGER PRIMARY KEY,
    artist        TEXT NOT NULL,
    track         TEXT NOT NULL,
    album         TEXT,
    track_no      INTEGER,
    duration      INTEGER,
    played_at     INTEGER NOT NULL,
    tries         INTEGER NOT NULL DEFAULT 0
);
"#;

/// Smart playlists get a second set of rules: songs to leave out.
const V10: &str = r#"
ALTER TABLE smart_playlists ADD COLUMN exclude TEXT NOT NULL DEFAULT '';
"#;

/// More tags for smart playlists: BPM, composer, grouping, category (the
/// podcast and iTunes one) and comment. Every local file's tags are read
/// again on the next scan to fill them in, which on a big library takes
/// about as long as the first scan did. Three smart playlists by rating
/// to start with.
const V11: &str = r#"
ALTER TABLE tracks ADD COLUMN bpm INTEGER;
ALTER TABLE tracks ADD COLUMN composer TEXT;
ALTER TABLE tracks ADD COLUMN grouping TEXT;
ALTER TABLE tracks ADD COLUMN category TEXT;
ALTER TABLE tracks ADD COLUMN comment TEXT;
UPDATE tracks SET mtime = 0 WHERE remote_id IS NULL;
INSERT INTO smart_playlists (name, query, exclude, created_at, updated_at) VALUES
    ('One Star', 'rating = 1', '', CAST(strftime('%s', 'now') AS INTEGER), CAST(strftime('%s', 'now') AS INTEGER)),
    ('Mid Tier', 'rating >= 2 and rating <= 3', '', CAST(strftime('%s', 'now') AS INTEGER), CAST(strftime('%s', 'now') AS INTEGER)),
    ('Best Rated', 'rating >= 4 sort by rating', '', CAST(strftime('%s', 'now') AS INTEGER), CAST(strftime('%s', 'now') AS INTEGER));
"#;

/// Waveforms for the seek bar, by song, keyed like loudness.
const V12: &str = r#"
CREATE TABLE waveforms (
    song    BLOB PRIMARY KEY,
    points  BLOB NOT NULL,              -- a byte each; empty if it has none
    size    INTEGER                     -- file size then, as for loudness
);
"#;

/// A song that moved takes its plays and its places in playlists along,
/// and looked through all of them for each one that did.
const V14: &str = r#"
CREATE INDEX plays_song ON plays(song);
CREATE INDEX playlist_items_uri ON playlist_items(uri);
"#;

/// Songs whose files went away, with what was known about them, so a file
/// that was moved or renamed is recognized when it turns up again. And which
/// file on its disk each song is, which finds one that was renamed and had
/// its tags changed in one go.
const V13: &str = r#"
ALTER TABLE tracks ADD COLUMN file_id TEXT;
CREATE INDEX tracks_size ON tracks(size);
CREATE INDEX tracks_file_id ON tracks(file_id);
CREATE TABLE gone (
    path          BLOB PRIMARY KEY,
    filename      TEXT NOT NULL,
    size          INTEGER NOT NULL,
    file_id       TEXT,
    duration_ms   INTEGER,
    title         TEXT,
    artist        TEXT,
    album         TEXT,
    track_no      INTEGER,
    album_key     TEXT NOT NULL,
    added_at      INTEGER NOT NULL,
    play_count    INTEGER NOT NULL,
    last_played   INTEGER,
    gone_at       INTEGER NOT NULL
);
CREATE INDEX gone_size ON gone(size);
CREATE INDEX gone_file_id ON gone(file_id);
"#;

/// What a server couldn't be told yet, episodes still to download, and
/// songs looked up by their file's name (a playlist from another computer).
const V15: &str = r#"
CREATE TABLE server_waiting (
    id      INTEGER PRIMARY KEY,
    server  TEXT NOT NULL,
    song    TEXT NOT NULL,              -- the server's id for it
    what    TEXT NOT NULL,              -- 'play', 'star' or 'unstar'
    at      INTEGER NOT NULL            -- when it played
);
CREATE TABLE episode_queue (
    id          INTEGER PRIMARY KEY,    -- in the order they were asked for
    episode_id  INTEGER NOT NULL UNIQUE REFERENCES episodes(id) ON DELETE CASCADE
);
CREATE INDEX tracks_filename ON tracks(filename);
"#;

pub fn configure(conn: &Connection) -> rusqlite::Result<()> {
    // First: switching to WAL (even when it already is) needs a lock, and
    // with several threads opening the database at start one of them
    // holds it. Without a timeout set yet, that failed at once with
    // "database is locked" instead of waiting its turn.
    conn.busy_timeout(std::time::Duration::from_secs(10))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    // A big library's lists (85,000 songs) read faster with more of the
    // file kept in memory than SQLite's 2 MB default, and their sorts
    // stay in memory rather than going to a temporary file.
    conn.pragma_update(None, "cache_size", -32_000)?;
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    Ok(())
}

pub fn migrate(conn: &mut Connection) -> rusqlite::Result<()> {
    let version = |c: &Connection| c.pragma_query_value(None, "user_version", |r| r.get(0));
    let current: i64 = version(conn)?;
    if current >= VERSION {
        return Ok(());
    }
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    // Asked again: the app's other window may have done it while this one
    // waited for its turn.
    let current: i64 = version(&tx)?;
    if current >= VERSION {
        return Ok(());
    }
    if current < 1 {
        tx.execute_batch(V1)?;
    }
    if current < 2 {
        tx.execute_batch(V2)?;
    }
    if current < 3 {
        tx.execute_batch(V3)?;
    }
    if current < 4 {
        tx.execute_batch(V4)?;
    }
    if current < 5 {
        tx.execute_batch(V5)?;
    }
    if current < 6 {
        tx.execute_batch(V6)?;
    }
    if current < 7 {
        tx.execute_batch(V7)?;
    }
    if current < 8 {
        tx.execute_batch(V8)?;
    }
    if current < 9 {
        tx.execute_batch(V9)?;
    }
    if current < 10 {
        tx.execute_batch(V10)?;
    }
    if current < 11 {
        tx.execute_batch(V11)?;
    }
    if current < 12 {
        tx.execute_batch(V12)?;
    }
    if current < 13 {
        tx.execute_batch(V13)?;
    }
    if current < 14 {
        tx.execute_batch(V14)?;
    }
    if current < 15 {
        tx.execute_batch(V15)?;
    }
    tx.pragma_update(None, "user_version", VERSION)?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Two windows started at once after an update.
    #[test]
    fn a_library_somebody_else_just_updated_is_left_alone() {
        let d = tempfile::tempdir().unwrap();
        let db = d.path().join("library.db");
        let open = || {
            let c = Connection::open(&db).unwrap();
            configure(&c).unwrap();
            c
        };
        let (mut here, there) = (open(), open());
        migrate(&mut here).unwrap();
        here.pragma_update(None, "user_version", 0).unwrap();
        there.execute_batch("BEGIN IMMEDIATE").unwrap();
        there.pragma_update(None, "user_version", VERSION).unwrap();
        let other = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            there.execute_batch("COMMIT").unwrap();
        });
        migrate(&mut here).unwrap();
        other.join().unwrap();
    }
}
