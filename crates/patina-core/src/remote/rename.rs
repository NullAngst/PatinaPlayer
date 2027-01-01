//! A server under another name: what the index has of it goes along.
//!
//! The name is part of every path and address of a server's songs. Without
//! this, a renamed server is a new one: its songs are read all over again,
//! and what's kept offline, rated or in a playlist belongs to songs that
//! aren't there any more.

use rusqlite::{Transaction, params};

use crate::library::{LibError, Library, path_bytes};

/// What names a server's songs: a table, a column, and whether that's text
/// rather than bytes.
const NAMED: [(&str, &str, bool); 11] = [
    ("tracks", "path", false),
    ("tracks", "dir", false),
    ("albums", "dir", false),
    ("playlist_items", "uri", false),
    ("plays", "song", false),
    ("loudness", "song", false),
    ("waveforms", "song", false),
    ("song_ratings", "path", false),
    // Starred folders. An album's key or an artist's name has no server in it.
    ("favorites", "key", false),
    ("podcasts", "feed_url", true),
    ("episodes", "audio_url", true),
];

/// Call the server `old` in the index `new` from now on. Does nothing if
/// there's no such server, or already one called that.
pub fn rename_source(lib: &mut Library, old: &str, new: &str) -> Result<(), LibError> {
    let (from, to) = (super::root(old), super::root(new));
    if lib.source_id(&from)?.is_none() || lib.source_id(&to)?.is_some() {
        return Ok(());
    }
    let (from, to) = (path_bytes(&from), path_bytes(&to));
    let tx = lib
        .conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute(
        "UPDATE sources SET root = ?2 WHERE root = ?1",
        params![from, to],
    )?;
    for (table, column, text) in NAMED {
        rename_in(&tx, (table, column, text), &from, &to)?;
    }
    tx.execute(
        "UPDATE favorites SET server = ?2 WHERE server = ?1",
        params![old, new],
    )?;
    tx.execute(
        "UPDATE server_waiting SET server = ?2 WHERE server = ?1",
        params![old, new],
    )?;
    tx.commit()?;
    Ok(())
}

/// The start of every value in one column. After the name comes a "/", a
/// "#" or nothing: a server called "Home" isn't "Home 2".
fn rename_in(
    tx: &Transaction,
    (table, column, text): (&str, &str, bool),
    from: &[u8],
    to: &[u8],
) -> rusqlite::Result<()> {
    let kind = if text { "TEXT" } else { "BLOB" };
    // Something may be there under the new name, from a server that had it
    // before. It belongs to nobody now.
    tx.execute(
        &format!(
            "UPDATE OR REPLACE {table} SET {column} = \
               CAST(?2 || substr({column}, length(CAST(?1 AS {kind})) + 1) AS {kind}) \
             WHERE {column} = CAST(?1 AS {kind}) \
                OR substr({column}, 1, length(CAST(?1 AS {kind})) + 1) IN \
                   (CAST(?1 || '/' AS {kind}), CAST(?1 || '#' AS {kind}))"
        ),
        params![from, to],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::{ServerKind, sync};

    fn values(lib: &Library, table: &str, column: &str) -> Vec<String> {
        let q = format!("SELECT CAST({column} AS TEXT) FROM {table} ORDER BY rowid");
        let mut st = lib.conn.prepare(&q).unwrap();
        let rows = st.query_map([], |r| r.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    }

    #[test]
    fn everything_with_the_name_in_it_goes_along() {
        let mut lib = Library::open_in_memory().unwrap();
        // Two bytes a letter: columns of text count letters, others bytes.
        let (old, new) = ("Köln", "Haus");
        let id = sync::ensure_source(&lib, old, ServerKind::Subsonic).unwrap();
        sync::ensure_source(&lib, "Köln 2", ServerKind::Subsonic).unwrap();
        let blob = |s: &str| s.as_bytes().to_vec();
        for (n, p) in ["server://Köln/a/1.flac", "server://Köln 2/a/1.flac"]
            .iter()
            .enumerate()
        {
            lib.conn
                .execute(
                    "INSERT INTO tracks (source_id, path, dir, filename, mtime, size, album_key, \
                     added_at) VALUES (?1, ?2, ?3, '1.flac', 0, 0, 'k', 0)",
                    params![id + n as i64, blob(p), blob(p.rsplit_once('/').unwrap().0)],
                )
                .unwrap();
        }
        for uri in ["server://Köln#1", "server://Köln 2#1", "file:/x"] {
            lib.conn
                .execute(
                    "INSERT INTO plays (song, played_at) VALUES (?1, 0)",
                    [blob(uri)],
                )
                .unwrap();
        }
        lib.conn
            .execute(
                "INSERT INTO podcasts (feed_url) VALUES ('server://Köln#ch1')",
                [],
            )
            .unwrap();
        rename_source(&mut lib, old, new).unwrap();
        assert_eq!(
            values(&lib, "sources", "root"),
            ["server://Haus", "server://Köln 2"]
        );
        assert_eq!(
            values(&lib, "tracks", "path"),
            ["server://Haus/a/1.flac", "server://Köln 2/a/1.flac"]
        );
        assert_eq!(values(&lib, "tracks", "dir")[0], "server://Haus/a");
        assert_eq!(
            values(&lib, "plays", "song"),
            ["server://Haus#1", "server://Köln 2#1", "file:/x"]
        );
        assert_eq!(values(&lib, "podcasts", "feed_url"), ["server://Haus#ch1"]);
        // Found by its path, so still bytes and not text.
        let p = std::path::Path::new("server://Haus/a/1.flac");
        assert!(lib.track_by_path(p).unwrap().is_some());
        // Not onto one that's there.
        rename_source(&mut lib, new, "Köln 2").unwrap();
        assert_eq!(values(&lib, "sources", "root")[0], "server://Haus");
    }
}
