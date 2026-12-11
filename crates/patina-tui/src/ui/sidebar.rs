//! The sidebar.

use super::*;

pub(super) const SIDEBAR_W: u16 = 24;

pub(super) fn draw_sidebar(f: &mut Frame, app: &mut App, area: Rect) {
    app.sidebar_area = area;
    if area.width == 0 {
        return;
    }
    let t = &app.theme;
    f.render_widget(Block::default().style(Style::default().bg(t.surface)), area);
    let status = app.b.service.as_ref().map(|s| s.status());
    let focused = app.focus == Focus::Sidebar;
    let mut lines = Vec::new();
    for (i, e) in app.b.sidebar.iter().enumerate() {
        let sel = i == app.b.sidebar_sel;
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

// ----- Library levels -----
