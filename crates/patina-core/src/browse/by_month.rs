//! By month: the months and years you listened in, and what one of them
//! was like.

use std::time::Duration;

use super::{Item, fmt_length};
use crate::library::summary::{Period, PeriodRow, Summary};
use crate::library::{ArtistMode, Library, Result};

pub(super) fn periods(lib: &Library) -> Result<Vec<Item>> {
    Ok(lib
        .listening_periods()?
        .into_iter()
        .map(Item::Period)
        .collect())
}

pub(super) fn summary(lib: &Library, p: Period, mode: ArtistMode) -> Result<Vec<Item>> {
    let s = lib.listening_summary(p, mode)?;
    if s.total.plays == 0 {
        return Ok(Vec::new());
    }
    let before = lib.listened_in(p.before())?;
    let mut items = numbers(&s, before);
    let mut list = |name: &'static str, rows: Vec<Item>| {
        if !rows.is_empty() {
            items.push(Item::Header(name.into()));
            items.extend(rows);
        }
    };
    list("Songs", s.top_songs.into_iter().map(Item::Track).collect());
    list(
        "Albums",
        s.top_albums.into_iter().map(Item::Album).collect(),
    );
    list(
        "Artists",
        s.top_artists.into_iter().map(Item::Artist).collect(),
    );
    Ok(items)
}

/// The lines above the lists.
fn numbers(s: &Summary, before: Duration) -> Vec<Item> {
    let mut out = Vec::new();
    let mut line = |label: &str, value: String| {
        out.push(Item::Info {
            label: label.into(),
            value,
        });
    };
    let mut listened = fmt_length(s.total.time);
    if let Some(more) = against(s.total.time, before) {
        listened = format!("{listened}, {more} {}", s.total.period.before().label());
    }
    line("Listened", listened);
    let gone = match s.gone {
        0 => String::new(),
        n => format!(", {n} of songs no longer in the library"),
    };
    line("Plays", format!("{}{gone}", s.total.plays));
    let first = match s.first_time {
        // The history starts here, so they all are.
        n if n == s.songs => String::new(),
        n => format!(", {n} of them for the first time"),
    };
    line("Different songs", format!("{}{first}", s.songs));
    if let Some((day, n)) = s.busiest {
        let plays = if n == 1 { "play" } else { "plays" };
        line(
            "Busiest day",
            format!("{} with {n} {plays}", day.format("%A, %-d %B")),
        );
    }
    out
}

/// "3 h 10 min more than", held against the time in the one before.
fn against(time: Duration, before: Duration) -> Option<String> {
    let minute = Duration::from_secs(60);
    if before < minute || time.abs_diff(before) < minute {
        return None;
    }
    let way = if time > before { "more" } else { "less" };
    Some(format!("{} {way} than", fmt_length(time.abs_diff(before))))
}

/// "41 h 12 min", for a period's row.
pub fn time_label(p: &PeriodRow) -> String {
    fmt_length(p.time)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_is_held_against_the_one_before() {
        let min = |m: u64| Duration::from_secs(m * 60);
        assert_eq!(against(min(90), min(30)).unwrap(), "1 h 0 min more than");
        assert_eq!(against(min(5), min(30)).unwrap(), "25 min less than");
        assert_eq!(against(min(5), min(0)), None);
    }
}
