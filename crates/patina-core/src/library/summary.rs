//! What was listened to, by month and year. Worked out from the plays in
//! the history, so it starts with the first one that's in it.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::Duration;

use chrono::{Datelike, Local, NaiveDate, TimeZone};
use rusqlite::{OptionalExtension, params};

use super::{AlbumRow, ArtistMode, ArtistRow, Library, Result, TrackRow, bytes_path};

/// How many songs, albums and artists a summary lists.
const TOP: usize = 10;

/// A month, or a whole year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Period {
    pub year: i32,
    /// 1 to 12.
    pub month: Option<u32>,
}

impl Period {
    pub fn month_of(at: i64) -> Option<Self> {
        let t = Local.timestamp_opt(at, 0).single()?;
        Some(Self {
            year: t.year(),
            month: Some(t.month()),
        })
    }

    /// "December 2026", or "2026".
    pub fn label(self) -> String {
        match self.first_day() {
            Some(d) if self.month.is_some() => d.format("%B %Y").to_string(),
            _ => self.year.to_string(),
        }
    }

    fn first_day(self) -> Option<NaiveDate> {
        NaiveDate::from_ymd_opt(self.year, self.month.unwrap_or(1), 1)
    }

    fn next(self) -> Self {
        let (year, month) = match self.month {
            Some(12) => (self.year + 1, Some(1)),
            Some(m) => (self.year, Some(m + 1)),
            None => (self.year + 1, None),
        };
        Self { year, month }
    }

    pub fn before(self) -> Self {
        let (year, month) = match self.month {
            Some(1) => (self.year - 1, Some(12)),
            Some(m) => (self.year, Some(m - 1)),
            None => (self.year - 1, None),
        };
        Self { year, month }
    }

    /// From its first second to the next one's, in local time.
    fn span(self) -> (i64, i64) {
        let start = |p: Self| p.first_day().and_then(day_starts).unwrap_or(0);
        (start(self), start(self.next()))
    }
}

/// The Unix time a day starts here. Where clocks change at midnight (Cairo,
/// Havana), one day of the year starts at one.
pub(super) fn day_starts(day: chrono::NaiveDate) -> Option<i64> {
    let midnight = day.and_hms_opt(0, 0, 0)?;
    let local = |t| Local.from_local_datetime(&t).earliest();
    let first = local(midnight).or_else(|| local(midnight + chrono::Duration::hours(1)))?;
    Some(first.timestamp())
}

/// How much was listened to in a period.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PeriodRow {
    pub period: Period,
    pub plays: i64,
    /// The length of all of them, of the songs that are still here.
    pub time: Duration,
}

/// A period, looked at closely. Songs, albums and artists have how often
/// they were played in it as their play count.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub total: PeriodRow,
    /// Different songs.
    pub songs: usize,
    /// The ones that were played for the first time.
    pub first_time: usize,
    /// Plays of songs that aren't in the library any more.
    pub gone: i64,
    /// The day with the most plays, and how many.
    pub busiest: Option<(NaiveDate, i64)>,
    pub top_songs: Vec<TrackRow>,
    pub top_albums: Vec<AlbumRow>,
    pub top_artists: Vec<ArtistRow>,
}

impl Library {
    /// Each month and year with plays in it, the latest first. A year comes
    /// before its months.
    pub fn listening_periods(&self) -> Result<Vec<PeriodRow>> {
        let mut st = self
            .conn
            .prepare_cached("SELECT song, played_at FROM plays ORDER BY played_at DESC")?;
        let mut rows = st.query([])?;
        let mut lengths: HashMap<Vec<u8>, Duration> = HashMap::new();
        let mut out: Vec<PeriodRow> = Vec::new();
        // Where the last one's month and year are in `out`, and when that
        // month started: the plays come in order, so most are in it too.
        let (mut month, mut year, mut since) = (0, 0, i64::MAX);
        while let Some(r) = rows.next()? {
            let (song, at): (Vec<u8>, i64) = (r.get(0)?, r.get(1)?);
            if at < since {
                let Some(p) = Period::month_of(at) else {
                    continue;
                };
                since = p.span().0;
                let empty = |period| PeriodRow {
                    period,
                    plays: 0,
                    time: Duration::ZERO,
                };
                if out.get(year).is_none_or(|y| y.period.year != p.year) {
                    year = out.len();
                    out.push(empty(Period { month: None, ..p }));
                }
                month = out.len();
                out.push(empty(p));
            }
            let time = match lengths.get(&song) {
                Some(t) => *t,
                None => {
                    let t = self.length_of(&song)?;
                    lengths.insert(song, t);
                    t
                }
            };
            for i in [month, year] {
                out[i].plays += 1;
                out[i].time += time;
            }
        }
        Ok(out)
    }

    /// How long a song is. Nothing for one that isn't here any more.
    fn length_of(&self, uri: &[u8]) -> Result<Duration> {
        let ms: Option<i64> = match uri.strip_prefix(b"file:") {
            Some(path) => self
                .conn
                .prepare_cached("SELECT duration_ms FROM tracks WHERE path = ?1")?
                .query_row([path], |r| r.get(0))
                .optional()?
                .flatten(),
            None => {
                return Ok(self
                    .track_by_uri(uri)?
                    .and_then(|t| t.duration)
                    .unwrap_or_default());
            }
        };
        Ok(Duration::from_millis(ms.unwrap_or(0).max(0) as u64))
    }

    /// The songs played in a period, with how often as their play count,
    /// the most played first; and how many plays were of songs that aren't
    /// here any more.
    fn songs_played(&self, p: Period) -> Result<(Vec<TrackRow>, i64)> {
        let (from, to) = p.span();
        let mut st = self.conn.prepare_cached(
            "SELECT song, COUNT(*) FROM plays WHERE played_at >= ?1 AND played_at < ?2 \
             GROUP BY song ORDER BY COUNT(*) DESC, MAX(played_at) DESC",
        )?;
        let rows: Vec<(Vec<u8>, i64)> = st
            .query_map([from, to], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let (mut songs, mut gone) = (Vec::with_capacity(rows.len()), 0);
        for (uri, plays) in rows {
            match self.track_by_uri(&uri)? {
                Some(mut t) => {
                    t.play_count = plays;
                    songs.push(t);
                }
                None => gone += plays,
            }
        }
        Ok((songs, gone))
    }

    /// Everything played in a period, the most played first.
    pub fn period_tracks(&self, p: Period) -> Result<Vec<TrackRow>> {
        Ok(self.songs_played(p)?.0)
    }

    pub fn listening_summary(&self, p: Period, mode: ArtistMode) -> Result<Summary> {
        let (songs, gone) = self.songs_played(p)?;
        let time = songs
            .iter()
            .map(|t| t.duration.unwrap_or_default() * t.play_count as u32)
            .sum();
        Ok(Summary {
            total: PeriodRow {
                period: p,
                plays: songs.iter().map(|t| t.play_count).sum::<i64>() + gone,
                time,
            },
            songs: songs.len(),
            first_time: self.first_plays(p)?,
            gone,
            busiest: self.busiest_day(p)?,
            top_albums: self.albums_of(&songs)?,
            top_artists: self.artists_of(&songs, mode)?,
            top_songs: songs.into_iter().take(TOP).collect(),
        })
    }

    /// How long was listened to in a period, to hold another against.
    pub fn listened_in(&self, p: Period) -> Result<Duration> {
        let songs = self.songs_played(p)?.0;
        Ok(songs
            .iter()
            .map(|t| t.duration.unwrap_or_default() * t.play_count as u32)
            .sum())
    }

    fn first_plays(&self, p: Period) -> Result<usize> {
        let (from, to) = p.span();
        let mut st = self.conn.prepare_cached(
            "SELECT song FROM plays GROUP BY song HAVING MIN(played_at) >= ?1 \
             AND MIN(played_at) < ?2",
        )?;
        let songs: Vec<Vec<u8>> = st
            .query_map(params![from, to], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut n = 0;
        for uri in &songs {
            n += usize::from(self.is_here(uri)?);
        }
        Ok(n)
    }

    fn is_here(&self, uri: &[u8]) -> Result<bool> {
        match uri.strip_prefix(b"file:") {
            Some(p) => {
                let p = bytes_path(p.to_vec());
                super::scan::is_indexed(&self.conn, &p)
            }
            None => Ok(self.track_by_uri(uri)?.is_some()),
        }
    }

    fn busiest_day(&self, p: Period) -> Result<Option<(NaiveDate, i64)>> {
        let (from, to) = p.span();
        let mut st = self.conn.prepare_cached(
            "SELECT played_at FROM plays WHERE played_at >= ?1 AND played_at < ?2",
        )?;
        let at: Vec<i64> = st
            .query_map([from, to], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let days = at
            .into_iter()
            .filter_map(|t| Some((Local.timestamp_opt(t, 0).single()?.date_naive(), 1)));
        Ok(add_up(days).into_iter().next())
    }

    fn albums_of(&self, songs: &[TrackRow]) -> Result<Vec<AlbumRow>> {
        let mut out = Vec::new();
        for (key, plays) in add_up(songs.iter().map(|t| (t.album_key.as_str(), t.play_count))) {
            // Songs that say no album are kept by their folder's name.
            if out.len() < TOP
                && let Some(mut a) = self.album(key)?
            {
                a.play_count = plays;
                out.push(a);
            }
        }
        Ok(out)
    }

    /// Artists, grouped the way the Artists view does.
    fn artists_of(&self, songs: &[TrackRow], mode: ArtistMode) -> Result<Vec<ArtistRow>> {
        let mut album_artist: HashMap<&str, Option<String>> = HashMap::new();
        let mut names: Vec<(String, i64)> = Vec::new();
        for t in songs {
            let name = match mode {
                ArtistMode::TrackArtist => t.artist.clone(),
                ArtistMode::AlbumArtist => match album_artist.get(t.album_key.as_str()) {
                    Some(a) => a.clone(),
                    None => {
                        let a = self.album(&t.album_key)?.map(|a| a.artist);
                        album_artist.insert(&t.album_key, a.clone());
                        a
                    }
                },
            };
            names.extend(name.map(|n| (n, t.play_count)));
        }
        // "bjork" and "Bjork" are one, by the name of the most played song.
        let mut spelled: HashMap<String, &str> = HashMap::new();
        for (n, _) in &names {
            spelled.entry(n.to_lowercase()).or_insert(n);
        }
        let mut out = Vec::new();
        let by_name = add_up(names.iter().map(|(n, plays)| (n.to_lowercase(), *plays)));
        for (key, plays) in by_name.into_iter().take(TOP) {
            let name = spelled[&key].to_string();
            let albums = self.artist_albums(&name, mode)?;
            out.push(ArtistRow {
                albums: albums.len() as i64,
                tracks: albums.iter().map(|a| a.track_count).sum(),
                plays,
                name,
            });
        }
        Ok(out)
    }
}

/// The plays of each, the most first. Among equals, the first one is first.
fn add_up<K: Hash + Eq + Clone>(all: impl Iterator<Item = (K, i64)>) -> Vec<(K, i64)> {
    let mut at: HashMap<K, usize> = HashMap::new();
    let mut out: Vec<(K, i64)> = Vec::new();
    for (k, n) in all {
        match at.get(&k) {
            Some(i) => out[*i].1 += n,
            None => {
                at.insert(k.clone(), out.len());
                out.push((k, n));
            }
        }
    }
    out.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i32, m: u32, d: u32) -> i64 {
        let day = NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let noon = day.and_hms_opt(12, 0, 0).unwrap();
        Local
            .from_local_datetime(&noon)
            .earliest()
            .unwrap()
            .timestamp()
    }

    /// Two albums by two artists, three minutes a song.
    fn library() -> Library {
        let lib = Library::open_in_memory().unwrap();
        lib.conn
            .execute(
                "INSERT INTO sources (kind, root) VALUES ('local', '/m')",
                [],
            )
            .unwrap();
        for (path, artist, album) in [
            ("/m/a1", "Björk", "Post"),
            ("/m/a2", "björk", "Post"),
            ("/m/b1", "Can", "Future Days"),
        ] {
            lib.conn
                .execute(
                    "INSERT INTO tracks (source_id, path, dir, filename, mtime, size, title, \
                       artist, album, album_key, duration_ms, added_at) \
                     VALUES (1, CAST(?1 AS BLOB), CAST('/m' AS BLOB), ?1, 0, 0, ?1, ?2, ?3, ?3, \
                       180000, 0)",
                    params![path, artist, album],
                )
                .unwrap();
        }
        let keys = ["Post", "Future Days"].map(String::from).into();
        super::super::scan::rebuild_albums(&lib.conn, &keys).unwrap();
        lib
    }

    fn play(lib: &Library, path: &str, when: i64) {
        let uri = super::super::file_uri(std::path::Path::new(path));
        lib.log_play(&uri, when).unwrap();
    }

    fn month(year: i32, m: u32) -> Period {
        Period {
            year,
            month: Some(m),
        }
    }

    #[test]
    fn months_come_latest_first_under_their_year() {
        let lib = library();
        play(&lib, "/m/a1", at(2025, 12, 31));
        play(&lib, "/m/a1", at(2026, 1, 1));
        play(&lib, "/m/b1", at(2026, 3, 9));
        play(&lib, "/m/b1", at(2026, 3, 10));
        let rows = lib.listening_periods().unwrap();
        let got: Vec<(String, i64, u64)> = rows
            .iter()
            .map(|r| (r.period.label(), r.plays, r.time.as_secs() / 60))
            .collect();
        let want = [
            ("2026", 3, 9),
            ("March 2026", 2, 6),
            ("January 2026", 1, 3),
            ("2025", 1, 3),
            ("December 2025", 1, 3),
        ];
        assert_eq!(got, want.map(|(l, n, m)| (l.to_string(), n, m)));
    }

    #[test]
    fn a_summary_counts_only_its_own_month() {
        let lib = library();
        play(&lib, "/m/a1", at(2026, 2, 28));
        for d in [1, 2, 2] {
            play(&lib, "/m/a1", at(2026, 3, d));
        }
        play(&lib, "/m/a2", at(2026, 3, 2));
        play(&lib, "/m/b1", at(2026, 3, 31));
        play(&lib, "/m/gone", at(2026, 3, 31));
        let s = lib
            .listening_summary(month(2026, 3), ArtistMode::TrackArtist)
            .unwrap();
        assert_eq!((s.total.plays, s.gone), (6, 1));
        assert_eq!(s.total.time, Duration::from_secs(15 * 60));
        assert_eq!((s.songs, s.first_time), (3, 2));
        assert_eq!(s.busiest.unwrap().1, 3);
        assert_eq!(s.top_songs[0].play_count, 3);
        assert_eq!(s.top_albums[0].name, "Post");
        assert_eq!(s.top_albums[0].play_count, 4);
        // One artist, however it's spelled.
        let artists: Vec<_> = s.top_artists.iter().map(|a| (&*a.name, a.plays)).collect();
        assert_eq!(artists, [("Björk", 4), ("Can", 1)]);
        assert_eq!(
            lib.listened_in(month(2026, 3).before()).unwrap(),
            Duration::from_secs(180)
        );
    }

    #[test]
    fn a_year_has_all_its_months() {
        let lib = library();
        play(&lib, "/m/a1", at(2026, 1, 1));
        play(&lib, "/m/b1", at(2026, 12, 31));
        play(&lib, "/m/b1", at(2027, 1, 1));
        let year = Period {
            year: 2026,
            month: None,
        };
        let s = lib
            .listening_summary(year, ArtistMode::AlbumArtist)
            .unwrap();
        assert_eq!((s.total.plays, s.songs), (2, 2));
    }

    #[test]
    fn the_month_before_january_is_december() {
        assert_eq!(month(2026, 1).before(), month(2025, 12));
        assert_eq!(month(2025, 12).next(), month(2026, 1));
    }
}
