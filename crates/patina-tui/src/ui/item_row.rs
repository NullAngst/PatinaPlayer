//! One row of the open view, for every kind of item it can hold.

use super::*;

pub(super) fn item_row<'a>(
    app: &App,
    item: &'a Item,
    i: usize,
    ctx: RowCtx,
    playing: Option<&std::path::Path>,
    marked: bool,
) -> Row<'a> {
    let t = &app.theme;
    let dim = Style::default().fg(t.wave_raw);
    // Its server can't be reached and none of it is kept: greyed, not gone.
    let off = !app.b.plays(item);
    let (text, muted) = if off {
        (dim, dim)
    } else {
        (Style::default().fg(t.text), Style::default().fg(t.muted))
    };
    // Pinned for offline: a mark where the play arrow goes.
    let mark = |c: &'static str| -> Cell<'static> {
        if app.b.pinned(item).is_some() {
            Cell::from(Span::styled("●", Style::default().fg(t.verdigris)))
        } else {
            Cell::from(Span::styled(c, dim))
        }
    };
    let cells: Vec<Cell> = match item {
        Item::Track(tr) => {
            let now = playing == Some(tr.path.as_path());
            let (ts, ss) = if now {
                (
                    Style::default()
                        .fg(t.verdigris)
                        .add_modifier(Modifier::BOLD),
                    Style::default().fg(t.verdigris),
                )
            } else {
                (text, muted)
            };
            let num = if ctx == RowCtx::Album {
                tr.track_no.map(|n| n.to_string()).unwrap_or_default()
            } else {
                (i + 1).to_string()
            };
            vec![
                if now {
                    Cell::from(Span::styled("▶", Style::default().fg(t.verdigris)))
                } else {
                    mark(" ")
                },
                Cell::from(Span::styled(num, dim)),
                Cell::from(titled(&tr.title, ts, tr.rating, t)),
                Cell::from(Span::styled(tr.artist.clone().unwrap_or_default(), ss)),
                Cell::from(Span::styled(tr.album.clone().unwrap_or_default(), ss)),
                Cell::from(Span::styled(
                    if ctx == RowCtx::Ranked {
                        plays(tr.play_count)
                    } else {
                        tr.duration.map(fmt_duration).unwrap_or_default()
                    },
                    muted,
                )),
            ]
        }
        Item::Missing { uri } => {
            let name =
                String::from_utf8_lossy(uri.strip_prefix(b"file:").unwrap_or(uri)).into_owned();
            let name = std::path::Path::new(&name)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or(name);
            vec![
                Cell::from(" "),
                Cell::from(Span::styled((i + 1).to_string(), dim)),
                Cell::from(Span::styled(
                    format!("missing: {name}"),
                    Style::default().fg(t.copper),
                )),
                Cell::from(""),
                Cell::from(""),
                Cell::from(""),
            ]
        }
        Item::Album(a) => vec![
            mark(" "),
            Cell::from(""),
            Cell::from(titled(&a.name, text, a.rating, t)),
            Cell::from(Span::styled(a.artist_line(), muted)),
            Cell::from(Span::styled(
                a.year.map(|y| y.to_string()).unwrap_or_default(),
                muted,
            )),
            Cell::from(Span::styled(
                if ctx == RowCtx::Ranked {
                    plays(a.play_count)
                } else {
                    format!("{} · {}", a.track_count, fmt_length(a.duration))
                },
                muted,
            )),
        ],
        Item::Artist(a) => vec![
            mark(" "),
            Cell::from(""),
            Cell::from(Span::styled(a.name.clone(), text)),
            Cell::from(Span::styled(
                format!("{} album{}", a.albums, s(a.albums)),
                muted,
            )),
            Cell::from(""),
            Cell::from(Span::styled(
                if ctx == RowCtx::Ranked {
                    plays(a.plays)
                } else {
                    format!("{} track{}", a.tracks, s(a.tracks))
                },
                muted,
            )),
        ],
        Item::Dir { name, .. } => vec![
            mark("▸"),
            Cell::from(""),
            Cell::from(Span::styled(name.clone(), text)),
            Cell::from(""),
            Cell::from(""),
            Cell::from(""),
        ],
        Item::Root { path, tracks } => vec![
            mark("▸"),
            Cell::from(""),
            Cell::from(Span::styled(
                match patina_core::remote::server_of(path) {
                    Some(name) => format!("{name} (server)"),
                    None => path.display().to_string(),
                },
                text,
            )),
            Cell::from(""),
            Cell::from(""),
            Cell::from(Span::styled(format!("{tracks} track{}", s(*tracks)), muted)),
        ],
        Item::Period(p) => vec![
            Cell::from(" "),
            Cell::from(""),
            Cell::from(Span::styled(p.period.label(), text)),
            Cell::from(Span::styled(
                patina_core::browse::by_month::time_label(p),
                muted,
            )),
            Cell::from(""),
            Cell::from(Span::styled(
                format!("{} play{}", p.plays, s(p.plays)),
                muted,
            )),
        ],
        Item::Genre(g) => vec![
            if app.b.genre_marked(&g.norm) {
                Cell::from(Span::styled("✓", Style::default().fg(t.verdigris)))
            } else {
                Cell::from(" ")
            },
            Cell::from(""),
            Cell::from(Span::styled(g.name.clone(), text)),
            Cell::from(Span::styled(
                format!("{} album{}", g.albums, s(g.albums)),
                muted,
            )),
            Cell::from(""),
            Cell::from(Span::styled(
                format!("{} track{}", g.tracks, s(g.tracks)),
                muted,
            )),
        ],
        Item::Playlist(p) => vec![
            mark(" "),
            Cell::from(""),
            Cell::from(Span::styled(p.name.clone(), text)),
            Cell::from(Span::styled(
                match (&p.server, p.readonly) {
                    (Some(s), true) => format!("on {s}, read-only"),
                    (Some(s), false) => format!("on {s}"),
                    _ => String::new(),
                },
                muted,
            )),
            Cell::from(""),
            Cell::from(Span::styled(
                format!("{} track{}", p.items, s(p.items)),
                muted,
            )),
        ],
        Item::Station { station, check, .. } => {
            let now = app
                .snap
                .track
                .as_ref()
                .is_some_and(|t| t.is_live() && t.url.as_deref() == Some(station.url.as_str()));
            let style = if now {
                Style::default()
                    .fg(t.verdigris)
                    .add_modifier(Modifier::BOLD)
            } else {
                text
            };
            let (status, st) = match check {
                Some(c) if c.starts_with("Not working") || c.contains("no stream answered") => {
                    (c.clone(), Style::default().fg(t.copper))
                }
                Some(c) => (c.clone(), muted),
                None if patina_core::snapclient::is_url(&station.url) => (
                    "Snapcast stream, a second ahead of the rooms".to_string(),
                    dim,
                ),
                None => (station.url.clone(), dim),
            };
            let snap = patina_core::snapclient::is_url(&station.url);
            vec![
                Cell::from(Span::styled(
                    if now { "▶" } else { " " },
                    Style::default().fg(t.verdigris),
                )),
                Cell::from(""),
                Cell::from(Span::styled(station.name.clone(), style)),
                Cell::from(Span::styled(status, st)),
                Cell::from(Span::styled(
                    if snap { "SNAPCAST" } else { "" },
                    Style::default().fg(t.verdigris),
                )),
                Cell::from(""),
            ]
        }
        Item::Podcast(p) => {
            let detail = match (&p.last_error, p.episodes) {
                (Some(e), 0) => {
                    Span::styled(format!("feed error: {e}"), Style::default().fg(t.copper))
                }
                (_, 0) => Span::styled("not fetched yet", dim),
                (_, n) => Span::styled(format!("{} new of {n}", p.unplayed), muted),
            };
            vec![
                Cell::from(" "),
                Cell::from(""),
                Cell::from(Span::styled(p.title.clone(), text)),
                Cell::from(Span::styled(p.author.clone().unwrap_or_default(), muted)),
                Cell::from(""),
                Cell::from(detail),
            ]
        }
        Item::Episode(e) => {
            let now = app.snap.track.as_ref().and_then(|t| t.episode) == Some(e.id);
            use patina_core::cache::EpisodeState;
            let dl = app.b.episode_download(e.id);
            let downloading = matches!(dl, Some(EpisodeState::Downloading { .. }));
            let date = e.published.and_then(chrono_date).unwrap_or_default();
            let progress = if let Some(EpisodeState::Downloading { done, total }) = dl {
                match total {
                    Some(t) if t > 0 => format!("↓ {}%", done * 100 / t),
                    _ => format!("↓ {} MB", done / 1_000_000),
                }
            } else if dl == Some(EpisodeState::Paused) {
                "↓ paused".into()
            } else if dl.is_some() {
                "↓ waiting".into()
            } else if e.played {
                "played".into()
            } else if e.position > std::time::Duration::from_secs(10) {
                match e.duration {
                    Some(d) if d > e.position => format!("{} left", fmt_duration(d - e.position)),
                    _ => format!("at {}", fmt_duration(e.position)),
                }
            } else {
                "new".into()
            };
            let style = if now {
                Style::default()
                    .fg(t.verdigris)
                    .add_modifier(Modifier::BOLD)
            } else if e.played {
                muted
            } else {
                text
            };
            vec![
                Cell::from(Span::styled(
                    if now {
                        "▶"
                    } else if e.download.is_some() {
                        "●"
                    } else {
                        " "
                    },
                    Style::default().fg(t.verdigris),
                )),
                Cell::from(""),
                Cell::from(Span::styled(e.title.clone(), style)),
                Cell::from(Span::styled(date, muted)),
                Cell::from(Span::styled(
                    progress,
                    if downloading {
                        Style::default().fg(t.verdigris)
                    } else {
                        muted
                    },
                )),
                Cell::from(Span::styled(
                    e.duration.map(fmt_duration).unwrap_or_default(),
                    muted,
                )),
            ]
        }
        Item::Group { name, open, count } => vec![
            Cell::from(Span::styled(
                if *open { "▾" } else { "▸" },
                Style::default().fg(t.verdigris),
            )),
            Cell::from(""),
            Cell::from(Span::styled(
                name.clone(),
                Style::default().add_modifier(Modifier::BOLD),
            )),
            Cell::from(Span::styled(format!("{count} settings"), dim)),
            Cell::from(""),
            Cell::from(""),
        ],
        Item::Header(h) => vec![
            Cell::from(""),
            Cell::from(""),
            Cell::from(Span::styled(
                h.clone(),
                Style::default()
                    .fg(t.verdigris)
                    .add_modifier(Modifier::BOLD),
            )),
            Cell::from(""),
            Cell::from(""),
            Cell::from(""),
        ],
        Item::Mix(m) => vec![
            mark("∞"),
            Cell::from(""),
            Cell::from(Span::styled(m.name.clone(), text)),
            Cell::from(Span::styled(format!("{} mix", capital(&m.kind)), muted)),
            Cell::from(""),
            Cell::from(Span::styled(
                if m.kind == "genre" { "" } else { "endless" },
                muted,
            )),
        ],
        Item::Smart(p) => vec![
            mark("⚙"),
            Cell::from(""),
            Cell::from(Span::styled(p.name.clone(), text)),
            Cell::from(Span::styled(p.rules(), muted)),
            Cell::from(""),
            Cell::from(Span::styled(
                format!("{} track{}", p.items, s(p.items)),
                muted,
            )),
        ],
        Item::Ipod(r) => vec![
            Cell::from(Span::styled(
                match r.kind {
                    patina_core::browse::ipod::IpodKind::Playlist(_) => "≡",
                    patina_core::browse::ipod::IpodKind::Album { .. } => "◎",
                },
                Style::default().fg(t.verdigris),
            )),
            Cell::from(""),
            Cell::from(Span::styled(r.label.clone(), text)),
            Cell::from(Span::styled(r.detail.clone(), muted)),
            Cell::from(""),
            Cell::from(""),
        ],
        Item::Pinned(p) => {
            let all = p.stored >= p.songs;
            vec![
                Cell::from(Span::styled(
                    if all { "●" } else { "◐" },
                    Style::default().fg(t.verdigris),
                )),
                Cell::from(""),
                Cell::from(Span::styled(p.pin.name.clone(), text)),
                Cell::from(Span::styled(
                    format!(
                        "{} · {} of {} song{} · {}",
                        p.pin.kind.label(),
                        p.stored,
                        p.songs,
                        s(p.songs as i64),
                        patina_core::browse::fmt_bytes(p.bytes)
                    ),
                    muted,
                )),
                Cell::from(""),
                Cell::from(""),
            ]
        }
        Item::Job(j) => {
            let st = if j.error.is_some() {
                Style::default().fg(t.copper)
            } else if j.active {
                Style::default().fg(t.verdigris)
            } else {
                muted
            };
            vec![
                Cell::from(Span::styled(
                    if j.active { "↓" } else { " " },
                    Style::default().fg(t.verdigris),
                )),
                Cell::from(""),
                Cell::from(Span::styled(j.label.clone(), text)),
                Cell::from(Span::styled(
                    format!("{} · {}", j.kind.label(), j.state()),
                    st,
                )),
                Cell::from(""),
                Cell::from(""),
            ]
        }
        Item::Action { label, .. } => vec![
            Cell::from(""),
            Cell::from(""),
            Cell::from(Span::styled(
                label.clone(),
                Style::default().fg(t.verdigris),
            )),
            Cell::from(Span::styled("Enter", dim)),
            Cell::from(""),
            Cell::from(""),
        ],
        Item::Info { label, value } => vec![
            Cell::from(""),
            Cell::from(""),
            Cell::from(Span::styled(label.clone(), muted)),
            // Nothing else is in the row, so the text has the rest of it.
            Cell::from(Span::styled(value.clone(), text)).column_span(3),
        ],
        Item::Setting(st) => {
            let accent = Style::default().fg(t.verdigris);
            let (label, value) = match &st.control {
                Control::Folder => (
                    Span::styled("Folder", muted),
                    Span::styled(st.label.clone(), text),
                ),
                Control::Toggle(on) => (
                    Span::styled(st.label.clone(), text),
                    Span::styled(
                        if *on { "[x] on" } else { "[ ] off" },
                        if *on { accent } else { muted },
                    ),
                ),
                // The amp's knobs as sliders.
                Control::Number {
                    value, min, max, ..
                } if matches!(
                    st.key,
                    patina_core::browse::Key::AmpParam(..)
                        | patina_core::browse::Key::AmpTrimIn(_)
                        | patina_core::browse::Key::AmpTrimOut(_)
                ) =>
                {
                    let w = 14usize;
                    let pos = if max > min {
                        ((value - min) as f64 / (max - min) as f64).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let fill = (pos * w as f64).round() as usize;
                    (
                        Span::styled(format!("  {}", st.label), text),
                        Span::styled(
                            format!(
                                "{}{} {}",
                                "━".repeat(fill),
                                "─".repeat(w - fill),
                                st.control.display()
                            ),
                            accent,
                        ),
                    )
                }
                Control::Choice { .. } | Control::Number { .. } => (
                    Span::styled(st.label.clone(), text),
                    Span::styled(format!("‹ {} ›", st.display()), text),
                ),
                Control::Action(a) => (
                    Span::styled(st.label.clone(), text),
                    Span::styled(
                        if st.key == patina_core::browse::Key::AddFolder {
                            format!("Enter or N: {}", lower_first(a))
                        } else {
                            format!("Enter: {}", lower_first(a))
                        },
                        accent,
                    ),
                ),
                Control::Text { value, .. } => (
                    Span::styled(st.label.clone(), text),
                    Span::styled(
                        st.control.display(),
                        if value.is_empty() { muted } else { text },
                    ),
                ),
                Control::Info(v) => (
                    Span::styled(st.label.clone(), muted),
                    Span::styled(v.clone(), muted),
                ),
                Control::Server(v) => (
                    Span::styled(st.label.clone(), accent),
                    Span::styled(v.clone(), text),
                ),
            };
            // Greyed out (leveling under bit-perfect): same row, all muted.
            let (label, value) = if st.disabled.is_some() {
                (
                    Span::styled(label.content, muted),
                    Span::styled(value.content, muted),
                )
            } else {
                (label, value)
            };
            vec![
                Cell::from(""),
                Cell::from(""),
                Cell::from(label),
                Cell::from(value),
                Cell::from(""),
                Cell::from(""),
            ]
        }
    };
    // Picked: a check where the play arrow goes.
    let mut cells = cells;
    if marked && !cells.is_empty() {
        cells[0] = Cell::from(Span::styled(
            "✓",
            Style::default()
                .fg(t.verdigris)
                .add_modifier(Modifier::BOLD),
        ));
    }
    Row::new(cells)
}
