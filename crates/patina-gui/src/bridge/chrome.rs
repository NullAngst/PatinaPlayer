//! What frames every view: the title, the buttons, the theme's colors,
//! and what an empty view says.

use super::*;
use crate::system_theme::SystemColors;

impl State {
    /// Columns, title actions and layout for the open level. Every view
    /// that can be played as a whole gets Play and Shuffle up front.
    pub(super) fn chrome(&self) -> (i32, Vec<&'static str>, Vec<(&'static str, String)>) {
        let (layout, cols, mut acts) = self.chrome_base();
        let src = self.b.level().map(|l| l.source.clone());
        match (self.b.section, &src) {
            (Section::Queue, _) if self.b.mix.as_ref().is_some_and(|m| m.saved.is_none()) => {
                acts.push(("save-mix", "Save this mix".into()));
            }
            (Section::Genres, Some(Source::Section(_))) if !self.b.genre_marks.is_empty() => {
                let n = self.b.genre_marks.len();
                acts.push((
                    "genre-mix",
                    if n == 1 {
                        "Play mix".into()
                    } else {
                        format!("Play mix of {n} genres")
                    },
                ));
                acts.push(("clear-marks", "Clear marks".into()));
            }
            (_, Some(Source::Genre { .. } | Source::ArtistAlbums(_) | Source::Album { .. }))
                if self.b.has_mixes() =>
            {
                acts.push(("mix", "Mix".into()));
            }
            _ => {}
        }
        // An album, artist, playlist or folder with server songs in it can
        // be kept offline whole.
        if let Some(pinned) = self.b.view_pin_state() {
            acts.push((
                "pin",
                if pinned {
                    "Kept offline".into()
                } else {
                    "Keep offline".into()
                },
            ));
        }
        if self.b.ipod_connected() && self.b.can_play_view() {
            acts.push(("ipod", "Send to iPod".into()));
        }
        // Look again: the server synced, the folders checked, the feeds
        // fetched (Podcasts has its own). Last, so on a phone it's in the
        // "…" menu.
        let refreshable = matches!(
            self.b.section,
            Section::Folders
                | Section::Artists
                | Section::Albums
                | Section::Songs
                | Section::Genres
                | Section::Playlists
        ) && (self.b.depth() == 1 || matches!(src, Some(Source::Folder(_))));
        if self.b.can_play_view() && !acts.iter().any(|(a, _)| *a == "play") {
            acts.splice(
                0..0,
                [
                    ("play", "Play".into()),
                    ("shuffle", "Shuffle".into()),
                    ("queue", "Add to queue".into()),
                    ("playlist", "Add to playlist".into()),
                ],
            );
        }
        if refreshable && !acts.iter().any(|(a, _)| *a == "refresh") {
            acts.push(("refresh", "Refresh".into()));
        }
        (layout, cols, acts)
    }

    pub(super) fn chrome_base(&self) -> (i32, Vec<&'static str>, Vec<(&'static str, String)>) {
        let src = self.b.level().map(|l| l.source.clone());
        let prefs = &self.b.prefs;
        let tracks_cols = vec!["#", "Title", "Artist", "Album", "Time"];
        match (self.b.section, src) {
            (Section::Queue, _) => (2, vec![], vec![]),
            (_, Some(Source::Album { .. })) => (
                0,
                vec!["#", "Title", "Artist", "Plays", "Time"],
                vec![
                    ("play", "Play".into()),
                    ("shuffle", "Shuffle".into()),
                    ("queue", "Add to queue".into()),
                    ("playlist", "Add to playlist".into()),
                ],
            ),
            (Section::Albums, Some(Source::Section(_))) => (
                1,
                vec![],
                vec![("sort", format!("Sort: {}", prefs.album_sort.label()))],
            ),
            (_, Some(Source::ArtistAlbums(_))) => (1, vec![], vec![]),
            (_, Some(Source::Genre { .. })) if !prefs.genre_songs => {
                (1, vec![], vec![("mode", "Show songs".into())])
            }
            (_, Some(Source::Genre { .. })) => {
                (0, tracks_cols, vec![("mode", "Show albums".into())])
            }
            (Section::MostListened, Some(Source::Section(_))) => (0, vec![], vec![]),
            (_, Some(Source::Period(_))) => (0, vec![], vec![]),
            (Section::ByMonth, Some(Source::Section(_))) => {
                (0, vec!["", "Month", "Listened", "", "Plays"], vec![])
            }
            (Section::TopAlbums, Some(Source::Section(_))) => {
                (0, vec!["#", "Album", "Artist", "Year", "Plays"], vec![])
            }
            (Section::TopArtists, Some(Source::Section(_))) => {
                (0, vec!["#", "Artist", "Albums", "", "Plays"], vec![])
            }
            (Section::Songs, Some(Source::Section(_))) => (
                0,
                tracks_cols,
                vec![
                    ("sort", format!("Sort: {}", prefs.song_sort.label())),
                    (
                        "reverse",
                        if prefs.song_desc {
                            "Reversed".into()
                        } else {
                            "Reverse".into()
                        },
                    ),
                ],
            ),
            // A grid of pictures, like Albums, or a list.
            (Section::Artists, Some(Source::Section(_))) => (
                if prefs.artist_list { 0 } else { 1 },
                if prefs.artist_list {
                    vec!["", "Artist", "Albums", "", "Tracks"]
                } else {
                    vec![]
                },
                vec![
                    (
                        "mode",
                        match prefs.artist_mode {
                            patina_core::library::ArtistMode::AlbumArtist => {
                                "By album artist".into()
                            }
                            patina_core::library::ArtistMode::TrackArtist => {
                                "By track artist".into()
                            }
                        },
                    ),
                    (
                        "view",
                        if prefs.artist_list {
                            "Grid".into()
                        } else {
                            "List".into()
                        },
                    ),
                ],
            ),
            (Section::Genres, Some(Source::Section(_))) => {
                (0, vec!["", "Genre", "Albums", "", "Tracks"], vec![])
            }
            (Section::Playlists, Some(Source::Section(_))) => (
                0,
                vec!["", "Playlist", "", "", "Tracks"],
                vec![
                    ("new", "New playlist".into()),
                    ("new-smart", "New smart playlist".into()),
                    ("import", "Import…".into()),
                ],
            ),
            (_, Some(Source::Playlist { .. })) => {
                (0, tracks_cols, vec![("export", "Export…".into())])
            }
            (_, Some(Source::Smart { .. })) => (
                0,
                tracks_cols,
                vec![
                    ("smart-edit", "Edit".into()),
                    ("export", "Export…".into()),
                    ("smart-export", "Export rules…".into()),
                ],
            ),
            (Section::History, _) => (0, tracks_cols, vec![]),
            (Section::Ipod, _) => (0, vec![], vec![]),
            (Section::Radio, _) => (
                0,
                vec!["", "Station", "Last test", "", ""],
                vec![("new", "New station".into())],
            ),
            (Section::Podcasts, Some(Source::Section(_))) => (
                0,
                vec!["", "Podcast", "Author", "", "Episodes"],
                vec![
                    ("subscribe", "Subscribe".into()),
                    ("refresh", "Refresh".into()),
                ],
            ),
            (_, Some(Source::Podcast { .. })) => (
                0,
                vec!["", "Episode", "Published", "Progress", "Length"],
                vec![("refresh", "Refresh".into())],
            ),
            (Section::Downloads, _) => (0, vec![], vec![]),
            (Section::Settings, _) => (
                0,
                vec![],
                vec![
                    ("open-groups", "Open all".into()),
                    ("fold-groups", "Fold all".into()),
                ],
            ),
            (s, _) if s.is_settings_page() => (0, vec![], vec![]),
            // Mixed artists, albums and songs: the group headings label them.
            (_, Some(Source::Search(_))) => (0, vec![], vec![]),
            (_, Some(Source::Folder(_))) => (0, tracks_cols, vec![]),
            (Section::Folders, Some(Source::Section(_))) => {
                (0, vec!["", "Folder", "", "", "Tracks"], vec![])
            }
            _ => (0, tracks_cols, vec![]),
        }
    }

    /// What an empty view says: why it's empty, and what fills it.
    /// `touch` words it for a finger: a long press, not a right-click.
    pub(super) fn empty_text(&self, touch: bool) -> String {
        if let Some(e) = &self.b.view_error {
            return e.clone();
        }
        let menu = if touch { "Long-press" } else { "Right-click" };
        match self.b.level().map(|l| &l.source) {
            Some(Source::Playlist { id, .. }) if *id == HEARTED && !self.classic() => {
                "No hearted songs yet. While a song plays, tap the heart in the player.".into()
            }
            Some(Source::Playlist { id, .. }) if *id == HEARTED => {
                "No hearted songs yet. While a song plays, tap the heart in the bar at the bottom or on Now Playing.".into()
            }
            Some(Source::Search(q)) if q.is_empty() => "Type to search the library.".into(),
            Some(Source::Search(_)) => "No matches.".into(),
            Some(Source::Section(Section::Playlists)) => "No playlists yet. Make one with New playlist.".into(),
            Some(Source::Playlist { .. }) => {
                format!("This playlist is empty. {menu} a song, album or folder and choose Add to playlist.")
            }
            Some(Source::Section(Section::Downloads)) => {
                format!("Nothing kept offline. {menu} a song, album, folder or playlist and choose Keep offline.")
            }

            Some(Source::Section(Section::Radio)) => "No stations yet. Add one with New station: a name, then its stream or playlist URL.".into(),
            Some(Source::Section(Section::Podcasts)) => "No podcasts yet. Subscribe with a feed URL.".into(),
            Some(Source::Section(Section::History)) => {
                "Nothing played yet. Songs land here once they count as played: half of one, or four minutes of it.".into()
            }
            Some(Source::Smart { .. }) => {
                "Nothing in the library matches this smart playlist right now. Edit changes what it looks for.".into()
            }
            Some(Source::Section(Section::MostListened | Section::TopAlbums | Section::TopArtists | Section::ByMonth)) => {
                "Nothing played yet. A song counts once you've heard half of it, or four minutes of it, whichever comes first.".into()
            }
            Some(Source::Podcast { .. }) => {
                if self.b.podcast_status().is_some_and(|p| p.refreshing) {
                    "Fetching the feed…".into()
                } else {
                    "No episodes with audio in this feed.".into()
                }
            }
            _ => {
                if self.b.library_status().is_some_and(|s| !s.ready) {
                    "Scanning your folders…".into()
                } else if self.no_music() {
                    "No music yet. Add a folder from this device, or a server.".into()
                } else {
                    "Nothing here.".into()
                }
            }
        }
    }

    /// Everything a row shows that isn't in its item: Favorites, genres
    /// marked for a mix, what greys out with a server away, what's pinned,
    /// the mix playing, an iPod. A change in any of these builds the rows
    /// again.
    pub(super) fn decor_stamp(&self) -> u64 {
        let one = |x: &dyn Fn(&mut std::collections::hash_map::DefaultHasher)| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            x(&mut h);
            h.finish()
        };
        // Favorites in any order: their hashes added up.
        let favs = self
            .fav_keys
            .iter()
            .map(|k| one(&|h| k.hash(h)))
            .fold(0u64, u64::wrapping_add);
        one(&|h| {
            favs.hash(h);
            for g in &self.b.genre_marks {
                g.norm.hash(h);
            }
            if self.b.avail.any_offline() {
                self.b.avail.stamp.hash(h);
            }
            for p in &self.b.cache_status.pins {
                p.pin.id.hash(h);
            }
            self.b.mix.as_ref().and_then(|m| m.saved).hash(h);
            self.b.ipod_connected().hash(h);
            self.b.config.appearance.theme.is_kawaii().hash(h);
        })
    }

    /// The system's colors for the System theme: this device's, or those
    /// of the one being controlled.
    pub(super) fn system_colors(&mut self) -> Option<SystemColors> {
        if !self.b.is_far() {
            let own = platform::system_colors();
            self.b.system_colors = own.as_ref().map(SystemColors::to_flat);
            return own;
        }
        SystemColors::from_flat(self.b.system_colors.as_deref()?)
    }

    /// Send the theme's colors to the home screen widget when they change:
    /// a new theme, or for System, a new wallpaper or dark mode. Read from
    /// the window's own palette, so the widget matches it exactly.
    pub(super) fn sync_widget_colors(&mut self, ui: &AppWindow) {
        let p = ui.global::<P>();
        let c = platform::WidgetColors {
            surface: p.get_surface().as_argb_encoded(),
            border: p.get_border().as_argb_encoded(),
            text: p.get_text().as_argb_encoded(),
            muted: p.get_muted().as_argb_encoded(),
            accent: p.get_verdigris().as_argb_encoded(),
        };
        if self.widget_sent != Some(c) {
            self.widget_sent = Some(c);
            platform::widget_colors(&c);
        }
    }

    /// Android's system bars, in the window's own units. Worked out again
    /// when the scale changes too: Android can send the bars before the
    /// window has its real scale, and bars turned into window units at a
    /// scale of 1 came out two to three times too tall, leaving a gap
    /// under the status bar and over the navigation bar.
    pub(super) fn sync_insets(&mut self, ui: &AppWindow) {
        let px = platform::insets();
        let scale = ui.window().scale_factor().max(0.1);
        if px == self.insets && scale == self.insets_scale {
            return;
        }
        self.insets = px;
        self.insets_scale = scale;
        let l = |v: i32| v as f32 / scale;
        ui.set_sys_left(l(px[0]));
        ui.set_sys_top(l(px[1]));
        ui.set_sys_right(l(px[2]));
        ui.set_sys_bottom(l(px[3]));
    }
}
