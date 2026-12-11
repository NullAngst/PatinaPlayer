//! The letter scrubber down the edge of long A to Z lists.

use super::*;

/// Lists shorter than this get no letter scrubber: a fling covers them.
pub(super) const SCRUB_MIN_ROWS: usize = 40;

/// Where a title files under on the scrubber, as SQLite's NOCASE sorts:
/// 0 for "#" (digits and marks, before the letters), 1 to 26 for a to z,
/// 27 for "…" (letters past ASCII, which sort after z).
pub(super) fn scrub_bucket(s: &str) -> u8 {
    match s.trim_start().chars().next() {
        None => 0,
        Some(c) if c.is_ascii_alphabetic() => (c.to_ascii_lowercase() as u8) - b'a' + 1,
        Some(c) if c.is_ascii() && (c as u8) < b'a' => 0,
        Some(_) => 27,
    }
}

pub(super) const SCRUB_LABELS: [&str; 28] = [
    "#", "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R",
    "S", "T", "U", "V", "W", "X", "Y", "Z", "…",
];

/// The scrubber's letters and the row each one starts at, for a list in
/// A to Z order by one of its columns. Empty when no column is in that
/// order (sorted by year, a playlist's own order) or it has under three
/// letters. A few rows out of order (a server sorting "The" apart, say)
/// are let through: each letter starts where it first comes in order.
pub(super) fn scrub_index(rows: &[Row]) -> (Vec<String>, Vec<i32>) {
    let cols: [fn(&Row) -> &SharedString; 3] = [|r| &r.title, |r| &r.sub, |r| &r.meta];
    for col in cols {
        let mut letters = Vec::new();
        let mut starts = Vec::new();
        let mut top: Option<u8> = None;
        let mut prev: Option<u8> = None;
        let mut out_of_order = 0usize;
        let mut counted = 0usize;
        for (i, r) in rows.iter().enumerate() {
            if !counts_for_columns(r) {
                continue;
            }
            counted += 1;
            let b = scrub_bucket(col(r).as_str());
            if prev.is_some_and(|p| b < p) {
                out_of_order += 1;
            }
            prev = Some(b);
            if top.is_none_or(|t| b > t) {
                top = Some(b);
                letters.push(SCRUB_LABELS[b as usize].to_string());
                starts.push(i as i32);
            }
        }
        if letters.len() >= 3 && out_of_order <= (counted / 50).max(2) {
            return (letters, starts);
        }
    }
    (Vec::new(), Vec::new())
}
