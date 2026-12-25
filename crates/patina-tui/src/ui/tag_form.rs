//! The tag form: a line for each field, and what the keys do.

use super::*;
use crate::app::TagEdit;

pub(super) fn draw_tag_form(f: &mut Frame, app: &App, area: Rect, e: &TagEdit) {
    const LABEL_W: usize = 15;
    let t = &app.theme;
    let r = popup(area, 76, e.values.len() as u16 + 4);
    f.render_widget(Clear, r);
    let value_w = (r.width as usize).saturating_sub(LABEL_W + 6);
    let rows_h = (r.height as usize).saturating_sub(4).max(1);
    let offset = e.selected.saturating_sub(rows_h - 1);
    let mut lines: Vec<Line> = Vec::new();
    let fields = e.form.fields.iter().zip(&e.values).enumerate();
    for (i, (field, value)) in fields.skip(offset).take(rows_h) {
        let here = i == e.selected;
        let mut line = vec![Span::styled(
            format!(" {}", pad(field.field.label(), LABEL_W)),
            Style::default().fg(if here { t.verdigris } else { t.muted }),
        )];
        if value.is_empty() && !here {
            let hint = if field.mixed {
                "not the same in every song"
            } else {
                ""
            };
            line.push(Span::styled(hint, Style::default().fg(t.wave_raw)));
        } else {
            line.push(Span::styled(
                fit_tail(value, value_w),
                Style::default().fg(t.text),
            ));
        }
        if here {
            line.push(Span::styled("▏", Style::default().fg(t.verdigris)));
        }
        lines.push(Line::from(line));
    }
    lines.push(Line::from(""));
    let (note, color) = match &e.error {
        Some(why) => (why.as_str(), t.copper),
        None => (
            "Up/Down pick a field, Enter saves to the files, Esc cancels",
            t.muted,
        ),
    };
    lines.push(Line::from(Span::styled(
        format!(" {note}"),
        Style::default().fg(color),
    )));
    let title = format!("Tags of {}", e.form.title);
    let title = truncate(&title, r.width.saturating_sub(4) as usize);
    f.render_widget(Paragraph::new(lines).block(frame_block(app, &title)), r);
}
