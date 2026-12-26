//! The worker's start and its loop: loading what's stored, and handling
//! commands.

use super::*;

impl Worker {
    /// Read what's kept, and drop rows whose file is gone (a cleaner went
    /// through ~/.cache) or whose server isn't configured any more.
    pub(super) fn load(&mut self) {
        let rows = store::load(&self.lib.conn).unwrap_or_else(|e| {
            log::warn!("can't read the cache index: {e}");
            Vec::new()
        });
        let mut idx = HashMap::new();
        for s in rows {
            if !s.file.is_file() || !self.servers.contains(&s.key.server) {
                if s.file.is_file() {
                    let _ = std::fs::remove_file(&s.file);
                }
                let _ = store::remove(&self.lib.conn, &s.key);
                continue;
            }
            idx.insert(s.key.clone(), s);
        }
        *self.shared.index.write_locked() = idx;
        // Half downloads of cached songs from last time: nothing wants them
        // yet, and the cache folder is no place to collect them.
        remove_parts(&self.roots.cache);
        self.resolve_pins();
        self.publish();
    }

    pub(super) fn run(mut self, rx: Receiver<Cmd>) {
        loop {
            let cmd = match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            match cmd {
                Some(Cmd::Quit) => break,
                Some(c) => self.handle(c),
                None => {}
            }
            self.tick();
        }
        // Stop downloads; their .parts resume next time.
        for a in self.active.iter().chain(self.stopping.values()) {
            a.stop.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn handle(&mut self, c: Cmd) {
        match c {
            Cmd::Quit => {}
            Cmd::Play { key, reply } => {
                let r = self.play(key);
                let _ = reply.send(r);
            }
            Cmd::Upcoming(keys) => {
                if keys != self.upcoming {
                    self.upcoming = keys;
                    self.learn(&self.upcoming.clone());
                    self.plan();
                }
            }
            Cmd::Touch(key) => {
                let t = now();
                if let Some(s) = self.shared.index.write_locked().get_mut(&key) {
                    s.last_used = t;
                }
                let _ = store::touch(&self.lib.conn, &key, t);
                self.playing = Some(key);
                self.play_open = false;
                self.plan();
            }
            Cmd::Config(cfg) => {
                self.cfg = cfg;
                self.plan();
                self.evict();
                self.publish();
            }
            Cmd::Servers(names) => {
                self.servers = names.into_iter().collect();
                self.drop_unknown_servers();
                self.resolve_pins();
                self.plan();
            }
            Cmd::RenameServer(old, new) => self.rename_server(&old, &new),
            Cmd::Pin(p) => {
                match store::add_pin(&self.lib.conn, &p) {
                    Ok(_) => {}
                    Err(e) => self.emit(CacheEvent::Error(format!("can't pin: {e}"))),
                }
                self.resolve_pins();
                self.plan();
            }
            Cmd::Unpin(id) => {
                let _ = store::remove_pin(&self.lib.conn, id);
                self.resolve_pins();
                self.plan();
            }
            Cmd::Replaced(songs) => self.replaced(&songs),
            Cmd::Resync => {
                // Songs that failed because a server was away get another go.
                self.failed.retain(|_, f| f.tries > 1);
                self.trouble.values_mut().for_each(|t| t.1 = None);
                self.resolve_pins();
                self.plan();
            }
            Cmd::Episode(id) => {
                let k = JobKey::Episode(id);
                self.failed.remove(&k);
                self.paused.remove(&k);
                if !self.episodes.contains(&id) {
                    self.episodes.push_back(id);
                }
                self.plan();
            }
            Cmd::CancelEpisode(id) => {
                self.episodes.retain(|&e| e != id);
                let k = JobKey::Episode(id);
                self.paused.remove(&k);
                self.failed.remove(&k);
                self.plan();
            }
            Cmd::Pause(None, p) => {
                self.paused_all = p;
                if !p {
                    self.paused.clear();
                    self.failed.clear();
                    self.trouble.clear();
                    self.disk_hold = None;
                }
                self.plan();
            }
            Cmd::Pause(Some(k), p) => {
                if p {
                    self.paused.insert(k);
                } else {
                    self.paused.remove(&k);
                    self.failed.remove(&k);
                }
                self.plan();
            }
            Cmd::Cancel(k) => {
                match &k {
                    JobKey::Episode(id) => {
                        let id = *id;
                        self.episodes.retain(|&e| e != id);
                    }
                    // A song coming up stays skipped until the queue moves;
                    // a pinned one stays pinned (unpin it to stop it).
                    JobKey::Song(s) => {
                        self.upcoming.retain(|u| u != s);
                    }
                }
                self.paused.remove(&k);
                self.plan();
            }
            Cmd::ClearCache => self.clear_cache(),
            Cmd::Finished {
                run,
                key,
                result,
                swap,
            } => self.finished(run, key, result, swap),
        }
    }

    pub(super) fn tick(&mut self) {
        if self.cfg.pause_on_metered
            && self
                .metered_checked
                .is_none_or(|t| t.elapsed() >= METERED_EVERY)
        {
            self.metered_checked = Some(Instant::now());
            let m = crate::cache::metered::is_metered();
            if m != self.metered {
                self.metered = m;
                log::info!("connection is {}metered", if m { "" } else { "no longer " });
                self.plan();
            }
        }
        // Failures whose retry time came.
        let now = Instant::now();
        let mut due = false;
        for f in self.failed.values_mut() {
            if !f.due && f.retry_at <= now {
                f.due = true;
                due = true;
            }
        }
        due |= self.holds_over();
        if due {
            self.plan();
        }
        if self.active.is_some() && self.last_progress.elapsed() >= PROGRESS_EVERY {
            self.last_progress = Instant::now();
            self.publish();
        }
    }
}
