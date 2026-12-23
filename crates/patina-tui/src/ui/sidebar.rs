//! The sidebar.

use super::*;

pub(super) const SIDEBAR_W: u16 = 24;

pub(super) fn draw_sidebar(f: &mut Frame, app: &mut App, area: Rect) {
    app.exit_area = Rect::default();
    if area.width == 0 {
        app.sidebar_area = area;
        return;
    }
    f.render_widget(
        Block::default().style(Style::default().bg(app.theme.surface)),
        area,
    );
    let area = draw_sidebar_frame(f, app, area);
    app.sidebar_area = area;
    // Keep the selection on screen.
    let rows = area.height as usize;
    let last = app.b.sidebar.len().saturating_sub(rows);
    let sel = app.b.sidebar_sel;
    app.sidebar_offset = app
        .sidebar_offset
        .min(sel.saturating_sub(1))
        .max((sel + 1).saturating_sub(rows))
        .min(last);
    let t = &app.theme;
    let status = app.b.library_status();
    let focused = app.focus == Focus::Sidebar;
    let mut lines = Vec::new();
    for (i, e) in app.b.sidebar.iter().enumerate().skip(app.sidebar_offset) {
        let sel = i == app.b.sidebar_sel && !app.on_exit;
        let base = if sel && focused {
            Style::default().bg(t.raised)
        } else {
            Style::default()
        };
        let line = match e {
            SideEntry::Section(s) => {
                let num = s.key().map(|c| c.to_string()).unwrap_or_else(|| " ".into());
                let active = *s == app.b.section;
                let style = if active {
                    base.fg(t.verdigris).add_modifier(Modifier::BOLD)
                } else {
                    base.fg(t.text)
                };
                Line::from(vec![
                    Span::styled(format!(" {num} "), base.fg(t.wave_raw)),
                    Span::styled(pad(s.label(), area.width as usize - 3), style),
                ])
            }
            SideEntry::Source {
                path,
                tracks,
                server: Some(state),
                ..
            } => {
                let name = patina_core::remote::server_of(path).unwrap_or("server");
                let (dot, dot_color) = match state {
                    ServerState::Ready => ("●", t.verdigris),
                    ServerState::Syncing { .. } | ServerState::Connecting => ("◌", t.verdigris),
                    _ => ("●", t.copper),
                };
                let right = match state {
                    ServerState::Syncing { done, total } if *total > 0 => format!("{done}/{total}"),
                    ServerState::NoPassword | ServerState::BadLogin => "login".into(),
                    ServerState::Offline(_) => "offline".into(),
                    _ => tracks.to_string(),
                };
                let w = area.width as usize;
                let name_w = w.saturating_sub(right.len() + 5);
                Line::from(vec![
                    Span::styled(format!(" {dot} "), base.fg(dot_color)),
                    Span::styled(pad(&truncate(name, name_w), name_w), base.fg(t.text)),
                    Span::styled(format!(" {right} "), base.fg(t.muted)),
                ])
            }
            SideEntry::Source {
                path,
                tracks,
                present,
                server: None,
            } => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                let scanning = status
                    .as_ref()
                    .and_then(|s| s.scanning.as_ref())
                    .filter(|sc| sc.root == *path && sc.total > 0);
                let (dot, dot_color) = if !present {
                    ("●", t.copper)
                } else if scanning.is_some() {
                    ("◌", t.verdigris)
                } else if status.as_ref().is_some_and(|s| s.watching) {
                    ("●", t.verdigris)
                } else {
                    ("●", t.muted)
                };
                let right = match scanning {
                    Some(sc) => format!("{}/{}", sc.done, sc.total),
                    None => tracks.to_string(),
                };
                let w = area.width as usize;
                let name_w = w.saturating_sub(right.len() + 5);
                Line::from(vec![
                    Span::styled(format!(" {dot} "), base.fg(dot_color)),
                    Span::styled(pad(&truncate(&name, name_w), name_w), base.fg(t.text)),
                    Span::styled(format!(" {right} "), base.fg(t.muted)),
                ])
            }
            SideEntry::Mix { name, .. } => {
                let playing = app
                    .b
                    .mix
                    .as_ref()
                    .and_then(|m| m.saved)
                    .is_some_and(|id| matches!(e, SideEntry::Mix { id: x, .. } if *x == id));
                let w = (area.width as usize).saturating_sub(3);
                Line::from(vec![
                    Span::styled(" ∞ ", base.fg(t.verdigris)),
                    Span::styled(
                        pad(&truncate(name, w), w),
                        if playing {
                            base.fg(t.verdigris).add_modifier(Modifier::BOLD)
                        } else {
                            base.fg(t.text)
                        },
                    ),
                ])
            }
            SideEntry::Favorite { label, .. } => {
                let w = (area.width as usize).saturating_sub(3);
                Line::from(vec![
                    Span::styled(" ★ ", base.fg(t.copper)),
                    Span::styled(pad(&truncate(label, w), w), base.fg(t.text)),
                ])
            }
            SideEntry::Label(l) => {
                Line::from(Span::styled(format!(" {l}"), Style::default().fg(t.muted)))
            }
            SideEntry::Gap => Line::from(""),
        };
        lines.push(line);
    }
    f.render_widget(Paragraph::new(lines), area);
}

/// Around the sidebar's list: the header above it, and with another
/// player's app on screen, that it's a remote control and the way out
/// below. Gives the room left between them.
fn draw_sidebar_frame(f: &mut Frame, app: &mut App, area: Rect) -> Rect {
    let far = app.b.is_far();
    let [head, list, exit] = Layout::vertical([
        Constraint::Length(if far { 3 } else { 2 }),
        Constraint::Min(0),
        Constraint::Length(if far { 3 } else { 0 }),
    ])
    .areas(area);
    let t = &app.theme;
    let orange = Style::default().fg(t.remote);
    let mut lines = vec![Line::from(vec![
        Span::styled(
            " Patina",
            Style::default().fg(t.text).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "Player",
            Style::default()
                .fg(t.verdigris)
                .add_modifier(Modifier::BOLD),
        ),
    ])];
    if far {
        lines.push(Line::from(Span::styled(" remote", orange)));
    }
    f.render_widget(Paragraph::new(lines), head);
    if !far {
        return list;
    }
    app.exit_area = exit;
    let t = &app.theme;
    let chosen = app.on_exit && app.focus == Focus::Sidebar;
    f.render_widget(
        Paragraph::new(Line::from("Exit remote control").centered())
            .style(if chosen { orange.bg(t.raised) } else { orange })
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(orange),
            ),
        exit,
    );
    list
}

// ----- Library levels -----
