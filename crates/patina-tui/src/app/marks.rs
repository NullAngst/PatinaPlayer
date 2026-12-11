//! Picking several rows.

use super::*;

impl App {
    /// Whether Space picks rows here: lists of songs, albums, artists,
    /// folders, genres and playlists, and the queue.
    pub(super) fn can_mark(&self) -> bool {
        if self.b.section == Section::Queue {
            return !self.b.player.queue().is_empty();
        }
        if self.b.section.is_settings_page() || self.b.section == Section::Ipod {
            return false;
        }
        matches!(
            self.b.selected_item(),
            Some(
                Item::Track(_)
                    | Item::Missing { .. }
                    | Item::Album(_)
                    | Item::Artist(_)
                    | Item::Dir { .. }
                    | Item::Root { .. }
                    | Item::Genre(_)
                    | Item::Playlist(_)
                    | Item::Smart(_)
                    | Item::Mix(_)
                    | Item::Episode(_)
                    | Item::Station { .. }
            )
        )
    }

    /// Space: pick the row (or let it go), then move to the next one.
    pub(super) fn mark_and_move(&mut self) {
        if self.b.section == Section::Queue {
            self.b.toggle_queue_mark(self.queue_sel);
        } else if let Some(i) = self.b.level().map(|l| l.selected) {
            self.b.toggle_mark(i);
        }
        self.move_sel(1);
    }

    /// U: pick every row, or let them all go.
    pub(super) fn mark_all(&mut self) {
        if self.b.section == Section::Queue {
            if self.b.clear_queue_marks() {
                return;
            }
            let n = self.b.player.queue().len();
            if n > 0 {
                self.b.toggle_queue_mark(0);
                self.b.mark_queue_range(n - 1);
            }
            return;
        }
        if !self.b.clear_marks() {
            self.b.mark_all();
        }
    }
}
