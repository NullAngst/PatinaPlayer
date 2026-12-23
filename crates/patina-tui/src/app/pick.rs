//! Lists to pick from, and confirmations.

use super::*;

impl App {
    /// Add the selection (the selected queue entry, in the queue) to a
    /// playlist.
    pub(super) fn pick_playlist(&mut self) {
        let add = if self.b.section == Section::Queue {
            self.b.queue_selection_paths(self.queue_sel)
        } else {
            self.b.playlist_paths_for_selection()
        };
        self.open_pick("Add to playlist", add);
    }

    /// Choose a playlist, or a new one, for `add`.
    pub(super) fn open_pick(&mut self, title: &str, add: Vec<PathBuf>) {
        if !self.b.has_library() {
            return self.b.error("Playlists need the library");
        }
        if add.is_empty() {
            return self.b.note("Only library songs can go in a playlist");
        }
        self.modal = Modal::PickPlaylist {
            title: format!("{title} ({})", patina_core::browse::count(add.len())),
            add,
            servers: self.b.connected_servers(),
            rows: self
                .b
                .playlists()
                .into_iter()
                .filter(|p| !p.readonly)
                .collect(),
            selected: 0,
        };
    }

    pub(super) fn pick_key(
        &mut self,
        k: KeyEvent,
        title: String,
        add: Vec<PathBuf>,
        servers: Vec<String>,
        rows: Vec<PlaylistRow>,
        mut selected: usize,
    ) {
        let n = rows.len() + servers.len() + 1;
        match k.code {
            KeyCode::Esc => return,
            KeyCode::Up | KeyCode::Char('k') => selected = selected.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => selected = (selected + 1).min(n - 1),
            KeyCode::Enter => {
                if selected == 0 {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::NewPlaylist { add },
                        buf: String::new(),
                    };
                } else if selected <= servers.len() {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::ServerPlaylist {
                            server: servers[selected - 1].clone(),
                            add,
                        },
                        buf: String::new(),
                    };
                } else {
                    let p = &rows[selected - 1 - servers.len()];
                    self.b.add_to_playlist(p.id, &p.name, &add);
                }
                return;
            }
            _ => {}
        }
        self.modal = Modal::PickPlaylist {
            title,
            add,
            servers,
            rows,
            selected,
        };
    }

    pub(super) fn confirm(&mut self, action: ConfirmAction) {
        match action {
            ConfirmAction::RemoveFeed(url) => self.b.unsubscribe(&url),
            ConfirmAction::DeletePlaylist(id) => self.b.delete_playlist(id),
            ConfirmAction::Setting(key, change) => self.b.change_setting(&key, change),
            ConfirmAction::RemoveFolder(p) => self.b.remove_folder(&p),
            ConfirmAction::RemoveServer(n) => self.b.remove_server(&n),
            ConfirmAction::ClearCache => self.b.list_action(ListAction::ClearCache),
            ConfirmAction::IpodRemove(row) => self.b.remove_from_ipod(&row),
        }
    }
}
