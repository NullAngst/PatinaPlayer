//! Podcast episodes waiting to be downloaded. They're in the library too,
//! so quitting halfway doesn't forget them.

use super::*;

impl Worker {
    /// The ones left from last time.
    pub(super) fn load_episodes(&mut self) {
        match self.lib.queued_episodes() {
            Ok(ids) => self.episodes = ids.into(),
            Err(e) => log::warn!("which episodes were still to download: {e}"),
        }
    }

    pub(super) fn want_episode(&mut self, id: i64) {
        if self.episodes.contains(&id) {
            return;
        }
        self.episodes.push_back(id);
        if let Err(e) = self.lib.queue_episode(id) {
            log::warn!("this download is forgotten on quitting: {e}");
        }
    }

    pub(super) fn drop_episode(&mut self, id: i64) {
        self.episodes.retain(|&e| e != id);
        if let Err(e) = self.lib.unqueue_episode(id) {
            log::warn!("this episode may be downloaded again: {e}");
        }
    }
}
