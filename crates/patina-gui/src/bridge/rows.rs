//! The main list's rows: one per item, with the columns every row in
//! the view would show the same thing in left out, and the marks (stars,
//! hearts) kept current.

use super::*;

impl State {
    pub(super) fn row(
        &self,
        item: &Item,
        i: usize,
        ctx: RowCtx,
        playing: Option<&std::path::Path>,
    ) -> Row {
        let mut r = Row {
            selectable: item.selectable(),
            num: ss((i + 1).to_string()),
            rating: -1,
            fav: -1,
            ..Default::default()
        };
        if let Some(rt) = Browser::item_rating(item) {
            r.rating = rt as i32;
            r.stars = ss("★".repeat(rt as usize));
        }
        if let Some(k) = patina_core::browse::marks::fav_key(item) {
            r.fav = i32::from(self.fav_keys.contains(&k));
        }
        match item {
            Item::Track(t) => {
                r.kind = 0;
                if ctx == RowCtx::Album {
                    r.num = ss(t.track_no.map(|n| n.to_string()).unwrap_or_default());
                    r.meta = ss(match t.play_count {
                        0 => String::new(),
                        n => plays(n),
                    });
                } else {
                    r.meta = ss(t.album.clone().unwrap_or_default());
                }
                r.title = ss(&t.title);
                r.sub = ss(t.artist.clone().unwrap_or_default());
                r.right = ss(if ctx == RowCtx::Ranked {
                    plays(t.play_count)
                } else {
                    t.duration.map(fmt_duration).unwrap_or_default()
                });
                r.playing = playing == Some(t.path.as_path());
            }
            Item::Missing { uri } => {
                r.kind = 11;
                let name =
                    String::from_utf8_lossy(uri.strip_prefix(b"file:").unwrap_or(uri)).into_owned();
                r.title = ss(std::path::Path::new(&name)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or(name));
                r.warn = true;
            }
            Item::Album(a) => {
                r.kind = 1;
                r.title = ss(&a.name);
                r.sub = ss(a.artist_line());
                r.meta = ss(a.year.map(|y| y.to_string()).unwrap_or_default());
                r.right = ss(if ctx == RowCtx::Ranked {
                    plays(a.play_count)
                } else {
                    format!("{} · {}", a.track_count, fmt_length(a.duration))
                });
            }
            Item::Artist(a) => {
                r.kind = 2;
                r.title = ss(&a.name);
                r.sub = ss(format!("{} album{}", a.albums, s_(a.albums)));
                r.right = ss(if ctx == RowCtx::Ranked {
                    plays(a.plays)
                } else {
                    format!("{} track{}", a.tracks, s_(a.tracks))
                });
            }
            Item::Dir { name, .. } => {
                r.kind = 3;
                r.title = ss(name);
            }
            Item::Root { path, tracks } => {
                r.kind = 3;
                r.title = ss(match patina_core::remote::server_of(path) {
                    Some(name) => name.to_string(),
                    None => path.display().to_string(),
                });
                if patina_core::remote::is_remote(path) {
                    r.sub = ss("server");
                }
                r.right = ss(format!("{tracks} track{}", s_(*tracks)));
            }
            Item::Period(p) => {
                r.kind = 20;
                r.num = SharedString::new();
                r.title = ss(p.period.label());
                r.sub = ss(patina_core::browse::by_month::time_label(p));
                r.right = ss(plays(p.plays));
            }
            Item::Genre(g) => {
                r.kind = 4;
                r.on = self.b.genre_marked(&g.norm);
                r.title = ss(&g.name);
                r.sub = ss(format!("{} album{}", g.albums, s_(g.albums)));
                r.right = ss(format!("{} track{}", g.tracks, s_(g.tracks)));
            }
            Item::Playlist(p) => {
                r.kind = 5;
                r.fixed = p.id == HEARTED;
                r.title = ss(&p.name);
                r.sub = ss(match (&p.server, p.readonly) {
                    (Some(s), true) => format!("on {s}, read-only"),
                    (Some(s), false) => format!("on {s}"),
                    _ => String::new(),
                });
                r.right = ss(format!("{} track{}", p.items, s_(p.items)));
            }
            Item::Station { station, check, .. } => {
                r.kind = 6;
                r.title = ss(&station.name);
                match check {
                    Some(c) => {
                        r.warn = c.starts_with("Not working") || c.contains("no stream answered");
                        r.sub = ss(c);
                    }
                    None => r.sub = ss(&station.url),
                }
                // A Snapcast stream: say so, and that it isn't in step with
                // the rooms, so it doesn't look broken next to them.
                if patina_core::snapclient::is_url(&station.url) {
                    r.right = ss("SNAPCAST");
                    if check.is_none() {
                        r.sub = ss("Snapcast stream, a second ahead of the rooms");
                    }
                }
                r.playing =
                    self.snap.track.as_ref().is_some_and(|t| {
                        t.is_live() && t.url.as_deref() == Some(station.url.as_str())
                    });
            }
            Item::Podcast(p) => {
                r.kind = 7;
                r.title = ss(&p.title);
                r.sub = ss(p.author.clone().unwrap_or_default());
                r.right = ss(match (&p.last_error, p.episodes) {
                    (Some(_), 0) => "feed error".to_string(),
                    (_, 0) => "not fetched".to_string(),
                    (_, n) => format!("{} new of {n}", p.unplayed),
                });
                r.warn = p.last_error.is_some() && p.episodes == 0;
            }
            Item::Episode(e) => {
                r.kind = 8;
                r.title = ss(&e.title);
                r.sub = ss(e.published.map(date).unwrap_or_default());
                use patina_core::cache::EpisodeState;
                let dl = self.b.episode_download(e.id);
                r.meta = ss(
                    if let Some(EpisodeState::Downloading { done, total }) = dl {
                        match total {
                            Some(t) if t > 0 => format!("downloading {}%", done * 100 / t),
                            _ => format!("downloading {} MB", done / 1_000_000),
                        }
                    } else if dl == Some(EpisodeState::Paused) {
                        "download paused".into()
                    } else if dl.is_some() {
                        "waiting to download".into()
                    } else if e.played {
                        "played".into()
                    } else if e.position > Duration::from_secs(10) {
                        match e.duration {
                            Some(d) if d > e.position => {
                                format!("{} left", fmt_duration(d - e.position))
                            }
                            _ => format!("at {}", fmt_duration(e.position)),
                        }
                    } else if e.download.is_some() {
                        "new · downloaded".into()
                    } else {
                        "new".into()
                    },
                );
                r.right = ss(e.duration.map(fmt_duration).unwrap_or_default());
                r.dim = e.played;
                r.downloaded = e.download.is_some();
                r.playing = self.snap.track.as_ref().and_then(|t| t.episode) == Some(e.id);
            }
            Item::Header(h) => {
                r.kind = 9;
                r.title = ss(h.to_uppercase());
            }
            Item::Group { name, open, count } => {
                r.kind = 19;
                r.num = SharedString::new();
                r.title = ss(name);
                r.sub = ss(format!(
                    "{count} setting{}",
                    if *count == 1 { "" } else { "s" }
                ));
                r.on = *open;
            }
            Item::Info { label, value } => {
                r.kind = 10;
                r.num = SharedString::new();
                r.title = ss(label);
                r.sub = ss(value);
            }
            Item::Setting(st) => {
                r.kind = 12;
                r.num = SharedString::new();
                r.title = ss(&st.label);
                r.sub = ss(st.display());
                r.meta = ss(st.help);
                (r.ctl, r.on) = match &st.control {
                    Control::Toggle(on) => (1, *on),
                    Control::Choice { .. } => (2, false),
                    Control::Number { .. } => (3, false),
                    Control::Text { value, .. } => (4, !value.is_empty()),
                    Control::Folder => (5, false),
                    Control::Action(_) if st.key == SettingKey::AddServer => (9, false),
                    Control::Action(_) if st.key == SettingKey::FindDlna => (10, false),
                    Control::Action(_) if st.key == SettingKey::MeasureLibrary => (11, false),
                    Control::Action(_) if st.key.is_eq() || st.key.is_amp() => (11, false),
                    Control::Action(_) if st.key == SettingKey::LastFmLink => (11, false),
                    Control::Action(_) if st.key == SettingKey::BackupLibrary => (11, false),
                    Control::Action(_)
                        if matches!(
                            st.key,
                            SettingKey::PlexSignIn
                                | SettingKey::AddPlex
                                | SettingKey::AddIcecast
                                | SettingKey::SnapRefresh
                                | SettingKey::SnapListen(_)
                        ) =>
                    {
                        (11, false)
                    }
                    Control::Action(_)
                        if matches!(
                            st.key,
                            SettingKey::RemoteCode
                                | SettingKey::ControlAnother
                                | SettingKey::PlayOnDevice
                                | SettingKey::EndGuest
                                | SettingKey::ShowOut(_)
                        ) =>
                    {
                        (11, false)
                    }
                    Control::Action(_) => (6, false),
                    Control::Info(_) => (7, false),
                    Control::Server(_) => (8, false),
                };
                if matches!(st.control, Control::Folder) {
                    r.meta = SharedString::new();
                }
                if let Some(why) = st.disabled {
                    r.off = true;
                    r.meta = ss(why);
                }
                // A server's row: its status line under its name.
                if matches!(st.control, Control::Server(_)) {
                    r.meta = r.sub.clone();
                }
            }
            Item::Pinned(p) => {
                r.kind = 13;
                r.num = SharedString::new();
                r.title = ss(&p.pin.name);
                r.sub = ss(p.pin.kind.label());
                r.meta = ss(format!(
                    "{} of {} song{}",
                    p.stored,
                    p.songs,
                    s_(p.songs as i64)
                ));
                r.right = ss(patina_core::browse::fmt_bytes(p.bytes));
                r.downloaded = p.stored >= p.songs;
            }
            Item::Job(j) => {
                r.kind = 14;
                r.num = SharedString::new();
                r.title = ss(&j.label);
                r.sub = ss(j.kind.label());
                r.meta = ss(j.state());
                r.playing = j.active;
                r.warn = j.error.is_some();
                r.on = j.paused;
            }
            Item::Action { label, .. } => {
                r.kind = 15;
                r.num = SharedString::new();
                r.title = ss(label);
            }
            Item::Mix(m) => {
                r.kind = 16;
                r.title = ss(&m.name);
                r.sub = ss(match m.kind.as_str() {
                    "genre" => "Genre mix",
                    "artist" => "Artist mix",
                    _ => "Track mix",
                });
                r.right = ss(if m.kind == "genre" { "" } else { "endless" });
                r.playing = self.b.mix.as_ref().and_then(|x| x.saved) == Some(m.id);
            }
            Item::Smart(p) => {
                r.kind = 17;
                r.title = ss(&p.name);
                r.sub = ss(p.rules());
                r.dim = false;
                r.right = ss(format!("{} track{}", p.items, s_(p.items)));
            }
            Item::Ipod(row) => {
                r.kind = 18;
                r.num = SharedString::new();
                r.title = ss(&row.label);
                r.sub = ss(&row.detail);
            }
        }
        r.off = r.off || !self.b.plays(item);
        r.can_mix = self.b.can_mix(item) && !matches!(item, Item::Mix(_));
        r.can_leave_out = self.b.can_leave_out(item);
        r.can_tag = self.b.can_edit_tags(item);
        r.can_pin = self.b.can_pin(item);
        r.pinned = r.can_pin && self.b.pinned(item).is_some();
        r
    }

    /// A row picked or let go of, or a range picked to it.
    pub(super) fn row_mark(&mut self, ui: &AppWindow, i: usize, range: bool) {
        if range {
            self.b.mark_range(i);
        } else {
            self.b.toggle_mark(i);
        }
        if let Some(sel) = self.selected_index() {
            ui.set_selected(sel as i32);
        }
        self.marks_dirty = true;
    }

    /// Redraw which rows are picked, touching only the ones that changed.
    pub(super) fn refresh_marks(&mut self, ui: &AppWindow) {
        let Some(l) = self.b.level() else { return };
        for i in 0..self.rows.row_count() {
            let want = l.is_marked(i);
            if let Some(mut r) = self.rows.row_data(i)
                && r.marked != want
            {
                r.marked = want;
                self.rows.set_row_data(i, r);
            }
        }
        let n = self.b.marked_count();
        ui.set_marked_count(n as i32);
        if n == 0 && !is_touch(ui) {
            self.marking = false;
        }
        ui.set_marking(self.marking);
    }
}

/// Lists at least this long keep their built rows for when they're opened
/// again.
pub(super) const CACHE_ROWS: usize = 2000;

/// A big list's rows as built, by what they were built from.
pub(super) struct RowsCache {
    pub(super) sig: (String, u64, u64),
    pub(super) rows: Vec<Row>,
    pub(super) art: Vec<Option<Req>>,
    pub(super) height: f32,
}

/// How high a row of the list is, `plain` for most. The same as
/// ListRow's `height`.
pub(super) fn row_height(kind: i32, plain: f32) -> f32 {
    match kind {
        9 => 34.0,
        12 => 54.0,
        19 => 50.0,
        _ => plain,
    }
}

pub(super) fn sub_line(t: &TrackInfo) -> String {
    let parts: Vec<&str> = [t.artist.as_deref(), t.album.as_deref()]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
    // An episode's artist is usually the show; don't say it twice.
    let mut out: Vec<&str> = Vec::new();
    for p in parts {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out.join(" · ")
}

pub(super) fn window(first: i32, count: i32, margin: i32, n: usize) -> Range<usize> {
    let start = (first - margin).max(0) as usize;
    let end = (first.max(0) + count.max(0) + margin).max(0) as usize;
    start.min(n)..end.min(n)
}

/// Every index in any of the old or new ranges, once each.
pub(super) fn touched(old: &[Range<usize>], new: &[Range<usize>]) -> Vec<usize> {
    let mut v: Vec<usize> = old.iter().chain(new).flat_map(Clone::clone).collect();
    v.sort_unstable();
    v.dedup();
    v
}

pub(super) fn set_strings(
    model: &VecModel<SharedString>,
    items: impl Iterator<Item = SharedString>,
) {
    let v: Vec<SharedString> = items.collect();
    if model.iter().ne(v.iter().cloned()) {
        model.set_vec(v);
    }
}

/// Replace the rows, in place when the list is the same length so the
/// view keeps its scroll position and nothing flickers.
pub(super) fn update_rows(model: &VecModel<Row>, rows: Vec<Row>) {
    if model.row_count() == rows.len() {
        for (i, r) in rows.into_iter().enumerate() {
            if model.row_data(i).as_ref() != Some(&r) {
                model.set_row_data(i, r);
            }
        }
    } else {
        model.set_vec(rows);
    }
}

/// How a list column is used across its rows.
pub(super) enum ColumnUse {
    /// No row has anything in it.
    Empty,
    /// Two or more rows, all saying this.
    Same(String),
    Varies,
}

/// Rows that have the list's columns: not headings, settings or groups.
pub(super) fn counts_for_columns(r: &Row) -> bool {
    !matches!(r.kind, 9 | 12 | 19)
}

pub(super) fn column_use(rows: &[Row], col: impl Fn(&Row) -> &SharedString) -> ColumnUse {
    let mut seen: Option<&str> = None;
    let mut filled = 0;
    let mut counted = 0;
    for r in rows.iter().filter(|r| counts_for_columns(r)) {
        counted += 1;
        let v = col(r).as_str();
        if v.is_empty() {
            // Some rows with it and some without: keep the column.
            if filled > 0 {
                return ColumnUse::Varies;
            }
            continue;
        }
        if filled < counted - 1 {
            return ColumnUse::Varies;
        }
        filled += 1;
        match seen {
            None => seen = Some(v),
            Some(s) if s == v => {}
            Some(_) => return ColumnUse::Varies,
        }
    }
    match seen {
        None => ColumnUse::Empty,
        Some(v) if filled >= 2 => ColumnUse::Same(v.to_string()),
        Some(_) => ColumnUse::Varies,
    }
}

/// "12 tracks", "3 stations", or "4 artists, 2 albums, 9 tracks" for a mix.
pub(super) fn count_label(items: &[Item]) -> String {
    let mut counts: Vec<(&'static str, usize)> = Vec::new();
    for it in items {
        let noun = match it {
            Item::Track(_) | Item::Missing { .. } => "track",
            Item::Album(_) => "album",
            Item::Artist { .. } => "artist",
            Item::Dir { .. } | Item::Root { .. } => "folder",
            Item::Genre(_) => "genre",
            Item::Playlist(_) => "playlist",
            Item::Period(p) if p.period.month.is_some() => "month",
            Item::Period(_) => "year",
            Item::Station { .. } => "station",
            Item::Podcast(_) => "podcast",
            Item::Episode(_) => "episode",
            Item::Pinned(_) => "pin",
            Item::Job(_) => "download",
            Item::Mix(_) => "mix",
            Item::Smart(_) => "smart playlist",
            Item::Ipod(r) => match r.kind {
                patina_core::browse::ipod::IpodKind::Playlist(_) => "playlist",
                patina_core::browse::ipod::IpodKind::Album { .. } => "album",
            },
            Item::Header(_)
            | Item::Info { .. }
            | Item::Setting(_)
            | Item::Group { .. }
            | Item::Action { .. } => {
                continue;
            }
        };
        match counts.iter_mut().find(|(n, _)| *n == noun) {
            Some((_, c)) => *c += 1,
            None => counts.push((noun, 1)),
        }
    }
    counts
        .iter()
        .map(|(n, c)| format!("{c} {n}{}", if *c == 1 { "" } else { "s" }))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The last nested row of each open Settings group gets 2, so the
/// group's panel rounds off under it.
pub(super) fn mark_group_ends(rows: &mut [Row]) {
    for i in 0..rows.len() {
        if rows[i].nest == 1 && rows.get(i + 1).is_none_or(|n| n.nest == 0) {
            rows[i].nest = 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_groups_last_row_rounds_it_off() {
        let row = |nest| Row {
            nest,
            ..Default::default()
        };
        let mut rows = vec![row(0), row(1), row(1), row(0), row(1), row(0), row(1)];
        mark_group_ends(&mut rows);
        let n: Vec<i32> = rows.iter().map(|r| r.nest).collect();
        assert_eq!(n, [0, 1, 2, 0, 2, 0, 2]);
    }
}
