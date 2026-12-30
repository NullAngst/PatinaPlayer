//! A row's menu, in the list and in the queue.

use super::*;

impl State {
    pub(super) fn row_act(&mut self, ui: &AppWindow, a: &str) {
        if self.b.selected_setting().is_some() {
            return self.setting_act(ui, a);
        }
        let item = self.b.selected_item();
        if matches!(a, "st-edit" | "st-up" | "st-down" | "st-delete")
            && matches!(
                item,
                Some(Item::Station {
                    server: Some(_),
                    ..
                })
            )
        {
            return self
                .b
                .note("Stations from a server are changed on the server");
        }
        if let Some(n) = a.strip_prefix("rate-").and_then(|n| n.parse::<u8>().ok()) {
            return self.b.rate_selected(n);
        }
        match a {
            "cover-find" | "cover-file" | "cover-clear" => {
                let t = self.b.selected_cover_target();
                self.cover_action(ui, a, t);
            }
            "info" => {
                let t = self.b.selected_info_target();
                self.open_info(ui, t, false);
            }
            "leave-out" => {
                if let Some(Item::Dir { path, .. }) = item {
                    self.b.leave_out(&path);
                }
            }
            "tags" => {
                let t = self.b.selected_info_target();
                self.open_tags(ui, t);
            }
            "select" => {
                if let Some(i) = self.selected_index() {
                    self.b.toggle_mark(i);
                }
                self.marking = is_touch(ui);
                self.marks_dirty = true;
            }
            "ipod" => self.b.send_selection_to_ipod(),
            "export" => self.open_export(ui, ExportKind::List),
            "smart-export" => self.open_export(ui, ExportKind::SmartRules),
            "smart-edit" => {
                if let Some(Item::Smart(p)) = item {
                    self.open_smart(ui, Some(p));
                }
            }
            "smart-delete" => {
                // At once: the note that follows offers Undo.
                if let Some(Item::Smart(p)) = item {
                    self.b.delete_smart(p.id);
                }
            }
            "ipod-remove" => {
                if let Some(Item::Ipod(row)) = item {
                    use patina_core::browse::ipod::IpodKind;
                    let what = match &row.kind {
                        IpodKind::Playlist(n) => {
                            format!("Take the playlist \"{n}\" off the iPod? Its songs stay on it.")
                        }
                        IpodKind::Album { album, .. } => {
                            format!(
                                "Take {album} off the iPod? Its songs are deleted from the iPod."
                            )
                        }
                    };
                    self.confirm(ui, what, "Remove", Confirm::IpodRemove(row));
                }
            }
            "lift" => self.lifted = self.selected_index(),
            "lift-cancel" => self.lifted = None,
            "drop" => {
                if let (Some(from), Some(to)) = (self.lifted, self.selected_index()) {
                    self.row_drag(from, to);
                }
            }
            "fav" => self.b.toggle_favorite_selected(),
            "play" => self.play_selected(),
            "next" => self.b.add_selected_to_queue(true),
            "queue" => self.b.add_selected_to_queue(false),
            "playlist" => {
                let paths = self.b.playlist_paths_for_selection();
                self.open_pick(ui, "", paths);
            }
            "pl-remove" => self.b.edit_playlist(true, 0),
            "go-album" | "go-artist" => {
                self.b.go_to_selected(a == "go-artist");
                self.after_go_to(ui);
            }
            "st-edit" => {
                if let Some(Item::Station { index, .. }) = item {
                    self.open_station(ui, Some(index));
                }
            }
            "st-test" => {
                if let Some(Item::Station { station, .. }) = item {
                    self.b.test_station(station.url);
                }
            }
            "st-up" | "st-down" => {
                if let Some(Item::Station { index, .. }) = item {
                    self.b
                        .move_station(index, if a == "st-up" { -1 } else { 1 });
                }
            }
            "st-delete" => {
                if let Some(Item::Station { index, .. }) = item {
                    self.b.delete_station(index);
                }
            }
            "unsubscribe" => {
                if let Some(Item::Podcast(p)) = item {
                    self.confirm(
                        ui,
                        format!("Unsubscribe from \"{}\"? Its episodes and your place in them are forgotten, and the ones you downloaded are deleted.", p.title),
                        "Unsubscribe",
                        Confirm::Unsubscribe(p.feed_url),
                    );
                }
            }
            "download" => {
                if let Some(Item::Episode(e)) = item {
                    self.b.toggle_download(&e);
                }
            }
            "dl-delete" => {
                if let Some(Item::Episode(e)) = item {
                    self.b.delete_download(e.id);
                }
            }
            "played" => {
                if let Some(Item::Episode(e)) = item {
                    self.b.toggle_played(&e);
                }
            }
            "pin" => self.b.toggle_pin_selected(),
            "mix" => {
                if let Some(it) = item {
                    self.b.mix_item(&it);
                    self.follow = true;
                }
            }
            "mark" => {
                if let Some(Item::Genre(g)) = item {
                    self.b.toggle_genre_mark(&g);
                }
            }
            "mix-rename" => {
                if let Some(Item::Mix(m)) = item {
                    self.dlg = Dlg::RenameMix(m.id);
                    open_text(ui, "Rename mix", "Name", &m.name, None, "Rename");
                }
            }
            "mix-delete" => {
                if let Some(Item::Mix(m)) = item {
                    self.b.delete_mix(m.id);
                }
            }
            "unpin" => {
                if let Some(Item::Pinned(p)) = item {
                    self.b.unpin(p.pin.id);
                }
            }
            "job-pause" => {
                if let Some(Item::Job(j)) = item {
                    self.b.toggle_job_pause(&j);
                }
            }
            "job-cancel" => {
                if let Some(Item::Job(j)) = item {
                    self.b.cancel_job(&j);
                }
            }
            "pl-rename" => {
                if let Some(Item::Playlist(p)) = item {
                    self.dlg = Dlg::RenamePlaylist(p.id);
                    open_text(ui, "Rename playlist", "Name", &p.name, None, "Rename");
                }
            }
            "pl-delete" => {
                // On this device: at once, with Undo. A server's goes for
                // good, so that one still asks.
                if let Some(Item::Playlist(p)) = item {
                    if self.b.playlist_undoable(p.id) {
                        self.b.delete_playlist(p.id);
                    } else {
                        self.confirm(
                            ui,
                            format!(
                                "Delete the playlist \"{}\"? It's deleted on the server too, for good.",
                                p.name
                            ),
                            "Delete",
                            Confirm::DeletePlaylist(p.id),
                        );
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn queue_act(&mut self, ui: &AppWindow, i: usize, a: &str) {
        self.queue_sel = i;
        self.follow = false;
        match a {
            "select" => {
                self.b.toggle_queue_mark(i);
                self.queue_marking = is_touch(ui);
            }
            "lift" => self.queue_lifted = Some(i),
            "lift-cancel" => self.queue_lifted = None,
            "drop" => {
                if let Some(from) = self.queue_lifted {
                    self.queue_drag(ui, from, i);
                }
            }
            "play" => {
                self.b.play_queue_position(i);
                self.follow = true;
            }
            "up" => self.queue_drag(ui, i, i.saturating_sub(1)),
            "down" => self.queue_drag(ui, i, i + 1),
            "remove" => self.b.remove_queue_selection(i),
            "playlist" => {
                let paths = self.b.queue_selection_paths(i);
                self.open_pick(ui, "", paths);
            }
            "go-album" | "go-artist" => {
                self.b.go_to_queue_position(i, a == "go-artist");
                self.after_go_to(ui);
            }
            "info" => {
                let t = self.b.queue_info_target(i);
                self.open_info(ui, t, false);
            }
            _ => {}
        }
    }

    /// After Go to album or artist: on a phone the queue panel covers the
    /// view it opened, so it folds away.
    pub(super) fn after_go_to(&mut self, ui: &AppWindow) {
        if ui.get_tiny() && ui.get_queue_panel() {
            ui.set_queue_panel(false);
        }
        ui.set_drawer_open(false);
    }
}
