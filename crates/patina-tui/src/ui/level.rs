//! The open view: its title line, the key hints, and its rows.

use super::*;

/// A title with its rating after it, in copper: "Blew  ★★★".
pub(super) fn titled<'a>(
    title: &str,
    style: Style,
    rating: u8,
    t: &crate::theme::Theme,
) -> Line<'a> {
    let mut v = vec![Span::styled(title.to_string(), style)];
    if rating > 0 {
        v.push(Span::styled(
            format!("  {}", "★".repeat(rating as usize)),
            Style::default().fg(t.copper),
        ));
    }
    Line::from(v)
}

/// What a row's columns show, which depends on the list it's in.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum RowCtx {
    Plain,
    /// Inside an album: track numbers instead of list positions.
    Album,
    /// A listening-stats list: plays in the last column.
    Ranked,
}

pub(super) fn plays(n: i64) -> String {
    format!("{n} play{}", s(n))
}

/// What columns a level uses, from the kind of rows in it.
#[derive(PartialEq)]
pub(super) enum Kind {
    Tracks,
    Albums,
    Names,
    Info,
    Stations,
    Episodes,
    Downloads,
}

pub(super) fn level_kind(items: &[Item]) -> Kind {
    if items
        .iter()
        .any(|i| matches!(i, Item::Job(_) | Item::Pinned(_) | Item::Action { .. }))
    {
        return Kind::Downloads;
    }
    if items
        .iter()
        .any(|i| matches!(i, Item::Track(_) | Item::Missing { .. }))
        && !items
            .iter()
            .any(|i| matches!(i, Item::Album(_) | Item::Artist { .. }))
    {
        Kind::Tracks
    } else if items.iter().all(|i| {
        matches!(
            i,
            Item::Info { .. } | Item::Setting(_) | Item::Header(_) | Item::Group { .. }
        )
    }) && items
        .iter()
        .any(|i| matches!(i, Item::Info { .. } | Item::Setting(_)))
    {
        Kind::Info
    } else if items.iter().all(|i| matches!(i, Item::Station { .. })) {
        Kind::Stations
    } else if items.iter().any(|i| matches!(i, Item::Episode(_)))
        && items
            .iter()
            .all(|i| matches!(i, Item::Episode(_) | Item::Header(_) | Item::Info { .. }))
    {
        Kind::Episodes
    } else if items.iter().all(|i| matches!(i, Item::Album(_))) && !items.is_empty() {
        Kind::Albums
    } else {
        Kind::Names
    }
}

pub(super) fn hints(app: &App) -> &'static str {
    let src = app.b.level().map(|l| &l.source);
    match (app.b.section, src) {
        (_, Some(Source::Search(_))) => "Enter open · a add · A play next · Esc back",
        (Section::Albums, Some(Source::Section(_))) => {
            "o sort · v play all · V shuffle · e queue all · P playlist all"
        }
        (Section::Songs, _) => {
            "o sort · O reverse · v play all · V shuffle · e queue all · P playlist all"
        }
        (Section::Artists, Some(Source::Section(_))) => {
            "t album/track artist · a add · X artist mix"
        }
        (_, Some(Source::Genre { .. })) => "t albums/songs · a add · X genre mix · Esc back",
        (Section::Genres, _) => "Enter open · M mark for a mix · X play the mix of marked genres",
        (_, Some(Source::Playlist { .. })) => {
            "Space pick · d remove · J/K move · > export · Esc back"
        }
        (_, Some(Source::Smart { .. })) => "v play all · E edit the query · > export · Esc back",
        (Section::Playlists, _) => {
            "N new · S smart · R rename · E edit smart · D delete · < import · > export"
        }
        (Section::History, _) => "Enter play from here · Space pick · a add · v play all",
        (Section::Ipod, _) => {
            "Enter on a button · d take off the iPod · E eject · Ctrl+P sends from any list"
        }
        (Section::Radio, _) => "Enter play · N new · E edit · T test · D delete · J/K move",
        (_, Some(Source::Podcast { .. })) => {
            "Enter play · w download · x delete file · P played · [ ] speed · z trim"
        }
        (Section::Podcasts, _) => "Enter open · N subscribe · D unsubscribe · F5 refresh",
        (Section::Downloads, _) => {
            "Enter open · w pause · x cancel or unpin · W pause all · C clear cache"
        }
        (Section::Settings, _) => {
            "Enter change (or sync a server) · h/l step · N add folder · E edit server · d remove"
        }
        (s, _) if s.source_group().is_some() => {
            "Enter change, sync or add · h/l step · E rename or edit a server · d remove it"
        }
        (Section::Eq, _) => {
            "Enter change · h/l ±0.5 dB · H/L move a band · o on/off · d remove a band · Ctrl+E here"
        }
        (Section::Amp, _) => "Enter change · h/l turn a knob · o rack on/off · Ctrl+A here",
        (Section::ByMonth, Some(Source::Section(_))) => {
            "Enter open · a add · p playlist with its songs"
        }
        (
            Section::MostListened | Section::TopAlbums | Section::TopArtists | Section::ByMonth,
            _,
        ) => "Enter open · v play all · V shuffle · e queue all · P playlist all",
        _ => "Space pick · v play all · e queue all · a add · p playlist · f offline · X mix",
    }
}

pub(super) fn title_line<'a>(app: &'a App, width: u16, right: &'a str) -> Line<'a> {
    let t = &app.theme;
    let crumbs = app.b.crumbs();
    let mut spans = vec![Span::raw(" ")];
    let n = crumbs.len();
    for (i, c) in crumbs.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(" › ", Style::default().fg(t.wave_raw)));
        }
        let style = if i + 1 == n {
            Style::default().fg(t.text).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(t.muted)
        };
        spans.push(Span::styled(c.clone(), style));
    }
    let used: usize = spans.iter().map(|s| s.width()).sum();
    let room = (width as usize).saturating_sub(used + 1);
    if right.len() < room {
        spans.push(Span::raw(" ".repeat(room - right.len())));
        spans.push(Span::styled(right, Style::default().fg(t.wave_raw)));
    }
    Line::from(spans)
}

pub(super) fn draw_level(f: &mut Frame, app: &mut App, area: Rect) {
    app.list_area = area;
    let [title_a, body] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);

    // Search box replaces the title while typing.
    if let Modal::Input {
        purpose: InputPurpose::Search,
        buf,
    } = &app.modal
    {
        let t = &app.theme;
        let line = Line::from(vec![
            Span::styled(" / ", Style::default().fg(t.verdigris)),
            Span::styled(
                fit_tail(buf, title_a.width.saturating_sub(4) as usize),
                Style::default().fg(t.text),
            ),
            Span::styled("▏", Style::default().fg(t.verdigris)),
        ]);
        f.render_widget(
            Paragraph::new(line).style(Style::default().bg(t.raised)),
            title_a,
        );
    } else {
        // Rows picked: what can be done with them, in place of the hints.
        let n = app.b.marked_count();
        let picked = format!(
            "{n} picked · Enter play · a add · A next · p playlist{} · Esc let go",
            if app.b.ipod_connected() {
                " · Ctrl+P iPod"
            } else {
                ""
            }
        );
        let right = if n > 0 { picked.as_str() } else { hints(app) };
        let line = title_line(app, title_a.width, right);
        f.render_widget(Paragraph::new(line), title_a);
    }

    let t = &app.theme;
    let Some(level) = app.b.stacks.get(&app.b.section).and_then(|s| s.last()) else {
        let msg = app
            .b
            .view_error
            .clone()
            .unwrap_or_else(|| "Nothing here".into());
        f.render_widget(
            Paragraph::new(Span::styled(
                format!(" {msg}"),
                Style::default().fg(t.muted),
            )),
            body,
        );
        return;
    };
    if level.items.is_empty() {
        let msg = match &level.source {
            // Another player's, on its way.
            _ if app.b.loading() => "Loading…".to_string(),
            Source::Search(q) if q.is_empty() => "Type to search the library".to_string(),
            Source::Search(_) => "No matches".to_string(),
            Source::Section(Section::Playlists) => {
                "No playlists yet. Press N to make one.".to_string()
            }
            Source::Playlist { .. } => "Empty. Add tracks with p from any view.".to_string(),
            Source::Section(Section::Radio) => {
                "No stations yet. Press N to add one: a name, then its stream or playlist URL."
                    .to_string()
            }
            Source::Section(Section::Podcasts) => {
                "No podcasts yet. Press N and paste a feed URL.".to_string()
            }
            Source::Section(Section::MostListened | Section::TopAlbums | Section::TopArtists | Section::ByMonth | Section::History) => {
                "Nothing played yet. A song counts once you've heard half of it, \
                 or four minutes of it, whichever comes first."
                    .to_string()
            }
            Source::Smart { .. } => {
                "Nothing in the library matches this smart playlist right now. E edits what it looks for."
                    .to_string()
            }
            Source::Podcast { .. } => {
                if app.b.podcast_status().is_some_and(|p| p.refreshing) {
                    "Fetching the feed…".to_string()
                } else {
                    "No episodes with audio in this feed.".to_string()
                }
            }
            _ => {
                let scanning = app.b.library_status().is_some_and(|s| !s.ready);
                if scanning {
                    "Scanning your folders…".into()
                } else {
                    "Nothing here".into()
                }
            }
        };
        f.render_widget(
            Paragraph::new(Span::styled(
                format!(" {msg}"),
                Style::default().fg(t.muted),
            )),
            body,
        );
        return;
    }

    let kind = level_kind(&level.items);
    let ctx = match &level.source {
        Source::Album { .. } => RowCtx::Album,
        Source::Section(s) if Section::STATS.contains(s) && *s != Section::History => {
            RowCtx::Ranked
        }
        Source::Period(_) => RowCtx::Ranked,
        _ => RowCtx::Plain,
    };
    let ranked = ctx == RowCtx::Ranked;
    let header = match kind {
        Kind::Tracks => vec!["", "#", "Title", "Artist", "Album", "Time"],
        Kind::Albums if ranked => vec!["", "", "Album", "Artist", "Year", "Plays"],
        Kind::Albums => vec!["", "", "Album", "Artist", "Year", "Length"],
        Kind::Names if ranked => vec!["", "", "Name", "", "", "Plays"],
        Kind::Names => vec!["", "", "Name", "", "", ""],
        Kind::Info => vec!["", "", "", "", "", ""],
        Kind::Stations => vec!["", "", "Station", "Last test", "", ""],
        Kind::Episodes => vec!["", "", "Episode", "Published", "Progress", "Length"],
        Kind::Downloads => vec!["", "", "", "", "", ""],
    };
    // The EQ view: its response curve above the rows.
    let body = if matches!(level.source, Source::Section(Section::Eq)) && body.height > 16 {
        let [curve, rest] =
            Layout::vertical([Constraint::Length(10), Constraint::Min(0)]).areas(body);
        draw_eq_curve(f, app, curve);
        rest
    } else {
        body
    };
    // In Settings, the selected option's help sits under the list.
    let help = match level.items.get(level.selected) {
        Some(Item::Setting(st)) if st.disabled.is_some() => st.disabled,
        Some(Item::Setting(st)) if !st.help.is_empty() => Some(st.help),
        _ => None,
    };
    let body = if let Some(h) = help {
        let [list, line] =
            Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(body);
        f.render_widget(
            Paragraph::new(Span::styled(format!(" {h}"), Style::default().fg(t.muted))),
            line,
        );
        list
    } else {
        body
    };
    let rows_h = body.height.saturating_sub(1) as usize;
    let n = level.items.len();
    let (sel, mut offset) = (level.selected.min(n - 1), level.offset);
    let margin = 2.min(rows_h / 4);
    if sel < offset + margin {
        offset = sel.saturating_sub(margin);
    } else if rows_h > 0 && sel + margin >= offset + rows_h {
        offset = (sel + margin + 1).saturating_sub(rows_h);
    }
    offset = offset.min(n.saturating_sub(rows_h));

    let playing = app.snap.track.as_ref().map(|t| t.path.clone());
    let focused = app.focus == Focus::Content;
    let rows: Vec<Row> = level
        .items
        .iter()
        .enumerate()
        .skip(offset)
        .take(rows_h)
        .map(|(i, item)| {
            let marked = level.is_marked(i);
            let mut row = item_row(app, item, i, ctx, playing.as_deref(), marked);
            if i == sel && item.selectable() {
                row = row.style(Style::default().bg(if focused { t.raised } else { t.surface }));
            } else if marked {
                row = row.style(Style::default().bg(t.surface));
            }
            row
        })
        .collect();

    let widths = match kind {
        Kind::Tracks => [
            Constraint::Length(1),
            Constraint::Length((n.to_string().len() as u16).max(2)),
            Constraint::Percentage(42),
            Constraint::Percentage(26),
            Constraint::Percentage(32),
            Constraint::Length(7),
        ],
        Kind::Albums => [
            Constraint::Length(1),
            Constraint::Length(0),
            Constraint::Percentage(48),
            Constraint::Percentage(40),
            Constraint::Length(5),
            Constraint::Length(12),
        ],
        Kind::Names => [
            Constraint::Length(1),
            Constraint::Length(0),
            Constraint::Percentage(55),
            Constraint::Percentage(25),
            Constraint::Percentage(20),
            Constraint::Length(12),
        ],
        Kind::Info => [
            Constraint::Length(1),
            Constraint::Length(0),
            Constraint::Length(24),
            Constraint::Min(10),
            Constraint::Length(0),
            Constraint::Length(0),
        ],
        Kind::Stations => [
            Constraint::Length(1),
            Constraint::Length(0),
            Constraint::Percentage(40),
            Constraint::Percentage(60),
            Constraint::Length(0),
            Constraint::Length(0),
        ],
        Kind::Episodes => [
            Constraint::Length(1),
            Constraint::Length(0),
            Constraint::Min(20),
            Constraint::Length(11),
            Constraint::Length(16),
            Constraint::Length(8),
        ],
        Kind::Downloads => [
            Constraint::Length(1),
            Constraint::Length(0),
            Constraint::Percentage(50),
            Constraint::Percentage(50),
            Constraint::Length(0),
            Constraint::Length(0),
        ],
    };
    let table = Table::new(rows, widths)
        .header(Row::new(header).style(Style::default().fg(t.muted).bg(t.surface)))
        .column_spacing(1);
    f.render_widget(table, body);

    if let Some(l) = app
        .b
        .stacks
        .get_mut(&app.b.section)
        .and_then(|s| s.last_mut())
    {
        l.offset = offset;
    }
}

/// "Use my usual EQ here" as "use my usual EQ here": only the first
/// letter, so names and abbreviations keep their capitals.
pub(super) fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
}

pub(super) fn s(n: i64) -> &'static str {
    if n == 1 { "" } else { "s" }
}

// ----- Queue -----
