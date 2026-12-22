//! Now Playing.

use super::*;

/// Ctrl+N: the cover as big as fits, what's playing, how it reaches the
/// speakers and the sound chain it goes through.
pub(super) fn draw_now_playing(f: &mut Frame, app: &mut App, area: Rect) {
    let r = Rect::new(
        area.x + 1,
        area.y,
        area.width.saturating_sub(2),
        area.height.saturating_sub(2),
    );
    f.render_widget(Clear, r);
    let title = match app.b.link() {
        Some(l) => format!("Now playing on {}  (Esc closes)", l.name()),
        None => "Now playing  (Esc closes)".into(),
    };
    let block = frame_block(app, &title);
    let inner = block.inner(r);
    f.render_widget(block, r);
    let np = app.b.now_playing(&app.snap);
    // The cover on the left, about square, when there's room for it.
    let art_w = if app.art.enabled() && inner.width >= 70 {
        (inner.height.saturating_sub(1) * 2).min(inner.width / 2)
    } else {
        0
    };
    let [art_a, text_a] =
        Layout::horizontal([Constraint::Length(art_w), Constraint::Min(20)]).areas(inner);
    if art_w > 0
        && let Some(img) = app.art.image.as_mut()
    {
        f.render_stateful_widget(crate::art::ArtView::widget(), art_a, img);
    }
    let t = &app.theme;
    let has = app.snap.track.is_some();
    let mut lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            format!(
                " {}",
                if has {
                    np.title.as_str()
                } else {
                    "Nothing playing"
                }
            ),
            Style::default()
                .fg(if has { t.text } else { t.muted })
                .add_modifier(Modifier::BOLD),
        )),
    ];
    if !np.artist.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(" {}", np.artist),
            Style::default().fg(t.text),
        )));
    }
    if !np.album.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(" {}", np.album),
            Style::default().fg(t.muted),
        )));
    }
    if let Some(r) = app.b.playing_rating().filter(|r| *r > 0) {
        lines.push(Line::from(Span::styled(
            format!(" {}", patina_core::browse::marks::stars_text(r)),
            Style::default().fg(t.copper),
        )));
    }
    lines.push(Line::from(""));
    if !np.format.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(" {}", np.format),
            Style::default()
                .fg(t.verdigris)
                .add_modifier(Modifier::BOLD),
        )));
    }
    let w = text_a.width.saturating_sub(2) as usize;
    for l in [&np.path, &np.output] {
        if l.is_empty() {
            continue;
        }
        let l = if std::ptr::eq(l, &np.output) {
            format!("Output: {l}")
        } else {
            l.clone()
        };
        for part in textwrap_lines(&l, w) {
            lines.push(Line::from(Span::styled(
                format!(" {part}"),
                Style::default().fg(t.muted),
            )));
        }
    }
    if has {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            " Sound chain",
            Style::default().fg(t.muted).add_modifier(Modifier::BOLD),
        )));
        for (name, state) in &np.chain {
            let on =
                !(state == "off" || state.starts_with("skipped") || state.contains("not touching"));
            lines.push(Line::from(vec![
                Span::styled(
                    if on { " ● " } else { " ○ " },
                    Style::default().fg(if on { t.verdigris } else { t.wave_raw }),
                ),
                Span::styled(pad(name, 15), Style::default().fg(t.text)),
                Span::styled(
                    state.clone(),
                    Style::default().fg(if on { t.verdigris } else { t.muted }),
                ),
            ]));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        " Space or c pause · n next · b back · ←/→ seek · Ctrl+L lyrics · Esc close",
        Style::default().fg(t.wave_raw),
    )));
    f.render_widget(Paragraph::new(lines), text_a);
}
