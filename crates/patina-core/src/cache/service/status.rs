//! Telling the window how the cache stands.

use super::*;

impl Worker {
    pub(super) fn publish(&mut self) {
        let mut st = Status {
            cap: self.cfg.cap(),
            paused: self.paused_all,
            metered_hold: self.cfg.pause_on_metered && self.metered,
            ..Default::default()
        };
        {
            let idx = self.shared.index.read_locked();
            for s in idx.values() {
                match s.tier {
                    Tier::Cache => {
                        st.cache_bytes += s.size;
                        st.cache_files += 1;
                    }
                    Tier::Offline => {
                        st.offline_bytes += s.size;
                        st.offline_files += 1;
                    }
                }
            }
            for p in &self.pins {
                let keys = self.pin_songs.get(&p.id).map(Vec::as_slice).unwrap_or(&[]);
                let mut row = PinRow {
                    pin: p.clone(),
                    songs: keys.len(),
                    stored: 0,
                    bytes: 0,
                };
                for k in keys {
                    if let Some(s) = idx.get(k).filter(|s| s.tier == Tier::Offline) {
                        row.stored += 1;
                        row.bytes += s.size;
                    }
                }
                st.pins.push(row);
            }
        }
        let label = |k: &JobKey| match k {
            JobKey::Song(s) => self
                .meta
                .get(s)
                .map(|m| m.label.clone())
                .unwrap_or_else(|| s.id.clone()),
            JobKey::Episode(id) => self
                .lib
                .episode(*id)
                .ok()
                .flatten()
                .map(|e| format!("{} · {}", e.title, e.podcast_title))
                .unwrap_or_else(|| format!("episode {id}")),
        };
        if let Some(a) = &self.active {
            st.active = Some(ActiveRow {
                key: a.key.clone(),
                kind: a.kind,
                label: a.label.clone(),
                done: a.progress.done(),
                total: a.progress.total(),
            });
            if let JobKey::Episode(id) = a.key {
                st.episodes.insert(
                    id,
                    EpisodeState::Downloading {
                        done: a.progress.done(),
                        total: a.progress.total(),
                    },
                );
            }
        }
        // What's waiting: everything wanted, plus what's held back.
        let active = self.active.as_ref().map(|a| a.key.clone());
        let mut rows: Vec<QueueRow> = Vec::new();
        let mut seen = HashSet::new();
        let mut push = |k: JobKey, kind: JobKind, rows: &mut Vec<QueueRow>| {
            if Some(&k) == active.as_ref() || !seen.insert(k.clone()) {
                return;
            }
            let size = match &k {
                JobKey::Song(s) => Some(self.size_of(s)),
                JobKey::Episode(_) => None,
            };
            rows.push(QueueRow {
                paused: self.paused_all || self.paused.contains(&k),
                error: self.failed.get(&k).map(|f| f.error.clone()),
                label: String::new(),
                key: k,
                kind,
                size,
            });
        };
        if let Some(p) = &self.playing
            && self.play_open
            && self.stored(p).is_none()
        {
            push(JobKey::Song(p.clone()), JobKind::Play, &mut rows);
        }
        if self.cfg.prefetch_on() {
            for s in &self.window {
                if self.stored(s).is_none() {
                    push(JobKey::Song(s.clone()), JobKind::Prefetch, &mut rows);
                }
            }
        }
        for id in &self.episodes {
            push(JobKey::Episode(*id), JobKind::Episode, &mut rows);
        }
        for s in &self.wanted {
            if self.stored(s) != Some(Tier::Offline) {
                push(JobKey::Song(s.clone()), JobKind::Offline, &mut rows);
            }
        }
        st.waiting = rows.len();
        rows.truncate(200);
        for r in &mut rows {
            r.label = label(&r.key);
            if let JobKey::Episode(id) = r.key {
                st.episodes.insert(
                    id,
                    if r.paused {
                        EpisodeState::Paused
                    } else {
                        EpisodeState::Queued
                    },
                );
            }
        }
        // Episodes past the first 200 still show as queued in their view.
        for id in &self.episodes {
            st.episodes.entry(*id).or_insert(EpisodeState::Queued);
        }
        st.queue = rows;
        let changed = {
            let mut cur = self.shared.status.locked();
            let changed = *cur != st;
            *cur = st;
            changed
        };
        if changed {
            self.emit(CacheEvent::Changed);
        }
    }
}
