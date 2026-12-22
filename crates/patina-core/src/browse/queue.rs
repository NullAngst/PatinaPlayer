//! The queue as a list: playing, removing and moving its songs.

use super::*;

impl Browser {
    pub fn play_queue_position(&self, pos: usize) {
        let id = self.player.queue().at(pos).map(|e| e.id);
        if let Some(id) = id {
            self.player.send(Command::PlayEntry(id));
        }
    }

    pub fn remove_queue_position(&mut self, pos: usize) {
        let id = self.player.queue().at(pos).map(|e| e.id);
        if let Some(id) = id {
            let infos = self.queue_infos(&[id]);
            self.player.send(Command::RemoveEntry(id));
            self.offer_undo("Took a song out of the queue", undo::Undo::Queue(infos));
        }
    }

    /// Move the entry at `pos` by `delta`. Returns its new position.
    pub fn move_queue_position(&self, pos: usize, delta: isize) -> usize {
        let (id, to) = {
            let q = self.player.queue();
            let Some(e) = q.at(pos) else { return pos };
            let to = (pos as isize + delta).clamp(0, q.len() as isize - 1) as usize;
            (e.id, to)
        };
        self.player.send(Command::MoveEntry { id, to });
        to
    }

    pub fn clear_queue(&mut self) {
        far!(self, ClearQueue {});
        let upcoming = self.queue_upcoming();
        self.end_mix();
        self.player.send(Command::ClearQueue);
        if !upcoming.is_empty() {
            self.offer_undo(
                format!("Cleared {} from the queue", count(upcoming.len())),
                undo::Undo::Queue(upcoming),
            );
        }
    }

    /// The queue's songs in play order, for adding to a playlist. Stations
    /// and podcast episodes can't go in one, so they're left out.
    pub fn queue_playlist_paths(&self) -> Vec<PathBuf> {
        self.player.queue().music_paths_in_order()
    }

    /// Everything the open view stands for, for adding to a playlist.
    pub fn view_playlist_paths(&self) -> Vec<PathBuf> {
        if self.far.is_some() {
            return wire::unpaths(self.look(far::Cmd::ViewPlaylistPaths {}));
        }
        self.view_tracks().into_iter().map(|t| t.path).collect()
    }

    /// The queue entry at `pos` as a playlist addition.
    pub fn queue_paths_at(&self, pos: usize) -> Vec<PathBuf> {
        let q = self.player.queue();
        q.at(pos)
            .filter(|e| !e.info.path.as_os_str().is_empty())
            .map(|e| vec![e.info.path.clone()])
            .unwrap_or_default()
    }
}
