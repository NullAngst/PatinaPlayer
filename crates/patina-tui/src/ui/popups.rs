//! Boxes over the view: typing, picking from a list, the command
//! palette, a confirmation.

use super::*;

pub(super) fn popup(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    )
}

pub(super) fn frame_block<'a>(app: &App, title: &'a str) -> Block<'a> {
    let t = &app.theme;
    Block::default()
        .title(Span::styled(
            format!(" {title} "),
            Style::default().fg(t.text),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(t.border))
        .style(Style::default().bg(t.surface))
}

/// An input box with a line of help or a live check under it.
pub(super) fn draw_input_note(
    f: &mut Frame,
    app: &App,
    area: Rect,
    title: &str,
    buf: &str,
    note: &str,
    warn: bool,
) {
    let t = &app.theme;
    let w = 76u16.min(area.width);
    let inner_w = w.saturating_sub(4) as usize;
    let note_lines = textwrap_lines(note, inner_w);
    let r = popup(area, w, 3 + note_lines.len() as u16);
    f.render_widget(Clear, r);
    let mut lines = vec![Line::from(vec![
        Span::styled(
            format!(" {}", fit_tail(buf, r.width.saturating_sub(4) as usize)),
            Style::default().fg(t.text),
        ),
        Span::styled("▏", Style::default().fg(t.verdigris)),
    ])];
    let style = Style::default().fg(if warn { t.copper } else { t.muted });
    lines.extend(
        note_lines
            .into_iter()
            .map(|l| Line::from(Span::styled(format!(" {l}"), style))),
    );
    f.render_widget(Paragraph::new(lines).block(frame_block(app, title)), r);
}

pub(super) fn draw_input_box(f: &mut Frame, app: &App, area: Rect, title: &str, buf: &str) {
    let t = &app.theme;
    let r = popup(area, 50, 3);
    f.render_widget(Clear, r);
    let line = Line::from(vec![
        Span::styled(
            format!(" {}", fit_tail(buf, r.width.saturating_sub(4) as usize)),
            Style::default().fg(t.text),
        ),
        Span::styled("▏", Style::default().fg(t.verdigris)),
    ]);
    f.render_widget(Paragraph::new(line).block(frame_block(app, title)), r);
}

/// A list to pick from. `first_dim` greys the first row, for "New…".
pub(super) fn draw_pick(
    f: &mut Frame,
    app: &App,
    area: Rect,
    title: &str,
    names: &[String],
    selected: usize,
    first_dim: bool,
) {
    let t = &app.theme;
    let h = (names.len().min(14) + 2) as u16;
    let r = popup(area, 50, h);
    f.render_widget(Clear, r);
    // What there's room for: a low terminal cuts the box.
    let rows_h = r.height.saturating_sub(2) as usize;
    let offset = selected.saturating_sub(rows_h.saturating_sub(1));
    let lines: Vec<Line> = names
        .iter()
        .enumerate()
        .skip(offset)
        .take(rows_h)
        .map(|(i, n)| {
            let style = if i == selected {
                Style::default().fg(t.verdigris).bg(t.raised)
            } else if i == 0 && first_dim {
                Style::default().fg(t.muted)
            } else {
                Style::default().fg(t.text)
            };
            Line::from(Span::styled(format!(" {}", pad(n, 47)), style))
        })
        .collect();
    f.render_widget(Paragraph::new(lines).block(frame_block(app, title)), r);
}

/// The command palette: what's typed, then the actions that match, with
/// their keys.
pub(super) fn draw_palette(f: &mut Frame, app: &App, area: Rect, query: &str, selected: usize) {
    let t = &app.theme;
    let hits = crate::palette::matches(query);
    let r = popup(area, 64, 18);
    f.render_widget(Clear, r);
    let rows_h = r.height.saturating_sub(4) as usize;
    let offset = selected.saturating_sub(rows_h.saturating_sub(1));
    let mut lines = vec![
        Line::from(vec![
            Span::styled(" : ", Style::default().fg(t.verdigris)),
            Span::styled(query.to_string(), Style::default().fg(t.text)),
            Span::styled("▏", Style::default().fg(t.verdigris)),
        ]),
        Line::from(""),
    ];
    if hits.is_empty() {
        lines.push(Line::from(Span::styled(
            " Nothing by that name",
            Style::default().fg(t.muted),
        )));
    }
    for (i, c) in hits.iter().enumerate().skip(offset).take(rows_h) {
        let style = if i == selected {
            Style::default().fg(t.verdigris).bg(t.raised)
        } else {
            Style::default().fg(t.text)
        };
        lines.push(Line::from(vec![
            Span::styled(format!(" {}", pad(c.name, 46)), style),
            Span::styled(format!(" {:>12} ", c.keys), Style::default().fg(t.muted)),
        ]));
    }
    f.render_widget(
        Paragraph::new(lines).block(frame_block(app, "Run. Type to narrow, Enter runs")),
        r,
    );
}

pub(super) fn draw_confirm(f: &mut Frame, app: &App, area: Rect, msg: &str) {
    let t = &app.theme;
    let w = (msg.chars().count() + 4).clamp(30, 76) as u16;
    let said = textwrap_lines(msg, w.min(area.width).saturating_sub(4) as usize);
    let r = popup(area, w, said.len() as u16 + 3);
    f.render_widget(Clear, r);
    // The answer stays in view where the question doesn't fit.
    let room = r.height.saturating_sub(3) as usize;
    let mut lines: Vec<Line> = said
        .into_iter()
        .take(room)
        .map(|l| Line::from(Span::styled(format!(" {l}"), Style::default().fg(t.text))))
        .collect();
    lines.push(Line::from(vec![
        Span::styled(" y ", Style::default().fg(t.bg).bg(t.copper)),
        Span::styled(" yes   ", Style::default().fg(t.muted)),
        Span::styled(" n ", Style::default().fg(t.bg).bg(t.verdigris_dim)),
        Span::styled(" no", Style::default().fg(t.muted)),
    ]));
    f.render_widget(Paragraph::new(lines).block(frame_block(app, "Confirm")), r);
}
