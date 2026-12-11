//! Fitting text to columns: cutting, padding, wrapping, and dates.

use super::*;

/// What's being typed, cut to `cols` columns from the end with a "…" in
/// front when it's longer, so the end and the cursor after it stay in view.
pub(super) fn fit_tail(s: &str, cols: usize) -> String {
    let width = |x: &str| Span::raw(x).width();
    if width(s) <= cols {
        return s.to_string();
    }
    let mut kept = Vec::new();
    let mut used = 1; // the "…"
    for c in s.chars().rev() {
        let cw = width(c.encode_utf8(&mut [0; 4]));
        if used + cw > cols {
            break;
        }
        used += cw;
        kept.push(c);
    }
    kept.reverse();
    format!("…{}", kept.into_iter().collect::<String>())
}

/// Words wrapped to `w` columns.
pub(super) fn textwrap_lines(s: &str, w: usize) -> Vec<String> {
    let w = w.max(10);
    let mut out = Vec::new();
    let mut line = String::new();
    for word in s.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > w {
            out.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

/// "artist" to "Artist".
pub(super) fn capital(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

pub(super) fn pad(s: &str, w: usize) -> String {
    let len = s.chars().count();
    if len >= w {
        s.chars().take(w).collect()
    } else {
        format!("{s}{}", " ".repeat(w - len))
    }
}

pub(super) fn truncate(s: &str, w: usize) -> String {
    if s.chars().count() <= w {
        s.to_string()
    } else if w <= 1 {
        s.chars().take(w).collect()
    } else {
        let mut out: String = s.chars().take(w - 1).collect();
        out.push('…');
        out
    }
}

pub(super) fn chrono_date(ts: i64) -> Option<String> {
    let days = ts.div_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm),
    // to avoid pulling a date crate into the TUI for one column.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        assert_eq!(super::chrono_date(0).unwrap(), "1970-01-01");
        assert_eq!(super::chrono_date(1_791_021_600).unwrap(), "2026-10-03");
    }
}

#[cfg(test)]
mod fit_tests {
    use super::fit_tail;

    #[test]
    fn long_input_shows_its_end() {
        assert_eq!(fit_tail("short", 10), "short");
        assert_eq!(
            fit_tail("/home/user/Music/Playlists/Mix.m3u8", 12),
            "…ts/Mix.m3u8"
        );
        assert_eq!(fit_tail("abc", 0), "…");
        // Wide characters count as two columns.
        assert_eq!(fit_tail("曲曲曲曲", 5), "…曲曲");
    }
}
