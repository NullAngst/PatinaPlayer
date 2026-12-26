//! Downloading: starting a job, a song or an episode, and what happens
//! when it ends.

use super::*;

impl Worker {
    /// What a song is downloaded as, for this server: a server set to
    /// convert keeps doing so; otherwise the cache's own setting decides.
    pub(super) fn format_for(&self, server: &str) -> (StreamFormat, u32) {
        let own = registry()
            .client(server)
            .map(|c| c.stream_setting())
            .unwrap_or((StreamFormat::Raw, 0));
        if own.0 != StreamFormat::Raw {
            own
        } else {
            (self.cfg.format, self.cfg.bitrate)
        }
    }

    pub(super) fn file_taken(&self, p: &Path, key: &SongKey) -> bool {
        let idx = self.shared.index.read_locked();
        idx.iter().any(|(k, s)| k != key && s.file == p)
            || self
                .active
                .iter()
                .chain(self.stopping.values())
                .any(|a| a.dest == p && a.key != JobKey::Song(key.clone()))
    }

    /// Start (or take back) the download for `key`.
    pub(super) fn start(&mut self, key: JobKey, kind: JobKind) -> Result<(), StartError> {
        if let Some(mut a) = self.stopping.remove(&key) {
            // Told to stop a moment ago and wanted again: let it run on. If
            // it already stopped, its Finished brings it back.
            a.stop.store(false, Ordering::Relaxed);
            a.kind = kind;
            self.active = Some(a);
            return Ok(());
        }
        let a = match &key {
            JobKey::Song(s) => self.prepare_song(s, kind)?,
            JobKey::Episode(id) => self.prepare_episode(*id)?,
        };
        let resume = a.original || matches!(key, JobKey::Episode(_));
        let converted = !resume;
        let (url, dest, progress, stop) = (
            a.url.clone(),
            a.dest.clone(),
            a.progress.clone(),
            a.stop.clone(),
        );
        let (tx, http, run) = (self.tx.clone(), self.http.clone(), a.run);
        let k2 = key.clone();
        let song = match &key {
            JobKey::Song(s) => {
                let (format, kbps) = self.format_for(&s.server);
                // What an original the server fails on comes as instead:
                // the cache's own conversion, or Opus at a rate that's hard
                // to tell from the original.
                let instead = if self.cfg.format == StreamFormat::Raw {
                    (StreamFormat::Opus, 256)
                } else {
                    (self.cfg.format, self.cfg.bitrate)
                };
                Some(SongJob {
                    server: s.server.clone(),
                    id: s.id.clone(),
                    format,
                    kbps,
                    original: a.original,
                    instead,
                })
            }
            JobKey::Episode(_) => None,
        };
        std::thread::Builder::new()
            .name("patina-download".into())
            .spawn(move || {
                let (r, swap) = match &song {
                    Some(g) => download_song(&http, &url, &dest, resume, &progress, &stop, g),
                    None => (
                        fetch::try_fetch(&http, &url, &dest, resume, &progress, &stop)
                            .map_err(|e| e.to_string()),
                        None,
                    ),
                };
                if converted {
                    fetch::drop_half(&dest, &progress, r.as_ref().ok());
                }
                if let Err(e) = &r {
                    progress.fail(e);
                }
                let _ = tx.send(Cmd::Finished {
                    run,
                    key: k2,
                    result: r,
                    swap,
                });
            })
            .map_err(|e| StartError::Local(e.to_string()))?;
        self.active = Some(a);
        self.last_progress = Instant::now();
        Ok(())
    }

    pub(super) fn prepare_song(
        &mut self,
        s: &SongKey,
        kind: JobKind,
    ) -> Result<Active, StartError> {
        self.learn(std::slice::from_ref(s));
        let meta = self.meta.get(s).cloned().unwrap_or(Meta {
            path: None,
            size: None,
            label: s.id.clone(),
        });
        let (format, kbps) = self.format_for(&s.server);
        let server = |e: RemoteError| StartError::Server(e.to_string());
        let client = registry().client(&s.server).map_err(server)?;
        let (url, original) = client.stream_url_as(&s.id, format, kbps).map_err(server)?;
        let ext = if original {
            meta.path
                .as_ref()
                .and_then(|p| p.extension())
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_else(|| "audio".into())
        } else {
            format.as_str().to_string()
        };
        let tier = if self.wanted.contains(s) {
            Tier::Offline
        } else {
            Tier::Cache
        };
        let root = match tier {
            Tier::Cache => &self.roots.cache,
            Tier::Offline => &self.roots.offline,
        };
        let want = store::file_for(root, s, meta.path.as_deref(), &ext);
        let dest = store::free_name(&want, s, |p| self.file_taken(p, s));
        let key = JobKey::Song(s.clone());
        let progress = self
            .parts
            .entry(key.clone())
            .or_insert_with(|| Arc::new(Progress::new()))
            .clone();
        let part = fetch::part_path(&dest);
        let local = |e: std::io::Error| StartError::Local(e.to_string());
        if let Some(d) = dest.parent() {
            std::fs::create_dir_all(d).map_err(local)?;
        }
        // The reader opens the .part, so it's there before anyone asks.
        let have = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&part)
            .and_then(|f| f.metadata())
            .map(|m| m.len())
            .map_err(local)?;
        progress.preset(
            if original { have } else { 0 },
            if original { meta.size } else { None },
        );
        if !original {
            // A conversion can't pick up halfway; start the file over.
            let _ = std::fs::File::create(&part);
        }
        progress.set_state(State::Running);
        let run = self.next_run;
        self.next_run += 1;
        Ok(Active {
            run,
            key,
            kind,
            stop: Arc::new(AtomicBool::new(false)),
            progress,
            dest,
            tier,
            original,
            format: if original {
                "raw".into()
            } else {
                format!("{}:{kbps}", format.as_str())
            },
            url,
            label: meta.label,
        })
    }

    pub(super) fn prepare_episode(&mut self, id: i64) -> Result<Active, StartError> {
        let ep = self
            .lib
            .episode(id)
            .map_err(|e| StartError::Local(e.to_string()))?
            .ok_or_else(|| StartError::Local("that episode is gone".into()))?;
        let dest = crate::podcast::place_for(&self.lib, &self.roots.podcasts, &ep)
            .map_err(|e| StartError::Local(e.to_string()))?;
        let url = match crate::remote::parse_episode_uri(&ep.audio_url) {
            Some(r) => {
                registry()
                    .stream(&r)
                    .map_err(|e| StartError::Server(e.to_string()))?
                    .0
            }
            None => ep.audio_url.clone(),
        };
        let key = JobKey::Episode(id);
        let progress = self
            .parts
            .entry(key.clone())
            .or_insert_with(|| Arc::new(Progress::new()))
            .clone();
        progress.preset(0, ep.size.filter(|s| *s > 0).map(|s| s as u64));
        progress.set_state(State::Running);
        let run = self.next_run;
        self.next_run += 1;
        Ok(Active {
            run,
            key,
            kind: JobKind::Episode,
            stop: Arc::new(AtomicBool::new(false)),
            progress,
            dest,
            tier: Tier::Offline,
            original: false,
            format: String::new(),
            url,
            label: format!("{} · {}", ep.title, ep.podcast_title),
        })
    }

    /// A song is playing (or about to). Hand back its file, or its
    /// download, started now if it wasn't running.
    pub(super) fn play(&mut self, key: SongKey) -> Result<PlayStart, PlayError> {
        self.playing = Some(key.clone());
        self.play_open = true;
        let jk = JobKey::Song(key.clone());
        self.failed.remove(&jk);
        self.trouble.remove(&key.server);
        self.paused.remove(&jk);
        let kept = self.shared.index.read_locked().get(&key).cloned();
        if let Some(s) = kept {
            if s.file.is_file() {
                self.play_open = false;
                return Ok(PlayStart::Stored {
                    path: s.file,
                    original: s.original,
                });
            }
            // Deleted behind our back. As long as it counts as kept, its
            // download isn't wanted and would be stopped again.
            self.forget(&key);
        }
        let running = self.active.as_ref().is_some_and(|a| a.key == jk);
        if !running {
            if let Some(a) = self.active.take() {
                a.stop.store(true, Ordering::Relaxed);
                self.stopping.insert(a.key.clone(), a);
            }
            if let Err(e) = self.start(jk.clone(), JobKind::Play) {
                self.plan();
                return Err(match e {
                    StartError::Server(m) => PlayError::Server(m),
                    StartError::Local(m) => PlayError::Local(m),
                });
            }
        }
        let a = self.active.as_mut().expect("just started");
        a.kind = JobKind::Play;
        let start = PlayStart::Growing {
            dest: a.dest.clone(),
            part: fetch::part_path(&a.dest),
            progress: a.progress.clone(),
            // Ranges only make sense on the original file.
            url: a.original.then(|| a.url.clone()),
            original: a.original,
        };
        self.plan();
        Ok(start)
    }

    pub(super) fn finished(
        &mut self,
        run: u64,
        key: JobKey,
        result: Result<Outcome, String>,
        swap: Option<Swap>,
    ) {
        let a = if self.active.as_ref().is_some_and(|a| a.run == run) {
            self.active.take()
        } else if self.stopping.get(&key).is_some_and(|a| a.run == run) {
            self.stopping.remove(&key)
        } else {
            None
        };
        let Some(mut a) = a else {
            self.plan();
            return;
        };
        match result {
            Ok(Outcome::Done) => {
                if let (Some(swap), JobKey::Song(s)) = (swap, &key) {
                    self.swapped(s, &mut a, swap);
                }
                self.parts.remove(&key);
                self.failed.remove(&key);
                self.disk_hold = None;
                if let JobKey::Song(s) = &key {
                    self.trouble.remove(&s.server);
                }
                if matches!(&key, JobKey::Song(s) if Some(s) == self.playing.as_ref()) {
                    self.play_open = false;
                }
                match &key {
                    JobKey::Song(s) => self.record(s, &a),
                    JobKey::Episode(id) => {
                        self.drop_episode(*id);
                        match self.lib.set_episode_download(*id, Some(&a.dest)) {
                            Ok(()) => self.emit(CacheEvent::EpisodeDone(*id)),
                            Err(e) => self.emit(CacheEvent::Error(e.to_string())),
                        }
                        self.shared.status.locked().episodes.remove(id);
                    }
                }
            }
            Ok(Outcome::Stopped) => {
                // Not wanted at all any more: tidy up its half file. Wanted
                // but paused or pushed back: keep it to resume.
                let wanted = self.wants().iter().any(|(k, _)| *k == key)
                    || self.paused.contains(&key)
                    || matches!(&key, JobKey::Episode(id) if self.episodes.contains(id));
                if !wanted {
                    self.parts.remove(&key);
                    let _ = std::fs::remove_file(fetch::part_path(&a.dest));
                    let root = match a.tier {
                        Tier::Cache => &self.roots.cache,
                        Tier::Offline => &self.roots.offline,
                    };
                    if matches!(key, JobKey::Song(_)) {
                        store::prune_dirs(root, a.dest.parent());
                    }
                }
            }
            Err(e) if a.progress.disk_failed() => {
                // What came so far only keeps the disk full, and the
                // library needs some room too. Someone reading it still can.
                let _ = std::fs::remove_file(fetch::part_path(&a.dest));
                self.hold_for_disk(&e);
                self.fail(&key, e);
            }
            Err(e) => {
                if let JobKey::Song(s) = &key {
                    self.emit(CacheEvent::ServerTrouble(s.server.clone()));
                    self.count_trouble(&s.server.clone());
                }
                let label = a.label.clone();
                if a.kind != JobKind::Play && a.kind != JobKind::Prefetch {
                    self.emit(CacheEvent::Error(format!(
                        "download of {label} failed: {e}"
                    )));
                }
                self.fail(&key, e);
            }
        }
        self.plan();
        self.emit(CacheEvent::Changed);
    }

    /// A download that came down as something other than what was asked
    /// for: give the file the name of what it is, so it's kept and played
    /// as that.
    pub(super) fn swapped(&mut self, s: &SongKey, a: &mut Active, swap: Swap) {
        let path = self.meta.get(s).and_then(|m| m.path.clone());
        let ext = match swap {
            Swap::Original => path
                .as_ref()
                .and_then(|p| p.extension())
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_else(|| "audio".into()),
            Swap::Converted(f, _) => f.as_str().to_string(),
        };
        let root = match a.tier {
            Tier::Cache => &self.roots.cache,
            Tier::Offline => &self.roots.offline,
        };
        let want = store::file_for(root, s, path.as_deref(), &ext);
        let dest = store::free_name(&want, s, |p| self.file_taken(p, s));
        if dest != a.dest {
            match std::fs::rename(&a.dest, &dest) {
                Ok(()) => a.dest = dest,
                Err(e) => log::warn!("can't rename {}: {e}", a.dest.display()),
            }
        }
        match swap {
            Swap::Original => {
                a.original = true;
                a.format = "raw".into();
            }
            Swap::Converted(f, kbps) => {
                a.original = false;
                a.format = format!("{}:{kbps}", f.as_str());
            }
        }
    }

    /// A song finished downloading: note it, and make room.
    pub(super) fn record(&mut self, s: &SongKey, a: &Active) {
        let size = std::fs::metadata(&a.dest).map(|m| m.len()).unwrap_or(0);
        let t = now();
        let row = Stored {
            key: s.clone(),
            // Pinned while it downloaded? Then it belongs offline after all.
            tier: if self.wanted.contains(s) {
                Tier::Offline
            } else {
                a.tier
            },
            file: a.dest.clone(),
            size,
            original: a.original,
            format: a.format.clone(),
            added_at: t,
            last_used: if a.kind == JobKind::Play { t } else { 0 },
        };
        if let Err(e) = store::put(&self.lib.conn, &row) {
            log::warn!("can't note the cached song: {e}");
        }
        let tier = row.tier;
        self.shared.index.write_locked().insert(s.clone(), row);
        if tier != a.tier {
            self.move_to(s, tier);
        }
        self.evict();
    }
}
