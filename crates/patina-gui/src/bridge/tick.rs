//! The window's timer: polling the browser and the player, and the
//! window's size tier.

use super::*;

impl State {
    pub(super) fn tick(&mut self, ui: &AppWindow) {
        // A section opened last tick: its placeholder rows have been drawn,
        // so read it now.
        if self.loading_shown {
            self.loading_shown = false;
            self.b.finish_pending();
        }
        for ev in self.b.poll() {
            if let Event::TrackChanged(_) = ev {
                self.follow = true;
            }
        }
        self.controlling_tick(ui);
        self.snap = self.b.player.snapshot();
        // Answers from the system's text dialogs first, so what they change
        // shows in this same tick.
        self.native_prompts(ui);
        self.desktop_tick(ui);
        self.poll_folder_pick();
        self.poll_eq_pick(ui);
        self.poll_import_pick(ui);
        for id in platform::take_media_ids() {
            self.home_mut().auto_play(&id);
            self.follow = true;
        }
        for a in platform::take_outside_actions() {
            match a.as_str() {
                "love" => self.heard_mut().toggle_love(),
                // Android's Back, from its callback: it goes through the
                // window as the Back key, so a dialog, the drawer or a
                // panel closes first, as with the key.
                "back" | "back-left" | "back-right" => {
                    // After this tick: the key's handler needs the state
                    // this tick is holding.
                    let left = self.back_from_left.clone();
                    let from_left = a == "back-left";
                    let weak = ui.as_weak();
                    Timer::single_shot(Duration::ZERO, move || {
                        let Some(u) = weak.upgrade() else { return };
                        left.set(from_left);
                        let back: SharedString = Key::Back.into();
                        let w = u.window();
                        w.dispatch_event(slint::platform::WindowEvent::KeyPressed {
                            text: back.clone(),
                        });
                        w.dispatch_event(slint::platform::WindowEvent::KeyReleased { text: back });
                        left.set(false);
                    });
                }
                _ => {}
            }
        }
        platform::set_now_loved(self.heard().loved_now);
        if let Some(found) = self.b.take_dlna_found() {
            self.open_dlna(ui, found);
        }
        self.sync_plex_sign_in(ui);
        self.sync_insets(ui);
        self.poll_backup();
        self.sync_window_size(ui);
        self.sync_look(ui);
        let look = &self.b.config.appearance;
        ui.set_side_land(look.sidebar_landscape.index());
        ui.set_side_port(look.sidebar_portrait.index());
        let theme = look.theme;
        if theme == Theme::System
            && self
                .system_checked
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
        {
            self.system_checked = Some(Instant::now());
            let colors = self.system_colors();
            if self.system_shown.as_ref() != Some(&colors) {
                let (pal, light) = crate::system_theme::palette(colors.as_ref());
                ui.global::<P>().set_system(pal);
                ui.global::<P>().set_system_light(light);
                self.system_shown = Some(colors);
            }
        }
        if self.theme != Some(theme) {
            self.theme = Some(theme);
            ui.global::<P>().set_theme(theme.index());
            // The sidebar's Japanese names and the album kicker change too.
            self.last_gen = u64::MAX;
        }
        if self.home.is_none() {
            self.sync_widget_colors(ui);
        }
        self.other_devices_tick(ui);
        for t in self.b.take_new_covers() {
            self.forget_cover(&t);
        }
        let art_arrived = self.art.collect();
        let qv = self.b.player.queue().version;
        let gen_changed = self.b.generation() != self.last_gen;
        let side_changed = self.b.side_generation() != self.last_side_gen;
        if gen_changed || qv != self.last_queue_ver {
            self.last_gen = self.b.generation();
            self.sync_view(ui);
        }
        self.loading_shown = self.b.loading();
        if gen_changed || side_changed || qv != self.last_queue_ver {
            self.last_side_gen = self.b.side_generation();
            self.sync_side(ui);
        }
        if qv != self.last_queue_ver || gen_changed {
            self.last_queue_ver = qv;
            self.sync_queue(ui);
        }
        let icons_only = ui.get_side_folded() && !ui.get_drawer();
        if ui.get_np_open() != self.np_shown || icons_only != self.side_icons {
            self.sync_side(ui);
        }
        if std::mem::take(&mut self.marks_dirty) && !gen_changed {
            self.refresh_marks(ui);
        }
        if gen_changed {
            let servers = self.b.queue_servers();
            if self
                .queue_servers
                .iter()
                .map(|x| x.to_string())
                .ne(servers.iter().cloned())
            {
                set_strings(&self.queue_servers, servers.iter().map(ss));
            }
        }
        // Scrolling, or covers finishing loading: touch only the rows that
        // come into view or leave it.
        self.update_row_art(ui, art_arrived);
        self.update_queue_art(ui, art_arrived);
        if art_arrived {
            self.update_hero_art(ui);
        }
        self.sync_grid(ui);
        self.sync_playback(ui);
        self.sync_vis_timer(ui);
        self.sync_backdrop(ui);
        self.sync_sources(ui);
        self.poll_covers(ui);
        self.notes(ui);
        // The drawer only exists on a tiny window (with the sidebar not
        // set to stay folded).
        if ui.get_drawer_open() && !ui.get_drawer() {
            ui.set_drawer_open(false);
        }
    }

    /// The window's size tiers follow its real size. The UI copies its
    /// size over when it changes, which misses a window that opens at its
    /// final size and never changes (a phone, a tablet).
    pub(super) fn sync_window_size(&self, ui: &AppWindow) {
        let w = ui.window();
        let size = w.size().to_logical(w.scale_factor());
        if size.width <= 0.0 || size.height <= 0.0 {
            return;
        }
        if (ui.get_win_w() - size.width).abs() > 0.5 {
            ui.set_win_w(size.width);
        }
        if (ui.get_win_h() - size.height).abs() > 0.5 {
            ui.set_win_h(size.height);
        }
    }

    // ----- Cover art on screen -----
}
