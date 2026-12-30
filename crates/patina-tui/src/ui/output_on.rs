//! Output On: the box with the devices that play together.

use super::*;
use crate::app::RoomsRow;

/// What its keys do, under the list.
const KEYS: [&str; 2] = [
    "Space check · o on/off · -/+ volume · h/l delay (H/L 10 ms)",
    "x forget · / look again · c test clicks · Esc close",
];

pub(super) fn draw_rooms(f: &mut Frame, app: &App, area: Rect, rows: &[RoomsRow], selected: usize) {
    let t = &app.theme;
    let s = app.b.output_on();
    let state = match (s.on, s.clicks) {
        (true, true) => "clicking",
        (true, false) => "on",
        _ => "off",
    };
    let title = format!("Output On: {state}, {}", s.count());
    // What the row picked has to say, when it isn't just playing.
    let more = match rows.get(selected) {
        Some(RoomsRow::Room(r)) if r.delay_ms != 0 => r.delay_says(),
        Some(RoomsRow::Room(r)) => r.explains(),
        _ => String::new(),
    };
    let r = popup(area, 66, rows.len().min(14) as u16 + 6);
    f.render_widget(Clear, r);
    let wide = r.width.saturating_sub(3) as usize;
    let fits = r.height.saturating_sub(6) as usize;
    let from = selected.saturating_sub(fits.saturating_sub(1));
    let mut lines: Vec<Line> = rows
        .iter()
        .enumerate()
        .skip(from)
        .take(fits)
        .map(|(i, row)| {
            let style = match row {
                _ if i == selected => Style::default().fg(t.verdigris).bg(t.raised),
                RoomsRow::Room(_) => Style::default().fg(t.text),
                _ => Style::default().fg(t.muted),
            };
            Line::from(Span::styled(format!(" {}", pad(&row.text(), wide)), style))
        })
        .collect();
    let muted = Style::default().fg(t.muted);
    lines.push(Line::from(Span::styled(
        format!(" {}", pad(&more, wide)),
        Style::default().fg(t.copper),
    )));
    lines.push(Line::from(""));
    lines.extend(KEYS.map(|k| Line::from(Span::styled(format!(" {k}"), muted))));
    f.render_widget(Paragraph::new(lines).block(frame_block(app, &title)), r);
}
