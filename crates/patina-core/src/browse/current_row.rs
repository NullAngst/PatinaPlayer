//! The selected row, moving it, and opening or playing it.

use super::*;

impl Browser {
    pub fn selected_item(&self) -> Option<Item> {
        self.level().and_then(|l| l.selected_item().cloned())
    }

    /// Select a row by index, if it can be selected.
    pub fn select(&mut self, index: usize) -> bool {
        if let Some(l) = self.level_sel()
            && index < l.items.len()
            && l.items[index].selectable()
        {
            l.selected = index;
            return true;
        }
        false
    }

    pub fn move_selection(&mut self, delta: isize) {
        if let Some(l) = self.level_sel() {
            if l.items.is_empty() {
                return;
            }
            let target =
                (l.selected as isize + delta).clamp(0, l.items.len() as isize - 1) as usize;
            l.selected = l.snap(target, if delta < 0 { -1 } else { 1 });
        }
    }

    pub(super) fn selection_tracks(&self) -> Vec<TrackRow> {
        let Some(lib) = &self.lib else {
            return Vec::new();
        };
        self.selection_items()
            .iter()
            .flat_map(|item| tracks_of(lib, item, &self.prefs))
            .collect()
    }

    /// Enter on the selected row: open it, or play it in context.
    pub fn activate(&mut self) -> Activated {
        far!(self, Activate {});
        let Some(item) = self.selected_item() else {
            return Activated::Nothing;
        };
        if let Some(src) = open(&item) {
            self.push(src);
            return Activated::Opened;
        }
        if let Item::Group { name, .. } = &item {
            self.toggle_settings_group(name);
            return Activated::Opened;
        }
        if matches!(
            item,
            Item::Station { .. } | Item::Episode(_) | Item::Track(_)
        ) && self.section != Section::Queue
        {
            self.end_mix();
        }
        let play = |b: &Self, tracks: Vec<TrackInfo>, start: usize, pos: Duration| {
            b.player
                .send(Command::SetQueueTracks { tracks, start, pos });
        };
        match &item {
            Item::Station { station, .. } => {
                play(self, vec![station_info(station)], 0, Duration::ZERO);
                Activated::Played
            }
            Item::Episode(e) => {
                // Fresh from the database, so the resume point is current.
                let e = self
                    .lib
                    .as_ref()
                    .and_then(|l| l.episode(e.id).ok().flatten())
                    .unwrap_or_else(|| e.clone());
                play(self, vec![e.to_info()], 0, e.resume_at());
                Activated::Played
            }
            Item::Track(_) => {
                if !self.avail.plays(&item, self.prefs.artist_mode) {
                    self.note(UNREACHABLE);
                    return Activated::Nothing;
                }
                // Play the whole list this track sits in, starting here, the
                // way picking a song in an album plays the album from there.
                // Songs that can't play right now (a server away, not kept)
                // are left out.
                let Some(level) = self.level() else {
                    return Activated::Nothing;
                };
                let playable = |rows: &[Item]| -> Vec<TrackRow> {
                    rows.iter()
                        .filter(|i| self.avail.plays(i, self.prefs.artist_mode))
                        .filter_map(|i| match i {
                            Item::Track(t) => Some(t.clone()),
                            _ => None,
                        })
                        .collect()
                };
                // By its place, since a song can be in the list twice.
                let (before, on) = level.items.split_at(level.selected);
                let mut tracks = playable(before);
                let start = tracks.len();
                tracks.extend(playable(on));
                play(
                    self,
                    tracks.iter().map(TrackRow::to_info).collect(),
                    start,
                    Duration::ZERO,
                );
                Activated::Played
            }
            Item::Action { action, .. } => {
                self.list_action(*action);
                Activated::Nothing
            }
            Item::Mix(m) => {
                self.play_saved_mix(m.id);
                Activated::Played
            }
            _ => Activated::Nothing,
        }
    }
}
