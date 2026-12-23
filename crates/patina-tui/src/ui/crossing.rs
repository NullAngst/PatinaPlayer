//! Between this device's app and another player's: the screen clears and
//! says that remote control starts or ends, and with which device.

use super::*;

/// How wide the line under the name gets.
const LINE_W: f32 = 32.0;

pub(super) fn draw_crossing(f: &mut Frame, app: &App, area: Rect, c: &Crossing) {
    let t = &app.theme;
    // The line draws out on the way there, and in on the way back.
    let (says, line) = if c.going {
        ("Starting remote control", c.along())
    } else {
        ("Exiting remote control", 1.0 - c.along())
    };
    let mut lines = vec![
        Line::from(Span::styled(
            says,
            Style::default().fg(t.text).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            truncate(&c.name, area.width as usize),
            Style::default().fg(t.remote),
        )),
        Line::from(Span::styled(
            "━".repeat((line * LINE_W) as usize),
            Style::default().fg(t.remote),
        )),
    ];
    if c.waiting {
        lines.push(Line::from(Span::styled(
            "Any key stays on this device",
            Style::default().fg(t.muted),
        )));
    }
    let h = (lines.len() as u16).min(area.height);
    let middle = Rect::new(area.x, area.y + (area.height - h) / 2, area.width, h);
    f.render_widget(Paragraph::new(lines).centered(), middle);
}
