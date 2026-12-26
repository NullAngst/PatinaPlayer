//! The library itself: rescanning it and backing up its database.

use super::*;

impl Browser {
    /// Each folder and server the library has songs from, and how many.
    /// Empty for another player's, which keeps its library there.
    pub fn source_rows(&self) -> Vec<crate::library::SourceRow> {
        let lib = self.lib.as_ref();
        lib.and_then(|l| l.sources().ok()).unwrap_or_default()
    }

    pub fn rescan(&mut self) {
        far!(self, Rescan {});
        if let Some(svc) = &self.service {
            svc.rescan();
        }
        if let Some(pod) = &self.pod {
            pod.refresh();
        }
        self.note("Checking folders and feeds for changes");
    }

    /// Look at where the open view comes from again. Server views and
    /// playlists sync the server (the one picked as the source, or all of
    /// them), library views check the local folders too, and Podcasts
    /// fetches the feeds.
    pub fn look_again(&mut self) {
        far!(self, LookAgain {});
        use crate::library::scope::Pick;
        let server = match &self.config.library.scope {
            Pick::Server(n) => Some(n.clone()),
            _ => None,
        };
        let servers = !self.config.servers.is_empty();
        let local = !matches!(self.config.library.scope, Pick::Server(_));
        match self.section {
            Section::Podcasts => {
                if let Some(p) = &self.pod {
                    p.refresh();
                }
                self.note("Checking the feeds for new episodes");
            }
            Section::Plex | Section::MusicServers | Section::Playlists => {
                if servers {
                    self.sync_server(server.as_deref());
                }
            }
            _ => {
                if local && let Some(svc) = &self.service {
                    svc.rescan();
                }
                if servers && self.remote.is_some() {
                    // Says which servers it's syncing.
                    self.sync_server(server.as_deref());
                } else if local {
                    self.note("Checking your folders for changes");
                }
            }
        }
        self.refresh_current();
    }

    /// An album in the library, by its key.
    pub fn album(&self, key: &str) -> Option<crate::library::AlbumRow> {
        far_look!(
            self,
            Album {
                key: key.to_string()
            }
        );
        self.lib.as_ref()?.album(key).ok().flatten()
    }

    /// A song in the library, by where it is.
    pub fn song_at(&self, path: &std::path::Path) -> Option<TrackRow> {
        far_look!(self, SongAt { path: path.into() });
        self.lib.as_ref()?.track_by_path(path).ok().flatten()
    }

    /// Where the library database is, while there is one.
    pub fn library_db(&self) -> Option<PathBuf> {
        (self.lib.is_some() && !self.settings_info.db_path.as_os_str().is_empty())
            .then(|| self.settings_info.db_path.clone())
    }

    /// Save a copy of the library database, off this thread: to `dest`, or
    /// to Downloads (the home folder without one) under a dated name. How
    /// it went comes as a note.
    pub fn backup_library(&mut self, dest: Option<PathBuf>) {
        far!(
            self,
            BackupLibrary {
                dest: dest.map(wire::WirePath)
            }
        );
        let Some(db) = self.library_db() else {
            return self.error("There's no library to back up (--no-library)");
        };
        let dest = dest.unwrap_or_else(crate::library::backup_dest);
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.send(
                crate::library::backup(&db, &dest)
                    .map(|n| {
                        format!(
                            "Saved a copy of the library to {} ({})",
                            dest.display(),
                            fmt_bytes(n)
                        )
                    })
                    .map_err(|e| format!("Couldn't back up the library: {e}")),
            );
        });
        self.backup_job = Some(rx);
        self.note("Backing up the library…");
    }

    pub(super) fn poll_backup(&mut self) {
        if let Some(rx) = &self.backup_job
            && let Ok(r) = rx.try_recv()
        {
            self.backup_job = None;
            match r {
                Ok(m) => self.note(m),
                Err(e) => self.error(e),
            }
        }
    }
}
