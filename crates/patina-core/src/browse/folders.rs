//! Library folders: adding and removing them.

use super::*;

impl Browser {
    /// Add a music folder to the library: the config, then a scan.
    /// Accepts `~/Music` as well as full paths.
    pub fn add_folder(&mut self, text: &str) -> bool {
        far!(
            self,
            AddFolder {
                text: text.to_string()
            }
        );
        let text = text.trim();
        if text.is_empty() {
            return false;
        }
        let dir = match crate::session::absolute(std::path::Path::new(text)) {
            Ok(d) => d,
            Err(e) => {
                self.error(format!("can't find {text}: {e}"));
                return false;
            }
        };
        if !dir.is_dir() {
            self.error(format!("{} isn't a folder", dir.display()));
            return false;
        }
        if self.config.library.folders.contains(&dir) {
            self.note(format!("{} is already in the library", dir.display()));
            return false;
        }
        match config::edit_library_folder(&self.config_path, &dir, true) {
            Ok(_) => {
                self.config.library.folders.push(dir.clone());
                self.apply_folders();
                self.note(format!("Added {}. Scanning it now.", dir.display()));
                self.sync_settings();
                true
            }
            Err(e) => {
                self.error(format!("couldn't save: {e}"));
                false
            }
        }
    }

    /// Take a folder out of the library. The files stay where they are.
    pub fn remove_folder(&mut self, dir: &std::path::Path) {
        far!(self, RemoveFolder { dir: dir.into() });
        match config::edit_library_folder(&self.config_path, dir, false) {
            Ok(_) => {
                self.config.library.folders.retain(|f| f != dir);
                self.apply_folders();
                self.note(format!("Removed {} from the library", dir.display()));
            }
            Err(e) => self.error(format!("couldn't save: {e}")),
        }
        self.sync_settings();
    }

    pub(super) fn apply_folders(&mut self) {
        if let Some(svc) = &self.service {
            svc.set_roots(
                self.config.library.folders.clone(),
                self.config.library.watch,
            );
        } else if !self.settings_info.no_library {
            self.note("The library starts with the next launch");
        }
    }
}
