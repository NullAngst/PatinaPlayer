//! The EQ's curve, drawn in text.

use super::*;

/// The EQ's response, 20 Hz to 20 kHz on a log axis, with a dot at each
/// band. Braille dots, so it's smooth enough to read in a terminal.
pub(super) fn draw_eq_curve(f: &mut Frame, app: &App, area: Rect) {
    use ratatui::widgets::canvas::{Canvas, Line as CLine, Points};
    let t = &app.theme;
    let eq = app.b.eq_settings();
    let pts = eq.curve(160);
    let bands = eq.bands();
    let top = pts
        .iter()
        .map(|p| p.1.abs())
        .chain(
            bands
                .iter()
                .filter(|b| b.kind.has_gain())
                .map(|b| b.gain.abs()),
        )
        .fold(12.0f64, f64::max)
        .ceil();
    let lx = |hz: f64| hz.max(20.0).log10();
    let on = eq.on;
    let curve_color = if on { t.verdigris } else { t.wave_raw };
    let title = format!(
        " {} · {} · preamp {:+.1} dB ",
        if on { "on" } else { "bypassed" },
        app.b.eq.preset_label(),
        eq.total_preamp()
    );
    let canvas = Canvas::default()
        .block(
            Block::default()
                .borders(Borders::BOTTOM)
                .border_style(Style::default().fg(t.border))
                .title(Span::styled(title, Style::default().fg(t.muted))),
        )
        .x_bounds([lx(20.0), lx(20000.0)])
        .y_bounds([-top, top])
        .marker(ratatui::symbols::Marker::Braille)
        .paint(move |ctx| {
            for hz in [100.0, 1000.0, 10000.0] {
                ctx.draw(&CLine {
                    x1: lx(hz),
                    y1: -top,
                    x2: lx(hz),
                    y2: top,
                    color: t.border,
                });
            }
            ctx.draw(&CLine {
                x1: lx(20.0),
                y1: 0.0,
                x2: lx(20000.0),
                y2: 0.0,
                color: t.wave_raw,
            });
            for w in pts.windows(2) {
                ctx.draw(&CLine {
                    x1: lx(w[0].0),
                    y1: w[0].1,
                    x2: lx(w[1].0),
                    y2: w[1].1,
                    color: curve_color,
                });
            }
            let dots: Vec<(f64, f64)> = bands
                .iter()
                .filter(|b| b.freq >= 20.0 && b.freq <= 20000.0)
                .map(|b| (lx(b.freq), if b.kind.has_gain() { b.gain } else { 0.0 }))
                .collect();
            ctx.draw(&Points {
                coords: &dots,
                color: t.copper,
            });
            ctx.print(
                lx(100.0),
                -top,
                Span::styled("100", Style::default().fg(t.muted)),
            );
            ctx.print(
                lx(1000.0),
                -top,
                Span::styled("1k", Style::default().fg(t.muted)),
            );
            ctx.print(
                lx(10000.0),
                -top,
                Span::styled("10k", Style::default().fg(t.muted)),
            );
            ctx.print(
                lx(20.0),
                top,
                Span::styled(format!("+{top}"), Style::default().fg(t.muted)),
            );
        });
    f.render_widget(canvas, area);
}
