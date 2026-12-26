//! Moving through the list and acting on what's picked: open, play,
//! shuffle and the view's own buttons.

use super::*;

impl State {
    pub(super) fn selected_index(&self) -> Option<usize> {
        self.b.level().map(|l| l.selected)
    }

    pub(super) fn move_sel(&mut self, ui: &AppWindow, delta: isize) {
        if self.b.section == Section::Queue {
            let n = self.b.player.queue().len();
            if n == 0 {
                return;
            }
            let first = self.queue_from().min(n - 1) as isize;
            self.queue_sel =
                (self.queue_sel as isize + delta).clamp(first, n as isize - 1) as usize;
            self.follow = false;
            ui.set_queue_sel(self.queue_sel as i32);
            ui.invoke_scroll_to(self.queue_sel as i32);
            return;
        }
        self.b.move_selection(delta);
        if let Some(i) = self.selected_index() {
            ui.set_selected(i as i32);
            if ui.get_layout() == 0 {
                let (top, height) = self.row_place(ui, i);
                ui.invoke_show_row(top, height);
            } else {
                ui.invoke_scroll_to(i as i32);
            }
        }
    }

    /// Where a row of the list starts, and how high it is.
    fn row_place(&self, ui: &AppWindow, i: usize) -> (f32, f32) {
        let plain = ui.global::<Ui>().get_row_h();
        let high = |i| {
            self.rows
                .row_data(i)
                .map_or(0.0, |r| row_height(r.kind, plain))
        };
        ((0..i).map(high).sum(), high(i))
    }

    /// Select a row the pointer pressed. Only the highlight moves: the rows
    /// themselves aren't rebuilt, which on a long list took long enough to
    /// swallow the next click.
    pub(super) fn select_row(&mut self, ui: &AppWindow, i: usize) -> bool {
        if self.b.select(i) {
            ui.set_selected(i as i32);
            true
        } else {
            false
        }
    }

    /// A row clicked or tapped: open it or play it.
    pub(super) fn activate_row(&mut self, ui: &AppWindow, i: usize) {
        let now = Instant::now();
        if self
            .last_activate
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(400))
        {
            return;
        }
        if self.select_row(ui, i) {
            self.last_activate = Some(now);
            if self.b.selected_setting().is_none() {
                self.activate_in(ui);
            }
        }
    }

    /// Enter or a click. Clearing the cache asks first.
    pub(super) fn activate_in(&mut self, ui: &AppWindow) {
        if let Some(Item::Action {
            action: ListAction::ClearCache,
            ..
        }) = self.b.selected_item()
        {
            return self.ask_clear_cache(ui);
        }
        self.activate();
    }

    pub(super) fn ask_clear_cache(&mut self, ui: &AppWindow) {
        self.confirm(
            ui,
            "Clear the song cache? Pinned songs stay, and songs come back as you play them.".into(),
            "Clear",
            Confirm::ClearCache,
        );
    }

    pub(super) fn activate(&mut self) {
        if self.b.section == Section::Queue {
            self.b.play_queue_position(self.queue_sel);
            self.follow = true;
            return;
        }
        if self.b.selected_setting().is_some() {
            return; // handled by key/act with the window at hand
        }
        if self.b.activate() == Activated::Played {
            self.follow = true;
        }
    }

    /// Play the item itself (from a context menu), even ones Enter would
    /// open, like an album or a folder.
    pub(super) fn play_selected(&mut self) {
        if self.b.play_selection() == Activated::Played {
            self.follow = true;
        }
    }

    /// The Mix button at the top of a genre, artist or album page.
    pub(super) fn mix_view(&mut self) {
        let item = match self.b.level().map(|l| l.source.clone()) {
            // A genre mix only needs the genre's name.
            Some(Source::Genre { norm, name }) => {
                Some(Item::Genre(patina_core::library::GenreRow {
                    norm,
                    name,
                    albums: 0,
                    tracks: 0,
                }))
            }
            Some(Source::Album { key }) => self.b.album(&key).map(Item::Album),
            Some(Source::ArtistAlbums(_)) => self.b.view_item(),
            _ => None,
        };
        if let Some(it) = item {
            self.b.mix_item(&it);
            self.follow = true;
        }
    }

    pub(super) fn play_view(&mut self, shuffle: bool) {
        self.b.play_view(shuffle);
        self.follow = true;
    }

    pub(super) fn view_action(&mut self, ui: &AppWindow, a: &str) {
        match a {
            "play" => self.play_view(false),
            "shuffle" => self.play_view(true),
            "queue" => self.b.queue_view(),
            "playlist" => {
                let paths = self.b.view_playlist_paths();
                self.open_pick(ui, "", paths);
            }
            "refresh" => self.b.look_again(),
            "sort" => self.b.cycle_sort(),
            "reverse" => self.b.reverse_songs(),
            "mode" => self.b.toggle_mode(),
            "view" => {
                self.b.prefs.artist_list = !self.b.prefs.artist_list;
                self.last_gen = u64::MAX;
            }
            "new" if self.b.section == Section::Radio => self.open_station(ui, None),
            "new" => {
                self.dlg = Dlg::NewPlaylist(Vec::new());
                open_text(ui, "New playlist", "Name", "", None, "Create");
            }
            "subscribe" => {
                self.open_feed(ui);
            }
            "open-groups" => self.b.set_settings_groups(true),
            "fold-groups" => self.b.set_settings_groups(false),
            "eq-toggle" => self.b.eq_toggle(),
            "eq-flat" => self.b.eq_flat(),
            "eq-import" => self.pick_eq_file(ui),
            "eq-save" => self.open_eq_save(ui),
            "amp-toggle" => self.b.amp_toggle(),
            "amp-save" => self.open_amp_save(ui),
            "pin" => self.b.toggle_pin_view(),
            "save-mix" => self.b.save_mix(),
            "genre-mix" => self.b.play_genre_mix(),
            "clear-marks" => self.b.clear_genre_marks(),
            "mix" => self.mix_view(),
            "new-smart" => self.open_smart(ui, None),
            "smart-edit" => {
                let t = self.b.smart_target();
                if let Some(p) = t {
                    self.open_smart(ui, Some(p));
                }
            }
            "import" => self.import_playlist(ui),
            "export" => self.open_export(ui, ExportKind::List),
            "queue-export" => self.open_export(ui, ExportKind::Queue),
            "smart-export" => self.open_export(ui, ExportKind::SmartRules),
            "ipod" => self.b.send_view_to_ipod(),
            _ => {}
        }
    }

    /// Choose a playlist, or a new one, for `paths`. `what` names them in
    /// the title ("the queue"); empty counts them instead.
    pub(super) fn open_pick(&mut self, ui: &AppWindow, what: &str, paths: Vec<PathBuf>) {
        if !self.b.has_library() {
            return self.b.error("Playlists need the library");
        }
        if paths.is_empty() {
            return self.b.note("Only library songs can go in a playlist");
        }
        let rows: Vec<PlaylistRow> = self
            .b
            .playlists()
            .into_iter()
            .filter(|p| !p.readonly)
            .collect();
        let servers = self.b.connected_servers();
        let mut items = vec![ss("New playlist…")];
        items.extend(servers.iter().map(|s| ss(format!("New playlist on {s}…"))));
        items.extend(rows.iter().map(|r| {
            ss(match &r.server {
                Some(s) => format!("{}  ({}, on {s})", r.name, r.items),
                None => format!("{}  ({})", r.name, r.items),
            })
        }));
        set_strings(&self.dlg_items, items.into_iter());
        let n = patina_core::browse::count(paths.len());
        ui.set_dlg_title(ss(if what.is_empty() {
            format!("Add {n} to a playlist")
        } else {
            format!("Add {what} ({n}) to a playlist")
        }));
        ui.set_dlg_new_first(true);
        ui.set_dialog(2);
        self.dlg = Dlg::Pick(paths, servers, rows);
    }

    pub(super) fn confirm(&mut self, ui: &AppWindow, msg: String, ok: &str, c: Confirm) {
        ui.set_dlg_title(ss("Are you sure?"));
        ui.set_dlg_message(ss(msg));
        ui.set_dlg_ok(ss(ok));
        ui.set_dialog(3);
        self.dlg = Dlg::Confirm(c);
    }

    // ----- The visualizer -----
}
