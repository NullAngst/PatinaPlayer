//! Keys in the open view.

use super::*;

impl App {
    pub(super) fn content_key(&mut self, k: KeyEvent) {
        if self.media_key(k) {
            return;
        }
        if self.b.section.is_settings_page() && self.settings_key(k) {
            return;
        }
        let queue = self.b.section == Section::Queue;
        let playlist = self.b.in_playlist().is_some();
        let lists = self.b.section == Section::Playlists && !playlist;
        let smart = self.b.smart_target();
        let in_smart = matches!(
            self.b.level().map(|l| &l.source),
            Some(Source::Smart { .. })
        );
        if self.b.section == Section::Ipod {
            match (k.code, self.b.selected_item()) {
                (KeyCode::Char('d') | KeyCode::Delete, Some(Item::Ipod(row))) => {
                    use patina_core::browse::ipod::IpodKind;
                    let msg = match &row.kind {
                        IpodKind::Playlist(n) => format!("Take the playlist \"{n}\" off the iPod?"),
                        IpodKind::Album { album, .. } => {
                            format!("Delete {album} from the iPod?")
                        }
                    };
                    self.modal = Modal::Confirm {
                        msg,
                        action: ConfirmAction::IpodRemove(row),
                    };
                    return;
                }
                (KeyCode::Char('E'), _) => {
                    self.b.list_action(ListAction::IpodEject);
                    return;
                }
                _ => {}
            }
        }
        match k.code {
            KeyCode::Esc if self.b.marked_count() > 0 || !self.b.queue_marks.is_empty() => {
                self.b.clear_marks();
                self.b.clear_queue_marks();
            }
            KeyCode::Char('U') => self.mark_all(),
            // Picked rows: Enter plays just them, in list order.
            KeyCode::Enter if !queue && self.b.marked_count() > 0 => {
                self.b.play_selection();
                self.follow = true;
            }
            KeyCode::Char('<') => {
                self.modal = Modal::Input {
                    purpose: InputPurpose::Import,
                    buf: "~/".into(),
                }
            }
            KeyCode::Char('>') => {
                let name = if queue {
                    Some("Queue".to_string())
                } else {
                    self.b.export_name()
                };
                match name {
                    Some(n) => {
                        self.modal = Modal::Input {
                            purpose: InputPurpose::Export { queue },
                            buf: self.b.default_export_path(&n).display().to_string(),
                        }
                    }
                    None => self
                        .b
                        .note("Pick a playlist, or open a list of songs, to export"),
                }
            }
            KeyCode::Char('}') => match self.b.smart_target() {
                Some(p) => {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::ExportRules,
                        buf: self
                            .b
                            .default_smart_export_path(&p.name)
                            .display()
                            .to_string(),
                    }
                }
                None => self.b.note("Pick a smart playlist to export its rules"),
            },
            KeyCode::Char('S') if lists => {
                self.modal = Modal::Input {
                    purpose: InputPurpose::SmartName {
                        edit: None,
                        query: String::new(),
                        exclude: String::new(),
                    },
                    buf: String::new(),
                }
            }
            KeyCode::Char('E') if (lists || in_smart) && smart.is_some() => {
                if let Some(p) = smart {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::SmartQuery {
                            name: p.name,
                            edit: Some(p.id),
                            exclude: p.exclude,
                        },
                        buf: p.query,
                    }
                }
            }
            KeyCode::Char('R')
                if lists && matches!(self.b.selected_item(), Some(Item::Smart(_))) =>
            {
                if let Some(Item::Smart(p)) = self.b.selected_item() {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::SmartName {
                            edit: Some(p.id),
                            query: p.query,
                            exclude: p.exclude,
                        },
                        buf: p.name,
                    }
                }
            }
            KeyCode::Char('D')
                if lists && matches!(self.b.selected_item(), Some(Item::Smart(_))) =>
            {
                if let Some(Item::Smart(p)) = self.b.selected_item() {
                    self.b.delete_smart(p.id);
                }
            }
            KeyCode::Up | KeyCode::Char('k') => self.move_sel(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_sel(1),
            KeyCode::PageUp => self.move_sel(-self.page()),
            KeyCode::PageDown => self.move_sel(self.page()),
            KeyCode::Home | KeyCode::Char('g') => self.move_sel(isize::MIN / 2),
            KeyCode::End | KeyCode::Char('G') => self.move_sel(isize::MAX / 2),
            KeyCode::Enter => self.activate(),
            KeyCode::Backspace | KeyCode::Esc => {
                self.b.pop();
            }
            KeyCode::Char('v') if !queue => self.play_view(false),
            KeyCode::Char('V') if !queue => self.play_view(true),
            KeyCode::Char('e') if !queue => self.b.queue_view(),
            KeyCode::Char('P') if !queue => {
                let add = self.b.view_playlist_paths();
                self.open_pick("Add this view to a playlist", add);
            }
            KeyCode::Char('i') | KeyCode::Char('I') => {
                let artist = k.code == KeyCode::Char('I');
                if queue {
                    self.b.go_to_queue_position(self.queue_sel, artist);
                } else {
                    self.b.go_to_selected(artist);
                }
            }
            KeyCode::Char('a') if !queue => self.b.add_selected_to_queue(false),
            KeyCode::Char('A') if !queue => self.b.add_selected_to_queue(true),
            KeyCode::Char('p') => self.pick_playlist(),
            KeyCode::Char('X') if !queue => self.b.mix_selected(),
            KeyCode::Char('M') if queue => self.b.save_mix(),
            KeyCode::Char('M') if self.b.section == Section::Genres => match self.b.selected_item()
            {
                Some(Item::Genre(g)) => self.b.toggle_genre_mark(&g),
                _ => self.b.note("M marks a genre for a mix"),
            },
            KeyCode::Char('R') if lists && matches!(self.b.selected_item(), Some(Item::Mix(_))) => {
                if let Some(Item::Mix(m)) = self.b.selected_item() {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::RenameMix { id: m.id },
                        buf: m.name,
                    }
                }
            }
            KeyCode::Char('D') if lists && matches!(self.b.selected_item(), Some(Item::Mix(_))) => {
                if let Some(Item::Mix(m)) = self.b.selected_item() {
                    self.b.delete_mix(m.id);
                }
            }
            KeyCode::Char('f') if !queue => self.b.toggle_pin_selected(),
            KeyCode::Char('*') if !queue => self.b.toggle_favorite_selected(),
            KeyCode::Char('y') if !queue => {
                let item = self.b.selected_item();
                self.pick_rate(item);
            }
            KeyCode::Char('T') if !queue => self.open_tags(),
            KeyCode::Char('F') if !queue => {
                if self.b.view_pin_state().is_some() {
                    self.b.toggle_pin_view();
                } else {
                    self.b.note(
                        "Open an album, artist, playlist or server folder to keep it offline",
                    );
                }
            }
            KeyCode::Char('o') => self.b.cycle_sort(),
            KeyCode::Char('B') => self.b.cycle_scope(),
            KeyCode::Char('O') => self.b.reverse_songs(),
            KeyCode::Char('t') => self.b.toggle_mode(),

            // Queue editing.
            KeyCode::Char('d') | KeyCode::Delete if queue => {
                self.b.remove_queue_selection(self.queue_sel)
            }
            KeyCode::Char('J') if queue => {
                self.queue_sel = self.b.move_queue_position(self.queue_sel, 1);
                self.follow = false;
            }
            KeyCode::Char('K') if queue => {
                self.queue_sel = self.b.move_queue_position(self.queue_sel, -1);
                self.follow = false;
            }
            KeyCode::Char('C') if queue => self.b.clear_queue(),
            KeyCode::Char('L') if queue => match self.b.queue_servers().first() {
                Some(s) => {
                    let s = s.clone();
                    self.b.load_server_queue(&s);
                }
                None => self.b.note("No connected server keeps a play queue"),
            },
            KeyCode::Char('S') if queue && !self.b.queue_marks.is_empty() => {
                let add = self.b.queue_selection_paths(self.queue_sel);
                self.open_pick("Add the picked songs to a playlist", add);
            }
            KeyCode::Char('S') if queue => {
                let add = self.b.queue_playlist_paths();
                self.open_pick("Add the queue to a playlist", add);
            }

            // Playlist editing.
            KeyCode::Char('d') | KeyCode::Delete if playlist => self.b.edit_playlist(true, 0),
            KeyCode::Char('J') if playlist => self.b.edit_playlist(false, 1),
            KeyCode::Char('K') if playlist => self.b.edit_playlist(false, -1),
            KeyCode::Char('N') if lists => {
                self.modal = Modal::Input {
                    purpose: InputPurpose::NewPlaylist { add: Vec::new() },
                    buf: String::new(),
                }
            }
            KeyCode::Char('R') if lists => {
                if let Some(Item::Playlist(p)) = self.b.selected_item() {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::RenamePlaylist { id: p.id },
                        buf: p.name,
                    }
                }
            }
            KeyCode::Char('D') if lists => {
                // On this device: at once, with Ctrl+Z to put it back. A
                // server's goes for good, so that one asks.
                if let Some(Item::Playlist(p)) = self.b.selected_item() {
                    if self.b.playlist_undoable(p.id) {
                        self.b.delete_playlist(p.id);
                    } else {
                        self.modal = Modal::Confirm {
                            msg: format!("Delete playlist \"{}\" on the server too?", p.name),
                            action: ConfirmAction::DeletePlaylist(p.id),
                        }
                    }
                }
            }
            _ => {}
        }
    }
}
