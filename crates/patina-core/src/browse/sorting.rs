//! Sort orders, and a view's modes (grid or list, album artist or track
//! artist).

use super::*;

impl Browser {
    pub fn cycle_sort(&mut self) {
        far!(self, CycleSort {});
        match self.section {
            Section::Albums => self.prefs.album_sort = self.prefs.album_sort.next(),
            Section::Songs => self.prefs.song_sort = self.prefs.song_sort.next(),
            _ => return,
        }
        if let Some(stack) = self.stacks.get_mut(&self.section) {
            stack.truncate(1);
        }
        self.refresh_current();
        if let Some(l) = self.level_mut() {
            l.selected = l.snap(0, 1);
            l.offset = 0;
        }
    }

    pub fn reverse_songs(&mut self) {
        far!(self, ReverseSongs {});
        if self.section == Section::Songs {
            self.prefs.song_desc = !self.prefs.song_desc;
            self.refresh_current();
        }
    }

    /// Artists: album or track artist. Genre: albums or songs.
    pub fn toggle_mode(&mut self) {
        far!(self, ToggleMode {});
        match self.level().map(|l| l.source.clone()) {
            Some(Source::Section(Section::Artists)) => {
                self.prefs.artist_mode = match self.prefs.artist_mode {
                    ArtistMode::AlbumArtist => ArtistMode::TrackArtist,
                    ArtistMode::TrackArtist => ArtistMode::AlbumArtist,
                };
                self.refresh_current();
                // The stats group artists the same way.
                for s in Section::STATS {
                    self.refresh_section(s);
                }
            }
            Some(Source::Genre { .. }) => {
                self.prefs.genre_songs = !self.prefs.genre_songs;
                self.refresh_current();
                if let Some(l) = self.level_mut() {
                    l.selected = l.snap(0, 1);
                    l.offset = 0;
                }
            }
            _ => {}
        }
    }
}
