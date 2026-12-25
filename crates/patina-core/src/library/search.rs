//! Searching the library as you type. Accents and capitals don't matter
//! ("bjork" finds Björk), every word has to be found somewhere, and what's
//! called what you typed comes before what only has it in its album or
//! artist.

use std::collections::HashMap;

use icu_normalizer::DecomposingNormalizerBorrowed;

use super::{AlbumRow, ArtistRow, Library, Result, TrackRow};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SearchResults {
    pub artists: Vec<ArtistRow>,
    pub albums: Vec<AlbumRow>,
    pub tracks: Vec<TrackRow>,
}

/// How text is compared: small letters, no accents, and one kind of
/// apostrophe and dash.
pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    plain_into(s, &mut out);
    out
}

fn plain_into(s: &str, out: &mut String) {
    if s.is_ascii() {
        out.push_str(s);
        out.make_ascii_lowercase();
        return;
    }
    // Taken apart, an ö is an o and two dots, and the dots are left out.
    for c in DecomposingNormalizerBorrowed::new_nfkd().normalize_iter(s.chars()) {
        match c {
            '\u{300}'..='\u{36f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' => {}
            // Letters of their own, that people type as these.
            'ø' | 'Ø' => out.push('o'),
            'đ' | 'Đ' | 'ð' | 'Ð' => out.push('d'),
            'ł' | 'Ł' => out.push('l'),
            'ħ' | 'Ħ' => out.push('h'),
            'ı' => out.push('i'),
            'æ' | 'Æ' => out.push_str("ae"),
            'œ' | 'Œ' => out.push_str("oe"),
            'þ' | 'Þ' => out.push_str("th"),
            'ß' | 'ẞ' => out.push_str("ss"),
            '’' | '‘' | 'ʼ' | '`' => out.push('\''),
            '‐'..='―' => out.push('-'),
            c if c.is_ascii() => out.push(c.to_ascii_lowercase()),
            c => out.extend(c.to_lowercase()),
        }
    }
}

/// What was typed, ready to compare with a lot of names.
struct Query {
    whole: String,
    words: Vec<String>,
    /// Kept between names, so looking through a big library doesn't ask
    /// for memory for each one.
    name: String,
    rest: String,
}

impl Query {
    fn new(q: &str) -> Self {
        let words: Vec<String> = plain(q).split_whitespace().map(str::to_string).collect();
        Self {
            whole: words.join(" "),
            words,
            name: String::new(),
            rest: String::new(),
        }
    }

    /// How well something matches: 0 is called just that, higher is worse,
    /// None isn't a match. `rest` is what else about it can hold a word.
    fn rank(&mut self, name: &str, rest: &[&str]) -> Option<u8> {
        self.name.clear();
        plain_into(name, &mut self.name);
        let name = self.name.as_str();
        // Most songs that match do by their title, so what else there is
        // waits until it's needed.
        let mut rest_done = false;
        let mut in_name = 0;
        for w in &self.words {
            if name.contains(w.as_str()) {
                in_name += 1;
                continue;
            }
            if !rest_done {
                self.rest.clear();
                for r in rest {
                    plain_into(r, &mut self.rest);
                    self.rest.push('\n');
                }
                rest_done = true;
            }
            if !self.rest.contains(w.as_str()) {
                return None;
            }
        }
        Some(if name == self.whole {
            0
        } else if name.starts_with(&self.whole) && starts_word(&name[self.whole.len()..]) {
            1
        } else if name.starts_with(&self.whole) {
            2
        } else if self.words.iter().all(|w| has_word(name, w)) {
            3
        } else if in_name == self.words.len() {
            4
        } else if in_name > 0 {
            5
        } else {
            6
        })
    }
}

/// Whether `s` goes on with something other than the same word.
fn starts_word(s: &str) -> bool {
    !s.chars().next().is_some_and(char::is_alphanumeric)
}

/// Whether a word in `name` starts with `w`.
fn has_word(name: &str, w: &str) -> bool {
    name.match_indices(w).any(|(i, _)| {
        !name[..i]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
    })
}

/// The best `limit` of what was found: its rank, its name to put equals in
/// order by, and what it is.
fn best<T>(mut found: Vec<(u8, String, T)>, limit: usize) -> Vec<T> {
    found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    found.truncate(limit);
    found.into_iter().map(|(.., x)| x).collect()
}

impl Library {
    /// Type-ahead search over the local index. Every word has to match
    /// somewhere, so "nirv bleach" finds the album.
    pub fn search(&self, query: &str, limit: usize) -> Result<SearchResults> {
        let mut q = Query::new(query);
        if q.words.is_empty() {
            return Ok(SearchResults::default());
        }
        Ok(SearchResults {
            artists: self.search_artists(&mut q, limit)?,
            albums: self.search_albums(&mut q, limit)?,
            tracks: self.search_tracks(&mut q, limit)?,
        })
    }

    fn search_artists(&self, q: &mut Query, limit: usize) -> Result<Vec<ArtistRow>> {
        let mut found = Vec::new();
        for a in self.artists(super::ArtistMode::AlbumArtist)? {
            if let Some(rank) = q.rank(&a.name, &[]) {
                found.push((rank, q.name.clone(), a));
            }
        }
        Ok(best(found, limit))
    }

    fn search_albums(&self, q: &mut Query, limit: usize) -> Result<Vec<AlbumRow>> {
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT key, name, artist FROM {}",
            self.albums_t()
        ))?;
        let mut rows = st.query([])?;
        let mut found = Vec::new();
        while let Some(r) = rows.next()? {
            let (name, artist) = (text(r, 1)?, text(r, 2)?);
            if let Some(rank) = q.rank(name, &[artist]) {
                found.push((rank, q.name.clone(), r.get::<_, String>(0)?));
            }
        }
        let found = best(found, limit).into_iter();
        found
            .filter_map(|key| self.album(&key).transpose())
            .collect()
    }

    fn search_tracks(&self, q: &mut Query, limit: usize) -> Result<Vec<TrackRow>> {
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT id, title, filename, artist, album FROM {}",
            self.tracks_t()
        ))?;
        let mut rows = st.query([])?;
        let mut found: Vec<(u8, String, i64)> = Vec::new();
        while let Some(r) = rows.next()? {
            let (title, file) = (text(r, 1)?, text(r, 2)?);
            let name = if title.is_empty() { file } else { title };
            if let Some(rank) = q.rank(name, &[file, text(r, 3)?, text(r, 4)?]) {
                found.push((rank, q.name.clone(), r.get(0)?));
            }
        }
        let ids = best(found, limit);
        let list: Vec<String> = ids.iter().map(i64::to_string).collect();
        let rows = self.tracks_where(&format!("WHERE id IN ({})", list.join(",")), [])?;
        let mut by_id: HashMap<i64, TrackRow> = rows.into_iter().map(|t| (t.id, t)).collect();
        Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
    }
}

/// A column's text without copying it. Empty if there's none.
fn text<'a>(r: &'a rusqlite::Row, i: usize) -> Result<&'a str> {
    Ok(r.get_ref(i)?
        .as_str_or_null()
        .map_err(rusqlite::Error::from)?
        .unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_and_capitals_dont_matter() {
        for (name, typed) in [
            ("Björk", "bjork"),
            ("Bjo\u{308}rk", "BJÖRK"),
            ("Sigur Rós", "sigur ros"),
            ("MØ", "mo"),
            ("Mötley Crüe", "motley crue"),
            ("Ænima", "aenima"),
            ("Łąki Łan", "laki lan"),
            ("Кино́", "КИНО"),
            ("Don’t Stop", "don't"),
            ("Ｄｅｎｋｉ", "denki"),
        ] {
            assert!(Query::new(typed).rank(name, &[]).is_some(), "{typed}");
        }
        assert_eq!(Query::new("bjork").rank("Beck", &[]), None);
    }

    #[test]
    fn what_its_called_beats_where_its_found() {
        let mut q = Query::new("blue");
        let mut last = None;
        for name in [
            "Blue",
            "Blue Train",
            "Bluebird",
            "Kind of Blue",
            "Deep-blues",
        ] {
            let r = q.rank(name, &["Miles Davis"]);
            assert!(r > last || name == "Deep-blues", "{name}");
            last = r;
        }
        assert!(q.rank("So What", &["Kind of Blue"]) > last);
        assert!(q.rank("So What", &["Milestones"]).is_none());
        // One word in the title and one in the artist.
        let mut q = Query::new("davis blue");
        assert!(
            q.rank("Blue in Green", &["Miles Davis"]) < q.rank("So What", &["Davis Kind of Blue"])
        );
    }
}
