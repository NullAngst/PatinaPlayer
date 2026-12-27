//! Playlists: adding to them, making, renaming, deleting and editing
//! them, on this device or a server.

use super::*;

impl Browser {
    /// Library files the selection stands for, for adding to a playlist.
    pub fn playlist_paths_for_selection(&self) -> Vec<PathBuf> {
        if self.far.is_some() {
            return wire::unpaths(self.look(far::Cmd::PlaylistPathsForSelection {}));
        }
        self.selection_tracks()
            .into_iter()
            .map(|t| t.path)
            .collect()
    }

    pub fn playlists(&self) -> Vec<PlaylistRow> {
        far_look!(self, Playlists {});
        self.lib
            .as_ref()
            .and_then(|l| l.playlists().ok())
            .unwrap_or_default()
    }

    /// Add files to an existing playlist. Files already in it are left
    /// out, and the note says so.
    pub fn add_to_playlist(&mut self, id: i64, name: &str, paths: &[PathBuf]) {
        far!(
            self,
            AddToPlaylist {
                id,
                name: name.to_string(),
                songs: crate::control::wire::paths(paths)
            }
        );
        if id == HEARTED {
            return self.note("Heart songs while they play to put them in Hearted songs");
        }
        if let Some(p) = self.playlist_row(id)
            && p.server.is_some()
        {
            return self.add_to_server_playlist(&p, paths);
        }
        self.drop_undo_of(id);
        let Some(lib) = self.lib.as_mut() else { return };
        match lib.append_to_playlist(id, paths) {
            Ok(added) => {
                let msg = added_note(added, paths.len(), name);
                self.note(msg);
            }
            Err(e) => self.error(e.to_string()),
        }
        self.refresh_section(Section::Playlists);
    }

    pub fn create_playlist(&mut self, name: &str, paths: &[PathBuf]) {
        far!(
            self,
            CreatePlaylist {
                name: name.to_string(),
                songs: crate::control::wire::paths(paths)
            }
        );
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let Some(lib) = self.lib.as_mut() else {
            return self.error("Playlists need the library");
        };
        let res = lib
            .create_playlist(name)
            .and_then(|id| lib.append_to_playlist(id, paths));
        match res {
            Ok(_) if paths.is_empty() => {
                self.note(format!("Created \"{name}\""));
                self.refresh_section(Section::Playlists);
            }
            Ok(n) => {
                self.note(format!("Made \"{name}\" with {}", count(n)));
                self.refresh_section(Section::Playlists);
            }
            Err(e) => self.error(e.to_string()),
        }
    }

    pub fn rename_playlist(&mut self, id: i64, name: &str) {
        far!(
            self,
            RenamePlaylist {
                id,
                name: name.to_string()
            }
        );
        if name.is_empty() {
            return;
        }
        if id == HEARTED {
            return self.note("Hearted songs keeps its name");
        }
        if !self.server_playlist_job(id, |rid| servers::Job::RenamePlaylist {
            id: rid,
            name: name.to_string(),
        }) {
            return;
        }
        if let Some(lib) = &self.lib
            && let Err(e) = lib.rename_playlist(id, name)
        {
            self.error(e.to_string());
        }
        self.refresh_section(Section::Playlists);
    }

    pub fn delete_playlist(&mut self, id: i64) {
        far!(self, DeletePlaylist { id });
        if id == HEARTED {
            return self.note("Hearted songs is always there; unheart songs to empty it");
        }
        // One on this device can come back.
        let keep = if self.playlist_undoable(id) {
            self.playlist_row(id)
                .zip(self.playlist_uris(id))
                .map(|(p, uris)| (p.name, uris))
        } else {
            None
        };
        if !self.server_playlist_job(id, |rid| servers::Job::DeletePlaylist { id: rid }) {
            return;
        }
        if let Some(lib) = &self.lib
            && let Err(e) = lib.delete_playlist(id)
        {
            self.error(e.to_string());
        }
        if let Some(stack) = self.stacks.get_mut(&Section::Playlists) {
            stack.truncate(1);
        }
        self.refresh_section(Section::Playlists);
        if let Some((name, uris)) = keep {
            self.offer_undo(
                format!("Deleted the playlist \"{name}\""),
                undo::Undo::Playlist { name, uris },
            );
        }
    }

    /// The open playlist's id, if a playlist is open.
    pub fn in_playlist(&self) -> Option<i64> {
        match self.level().map(|l| &l.source) {
            Some(Source::Playlist { id, .. }) => Some(*id),
            _ => None,
        }
    }

    /// Remove (`remove`) or move by `delta` the selected item of the open
    /// playlist.
    pub fn edit_playlist(&mut self, remove: bool, delta: isize) {
        far!(self, EditPlaylist { remove, delta });
        let Some(id) = self.in_playlist() else { return };
        if id == HEARTED {
            return self.edit_hearted(remove);
        }
        if self.playlist_row(id).is_some_and(|p| p.readonly) {
            return self.note(
                "That playlist is someone else's on the server; it can't be changed from here",
            );
        }
        let Some(mut uris) = self.open_playlist_uris(id) else {
            return;
        };
        let Some(level) = self.level() else { return };
        let sel = level.selected;
        if sel >= uris.len() {
            return;
        }
        let before = undo::Undo::PlaylistItems {
            id,
            uris: uris.clone(),
        };
        if remove && !level.marked.is_empty() {
            let keep: Vec<Vec<u8>> = level
                .items
                .iter()
                .filter(|i| matches!(i, Item::Track(_) | Item::Missing { .. }))
                .zip(uris)
                .filter(|(i, _)| !level.marked.contains(&i.key()))
                .map(|(_, u)| u)
                .collect();
            let gone = level.items.len() - keep.len();
            self.store_playlist(id, keep, sel, Some(gone));
            return self.offer_undo(format!("Took {} out of the playlist", count(gone)), before);
        }
        let new_sel = if remove {
            uris.remove(sel);
            sel.min(uris.len().saturating_sub(1))
        } else {
            let to = (sel as isize)
                .saturating_add(delta)
                .clamp(0, uris.len() as isize - 1) as usize;
            if to == sel {
                return;
            }
            let u = uris.remove(sel);
            uris.insert(to, u);
            to
        };
        self.store_playlist(id, uris, new_sel, None);
        if remove {
            self.offer_undo("Took a song out of the playlist", before);
        }
    }

    /// The songs in the rows of the open playlist, if that's still what is
    /// in it. Another PatinaPlayer, or this one in another view, may have
    /// changed it since these were read.
    pub(super) fn open_playlist_uris(&mut self, id: i64) -> Option<Vec<Vec<u8>>> {
        let uris: Vec<Vec<u8>> = self
            .level()?
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Track(t) => Some(t.uri()),
                Item::Missing { uri } => Some(uri.clone()),
                _ => None,
            })
            .collect();
        if self.playlist_uris(id).is_some_and(|now| now != uris) {
            self.refresh_current();
            self.note("This playlist changed in the meantime, so that wasn't done. Try again");
            return None;
        }
        Some(uris)
    }

    /// Save a playlist's new order (or what's left of it), on the server
    /// too for a server playlist, and redraw it.
    pub(super) fn store_playlist(
        &mut self,
        id: i64,
        uris: Vec<Vec<u8>>,
        new_sel: usize,
        removed: Option<usize>,
    ) {
        self.drop_undo_of(id);
        let was = self.playlist_uris(id).unwrap_or_default();
        if let Some(lib) = self.lib.as_mut()
            && let Err(e) = lib.set_playlist_items(id, &uris)
        {
            return self.error(e.to_string());
        }
        self.push_server_playlist(id, &uris, &was);
        // The open playlist's rows are what the next change to it is made
        // from, so they can't be left as they were. The list of playlists
        // has the counts.
        self.refresh_section(Section::Playlists);
        if self.section != Section::Playlists && self.in_playlist() == Some(id) {
            self.refresh_current();
        }
        // An undo can come from anywhere, and that place stays as it is.
        if self.in_playlist() == Some(id)
            && let Some(l) = self.level_mut()
        {
            l.selected = l.snap(new_sel.min(l.items.len().saturating_sub(1)), 1);
            if removed.is_some() {
                l.marked.clear();
                l.anchor = None;
            }
        }
    }
}
