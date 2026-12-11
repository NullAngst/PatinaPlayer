//! The queue: as a view of its own, and as the panel beside the list.

use super::*;

pub(super) const QUEUE_W: u16 = 42;

pub(super) fn draw_queue(f: &mut Frame, app: &mut App, area: Rect) {
    app.list_area = area;
    let [title_a, body] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
    let t = &app.theme;
    let q = app.b.player.queue();
    let n = q.len();
    let total: std::time::Duration = q
        .play_order()
        .iter()
        .filter_map(|&id| q.get(id).and_then(|e| e.info.duration))
        .sum();
    let title = match (n, app.b.mix_title()) {
        (0, _) => "Queue".to_string(),
        (_, Some(mix)) => format!("Queue · {mix} · {n} tracks so far"),
        _ => format!(
            "Queue · {n} track{} · {}",
            if n == 1 { "" } else { "s" },
            fmt_length(total)
        ),
    };
    let picked = app.b.queue_marks.len();
    let hint = if picked > 0 {
        "Space pick · d remove picked · S add picked to a playlist · Esc let go"
    } else if app.b.mix.as_ref().is_some_and(|m| m.saved.is_none()) {
        "Enter play · Space pick · d remove · J/K move · S add to playlist · M save the mix"
    } else {
        "Enter play · Space pick · d remove · J/K move · S add to playlist · > export · C clear"
    };
    let mut spans = vec![Span::styled(
        format!(" {title}"),
        Style::default().fg(t.text).add_modifier(Modifier::BOLD),
    )];
    let room = (title_a.width as usize).saturating_sub(title.len() + 2);
    if hint.len() < room {
        spans.push(Span::raw(" ".repeat(room - hint.len())));
        spans.push(Span::styled(hint, Style::default().fg(t.wave_raw)));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), title_a);

    if n == 0 {
        f.render_widget(
            Paragraph::new(Span::styled(
                " Queue is empty. Press a on anything in the library to add it.",
                Style::default().fg(t.muted),
            )),
            body,
        );
        return;
    }

    let rows_h = body.height.saturating_sub(1) as usize;
    let sel = app.queue_sel.min(n - 1);
    let margin = 2.min(rows_h / 4);
    let mut offset = app.queue_offset;
    if sel < offset + margin {
        offset = sel.saturating_sub(margin);
    } else if rows_h > 0 && sel + margin >= offset + rows_h {
        offset = (sel + margin + 1).saturating_sub(rows_h);
    }
    offset = offset.min(n.saturating_sub(rows_h));

    let current = q.current();
    let state = app.snap.state;
    let focused = app.focus == Focus::Content;
    let rows: Vec<Row> = q
        .play_order()
        .iter()
        .enumerate()
        .skip(offset)
        .take(rows_h)
        .filter_map(|(pos, &id)| q.get(id).map(|e| (pos, e)))
        .map(|(pos, e)| {
            let info = &e.info;
            let is_cur = current == Some(e.id);
            let picked = app.b.queue_marks.contains(&e.id);
            let marker = match (is_cur, state) {
                _ if picked => "✓",
                (true, PlayState::Playing) => "▶",
                (true, PlayState::Paused) => "‖",
                (true, PlayState::Stopped) => "■",
                _ => " ",
            };
            let (mut style, mut sub) = (Style::default().fg(t.text), Style::default().fg(t.muted));
            if e.failed {
                style = style.fg(t.copper);
                sub = sub.fg(t.copper_dim);
            } else if !app.b.avail.info_plays(info) {
                // Its server is away and it isn't kept: it'll be skipped.
                style = style.fg(t.wave_raw);
                sub = sub.fg(t.wave_raw);
            } else if is_cur {
                style = style.fg(t.verdigris).add_modifier(Modifier::BOLD);
                sub = sub.fg(t.verdigris);
            }
            let mut row = Row::new(vec![
                Cell::from(Span::styled(marker, Style::default().fg(t.verdigris))),
                Cell::from(Span::styled(
                    format!("{}", pos + 1),
                    Style::default().fg(t.wave_raw),
                )),
                Cell::from(Span::styled(info.display_title(), style)),
                Cell::from(Span::styled(info.artist.clone().unwrap_or_default(), sub)),
                Cell::from(Span::styled(info.album.clone().unwrap_or_default(), sub)),
                Cell::from(Span::styled(
                    info.duration.map(fmt_duration).unwrap_or_default(),
                    Style::default().fg(t.muted),
                )),
            ]);
            if pos == sel {
                row = row.style(Style::default().bg(if focused { t.raised } else { t.surface }));
            } else if picked {
                row = row.style(Style::default().bg(t.surface));
            }
            row
        })
        .collect();
    let num_w = (n.to_string().len() as u16).max(2);
    let table = Table::new(
        rows,
        [
            Constraint::Length(1),
            Constraint::Length(num_w),
            Constraint::Percentage(42),
            Constraint::Percentage(26),
            Constraint::Percentage(32),
            Constraint::Length(7),
        ],
    )
    .header(
        Row::new(vec!["", "#", "Title", "Artist", "Album", "Time"])
            .style(Style::default().fg(t.muted).bg(t.surface)),
    )
    .column_spacing(1);
    f.render_widget(table, body);
    drop(q);
    app.queue_sel = sel;
    app.queue_offset = offset;
}

pub(super) fn draw_queue_panel(f: &mut Frame, app: &mut App, area: Rect) {
    let t = &app.theme;
    let block = Block::default()
        .borders(Borders::LEFT)
        .border_style(Style::default().fg(t.border))
        .style(Style::default().bg(t.surface));
    let mut inner = block.inner(area);
    f.render_widget(block, area);
    // Cover art on top, about square: terminal cells are roughly twice as
    // tall as they are wide.
    if app.art.enabled() && inner.height > 12 {
        let art_h = ((inner.width.saturating_sub(2)) / 2).min(inner.height / 2);
        let art_area = Rect::new(inner.x + 1, inner.y, inner.width.saturating_sub(2), art_h);
        if let Some(img) = app.art.image.as_mut() {
            f.render_stateful_widget(crate::art::ArtView::widget(), art_area, img);
        }
        inner = Rect::new(
            inner.x,
            inner.y + art_h + 1,
            inner.width,
            inner.height - art_h - 1,
        );
    }
    let t = &app.theme;
    let q = app.b.player.queue();
    let start = q.current().and_then(|c| q.position(c)).unwrap_or(0);
    let mut lines = vec![Line::from(Span::styled(
        " Up next",
        Style::default().fg(t.text).add_modifier(Modifier::BOLD),
    ))];
    let w = inner.width as usize;
    for (k, &id) in q
        .play_order()
        .iter()
        .skip(start)
        .take(inner.height.saturating_sub(1) as usize)
        .enumerate()
    {
        let Some(e) = q.get(id) else { continue };
        let cur = k == 0 && q.current() == Some(id);
        let title = truncate(&e.info.display_title(), w.saturating_sub(4));
        let style = if cur {
            Style::default()
                .fg(t.verdigris)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(t.text)
        };
        lines.push(Line::from(vec![
            Span::styled(
                if cur { " ▶ " } else { "   " },
                Style::default().fg(t.verdigris),
            ),
            Span::styled(title, style),
        ]));
    }
    if q.is_empty() {
        lines.push(Line::from(Span::styled(
            " Nothing queued",
            Style::default().fg(t.muted),
        )));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

// ----- Bottom bar -----
