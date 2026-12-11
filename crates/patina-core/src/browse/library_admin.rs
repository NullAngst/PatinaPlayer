//! The library itself: rescanning it and backing up its database.

use super::*;

impl Browser {
    pub fn rescan(&mut self) {
        if let Some(svc) = &self.service {
            svc.rescan();
        }
        if let Some(pod) = &self.pod {
            pod.refresh();
        }
        self.note("Checking folders and feeds for changes");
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
