//! Room: evicting to stay under the size limit, forgetting files, and
//! moving the cache.

use super::*;

impl Worker {
    /// Least recently played first, until the cache fits its cap. The song
    /// playing and the ones prefetch is holding stay.
    pub(super) fn evict(&mut self) {
        let cap = self.cfg.cap();
        let keep: HashSet<&SongKey> = self.window.iter().chain(self.playing.iter()).collect();
        let mut gone = Vec::new();
        {
            let idx = self.shared.index.read_locked();
            let mut total: u64 = idx
                .values()
                .filter(|s| s.tier == Tier::Cache)
                .map(|s| s.size)
                .sum();
            if total <= cap {
                return;
            }
            let mut c: Vec<&Stored> = idx
                .values()
                .filter(|s| s.tier == Tier::Cache && !keep.contains(&s.key))
                .collect();
            c.sort_by_key(|s| (s.last_used, s.added_at));
            for s in c {
                if total <= cap {
                    break;
                }
                total = total.saturating_sub(s.size);
                gone.push(s.key.clone());
            }
        }
        for k in gone {
            self.forget(&k);
        }
    }

    /// Delete a kept song, file and row.
    pub(super) fn forget(&mut self, k: &SongKey) {
        let removed = self.shared.index.write_locked().remove(k);
        if let Some(s) = removed {
            let _ = std::fs::remove_file(&s.file);
            let root = match s.tier {
                Tier::Cache => &self.roots.cache,
                Tier::Offline => &self.roots.offline,
            };
            store::prune_dirs(root, s.file.parent());
        }
        let _ = store::remove(&self.lib.conn, k);
    }

    pub(super) fn clear_cache(&mut self) {
        let keys: Vec<SongKey> = self
            .shared
            .index
            .read_locked()
            .values()
            .filter(|s| s.tier == Tier::Cache)
            .map(|s| s.key.clone())
            .collect();
        for k in keys {
            self.forget(&k);
        }
        self.plan();
        self.emit(CacheEvent::Changed);
    }

    /// Move a kept song between the cache and the offline folder.
    pub(super) fn move_to(&mut self, k: &SongKey, tier: Tier) {
        let Some(s) = self.shared.index.read_locked().get(k).cloned() else {
            return;
        };
        let (from_root, to_root) = match tier {
            Tier::Offline => (&self.roots.cache, &self.roots.offline),
            Tier::Cache => (&self.roots.offline, &self.roots.cache),
        };
        let to = match s.file.strip_prefix(from_root) {
            Ok(rel) => to_root.join(rel),
            Err(_) => {
                let ext = s
                    .file
                    .extension()
                    .map(|e| e.to_string_lossy().into_owned())
                    .unwrap_or_default();
                store::file_for(to_root, k, None, &ext)
            }
        };
        let to = store::free_name(&to, k, |p| self.file_taken(p, k));
        let moved = if s.file == to {
            Ok(())
        } else {
            store::move_file(&s.file, &to)
        };
        match moved {
            Ok(()) => {
                store::prune_dirs(from_root, s.file.parent());
                let row = Stored {
                    tier,
                    file: to,
                    ..s
                };
                let _ = store::put(&self.lib.conn, &row);
                self.shared.index.write_locked().insert(k.clone(), row);
            }
            Err(e) => log::warn!("can't move {}: {e}", s.file.display()),
        }
    }
}
