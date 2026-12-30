//! Drawing. Sidebar on the left, the open view in the middle, the queue
//! panel on the right when it's toggled on, and the two-line bottom bar.

use patina_core::{PlayState, Repeat};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Cell, Clear, Paragraph, Row, Table};

use crate::app::{App, CastRow, Crossing, Focus, InputPurpose, Modal, PlayerRow};
use patina_core::browse::SideEntry;
use patina_core::browse::{Control, Item, Section, Source, fmt_duration, fmt_length};
use patina_core::remote::ServerState;

mod bar;
mod crossing;
mod eq_curve;
mod help;
mod item_row;
mod level;
mod lyrics;
mod now_playing;
mod output_on;
mod popups;
mod queue;
mod sidebar;
mod tag_form;
mod text;

use bar::*;
use crossing::*;
use eq_curve::*;
use help::*;
use item_row::*;
use level::*;
use lyrics::*;
use now_playing::*;
use output_on::*;
use popups::*;
use queue::*;
use sidebar::*;
use tag_form::*;
use text::*;

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    f.render_widget(
        Block::default().style(Style::default().bg(app.theme.bg).fg(app.theme.text)),
        area,
    );
    if let Some(c) = &app.crossing {
        return draw_crossing(f, app, area, c);
    }

    let toast_h = u16::from(app.toast.is_some());
    let [main, toast, bar] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(toast_h),
        Constraint::Length(2),
    ])
    .areas(area);

    let side_w = if area.width >= 70 { SIDEBAR_W } else { 0 };
    // The lyrics, while they're up, take the panel's place.
    let lyrics = app.b.lyrics().is_some();
    let queue_w = if lyrics && area.width >= 90 {
        LYRICS_W.min(area.width / 3)
    } else if app.queue_panel && area.width >= 100 {
        QUEUE_W
    } else {
        0
    };
    let [side, content, panel] = Layout::horizontal([
        Constraint::Length(side_w),
        Constraint::Min(20),
        Constraint::Length(queue_w),
    ])
    .areas(main);

    draw_sidebar(f, app, side);
    let content = draw_doing_there(f, app, content);
    if app.b.section == Section::Queue {
        draw_queue(f, app, content);
    } else {
        draw_level(f, app, content);
    }
    if queue_w > 0 && lyrics {
        draw_lyrics_panel(f, app, panel);
    } else if queue_w > 0 {
        draw_queue_panel(f, app, panel);
    }
    draw_toast(f, app, toast);
    draw_bar(f, app, bar);

    match &app.modal {
        Modal::Help => draw_help(f, app, area),
        Modal::Palette { query, selected } => draw_palette(f, app, area, query, *selected),
        Modal::Input { purpose, buf } if !matches!(purpose, InputPurpose::Search) => {
            let title = match purpose {
                InputPurpose::NewPlaylist { .. } => "New playlist",
                InputPurpose::RenamePlaylist { .. } => "Rename playlist",
                InputPurpose::RenameMix { .. } => "Rename mix",
                InputPurpose::Search => "",
                InputPurpose::StationName { edit: None } => "New station: name",
                InputPurpose::StationName { .. } => "Edit station: name",
                InputPurpose::StationUrl { .. } => "Station URL (stream, .pls, .m3u or .m3u8)",
                InputPurpose::FeedUrl => "Podcast feed URL",
                InputPurpose::AddFolder => "Add a music folder",
                InputPurpose::SetValue { label, .. } => label.as_str(),
                InputPurpose::RenameServer(_) => "Server: new name",
                InputPurpose::PlexByHand => "Plex server: address, a space, then its X-Plex-Token",
                InputPurpose::IcecastUrl => "Icecast server address (radio.example.com:8000)",
                InputPurpose::ServerName(f) if f.old.is_some() => "Server: name",
                InputPurpose::ServerName(_) => "New server: a name for it",
                InputPurpose::ServerUrl(_) => "Server address (https://music.example.com)",
                InputPurpose::ServerUser(_) => "User name (empty if you'll give an API key)",
                InputPurpose::ServerSecret(f) if f.old.is_some() => {
                    "Password or API key (empty keeps the saved one)"
                }
                InputPurpose::ServerSecret(_) => "Password or API key",
                InputPurpose::ServerPlaylist { .. } => "New playlist on the server",
                InputPurpose::EqPresetName => "Save the EQ as a preset called",
                InputPurpose::AmpPresetName => "Save the amp stack as a preset called",
                InputPurpose::EqImport => "AutoEq or APO file (ParametricEQ.txt, GraphicEQ.txt)",
                InputPurpose::SmartName { edit: None, .. } => "New smart playlist: a name",
                InputPurpose::SmartName { .. } => "Rename smart playlist",
                InputPurpose::SmartQuery { .. } => {
                    "Songs where (Enter goes on to songs to leave out, Esc cancels)"
                }
                InputPurpose::SmartExclude { .. } => {
                    "Leave out songs where (empty for none; Enter saves, Esc cancels)"
                }
                InputPurpose::Export { queue: true } => "Export the queue as M3U8 to",
                InputPurpose::Export { .. } => "Export as M3U8 to",
                InputPurpose::ExportRules => "Export the smart playlist's rules to",
                InputPurpose::FindSetting => "Find a setting (empty shows them all)",
                InputPurpose::Import => "Import an .m3u, .m3u8, .pls or .smart.toml file",
                InputPurpose::CastSnapcast => {
                    "Snapcast server: host or host:port (its TCP source, 4953 unless changed)"
                }
                InputPurpose::PlayerAddr => "Player to control: host or host:port",
                InputPurpose::PlayerCode { .. } => {
                    "Its code (Settings, Remote control, on that one)"
                }
                InputPurpose::PlayAddr | InputPurpose::RoomAddr => {
                    "PatinaPlayer to play on: host or host:port"
                }
                InputPurpose::PlayCode { .. } | InputPurpose::RoomCode { .. } => {
                    "Its code or PIN (on its screen, or in its Settings, Remote control)"
                }
                InputPurpose::Sleep if app.snap.sleep.is_some() => {
                    "Sleep timer (empty turns it off)"
                }
                InputPurpose::Sleep => "Sleep timer: pause after, or at",
            };
            // Passwords show as dots.
            let shown = if matches!(purpose, InputPurpose::ServerSecret(_)) {
                "•".repeat(buf.chars().count())
            } else {
                buf.clone()
            };
            match purpose {
                // The query is checked as it's typed: what it matches, or
                // why it doesn't work.
                InputPurpose::SmartQuery { exclude, .. } => {
                    let (note, warn) = if buf.trim().is_empty() && exclude.trim().is_empty() {
                        (
                            format!(
                                "Empty matches every song. {}",
                                patina_core::library::smart::HELP
                            ),
                            false,
                        )
                    } else {
                        let c = app.b.check_smart(buf, exclude);
                        (c.message, !c.ok)
                    };
                    draw_input_note(f, app, area, title, &shown, &note, warn);
                }
                // The same check, with this box as the songs to leave out.
                InputPurpose::SmartExclude { query, .. } => {
                    let c = app.b.check_smart(query, buf);
                    let note = if buf.trim().is_empty() {
                        format!(
                            "{}. Rules here take songs out, like: artist is \"the beatles\"",
                            c.message
                        )
                    } else {
                        c.message
                    };
                    draw_input_note(f, app, area, title, &shown, &note, !c.ok);
                }
                // When it would pause, as it's typed, or what's wrong.
                InputPurpose::Sleep => {
                    let (note, warn) = if buf.trim().is_empty() {
                        match app.snap.sleep {
                            Some(t) => (
                                format!("{}. Enter on empty turns it off", t.describe()),
                                false,
                            ),
                            None => (patina_core::sleep::HELP.to_string(), false),
                        }
                    } else {
                        match patina_core::sleep::parse(buf) {
                            Ok(t) => (t.describe(), false),
                            Err(e) => (e, true),
                        }
                    };
                    draw_input_note(f, app, area, title, &shown, &note, warn);
                }
                _ => draw_input_box(f, app, area, title, &shown),
            }
        }
        Modal::NowPlaying => draw_now_playing(f, app, area),
        Modal::PickPlaylist {
            title,
            servers,
            rows,
            selected,
            ..
        } => {
            let names: Vec<String> = std::iter::once("New playlist…".to_string())
                .chain(servers.iter().map(|s| format!("New playlist on {s}…")))
                .chain(rows.iter().map(|r| match &r.server {
                    Some(s) => format!("{}  ({}, on {s})", r.name, r.items),
                    None => format!("{}  ({})", r.name, r.items),
                }))
                .collect();
            draw_pick(f, app, area, title, &names, *selected, true);
        }
        Modal::PickDlna { found, selected } => {
            let names: Vec<String> = found.iter().map(|f| f.label()).collect();
            let title = if found.len() == 1 {
                "Found a DLNA server. Enter adds it"
            } else {
                "Found DLNA servers. Enter adds one"
            };
            draw_pick(f, app, area, title, &names, *selected, false);
        }
        Modal::PickChoice {
            title,
            options,
            selected,
            ..
        } => draw_pick(f, app, area, title, &labels(options), *selected, false),
        Modal::PickCast { rows, selected, .. } => {
            let on = app.b.casting();
            let known = app.b.known_addrs();
            let here = match app.b.link() {
                Some(l) => l.name(),
                None => "This device".into(),
            };
            let names: Vec<String> = rows
                .iter()
                .map(|r| match r {
                    CastRow::Here if on.is_none() => format!("{here}   (playing)"),
                    CastRow::Here => here.clone(),
                    CastRow::To(t) => {
                        let mut name = app.b.cast_label(t);
                        if on.as_ref() == Some(t) {
                            name.push_str("   (playing)");
                        }
                        match known.contains(&t.addr) {
                            true => format!("{} [x]", pad(&name, 43)),
                            false => name,
                        }
                    }
                    CastRow::Looking => "Looking for devices…".to_string(),
                    CastRow::Patina => "A PatinaPlayer, by address…".to_string(),
                    CastRow::OwnSound => "This device's own sound…".to_string(),
                    CastRow::Snapcast => "A Snapcast server, by address…".to_string(),
                })
                .collect();
            draw_pick(
                f,
                app,
                area,
                "Play on. Enter picks, x forgets",
                &names,
                *selected,
                false,
            );
        }
        Modal::Rooms { rows, selected, .. } => draw_rooms(f, app, area, rows, *selected),
        Modal::PickOwnDevice { options, selected } => {
            let title = "This device's own sound. Enter picks";
            draw_pick(f, app, area, title, &labels(options), *selected, false);
        }
        Modal::PickPlayer { rows, selected, .. } => {
            let names: Vec<String> = rows
                .iter()
                .map(|r| match r {
                    PlayerRow::Found(p) if p.known => format!("{} [x]", pad(&p.label(), 43)),
                    PlayerRow::Found(p) => p.label(),
                    PlayerRow::Looking => "Looking for players…".to_string(),
                    PlayerRow::Type => "By address…".to_string(),
                })
                .collect();
            let title = "Control a device. Enter picks, x forgets";
            draw_pick(f, app, area, title, &names, *selected, false);
        }
        Modal::PickRate {
            title, selected, ..
        } => {
            let opts: Vec<String> = (0..=5u8)
                .map(|n| {
                    if n == 0 {
                        "☆☆☆☆☆  no rating".to_string()
                    } else {
                        patina_core::browse::marks::stars_text(n)
                    }
                })
                .collect();
            draw_pick(f, app, area, title, &opts, *selected, false)
        }
        Modal::Tags(e) => draw_tag_form(f, app, area, e),
        Modal::Confirm { msg, .. } => draw_confirm(f, app, area, msg),
        _ => {}
    }
}

/// What a setting's choices are called.
fn labels(options: &[(String, String)]) -> Vec<String> {
    options.iter().map(|(_, l)| l.clone()).collect()
}

/// Over the open view while controlling another player: what it does and on
/// which device, and the way out. Gives the room left under it.
fn draw_doing_there(f: &mut Frame, app: &App, area: Rect) -> Rect {
    let Some(doing) = app.b.doing_there() else {
        return area;
    };
    const OUT: &str = "Ctrl+X exits ";
    let [line, rest] = Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
    // A place of its own for each, so a name in wide letters doesn't push
    // the way out off the screen.
    let [said, out] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(OUT.len() as u16)]).areas(line);
    let doing = truncate(&doing, (said.width as usize).saturating_sub(2));
    let style = Style::default();
    f.render_widget(
        Paragraph::new(format!(" {doing}")).style(style.fg(app.theme.remote)),
        said,
    );
    f.render_widget(Paragraph::new(OUT).style(style.fg(app.theme.muted)), out);
    rest
}

fn draw_toast(f: &mut Frame, app: &App, area: Rect) {
    let t = &app.theme;
    let Some((msg, _, err)) = &app.toast else {
        return;
    };
    let (tag, color) = if *err {
        (" ! ", t.copper)
    } else {
        (" · ", t.verdigris)
    };
    let p = Paragraph::new(Line::from(vec![
        Span::styled(tag, Style::default().fg(t.bg).bg(color)),
        Span::styled(format!(" {msg}"), Style::default().fg(color)),
    ]))
    .style(Style::default().bg(t.surface));
    f.render_widget(p, area);
}

// ----- Sidebar -----
