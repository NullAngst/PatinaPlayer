//! Songs whose file changed on the server: retagged, or another one under
//! the same id. What's kept of them is the old file.

use super::*;

impl Worker {
    /// Forget what's kept of these, half downloads too. Pinned ones come
    /// down again. A file that's playing plays on, since it's open.
    pub(super) fn replaced(&mut self, songs: &[SongKey]) {
        for s in songs {
            let key = JobKey::Song(s.clone());
            self.forget(s);
            // Its size and name are from before too.
            let was = self.meta.remove(s);
            let busy = self.active.as_ref().is_some_and(|a| a.key == key)
                || self.stopping.contains_key(&key);
            if busy {
                continue;
            }
            self.parts.remove(&key);
            self.failed.remove(&key);
            let path = was.and_then(|m| m.path);
            let ext = path
                .as_ref()
                .and_then(|p| p.extension())
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_else(|| "audio".into());
            for root in [&self.roots.cache, &self.roots.offline] {
                let file = store::file_for(root, s, path.as_deref(), &ext);
                let file = store::free_name(&file, s, |p| self.file_taken(p, s));
                let _ = std::fs::remove_file(fetch::part_path(&file));
            }
        }
        log::info!("{} songs changed on their server", songs.len());
        self.plan();
        self.emit(CacheEvent::Changed);
    }
}
