//! The lyrics panel.

use super::*;

/// Compact "up next" list beside whatever view is open.
pub(super) const LYRICS_W: u16 = 48;

pub(super) fn draw_lyrics_panel(f: &mut Frame, app: &mut App, area: Rect) {
    use patina_core::browse::marks::LyricsStatus;
    let t = &app.theme;
    let block = Block::default()
        .borders(Borders::LEFT)
        .border_style(Style::default().fg(t.border))
        .style(Style::default().bg(t.surface));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let stale = app.b.lyrics_stale();
    let Some(v) = app.b.lyrics() else { return };
    let w = inner.width.saturating_sub(2) as usize;
    let mut lines = vec![Line::from(Span::styled(
        format!(" {}", truncate(&v.title, w)),
        Style::default().fg(t.text).add_modifier(Modifier::BOLD),
    ))];
    let note = |s: String, c| Line::from(Span::styled(format!(" {s}"), Style::default().fg(c)));
    if stale {
        lines.push(note(
            "Another song is playing. Ctrl+L looks it up.".into(),
            t.copper,
        ));
    }
    match &v.status {
        LyricsStatus::Looking => lines.push(note("Looking…".into(), t.muted)),
        LyricsStatus::Nothing(why) => lines.push(note(why.clone(), t.muted)),
        LyricsStatus::Failed(e) => lines.push(note(format!("Couldn't look: {e}"), t.copper)),
        LyricsStatus::Found(l) => {
            lines.push(note(l.origin.label().to_string(), t.wave_raw));
            lines.push(Line::from(""));
            let cur = if stale {
                None
            } else {
                l.line_at(app.snap.position)
            };
            let room = inner.height.saturating_sub(lines.len() as u16) as usize;
            // Keep the playing line a third of the way down.
            let first = cur.map(|c| c.saturating_sub(room / 3)).unwrap_or(0);
            for (i, (_, text)) in l.lines.iter().enumerate().skip(first).take(room) {
                let style = if Some(i) == cur {
                    Style::default()
                        .fg(t.verdigris)
                        .add_modifier(Modifier::BOLD)
                } else if l.synced && cur.is_some_and(|c| i < c) {
                    Style::default().fg(t.muted)
                } else {
                    Style::default().fg(t.text)
                };
                lines.push(Line::from(Span::styled(
                    format!(" {}", truncate(text, w)),
                    style,
                )));
            }
        }
    }
    // Notes can run long; lyric lines are cut to fit already.
    f.render_widget(
        Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: false }),
        inner,
    );
}
