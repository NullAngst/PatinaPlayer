//! Pinned (kept offline) songs: matching them to their servers.

use super::*;

impl Worker {
    /// Work out which songs the pins stand for now, and put kept songs in
    /// the folder they belong in.
    pub(super) fn resolve_pins(&mut self) {
        // A database that can't be read for a moment doesn't mean nothing
        // is pinned: what's kept offline would go to the cache, and from
        // there out of it.
        match store::pins(&self.lib.conn) {
            Ok(p) => self.pins = p,
            Err(e) => return log::warn!("can't read what's kept offline: {e}"),
        }
        let mut wanted = Vec::new();
        let mut set = HashSet::new();
        let mut before = std::mem::take(&mut self.pin_songs);
        for p in &self.pins {
            let rows = match store::resolve(&self.lib, p) {
                Ok(rows) => rows,
                Err(e) => {
                    log::warn!("can't read what \"{}\" has: {e}", p.name);
                    let keys = before.remove(&p.id).unwrap_or_default();
                    for k in &keys {
                        if set.insert(k.clone()) {
                            wanted.push(k.clone());
                        }
                    }
                    self.pin_songs.insert(p.id, keys);
                    continue;
                }
            };
            let mut keys = Vec::new();
            for t in rows {
                let Some(r) = t.remote() else { continue };
                let k = SongKey::new(r.server, r.id);
                self.meta.entry(k.clone()).or_insert_with(|| Meta {
                    path: Some(t.path.clone()),
                    size: (t.size > 0).then_some(t.size),
                    label: match &t.artist {
                        Some(a) => format!("{} · {a}", t.title),
                        None => t.title.clone(),
                    },
                });
                if set.insert(k.clone()) {
                    wanted.push(k.clone());
                }
                keys.push(k);
            }
            self.pin_songs.insert(p.id, keys);
        }
        self.wanted = wanted;
        *self.shared.wanted.write_locked() = set.clone();
        let (promote, demote): (Vec<SongKey>, Vec<SongKey>) = {
            let idx = self.shared.index.read_locked();
            (
                self.wanted
                    .iter()
                    .filter(|k| idx.get(*k).is_some_and(|s| s.tier == Tier::Cache))
                    .cloned()
                    .collect(),
                idx.values()
                    .filter(|s| s.tier == Tier::Offline && !set.contains(&s.key))
                    .map(|s| s.key.clone())
                    .collect(),
            )
        };
        for k in promote {
            self.move_to(&k, Tier::Offline);
        }
        for k in demote {
            self.move_to(&k, Tier::Cache);
        }
        self.evict();
        self.publish();
        self.emit(CacheEvent::Changed);
    }

    pub(super) fn drop_unknown_servers(&mut self) {
        let gone: Vec<SongKey> = self
            .shared
            .index
            .read_locked()
            .keys()
            .filter(|k| !self.servers.contains(&k.server))
            .cloned()
            .collect();
        for k in gone {
            self.forget(&k);
        }
        let prefix = crate::remote::SCHEME;
        for p in store::pins(&self.lib.conn).unwrap_or_default() {
            if matches!(p.kind, store::PinKind::Folder | store::PinKind::Song) {
                let k = p.key_str();
                let server = k
                    .strip_prefix(prefix)
                    .map(|r| r.split('/').next().unwrap_or(r));
                if server.is_some_and(|s| !self.servers.contains(s)) {
                    let _ = store::remove_pin(&self.lib.conn, p.id);
                }
            }
        }
    }

    pub(super) fn rename_server(&mut self, old: &str, new: &str) {
        let _ = store::rename_server(&self.lib.conn, old, new);
        let _ = store::rename_server_pins(&self.lib.conn, old, new);
        {
            let mut idx = self.shared.index.write_locked();
            let moved: Vec<SongKey> = idx.keys().filter(|k| k.server == old).cloned().collect();
            for k in moved {
                if let Some(mut s) = idx.remove(&k) {
                    s.key.server = new.to_string();
                    idx.insert(s.key.clone(), s);
                }
            }
        }
        self.servers.remove(old);
        self.servers.insert(new.to_string());
        let fix = |k: &mut SongKey| {
            if k.server == old {
                k.server = new.to_string();
            }
        };
        self.playing.iter_mut().for_each(fix);
        self.upcoming.iter_mut().for_each(fix);
        self.meta.clear();
        self.resolve_pins();
        self.plan();
    }
}
