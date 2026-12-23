//! The sidebar: its entries, which groups are folded, and when it shows.

use super::*;

impl State {
    pub(super) fn sync_side(&mut self, ui: &AppWindow) {
        ui.set_scope_label(ss(self.b.scope().label()));
        let in_settings = self.b.section == Section::Settings;
        ui.set_search_settings(in_settings);
        // Settings narrowed, then left: it's all there next time, and the
        // box is empty for the library.
        if !in_settings && !self.b.settings_filter().is_empty() {
            self.b.set_settings_filter("");
            ui.set_search_text(SharedString::new());
        }
        let icons = ui.global::<Icons>();
        let kawaii = self.look().theme.is_kawaii();
        let np = ui.get_np_open();
        self.np_shown = np;
        let status = self.b.library_status();
        let open_folder = match self.b.level().map(|l| &l.source) {
            Some(Source::Folder(p)) if self.b.section == Section::Folders => Some(p.clone()),
            _ => None,
        };
        // Now Playing first. It isn't one of the core's sections (the
        // terminal app opens it as a popup), so it's added here and the
        // sidebar's rows map to the core's through side_map.
        let now_playing = SideItem {
            kind: 0,
            label: ss("Now Playing"),
            sub: ss(if kawaii { "いま きいてる" } else { "" }),
            icon: icons.get_now_playing(),
            active: np,
            count: SharedString::new(),
            dot: 0,
        };
        // Groups folded to their heading: what's under them, up to the next
        // gap or heading, is left out.
        // In icons only there are no headings to open them from, so
        // nothing is folded there.
        let icons_only = ui.get_side_folded() && !ui.get_drawer();
        let folded = if icons_only {
            Vec::new()
        } else {
            self.side_folded()
        };
        let mut map = vec![SideTarget::NowPlaying];
        let mut skipping = false;
        let shown: Vec<(usize, &SideEntry)> = self
            .b
            .sidebar
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                match e {
                    SideEntry::Label(l) => {
                        skipping = folded.iter().any(|f| f == l);
                        return true;
                    }
                    SideEntry::Gap => skipping = false,
                    _ => {}
                }
                !skipping
            })
            .collect();
        for (j, e) in &shown {
            map.push(match e {
                SideEntry::Label(l) => SideTarget::Fold(l),
                SideEntry::Gap => SideTarget::Nothing,
                _ => SideTarget::Core(*j),
            });
        }
        self.side_map = map;
        let items: Vec<SideItem> = std::iter::once(now_playing)
            .chain(shown.into_iter().map(|(_, e)| match e {
                SideEntry::Section(s) => SideItem {
                    kind: 0,
                    label: ss(match s {
                        Section::Ipod => self.b.ipod_name().unwrap_or_else(|| "iPod".into()),
                        _ => s.label().to_string(),
                    }),
                    sub: ss(if kawaii { jp_section(*s) } else { "" }),
                    icon: match s {
                        Section::Folders => icons.get_folders(),
                        Section::Artists => icons.get_artists(),
                        Section::Albums => icons.get_albums(),
                        Section::Songs => icons.get_songs(),
                        Section::Genres => icons.get_genres(),
                        Section::Playlists => icons.get_playlists(),
                        Section::Radio => icons.get_radio(),
                        Section::Podcasts => icons.get_podcasts(),
                        Section::Queue => icons.get_queue(),
                        Section::Downloads => icons.get_downloads(),
                        Section::Settings => icons.get_settings(),
                        Section::Eq => icons.get_eq(),
                        Section::Amp => icons.get_amp(),
                        Section::MostListened => icons.get_most_listened(),
                        Section::TopAlbums => icons.get_top_albums(),
                        Section::TopArtists => icons.get_top_artists(),
                        Section::History => icons.get_history(),
                        Section::Ipod => icons.get_ipod(),
                        Section::Plex => icons.get_plex(),
                        Section::MusicServers => icons.get_servers(),
                        Section::Dlna => icons.get_dlna(),
                        Section::Icecast => icons.get_icecast(),
                        Section::Snapcast => icons.get_snapcast(),
                    },
                    active: *s == self.b.section && !np,
                    count: ss(if *s == Section::Queue {
                        let n = self.b.player.queue().len();
                        if n > 0 { n.to_string() } else { String::new() }
                    } else {
                        String::new()
                    }),
                    dot: 0,
                },
                SideEntry::Source {
                    path,
                    tracks,
                    server: Some(state),
                    ..
                } => SideItem {
                    kind: 1,
                    sub: SharedString::new(),
                    label: ss(patina_core::remote::server_of(path).unwrap_or("server")),
                    count: ss(match state {
                        ServerState::Syncing { done, total } if *total > 0 => {
                            format!("{done}/{total}")
                        }
                        ServerState::Offline(_) => "offline".into(),
                        ServerState::NoPassword | ServerState::BadLogin => "login".into(),
                        _ => tracks.to_string(),
                    }),
                    icon: SharedString::new(),
                    active: open_folder.as_ref() == Some(path) && !np,
                    dot: match state {
                        ServerState::Ready => 0,
                        ServerState::Syncing { .. } | ServerState::Connecting => 1,
                        _ => 2,
                    },
                },
                SideEntry::Source {
                    path,
                    tracks,
                    present,
                    server: None,
                } => {
                    let scanning = status
                        .as_ref()
                        .and_then(|s| s.scanning.as_ref())
                        .filter(|sc| sc.root == *path && sc.total > 0);
                    SideItem {
                        kind: 1,
                        sub: SharedString::new(),
                        label: ss(path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.display().to_string())),
                        count: ss(match scanning {
                            Some(sc) => format!("{}/{}", sc.done, sc.total),
                            None if !present => "missing".into(),
                            None => tracks.to_string(),
                        }),
                        icon: SharedString::new(),
                        active: open_folder.as_ref() == Some(path) && !np,
                        dot: if !present {
                            2
                        } else if scanning.is_some() {
                            1
                        } else if status.as_ref().is_some_and(|s| s.watching) {
                            0
                        } else {
                            3
                        },
                    }
                }
                SideEntry::Favorite { label, .. } => SideItem {
                    kind: 4,
                    label: ss(label),
                    sub: SharedString::new(),
                    icon: icons.get_star(),
                    active: false,
                    count: SharedString::new(),
                    dot: 0,
                },
                SideEntry::Mix { id, name } => SideItem {
                    kind: 0,
                    label: ss(name),
                    sub: SharedString::new(),
                    icon: icons.get_radio(),
                    active: self.b.mix.as_ref().and_then(|m| m.saved) == Some(*id) && !np,
                    count: SharedString::new(),
                    dot: 0,
                },
                SideEntry::Label(l) => SideItem {
                    kind: 2,
                    label: ss(l.to_uppercase()),
                    sub: ss(if kawaii { jp_label(l) } else { "" }),
                    // Open: the chevron points down.
                    active: !folded.iter().any(|f| f == l),
                    ..Default::default()
                },
                SideEntry::Gap => SideItem {
                    kind: 3,
                    ..Default::default()
                },
            }))
            .collect();
        if self.side.row_count() == items.len() {
            for (i, it) in items.into_iter().enumerate() {
                if self.side.row_data(i).as_ref() != Some(&it) {
                    self.side.set_row_data(i, it);
                }
            }
        } else {
            self.side.set_vec(items);
        }
    }

    /// Draw the sidebar again on this tick. How it's folded is up to this
    /// device, so while another player's app is in the window, nothing in
    /// that says it changed.
    pub(super) fn side_again(&mut self) {
        self.last_side_gen = u64::MAX;
    }

    /// The sidebar groups folded to their heading. Until one's been folded
    /// or opened by hand, Sources and Play on start folded once there's
    /// somewhere to play from (a music folder or a server): set up, they're
    /// visited now and then, and the rest of the sidebar gets the room.
    pub(super) fn side_folded(&self) -> Vec<String> {
        if let Some(f) = &self.layout().sidebar_folded {
            return f.clone();
        }
        let set_up = !self.b.config.library.folders.is_empty() || !self.b.config.servers.is_empty();
        if set_up {
            vec!["Sources".into(), "Play on".into()]
        } else {
            Vec::new()
        }
    }
}

/// The side panel's tab showing: 0 lyrics, 1 info, 2 queue, -1 none. The
/// same as `side-shown` in `app.slint`.
pub(super) fn side_shown(ui: &AppWindow) -> i32 {
    let open = [
        ui.get_lyrics_open(),
        ui.get_info_open(),
        ui.get_queue_panel(),
    ];
    let tab = ui.get_side_tab();
    if (0..3).contains(&tab) && open[tab as usize] {
        return tab;
    }
    [1, 0, 2]
        .into_iter()
        .find(|&t| open[t as usize])
        .unwrap_or(-1)
}

/// What a row of the sidebar does when it's clicked.
#[derive(Debug, Clone, Copy)]
pub(super) enum SideTarget {
    NowPlaying,
    /// The core's sidebar entry at this index.
    Core(usize),
    /// A group's heading: fold it, or open it.
    Fold(&'static str),
    Nothing,
}
