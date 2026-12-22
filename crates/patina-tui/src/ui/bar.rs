//! The bar along the bottom: the song, the seek bar, volume and the
//! sound chain's badges.

use super::*;

pub(super) fn draw_bar(f: &mut Frame, app: &mut App, area: Rect) {
    let t = &app.theme;
    let s = &app.snap;
    f.render_widget(Block::default().style(Style::default().bg(t.surface)), area);
    let [top, bottom] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(area);

    let (glyph, gstyle) = match s.state {
        PlayState::Playing if s.buffering => ("…", Style::default().fg(t.copper)),
        PlayState::Playing => ("▶", Style::default().fg(t.verdigris)),
        PlayState::Paused => ("‖", Style::default().fg(t.muted)),
        PlayState::Stopped => ("■", Style::default().fg(t.wave_raw)),
    };
    let mut left = vec![Span::styled(format!(" {glyph} "), gstyle)];
    match app.b.loved_now {
        Some(true) => left.push(Span::styled("♥ ", Style::default().fg(t.copper))),
        Some(false) => left.push(Span::styled("♡ ", Style::default().fg(t.wave_raw))),
        None => {}
    }
    if let Some(r) = app.b.playing_rating() {
        left.push(Span::styled(
            format!("{} ", patina_core::browse::marks::stars_text(r)),
            Style::default().fg(if r > 0 { t.copper } else { t.wave_raw }),
        ));
    }
    match &s.track {
        Some(info) => {
            left.push(Span::styled(
                info.display_title(),
                Style::default().fg(t.text).add_modifier(Modifier::BOLD),
            ));
            if info.is_live() {
                // Station name, then what's on.
                if let Some(now) = &s.live_title {
                    left.push(Span::styled(
                        format!(" · {now}"),
                        Style::default().fg(t.text),
                    ));
                }
            } else {
                for part in [&info.artist, &info.album].into_iter().flatten() {
                    left.push(Span::styled(
                        format!(" · {part}"),
                        Style::default().fg(t.muted),
                    ));
                }
            }
        }
        None => left.push(Span::styled(
            "Nothing playing",
            Style::default().fg(t.muted),
        )),
    }
    if let Some(r) = &s.reconnect {
        let secs =
            r.at.saturating_duration_since(std::time::Instant::now())
                .as_secs();
        left.push(Span::styled(
            format!(
                "  connection lost, retrying in {secs} s (attempt {})",
                r.attempt
            ),
            Style::default().fg(t.copper),
        ));
    } else if s.buffering {
        left.push(Span::styled("  buffering", Style::default().fg(t.copper)));
    }

    let mut right = Vec::new();
    // With no room for the sidebar, which says so otherwise.
    if app.sidebar_area.width == 0
        && let Some(l) = app.b.link()
    {
        right.push(Span::styled(
            format!(" remote: {}, Ctrl+X exits ", l.name()),
            Style::default().fg(t.remote).bg(t.raised),
        ));
        right.push(Span::raw(" "));
    }
    // The source being browsed; B steps through them.
    if app.b.has_library() {
        let scope = app.b.scope();
        right.push(Span::styled(
            format!(" {} ", scope.label()),
            Style::default()
                .fg(if *scope == patina_core::library::scope::Pick::All {
                    t.muted
                } else {
                    t.verdigris
                })
                .bg(t.raised),
        ));
        right.push(Span::raw(" "));
    }
    if let Some(info) = s
        .track
        .as_ref()
        .filter(|i| i.kind == patina_core::track::MediaKind::Podcast)
        && ((s.podcast_tempo - 1.0).abs() > 0.01 || s.podcast_trim)
    {
        let mut tag = format!(" {:.1}x", s.podcast_tempo);
        if s.podcast_trim {
            tag.push_str(" trim");
        }
        tag.push(' ');
        let _ = info;
        right.push(Span::styled(tag, Style::default().fg(t.copper)));
        right.push(Span::raw(" "));
    }
    // Playing on another device (Ctrl+T).
    if let Some(to) = app.b.casting() {
        right.push(Span::styled(
            format!(" → {} ", to.label()),
            Style::default().fg(t.verdigris).bg(t.raised),
        ));
        right.push(Span::raw(" "));
    }
    match (&s.exclusive, &s.bit_perfect_refused) {
        (Some(e), _) => {
            let (label, fg) = if e.exact {
                (" BIT-PERFECT ", t.verdigris)
            } else {
                (" EXCLUSIVE ", t.muted)
            };
            right.push(Span::styled(label, Style::default().fg(fg).bg(t.raised)));
            right.push(Span::raw(" "));
        }
        (None, Some(_)) => {
            right.push(Span::styled(
                " NOT BIT-PERFECT ",
                Style::default().fg(t.copper).bg(t.raised),
            ));
            right.push(Span::raw(" "));
        }
        _ => {}
    }
    // The limiter: always there, padded to the width of its longest
    // reading, so the title beside it doesn't jump when it starts or stops.
    // Copper with how much it's taking off while it works, dim otherwise.
    {
        let (txt, fg) = if s.limiting_db >= 0.1 {
            (format!("LIM -{:.1} dB", s.limiting_db.min(99.9)), t.copper)
        } else {
            ("LIM".to_string(), t.wave_raw)
        };
        right.push(Span::styled(
            format!(" {txt:^12} "),
            Style::default().fg(fg).bg(t.raised),
        ));
        right.push(Span::raw(" "));
    }
    // The EQ, lit when it's on and doing something.
    {
        let eq = app.b.eq_settings();
        let lit = eq.on && !eq.is_flat();
        right.push(Span::styled(
            " EQ ",
            Style::default()
                .fg(if lit { t.verdigris } else { t.wave_raw })
                .bg(t.raised),
        ));
        right.push(Span::raw(" "));
    }
    // The sleep timer's time left.
    if let Some(sl) = s.sleep {
        right.push(Span::styled(
            format!(" sleep {} ", sl.short()),
            Style::default().fg(t.verdigris).bg(t.raised),
        ));
        right.push(Span::raw(" "));
    }
    // The amp stack, lit when it's on and a device in it is.
    {
        let lit = app.b.amp_settings().changes_sound();
        right.push(Span::styled(
            " AMP ",
            Style::default()
                .fg(if lit { t.copper } else { t.wave_raw })
                .bg(t.raised),
        ));
        right.push(Span::raw(" "));
    }
    // The leveling gain on what's playing: "-4.2 dB", "-6.0 dB?" while it's
    // a guess, "~-9.1 dB" under the live normalizer.
    if let Some(l) = s.level {
        let txt = l.short();
        if !txt.is_empty() {
            right.push(Span::styled(
                format!(" {txt} "),
                Style::default().fg(t.muted).bg(t.raised),
            ));
            right.push(Span::raw(" "));
        }
    }
    if let Some(info) = &s.track {
        let badge = info.badge();
        if !badge.is_empty() {
            right.push(Span::styled(
                format!(" {badge} "),
                Style::default().fg(t.verdigris).bg(t.raised),
            ));
        }
    }
    // Resampled: from and to, in copper, since the source rate isn't
    // what's playing.
    if let Some(r) = s.resample {
        right.push(Span::styled(
            format!(" {} ", patina_core::browse::settings::resample_badge(r)),
            Style::default().fg(t.copper).bg(t.raised),
        ));
        right.push(Span::raw(" "));
    }
    if let Some(out) = &s.output {
        right.push(Span::styled(
            format!(" {out} "),
            Style::default().fg(t.muted),
        ));
    }
    let right_w: u16 = right.iter().map(|s| s.width() as u16).sum();
    let [l1, r1] = Layout::horizontal([Constraint::Min(1), Constraint::Length(right_w)]).areas(top);
    f.render_widget(Paragraph::new(Line::from(left)), l1);
    f.render_widget(Paragraph::new(Line::from(right)), r1);

    let on = Style::default().fg(t.verdigris);
    let off = Style::default().fg(t.wave_raw);
    let repeat = match s.repeat {
        Repeat::Off => Span::styled("↻ ", off),
        Repeat::All => Span::styled("↻ ", on),
        Repeat::One => Span::styled("↻1", on),
    };
    let modes = vec![
        Span::raw(" "),
        Span::styled("⇄", if s.shuffle { on } else { off }),
        Span::raw(" "),
        repeat,
        Span::raw(" "),
    ];
    let elapsed = fmt_duration(s.position);
    let remaining = match s.duration {
        Some(d) => format!("-{}", fmt_duration(d.saturating_sub(s.position))),
        None if s.live => String::new(),
        None => "--:--".into(),
    };
    let vol_label = if s.muted {
        " mute".to_string()
    } else if s.volume_locked {
        // Bit-perfect on a DAC with no volume control.
        " 100% fixed".to_string()
    } else {
        format!(" {:>3}%", (s.volume * 100.0).round() as u32)
    };

    let [m, el, seek, rem, vol_icon, vol, vol_txt] = Layout::horizontal([
        Constraint::Length(7),
        Constraint::Length(elapsed.len() as u16 + 1),
        Constraint::Min(10),
        Constraint::Length(remaining.len() as u16 + 2),
        Constraint::Length(5),
        Constraint::Length(12),
        Constraint::Length(vol_label.len() as u16 + 1),
    ])
    .areas(bottom);
    f.render_widget(Paragraph::new(Line::from(modes)), m);
    f.render_widget(
        Paragraph::new(Span::styled(elapsed, Style::default().fg(t.muted))),
        el,
    );

    app.seek_area = seek;
    let frac = match s.duration {
        Some(d) if !d.is_zero() => (s.position.as_secs_f64() / d.as_secs_f64()).clamp(0.0, 1.0),
        _ => 0.0,
    };
    if s.live {
        // No length and no seeking: a plain label instead of a bar.
        f.render_widget(
            Paragraph::new(Span::styled(" live", Style::default().fg(t.verdigris))),
            seek,
        );
    } else {
        f.render_widget(
            Paragraph::new(bar_line(seek.width, frac, t.verdigris, t.wave_raw)),
            seek,
        );
    }
    f.render_widget(
        Paragraph::new(Span::styled(
            format!(" {remaining}"),
            Style::default().fg(t.muted),
        )),
        rem,
    );

    app.volume_area = vol;
    f.render_widget(
        Paragraph::new(Span::styled(" vol ", Style::default().fg(t.muted))),
        vol_icon,
    );
    let vcolor = if s.muted { t.wave_raw } else { t.verdigris };
    f.render_widget(
        Paragraph::new(bar_line(vol.width, s.volume, vcolor, t.wave_raw)),
        vol,
    );
    f.render_widget(
        Paragraph::new(Span::styled(
            vol_label,
            Style::default().fg(if s.muted { t.copper } else { t.muted }),
        )),
        vol_txt,
    );
}

pub(super) fn bar_line(width: u16, frac: f64, fill: Color, rest: Color) -> Line<'static> {
    let w = width as usize;
    let filled = ((w as f64) * frac).round() as usize;
    Line::from(vec![
        Span::styled("━".repeat(filled.min(w)), Style::default().fg(fill)),
        Span::styled(
            "─".repeat(w.saturating_sub(filled)),
            Style::default().fg(rest),
        ),
    ])
}

// ----- Overlays -----
