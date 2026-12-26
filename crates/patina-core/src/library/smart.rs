//! Smart playlists: a saved query over the library, run again every time
//! the playlist opens, so it's never out of date.
//!
//! The query is a line of text, the same in the TUI, the desktop and the
//! phone:
//!
//! ```text
//! rating >= 4 and genre is "blues rock"
//! played > 180d                      not played in six months (or never)
//! added < 30d sort by added          added in the last 30 days, newest first
//! artist contains nirvana and not album contains live
//! lossless and rate > 48k sort by random limit 100
//! ```
//!
//! Clauses are `field op value`. `and` is implied between clauses, `or`
//! and parentheses group them, `not` turns one round. A trailing
//! `sort by <key> [asc|desc]` and `limit <n>` shape the result.

use std::fmt;

mod parse;
mod sql;

pub use parse::*;
use sql::*;

pub mod form;

use rusqlite::params;
use rusqlite::types::Value;

use super::tags::normalize_genre;
use super::{Library, Result, TrackRow, now_secs, subtree_range};

/// The help line both frontends show next to the query box.
pub const HELP: &str = "Fields: title, artist, albumartist, album, genre, composer, grouping, category, comment, \
year, bpm, rating, albumrating, plays, played, added, modified, length, track, disc, format, rate, bits, bitrate, \
channels, size, lossless, folder, source. \
Example: rating >= 4 and genre is \"blues rock\" and played > 180d sort by random limit 100";

/// Examples, for an empty query box.
pub const EXAMPLES: &[(&str, &str)] = &[
    ("rating >= 4", "four and five star songs"),
    ("played > 180d", "not played in six months, or never"),
    (
        "added < 30d sort by added",
        "added in the last 30 days, newest first",
    ),
    (
        "genre is \"blues rock\" and year 1965-1975",
        "a genre in a span of years",
    ),
    (
        "plays = 0 and lossless",
        "lossless songs you haven't played yet",
    ),
    ("sort by random limit 50", "50 random songs"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Title,
    Artist,
    AlbumArtist,
    Album,
    Genre,
    Year,
    Rating,
    AlbumRating,
    Plays,
    Played,
    Added,
    Length,
    Format,
    Rate,
    Bits,
    Lossless,
    Folder,
    Source,
    Bpm,
    Composer,
    Grouping,
    Category,
    Comment,
    TrackNo,
    DiscNo,
    Bitrate,
    /// In MB.
    Size,
    Channels,
    /// When the file last changed on disk.
    Modified,
}

impl Field {
    fn parse(w: &str) -> Option<Self> {
        Some(match w {
            "title" | "name" | "song" => Field::Title,
            "artist" => Field::Artist,
            "albumartist" | "album_artist" | "album-artist" => Field::AlbumArtist,
            "album" => Field::Album,
            "genre" => Field::Genre,
            "year" => Field::Year,
            "rating" | "stars" => Field::Rating,
            "albumrating" | "album_rating" | "album-rating" => Field::AlbumRating,
            "plays" | "playcount" | "count" => Field::Plays,
            "played" | "lastplayed" | "last_played" => Field::Played,
            "added" => Field::Added,
            "length" | "duration" | "time" => Field::Length,
            "format" | "codec" => Field::Format,
            "rate" | "samplerate" | "sample_rate" => Field::Rate,
            "bits" | "depth" => Field::Bits,
            "lossless" => Field::Lossless,
            "folder" | "path" | "in" => Field::Folder,
            "source" | "server" => Field::Source,
            "bpm" | "tempo" => Field::Bpm,
            "composer" => Field::Composer,
            "grouping" | "group" => Field::Grouping,
            "category" => Field::Category,
            "comment" | "comments" => Field::Comment,
            "track" | "trackno" | "track_no" | "tracknumber" => Field::TrackNo,
            "disc" | "disk" | "discno" | "disc_no" | "discnumber" => Field::DiscNo,
            "bitrate" | "kbps" => Field::Bitrate,
            "size" | "filesize" => Field::Size,
            "channels" => Field::Channels,
            "modified" | "changed" | "mtime" => Field::Modified,
            _ => return None,
        })
    }

    fn kind(self) -> Kind {
        match self {
            Field::Title
            | Field::Artist
            | Field::AlbumArtist
            | Field::Album
            | Field::Format
            | Field::Composer
            | Field::Grouping
            | Field::Category
            | Field::Comment => Kind::Text,
            Field::Genre => Kind::Genre,
            Field::Year
            | Field::Rating
            | Field::AlbumRating
            | Field::Plays
            | Field::Length
            | Field::Rate
            | Field::Bits
            | Field::Bpm
            | Field::TrackNo
            | Field::DiscNo
            | Field::Bitrate
            | Field::Size
            | Field::Channels => Kind::Number,
            Field::Played | Field::Added | Field::Modified => Kind::Time,
            Field::Lossless => Kind::Bool,
            Field::Folder => Kind::Folder,
            Field::Source => Kind::Source,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Field::Title => "title",
            Field::Artist => "artist",
            Field::AlbumArtist => "albumartist",
            Field::Album => "album",
            Field::Genre => "genre",
            Field::Year => "year",
            Field::Rating => "rating",
            Field::AlbumRating => "albumrating",
            Field::Plays => "plays",
            Field::Played => "played",
            Field::Added => "added",
            Field::Length => "length",
            Field::Format => "format",
            Field::Rate => "rate",
            Field::Bits => "bits",
            Field::Lossless => "lossless",
            Field::Folder => "folder",
            Field::Source => "source",
            Field::Bpm => "bpm",
            Field::Composer => "composer",
            Field::Grouping => "grouping",
            Field::Category => "category",
            Field::Comment => "comment",
            Field::TrackNo => "track",
            Field::DiscNo => "disc",
            Field::Bitrate => "bitrate",
            Field::Size => "size",
            Field::Channels => "channels",
            Field::Modified => "modified",
        }
    }

    /// The SQL for the field's value, on a row of `tracks`.
    fn column(self) -> &'static str {
        match self {
            Field::Title => "COALESCE(title, filename)",
            Field::Artist => "COALESCE(artist, '')",
            Field::AlbumArtist => "COALESCE(album_artist, artist, '')",
            Field::Album => "COALESCE(album, '')",
            Field::Format => "COALESCE(codec, '')",
            Field::Year => "year",
            Field::Rating => {
                "COALESCE((SELECT stars FROM song_ratings sr WHERE sr.path = tracks.path), 0)"
            }
            Field::AlbumRating => {
                "COALESCE((SELECT stars FROM album_ratings ar WHERE ar.key = tracks.album_key), 0)"
            }
            Field::Plays => "play_count",
            Field::Played => "last_played",
            Field::Added => "added_at",
            Field::Length => "(duration_ms / 1000)",
            Field::Rate => "sample_rate",
            Field::Bits => "bits",
            Field::Lossless => "lossless",
            Field::Bpm => "bpm",
            Field::Composer => "COALESCE(composer, '')",
            Field::Grouping => "COALESCE(grouping, '')",
            Field::Category => "COALESCE(category, '')",
            Field::Comment => "COALESCE(comment, '')",
            Field::TrackNo => "track_no",
            Field::DiscNo => "disc_no",
            Field::Bitrate => "kbps",
            Field::Size => "(size / 1048576)",
            Field::Channels => "channels",
            // A file not looked at since an update (0) counts as unknown.
            Field::Modified => "NULLIF(mtime, 0)",
            Field::Genre | Field::Folder | Field::Source => "",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Genre,
    Number,
    Time,
    Bool,
    Folder,
    Source,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Is,
    IsNot,
    Contains,
    Starts,
    Ends,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    And(Vec<Expr>),
    Or(Vec<Expr>),
    Not(Box<Expr>),
    Cond {
        field: Field,
        op: Op,
        value: String,
    },
    /// `played never`
    Never(Field),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    Album,
    Title,
    Artist,
    Year,
    Added,
    Played,
    Plays,
    Rating,
    Length,
    Random,
}

impl SortKey {
    fn parse(w: &str) -> Option<Self> {
        Some(match w {
            "album" => SortKey::Album,
            "title" | "name" => SortKey::Title,
            "artist" => SortKey::Artist,
            "year" => SortKey::Year,
            "added" => SortKey::Added,
            "played" | "lastplayed" => SortKey::Played,
            "plays" | "playcount" => SortKey::Plays,
            "rating" | "stars" => SortKey::Rating,
            "length" | "duration" => SortKey::Length,
            "random" | "shuffle" => SortKey::Random,
            _ => return None,
        })
    }

    /// Newest, most and highest first, unless asked otherwise.
    fn desc_by_default(self) -> bool {
        matches!(
            self,
            SortKey::Added | SortKey::Played | SortKey::Plays | SortKey::Rating
        )
    }

    fn order_by(self, desc: bool) -> String {
        let d = if desc { " DESC" } else { "" };
        let album = "album_key, disc_no, track_no, filename";
        match self {
            SortKey::Album => {
                format!("COALESCE(album_artist, artist) COLLATE NOCASE{d}, year, {album}")
            }
            SortKey::Title => format!("COALESCE(title, filename) COLLATE NOCASE{d}"),
            SortKey::Artist => format!("artist IS NULL, artist COLLATE NOCASE{d}, year, {album}"),
            SortKey::Year => format!("year IS NULL, year{d}, {album}"),
            SortKey::Added => format!("added_at{d}, {album}"),
            SortKey::Played => format!("last_played IS NULL, last_played{d}"),
            SortKey::Plays => format!("play_count{d}, last_played DESC"),
            SortKey::Rating => format!("{}{d}, {album}", Field::Rating.column()),
            SortKey::Length => format!("duration_ms{d}"),
            // Shuffled in Rust, with a seed that holds still while the app
            // runs, so the list doesn't reshuffle under you.
            SortKey::Random => "id".into(),
        }
    }
}

/// How much a smart playlist holds at most: songs, or as many as fit in
/// a length of time or a size, taken in the playlist's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    Songs(u32),
    Minutes(u32),
    Hours(u32),
    Mb(u32),
    Gb(u32),
}

impl Limit {
    /// As the query writes it: "100", "90 minutes", "4 gb".
    pub fn text(self) -> String {
        match self {
            Limit::Songs(n) => n.to_string(),
            Limit::Minutes(n) => format!("{n} minutes"),
            Limit::Hours(n) => format!("{n} hours"),
            Limit::Mb(n) => format!("{n} mb"),
            Limit::Gb(n) => format!("{n} gb"),
        }
    }

    pub fn count(self) -> u32 {
        match self {
            Limit::Songs(n) | Limit::Minutes(n) | Limit::Hours(n) | Limit::Mb(n) | Limit::Gb(n) => {
                n
            }
        }
    }

    /// The most of a song's length (seconds) or size (bytes) it holds,
    /// for the kinds that aren't counted in songs.
    fn budget(self) -> Option<(bool, u64)> {
        match self {
            Limit::Songs(_) => None,
            Limit::Minutes(n) => Some((true, u64::from(n) * 60)),
            Limit::Hours(n) => Some((true, u64::from(n) * 3600)),
            Limit::Mb(n) => Some((false, u64::from(n) << 20)),
            Limit::Gb(n) => Some((false, u64::from(n) << 30)),
        }
    }

    fn unit(w: &str) -> Option<fn(u32) -> Limit> {
        Some(match w {
            "" | "songs" | "song" | "items" | "item" | "tracks" | "track" => Limit::Songs,
            "minutes" | "minute" | "min" | "mins" | "m" => Limit::Minutes,
            "hours" | "hour" | "h" | "hr" | "hrs" => Limit::Hours,
            "mb" | "megabytes" => Limit::Mb,
            "gb" | "gigabytes" => Limit::Gb,
            _ => return None,
        })
    }
}

/// A parsed query.
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    pub expr: Option<Expr>,
    /// Songs to leave out, from the second box: any song these rules are
    /// true for goes, whatever the first box says.
    pub exclude: Option<Expr>,
    pub sort: Option<(SortKey, bool)>,
    pub limit: Option<Limit>,
}

impl Query {
    /// Why rules that match nothing might be asking for the wrong thing:
    /// two `is` rules on one field joined by `and`, like `genre is grunge
    /// and genre is post-grunge`. That asks for songs that are both at
    /// once, which reads like "either" but isn't. Says so, with the `or`
    /// that was likely meant. None when there's no such pair.
    pub fn both_hint(&self) -> Option<String> {
        fn find(e: &Expr) -> Option<(Field, String, String)> {
            match e {
                Expr::And(xs) => {
                    let is: Vec<(Field, &String)> = xs
                        .iter()
                        .filter_map(|x| match x {
                            Expr::Cond {
                                field,
                                op: Op::Is,
                                value,
                            } => Some((*field, value)),
                            _ => None,
                        })
                        .collect();
                    for (i, (f, a)) in is.iter().enumerate() {
                        if let Some((_, b)) = is[i + 1..]
                            .iter()
                            .find(|(g, b)| g == f && !b.eq_ignore_ascii_case(a))
                        {
                            return Some((*f, (*a).clone(), (*b).clone()));
                        }
                    }
                    xs.iter().find_map(find)
                }
                Expr::Or(xs) => xs.iter().find_map(find),
                Expr::Not(x) => find(x),
                _ => None,
            }
        }
        let (field, a, b) = find(self.expr.as_ref()?)?;
        let q = |v: &str| {
            if v.contains(char::is_whitespace) {
                format!("\"{v}\"")
            } else {
                v.to_string()
            }
        };
        let name = field.name();
        let either = format!("{name} is {} or {name} is {}", q(&a), q(&b));
        Some(if field == Field::Genre {
            format!(
                "\"and\" means a song tagged with both genres, and none are. For songs in either, use or: {either}"
            )
        } else {
            format!(
                "\"and\" means a song whose {name} is both at once, which can't be. For either, use or: {either}"
            )
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError(pub String);

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ParseError {}

/// A smart playlist, as Playlists lists it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SmartRow {
    pub id: i64,
    pub name: String,
    pub query: String,
    /// The songs-to-leave-out rules, empty when there are none.
    pub exclude: String,
    /// Songs it matches right now.
    pub items: i64,
}

/// The seed for random order, fixed while the app runs.
fn seed() -> u64 {
    use std::sync::OnceLock;
    static SEED: OnceLock<u64> = OnceLock::new();
    *SEED.get_or_init(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9_7f4a_7c15)
            | 1
    })
}

fn shuffle<T>(v: &mut [T], mut s: u64) {
    for i in (1..v.len()).rev() {
        // xorshift64
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        v.swap(i, (s % (i as u64 + 1)) as usize);
    }
}

impl SmartRow {
    /// Both boxes on one line, for a list: "genre is pop · leaving out
    /// artist is beatles".
    pub fn rules(&self) -> String {
        if self.exclude.trim().is_empty() {
            self.query.clone()
        } else if self.query.trim().is_empty() {
            format!("everything · leaving out {}", self.exclude)
        } else {
            format!("{} · leaving out {}", self.query, self.exclude)
        }
    }
}

impl Library {
    fn smart_sql(&self, q: &Query) -> (String, Vec<Value>) {
        let mut sql = Sql {
            args: Vec::new(),
            now: now_secs(),
        };
        let mut clause = where_clause(&mut sql, q);
        let (key, desc) = q.sort.unwrap_or((SortKey::Album, false));
        clause.push_str(&format!(" ORDER BY {}", key.order_by(desc)));
        if key != SortKey::Random
            && let Some(Limit::Songs(n)) = q.limit
        {
            clause.push_str(&format!(" LIMIT {n}"));
        }
        (clause, sql.args)
    }

    /// The songs a query matches, in its order.
    pub fn query_tracks(&self, q: &Query, salt: i64) -> Result<Vec<TrackRow>> {
        let (clause, args) = self.smart_sql(q);
        let mut rows = self.scoped_where(&clause, rusqlite::params_from_iter(args))?;
        if q.sort.is_some_and(|(k, _)| k == SortKey::Random) {
            shuffle(
                &mut rows,
                seed() ^ (salt as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15),
            );
            if let Some(Limit::Songs(n)) = q.limit {
                rows.truncate(n as usize);
            }
        }
        // As many as fit in the time or size, in the playlist's order.
        if let Some((by_time, budget)) = q.limit.and_then(Limit::budget) {
            let mut used = 0u64;
            let mut keep = 0;
            for r in &rows {
                let cost = if by_time {
                    r.duration.map_or(0, |d| d.as_secs())
                } else {
                    r.size
                };
                if used + cost > budget {
                    break;
                }
                used += cost;
                keep += 1;
            }
            rows.truncate(keep);
        }
        Ok(rows)
    }

    /// How many songs a query matches, with its limit.
    pub fn query_count(&self, q: &Query) -> Result<i64> {
        let mut sql = Sql {
            args: Vec::new(),
            now: now_secs(),
        };
        let clause = where_clause(&mut sql, q);
        let n: i64 = self.conn.query_row(
            &format!("SELECT COUNT(*) FROM {} {clause}", self.tracks_t()),
            rusqlite::params_from_iter(sql.args),
            |r| r.get(0),
        )?;
        Ok(match q.limit {
            Some(Limit::Songs(l)) => n.min(l as i64),
            // Time and size: only counting them out says how many fit.
            Some(_) => self.query_tracks(q, 0)?.len() as i64,
            None => n,
        })
    }

    pub fn smart_playlists(&self) -> Result<Vec<SmartRow>> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, name, query, exclude FROM smart_playlists ORDER BY name COLLATE NOCASE, id",
        )?;
        let rows: Vec<(i64, String, String, String)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut out = Vec::with_capacity(rows.len());
        for (id, name, query, exclude) in rows {
            let items = match parse_with(&query, &exclude) {
                Ok(q) => self.query_count(&q)?,
                Err(_) => 0,
            };
            out.push(SmartRow {
                id,
                name,
                query,
                exclude,
                items,
            });
        }
        Ok(out)
    }

    pub fn smart_playlist(&self, id: i64) -> Result<Option<SmartRow>> {
        Ok(self.smart_playlists()?.into_iter().find(|s| s.id == id))
    }

    /// The songs a saved smart playlist matches right now.
    pub fn smart_tracks(&self, id: i64) -> Result<Vec<TrackRow>> {
        let Some((text, exclude)) = self
            .conn
            .query_row(
                "SELECT query, exclude FROM smart_playlists WHERE id = ?1",
                [id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .ok()
        else {
            return Ok(Vec::new());
        };
        match parse_with(&text, &exclude) {
            Ok(q) => self.query_tracks(&q, id),
            Err(_) => Ok(Vec::new()),
        }
    }

    /// Save a new smart playlist: its rules, and the rules for songs to
    /// leave out (empty for none). Both are checked first; a bad one comes
    /// back as the error, and nothing is saved.
    pub fn create_smart(
        &self,
        name: &str,
        query: &str,
        exclude: &str,
    ) -> std::result::Result<i64, SmartError> {
        parse_with(query, exclude)?;
        let now = now_secs();
        self.conn.execute(
            "INSERT INTO smart_playlists (name, query, exclude, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?4)",
            params![name, query.trim(), exclude.trim(), now],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_smart(
        &self,
        id: i64,
        name: &str,
        query: &str,
        exclude: &str,
    ) -> std::result::Result<(), SmartError> {
        parse_with(query, exclude)?;
        self.conn.execute(
            "UPDATE smart_playlists SET name = ?2, query = ?3, exclude = ?4, updated_at = ?5 \
             WHERE id = ?1",
            params![id, name, query.trim(), exclude.trim(), now_secs()],
        )?;
        Ok(())
    }

    pub fn delete_smart(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM smart_playlists WHERE id = ?1", [id])?;
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SmartError {
    #[error("{0}")]
    Query(#[from] ParseError),
    #[error("library database: {0}")]
    Db(#[from] rusqlite::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_examples() {
        for (q, _) in EXAMPLES {
            parse(q).unwrap_or_else(|e| panic!("{q}: {e}"));
        }
        parse("").unwrap();
        parse("album artist is \"The Band\" or (artist ~ nirvana and not album ~ live)").unwrap();
        parse("played never").unwrap();
        parse("never played").unwrap();
        parse("lossy sort by plays limit 5").unwrap();
        parse("length > 4:30 rate >= 96k bits = 24").unwrap();
        parse("bpm 120-130 and composer contains bach and grouping is \"Side A\"").unwrap();
        parse("category is jazz or comment contains live").unwrap();
        parse("track <= 3 and disc = 1 and bitrate >= 256 and size < 20 and channels = 2").unwrap();
        parse("modified < 30d").unwrap();
    }

    #[test]
    fn and_binds_tighter_than_or() {
        let q = parse("rating 5 or rating 4 and plays 0").unwrap();
        assert!(matches!(q.expr, Some(Expr::Or(ref v)) if v.len() == 2));
    }

    #[test]
    fn sort_and_limit() {
        let q = parse("sort by added limit 20").unwrap();
        assert_eq!(q.expr, None);
        assert_eq!(q.sort, Some((SortKey::Added, true)));
        assert_eq!(q.limit, Some(Limit::Songs(20)));
        for (text, want) in [
            ("limit 90 minutes", Limit::Minutes(90)),
            ("limit 2 hours", Limit::Hours(2)),
            ("limit 700 MB", Limit::Mb(700)),
            ("limit 4gb", Limit::Gb(4)),
            ("limit 25 songs", Limit::Songs(25)),
        ] {
            assert_eq!(parse(text).unwrap().limit, Some(want), "{text}");
            assert_eq!(
                parse(&format!("limit {}", want.text())).unwrap().limit,
                Some(want)
            );
        }
        let q = parse("sort by year asc").unwrap();
        assert_eq!(q.sort, Some((SortKey::Year, false)));
    }

    #[test]
    fn bad_queries_say_why() {
        for (q, has) in [
            ("ratting > 3", "don't know the field"),
            ("rating contains 4", "is a number"),
            ("artist > abc", "is text"),
            ("added is 30d", "takes < or >"),
            ("added < soon", "isn't an age"),
            ("artist is \"Nirvana", "isn't closed"),
            ("(rating 5", "isn't closed"),
            ("rating 5)", "no \"(\""),
            ("sort by colour", "can't sort by"),
            ("limit lots", "limit needs"),
            ("limit 5 fortnights", "limit takes"),
            ("length > forever", "isn't a length"),
        ] {
            let e = parse(q).expect_err(q);
            assert!(e.0.contains(has), "{q}: {e}");
        }
    }

    #[test]
    fn units() {
        assert_eq!(number(Field::Length, "4:30"), Some(270));
        assert_eq!(number(Field::Length, "5m"), Some(300));
        assert_eq!(number(Field::Rate, "44.1k"), Some(44100));
        assert_eq!(age("2w"), Some(14 * 86_400));
        assert_eq!(age("6mo"), Some(180 * 86_400));
        assert_eq!(range("1999-1990"), Some((1990, 1999)));
        assert!(date("2024-01-31").is_some());
        assert!(date("2024-13-01").is_none());
        for (v, next) in [
            ("2024", "2025"),
            ("2024-12", "2025-01"),
            ("2024-02-29", "2024-03"),
        ] {
            assert_eq!(period(v).unwrap().1, date(next).unwrap(), "{v}");
        }
    }
}
