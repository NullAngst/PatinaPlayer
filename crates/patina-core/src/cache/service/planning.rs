//! What to download next: the prefetch window, what's wanted, and what's
//! blocked after failing.

use super::*;

impl Worker {
    /// Look up what the index knows about songs not seen yet.
    pub(super) fn learn(&mut self, keys: &[SongKey]) {
        let mut by_server: HashMap<&str, Vec<String>> = HashMap::new();
        for k in keys {
            if !self.meta.contains_key(k) {
                by_server.entry(&k.server).or_default().push(k.id.clone());
            }
        }
        let mut found = Vec::new();
        for (server, ids) in by_server {
            let rows = self.lib.tracks_by_remote(server, &ids).unwrap_or_default();
            for (id, row) in ids.into_iter().zip(rows) {
                let key = SongKey::new(server, id);
                let meta = match row {
                    Some(t) => Meta {
                        path: Some(t.path.clone()),
                        size: (t.size > 0).then_some(t.size),
                        label: match &t.artist {
                            Some(a) => format!("{} · {a}", t.title),
                            None => t.title.clone(),
                        },
                    },
                    None => Meta {
                        path: None,
                        size: None,
                        label: format!("song {} on {}", key.id, key.server),
                    },
                };
                found.push((key, meta));
            }
        }
        self.meta.extend(found);
    }

    pub(super) fn size_of(&self, k: &SongKey) -> u64 {
        if let Some(s) = self.shared.index.read_locked().get(k) {
            return s.size;
        }
        self.meta.get(k).and_then(|m| m.size).unwrap_or(GUESS_SIZE)
    }

    pub(super) fn stored(&self, k: &SongKey) -> Option<Tier> {
        self.shared.index.read_locked().get(k).map(|s| s.tier)
    }

    /// The songs prefetch keeps: the next ones in the queue, nearest
    /// first, until the size or the count runs out.
    pub(super) fn compute_window(&mut self) {
        self.window.clear();
        if !self.cfg.prefetch_on() {
            return;
        }
        let budget = self.cfg.prefetch_bytes();
        let (mut bytes, mut n) = (0u64, 0u32);
        let mut seen = HashSet::new();
        for k in &self.upcoming {
            if Some(k) == self.playing.as_ref() || !seen.insert(k) {
                continue;
            }
            match self.cfg.prefetch {
                PrefetchMode::Tracks if n >= self.cfg.prefetch_tracks => break,
                PrefetchMode::Size => {
                    let size = self.size_of(k);
                    if bytes + size > budget {
                        break;
                    }
                    bytes += size;
                }
                PrefetchMode::Tracks => {}
            }
            self.window.push(k.clone());
            n += 1;
        }
    }

    pub(super) fn blocked(&self, k: &JobKey) -> bool {
        self.paused.contains(k)
            || self
                .failed
                .get(k)
                .is_some_and(|f| f.retry_at > Instant::now())
            || matches!(k, JobKey::Song(s) if self.left_alone(&s.server))
    }

    /// Everything that should download, most urgent first.
    pub(super) fn wants(&self) -> Vec<(JobKey, JobKind)> {
        let mut v = Vec::new();
        if let Some(p) = &self.playing
            && self.play_open
            && self.stored(p).is_none()
        {
            let k = JobKey::Song(p.clone());
            if self.active.as_ref().is_some_and(|a| a.key == k) || !self.blocked(&k) {
                v.push((k, JobKind::Play));
            }
        }
        // Explicit episode downloads aren't background: they go on metered
        // connections too. Pausing everything holds them.
        let metered_hold = self.cfg.pause_on_metered && self.metered;
        if !self.paused_all && self.disk_hold.is_none() {
            if !metered_hold {
                for s in &self.window {
                    let k = JobKey::Song(s.clone());
                    if self.stored(s).is_none() && !self.blocked(&k) {
                        v.push((k, JobKind::Prefetch));
                    }
                }
            }
            for id in &self.episodes {
                let k = JobKey::Episode(*id);
                if !self.blocked(&k) {
                    v.push((k, JobKind::Episode));
                }
            }
            if !metered_hold {
                // Looked up, not searched: there can be ten thousands.
                let before: HashSet<JobKey> = v.iter().map(|(k, _)| k.clone()).collect();
                for s in &self.wanted {
                    let k = JobKey::Song(s.clone());
                    if self.stored(s) != Some(Tier::Offline)
                        && !self.blocked(&k)
                        && !before.contains(&k)
                    {
                        v.push((k, JobKind::Offline));
                    }
                }
            }
        }
        v
    }

    /// Work out the window and what should run, and make it so.
    pub(super) fn plan(&mut self) {
        self.compute_window();
        *self.shared.wanted.write_locked() = self.wanted.iter().cloned().collect();
        let wants = self.wants();
        // A running download nothing wants goes. One that something more
        // urgent wants the line for steps aside, and picks up later.
        if let Some(a) = &self.active {
            let mine = wants.iter().position(|(k, _)| *k == a.key);
            let stop = match (mine, wants.first()) {
                (None, _) => true,
                (Some(0), _) => false,
                (Some(i), Some((_, top))) => {
                    let my_kind = wants[i].1;
                    // The next song goes ahead of songs further down.
                    *top < my_kind
                        || (*top == JobKind::Prefetch
                            && my_kind == JobKind::Prefetch
                            && self
                                .window
                                .first()
                                .is_some_and(|w| wants[0].0 == JobKey::Song(w.clone())))
                }
                (Some(_), None) => true,
            };
            if stop {
                let a = self.active.take().unwrap();
                a.stop.store(true, Ordering::Relaxed);
                self.stopping.insert(a.key.clone(), a);
            } else if let Some(i) = mine {
                // Same download, maybe for a new reason (prefetch to play).
                let kind = wants[i].1;
                if let Some(a) = self.active.as_mut() {
                    a.kind = kind;
                }
            }
        }
        if self.active.is_none() {
            self.start_first(wants);
        }
        self.publish();
    }

    /// Start the first of these that will.
    fn start_first(&mut self, wants: Vec<(JobKey, JobKind)>) {
        for (k, kind) in wants {
            // Nobody to ask for it. It keeps its place for when the server
            // is back, which isn't a failure.
            if let JobKey::Song(s) = &k
                && !self.stopping.contains_key(&k)
                && registry().client(&s.server).is_err()
            {
                continue;
            }
            // It has failed enough of the ones before this.
            if matches!(&k, JobKey::Song(s) if self.left_alone(&s.server)) {
                continue;
            }
            match self.start(k.clone(), kind) {
                Ok(()) => return,
                // Nor would the next one.
                Err(StartError::Local(e)) => {
                    self.hold_for_disk(&e);
                    return self.fail(&k, e);
                }
                Err(StartError::Server(e)) => {
                    if let JobKey::Song(s) = &k {
                        self.count_trouble(&s.server.clone());
                    }
                    self.fail(&k, e);
                }
            }
        }
    }

    pub(super) fn fail(&mut self, k: &JobKey, error: String) {
        let tries = self.failed.get(k).map_or(0, |f| f.tries) + 1;
        let wait = match tries {
            1 => Duration::from_secs(60),
            2 => Duration::from_secs(300),
            _ => Duration::from_secs(1800),
        };
        log::info!("download failed ({error}), trying again in {wait:?}");
        self.failed.insert(
            k.clone(),
            Failure {
                retry_at: Instant::now() + wait,
                error,
                tries,
                due: false,
            },
        );
    }
}
