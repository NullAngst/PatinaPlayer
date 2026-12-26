//! Songs' waveforms ([`crate::waveform`]), kept by song like loudness, so
//! each is only worked out once.

use rusqlite::{OptionalExtension, params};

use super::loudness::{file_size, song_key};
use super::{Library, Result};
use crate::track::TrackInfo;

impl Library {
    /// A song's waveform. None when it hasn't been worked out, or the file
    /// has changed since; empty when it was tried and there's none to be
    /// had.
    pub fn waveform(&self, info: &TrackInfo) -> Result<Option<Vec<u8>>> {
        let Some(song) = song_key(info) else {
            return Ok(None);
        };
        let row: Option<(Vec<u8>, Option<i64>)> = self
            .conn
            .prepare_cached("SELECT points, size FROM waveforms WHERE song = ?1")?
            .query_row([song], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let now = || file_size(&info.path).map(|s| s as i64);
        Ok(row
            .filter(|(points, size)| {
                info.remote.is_some()
                    || match size {
                        Some(_) => *size == now(),
                        // Nothing, of a file that wasn't there at the time.
                        None => !points.is_empty(),
                    }
            })
            .map(|(points, _)| points))
    }

    /// Keep a waveform, or that there's none to be had (empty). `size` is
    /// the file's, for one that can change.
    pub fn put_waveform(&self, song: &[u8], points: &[u8], size: Option<u64>) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO waveforms (song, points, size) VALUES (?1, ?2, ?3)",
            params![song, points, size.map(|s| s as i64)],
        )?;
        Ok(())
    }
}
