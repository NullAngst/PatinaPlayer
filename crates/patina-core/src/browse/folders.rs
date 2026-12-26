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

    /// Whether a row is a folder on this device that can be left out.
    pub fn can_leave_out(&self, item: &Item) -> bool {
        matches!(item, Item::Dir { path, .. } if !crate::remote::is_remote(path))
    }

    /// Leave one folder out of the library, and what's in it. The files
    /// stay where they are.
    pub fn leave_out(&mut self, dir: &std::path::Path) {
        far!(self, LeaveOut { dir: dir.into() });
        let mut lines = self.config.library.leave_out.clone();
        lines.push(crate::library::left_out::line_for(dir));
        match self.set_left_out(lines) {
            Ok(()) => self.note(format!(
                "Left out {}. Settings, Folders to leave out has the list",
                dir.file_name().unwrap_or(dir.as_os_str()).display()
            )),
            Err(e) => self.error(format!("couldn't save: {e}")),
        }
        self.sync_settings();
    }

    pub(super) fn set_left_out(&mut self, lines: Vec<String>) -> Result<(), config::ConfigError> {
        config::set_value(
            &self.config_path,
            "library",
            "leave_out",
            lines.iter().collect::<toml_edit::Array>(),
        )?;
        self.config.library.leave_out = lines;
        self.apply_folders();
        Ok(())
    }

    pub(super) fn apply_folders(&mut self) {
        if let Some(svc) = &self.service {
            svc.set_folders((&self.config.library).into());
        } else if !self.settings_info.no_library {
            self.note("The library starts with the next launch");
        }
    }
}
