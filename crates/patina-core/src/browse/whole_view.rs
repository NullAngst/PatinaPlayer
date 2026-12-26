//! Acting on everything a view shows: Play, Shuffle and Add to queue.

use super::*;

impl Browser {
    /// Whether the open view has a "play all": anything built from the
    /// library, but not stations, podcasts, or lists of lists (genres,
    /// playlists) where the same song would come up more than once.
    pub fn can_play_view(&self) -> bool {
        let Some(level) = self.level() else {
            return false;
        };
        let playable = !matches!(
            level.source,
            Source::Section(
                Section::Radio
                    | Section::Podcasts
                    | Section::Queue
                    | Section::Downloads
                    | Section::Settings
                    | Section::Eq
                    | Section::Amp
                    | Section::Genres
                    | Section::Playlists
                    | Section::ByMonth
                    | Section::Plex
                    | Section::MusicServers
                    | Section::Dlna
                    | Section::Icecast
                    | Section::Snapcast
            ) | Source::Podcast { .. }
        );
        playable && self.has_library() && level.items.iter().any(Item::selectable)
    }

    /// Everything the open view stands for, in view order: a folder's
    /// whole tree, every album in a list, an artist's albums one after
    /// another. In a grouped list (search, Most listened) only the songs
    /// count, since the albums and artists there overlap them.
    pub fn view_tracks(&self) -> Vec<TrackRow> {
        let (Some(lib), Some(level)) = (&self.lib, self.level()) else {
            return Vec::new();
        };
        if !self.can_play_view() {
            return Vec::new();
        }
        // One query for a folder, however many subfolders it has.
        if let Source::Folder(dir) = &level.source {
            return lib.tracks_under(dir).unwrap_or_default();
        }
        // All of the month, where the view has the most played songs.
        if let Source::Period(p) = &level.source {
            return lib.period_tracks(*p).unwrap_or_default();
        }
        let grouped = level.items.iter().any(|i| matches!(i, Item::Header(_)));
        level
            .items
            .iter()
            .filter(|i| !grouped || matches!(i, Item::Track(_)))
            .flat_map(|i| tracks_of(lib, i, &self.prefs))
            .collect()
    }

    /// Play the whole view from the top, in order or shuffled. Shuffle is
    /// left on or off to match, so the shuffle button flips between the two
    /// afterwards.
    pub fn play_view(&mut self, shuffle: bool) {
        far!(self, PlayView { shuffle });
        let tracks = self.playable(self.view_tracks().iter().map(TrackRow::to_info).collect());
        if tracks.is_empty() {
            return self.note("Nothing here to play");
        }
        let n = tracks.len();
        self.end_mix();
        self.player.send(Command::PlayAll { tracks, shuffle });
        self.note(format!(
            "{} {}",
            if shuffle { "Shuffling" } else { "Playing" },
            count(n)
        ));
    }

    /// Add the whole view to the end of the queue.
    pub fn queue_view(&mut self) {
        far!(self, QueueView {});
        let tracks = self.playable(self.view_tracks().iter().map(TrackRow::to_info).collect());
        if tracks.is_empty() {
            return self.note("Nothing here to add");
        }
        let n = tracks.len();
        self.player.send(Command::AppendTracks(tracks));
        self.note(format!("Added {} to the queue", count(n)));
    }

    /// Play the selected item by itself, even one Enter would open (an
    /// album, a folder, an artist). Songs, stations and episodes play the
    /// way Enter plays them.
    pub fn play_selection(&mut self) -> Activated {
        far!(self, PlaySelection {});
        if self.marked_count() > 0 {
            return self.play_marked();
        }
        let Some(item) = self.selected_item() else {
            return Activated::Nothing;
        };
        if matches!(
            item,
            Item::Track(_) | Item::Station { .. } | Item::Episode(_) | Item::Mix(_)
        ) {
            return self.activate();
        }
        let tracks = self.playable(infos_of(self.lib.as_ref(), &item, &self.prefs));
        if tracks.is_empty() {
            if self.avail.any_offline() {
                self.note(UNREACHABLE);
            }
            return Activated::Nothing;
        }
        self.end_mix();
        self.player.send(Command::SetQueueTracks {
            tracks,
            start: 0,
            pos: Duration::ZERO,
        });
        Activated::Played
    }

    /// Add the selection to the queue, at the end or right after the
    /// current track.
    pub fn add_selected_to_queue(&mut self, next: bool) {
        far!(self, AddSelectedToQueue { next });
        let items = self.selection_items();
        if items.is_empty() {
            return;
        }
        let infos = self.playable(
            items
                .iter()
                .flat_map(|item| infos_of(self.lib.as_ref(), item, &self.prefs))
                .collect(),
        );
        if infos.is_empty() {
            if self.avail.any_offline() {
                self.note(UNREACHABLE);
            }
            return;
        }
        let n = infos.len();
        if next {
            self.player.send(Command::PlayNext(infos));
            self.note(format!("Playing next: {}", count(n)));
        } else {
            self.player.send(Command::AppendTracks(infos));
            self.note(format!("Added {} to the queue", count(n)));
        }
    }
}
