//! Wiring the window's callbacks to the bridge.

use super::*;

/// Wire the window to the core. `hide_on_close` is kept up to date with
/// whether closing the window should hide it to the tray.
pub fn install(
    ui: &AppWindow,
    mut b: Browser,
    playing_files: bool,
    hide_on_close: Rc<std::cell::Cell<bool>>,
) -> Bridge {
    // Sections read on the frame after they're opened, so placeholder
    // rows show first. The window comes up sooner this way too.
    b.defer_builds = true;
    b.switch_soon(if playing_files {
        Section::Queue
    } else {
        Section::Folders
    });
    // A phone: long presses for menus, sliders for the amp's dials.
    ui.global::<Ui>().set_touch(cfg!(target_os = "android"));
    // Another player controlling this one asks from the network's threads:
    // see to it now, not on the next tick, so its window doesn't lag.
    {
        let weak = ui.as_weak();
        b.set_waker(move || {
            let _ = weak.upgrade_in_event_loop(|u| u.invoke_woken());
        });
    }
    // The system's text dialogs, where the platform offers them.
    ui.set_native_text(platform::hooks().is_some());
    let st = Rc::new(RefCell::new(State::new(b, hide_on_close)));
    {
        let s = st.borrow();
        ui.set_side(ModelRc::from(s.side.clone()));
        ui.set_words(ModelRc::from(s.words.clone()));
        ui.set_places(ModelRc::from(s.places.clone()));
        ui.set_sources(ModelRc::from(s.source_rows.clone()));
        ui.set_rows(ModelRc::from(s.rows.clone()));
        ui.set_eq_bands(ModelRc::from(s.eq_bands.clone()));
        ui.set_amp_units(ModelRc::from(s.amp_units.clone()));
        ui.set_queue(ModelRc::from(s.queue.clone()));
        ui.set_queue_before(ModelRc::from(s.queue_before.clone()));
        ui.set_queue_after(ModelRc::from(s.queue_after.clone()));
        ui.set_queue_up_next(ModelRc::from(s.queue_up_next.clone()));
        ui.set_wave_bars(s.mini.bars());
        ui.set_crumbs(ModelRc::from(s.crumbs.clone()));
        ui.set_columns(ModelRc::from(s.columns.clone()));
        ui.set_actions(ModelRc::from(s.actions.clone()));
        ui.set_action_labels(ModelRc::from(s.action_labels.clone()));
        ui.set_more_actions(ModelRc::from(s.more_actions.clone()));
        ui.set_more_labels(ModelRc::from(s.more_labels.clone()));
        ui.set_scrub_letters(ModelRc::from(s.scrub_letters.clone()));
        ui.set_scrub_rows(ModelRc::from(s.scrub_rows.clone()));
        set_strings(&s.recent_model, s.recent.iter().map(ss));
        ui.set_recent_searches(ModelRc::from(s.recent_model.clone()));
        ui.set_dlg_items(ModelRc::from(s.dlg_items.clone()));
        ui.set_queue_servers(ModelRc::from(s.queue_servers.clone()));
        ui.set_np_chain(ModelRc::from(s.np_chain.clone()));
        ui.set_grid_rows(ModelRc::from(s.grid_rows.clone()));
        ui.set_covers_found(ModelRc::from(s.covers_model.clone()));
    }

    // Wire a callback to a closure that gets the state and the window.
    macro_rules! on {
        ($setter:ident, |$s:ident, $u:ident $(, $arg:ident)*| $body:expr) => {{
            let st = st.clone();
            let weak = ui.as_weak();
            ui.$setter(move |$($arg),*| {
                let Some($u) = weak.upgrade() else { return Default::default() };
                let mut guard = st.borrow_mut();
                let $s = &mut *guard;
                let r = $body;
                $s.tick(&$u);
                r
            });
        }};
    }

    on!(on_pick_scope, |s, u| s.pick_scope(&u));

    on!(on_go_tab, |s, u, i| s.go_tab(&u, i));
    // The menu's rows are filled by the tick that follows.
    on!(on_open_sources, |s, u| {});
    on!(on_source_pick, |s, _u, i| s.source_pick(i.max(0) as usize));
    on!(on_source_act, |s, u, i, a| s.source_act(
        &u,
        i.max(0) as usize,
        a.as_str()
    ));
    on!(on_source_add, |s, u, a| s.source_add(&u, a.as_str()));
    on!(on_place_go, |s, u, i| s.open_place(&u, i));
    on!(on_place_act, |s, _u, i, a| s.side_act(i, a.as_str()));
    on!(on_side_clicked, |s, u, i| s.open_place(&u, i));
    on!(on_side_fold, |s, _u, landscape, fold| s
        .b
        .set_sidebar(landscape, fold));
    on!(on_exit_remote, |s, u| s.exit_remote(&u));
    on!(on_cross_cancel, |s, u| s.dont_start_remote(&u));
    {
        let st = st.clone();
        ui.on_woken(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                s.home_mut().answer_controllers();
            }
        });
    }
    on!(on_mini_moved, |s, u| s.sync_backdrop(&u));
    on!(on_back, |s, u| s.back(&u));
    on!(on_forward, |s, u| {
        s.b.go_forward();
    });
    on!(on_search_edited, |s, u, text| s
        .search_typed(&u, text.as_str()));
    on!(on_search_cancel, |s, u| s.search_cancel(&u));
    on!(on_search_tapped, |s, u| s.open_search_prompt(&u));
    on!(on_crumb_clicked, |s, u, i| s.b.pop_to(i as usize + 1));
    on!(on_row_select, |s, u, i| {
        s.select_row(&u, i as usize);
    });
    on!(on_row_activate, |s, u, i| s.activate_row(&u, i as usize));
    on!(on_eq_point, |s, _u, i, x, g| s
        .eq_point(i as usize, x as f64, g as f64));
    on!(on_eq_chip, |s, u| s.go_to(&u, Section::Eq));
    on!(on_np_rate, |s, u, n| {
        s.b.rate_playing(n.clamp(0, 5) as u8);
        // It can come from a menu inside a menu.
        menu_target::keys_back(&u);
    });
    on!(on_hero_rate, |s, _u, n| s.b.rate_level(n.clamp(0, 5) as u8));
    on!(on_hero_fav, |s, _u| s.b.toggle_favorite_level());
    on!(on_lyrics_clicked, |s, _u| s.toggle_lyrics());
    on!(on_info_close, |s, u| s.close_info(&u));
    on!(on_toast_dismiss, |s, u| s.dismiss_toast(&u));
    on!(on_recent_search, |s, u, q| s.recent_search(&u, q.as_str()));
    // Passing a letter on the scrubber: the lightest buzz. Nothing else to
    // do, so not through on! and its tick.
    ui.on_scrub_tick(|| platform::haptic(platform::Haptic::Clock));
    on!(on_clear_recent, |s, _u| s.clear_recent());
    on!(on_undo, |s, u| {
        u.set_toast_undo(false);
        s.b.undo();
    });
    on!(on_np_info, |s, u| s.np_info(&u));
    on!(on_info_copied, |s, _u, label| s
        .b
        .note(format!("Copied the {}", label.to_lowercase())));
    on!(on_side_act, |s, _u, i, a| s.side_act(i, a.as_str()));
    on!(on_amp_chip, |s, u| s.go_to(&u, Section::Amp));
    on!(on_amp_knob, |s, _u, i, j, p| s
        .amp_knob(i as usize, j as usize, p as f64));
    on!(on_amp_step, |s, _u, i, j| s
        .amp_step(i as usize, j as usize));
    on!(on_amp_unit_toggle, |s, _u, i| {
        if let Some(u) = s.b.amp_settings().units.get(i as usize).copied() {
            s.b.amp_set_unit_on(u.kind, !u.on);
        }
    });
    on!(on_output_clicked, |s, u| s.pick_device(&u));
    on!(on_love_clicked, |s, _u| s.b.toggle_love());
    on!(on_np_act, |s, u, a| s.np_act(&u, &a));
    on!(on_hero_cover, |s, u, a| {
        let t = s.b.level_cover_target();
        s.cover_action(&u, &a, t)
    });
    on!(on_cover_pick, |s, u, i| s.cover_pick(&u, i.max(0) as usize));
    on!(on_cover_file, |s, u| {
        if let Some(t) = s.covers.target.clone() {
            s.dlg = Dlg::None;
            u.set_dialog(0);
            u.invoke_focus_root();
            s.pick_cover_file(t);
        }
    });
    on!(on_cover_terms, |s, u| s.open_cover_terms(&u));
    on!(on_cover_search, |s, u, artist, album, year| {
        let Some(mut t) = s.covers.target.clone() else {
            return;
        };
        t.artist = artist.trim().to_string();
        if t.kind == CoverKind::Album {
            t.album = album.trim().to_string();
            t.year = year.trim().parse().ok();
        }
        if t.artist.is_empty() && t.album.is_empty() {
            return u.set_covers_note(ss("Type something to look for"));
        }
        s.open_cover_find(&u, t);
    });
    on!(on_level_clicked, |s, u| {
        let tip = u.get_level_tip().to_string();
        if !tip.is_empty() {
            s.b.note(tip);
        }
    });
    on!(on_bp_clicked, |s, u| {
        let tip = u.get_bp_tip().to_string();
        if !tip.is_empty() {
            s.b.note(tip);
        }
    });
    on!(on_row_act, |s, u, i, a| {
        s.select_row(&u, i as usize);
        s.row_act(&u, a.as_str());
    });
    // A long press that opened a row's menu, and picking rows: a buzz
    // under the finger, on a phone.
    on!(on_sheet_row, |s, u, i| {
        platform::haptic(platform::Haptic::LongPress);
        s.open_row_sheet(&u, i.max(0) as usize)
    });
    on!(on_sheet_queue, |s, u, i| {
        platform::haptic(platform::Haptic::LongPress);
        s.open_queue_sheet(&u, i.max(0) as usize)
    });
    on!(on_sheet_pick, |s, u, a| s.menu_act(&u, a.as_str()));
    on!(on_row_menu, |s, _u, i| s.menu_on_row(i.max(0) as usize));
    on!(on_queue_menu, |s, _u, i| s.menu_on_queue(i.max(0) as usize));
    on!(on_menu_act, |s, u, a| s.menu_act(&u, a.as_str()));
    on!(on_view_action, |s, u, a| s.view_action(&u, a.as_str()));
    on!(on_row_mark, |s, u, i, range| {
        platform::haptic(platform::Haptic::Tick);
        s.row_mark(&u, i as usize, range)
    });
    on!(on_row_drag, |s, _u, from, to| s
        .row_drag(from as usize, to.max(0) as usize));
    on!(on_sel_action, |s, u, a| s.sel_action(&u, a.as_str()));
    on!(on_queue_mark, |s, _u, i, range| {
        platform::haptic(platform::Haptic::Tick);
        if range {
            s.b.mark_queue_range(i as usize);
        } else {
            s.b.toggle_queue_mark(i as usize);
        }
    });
    on!(on_queue_drag, |s, u, from, to| s.queue_drag(
        &u,
        from as usize,
        to.max(0) as usize
    ));
    on!(on_dlg_edited, |s, u, field, text| {
        // Either box changes what the rules match.
        if matches!(field, 2 | 3) && matches!(s.dlg, Dlg::SmartNew | Dlg::SmartEdit(_)) {
            let (q, x) = if field == 2 {
                (text.to_string(), u.get_dlg_text3().to_string())
            } else {
                (u.get_dlg_text2().to_string(), text.to_string())
            };
            s.smart_note(&u, &q, &x);
        }
        if field == 1 && matches!(s.dlg, Dlg::Sleep) {
            s.sleep_note(&u, text.as_str());
        }
    });
    on!(on_queue_select, |s, u, i| {
        s.queue_sel = i as usize;
        s.follow = false;
        u.set_queue_sel(i);
    });
    on!(on_queue_activate, |s, u, i| {
        let now = Instant::now();
        if s.last_activate
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(400))
        {
            return;
        }
        s.last_activate = Some(now);
        s.b.play_queue_position(i as usize);
        s.follow = true;
    });
    on!(on_queue_act, |s, u, i, a| s.queue_act(
        &u,
        i as usize,
        a.as_str()
    ));
    on!(on_queue_save, |s, u| {
        if s.b.player.queue().is_empty() {
            return;
        }
        let paths = s.b.queue_playlist_paths();
        s.open_pick(&u, "the queue", paths);
    });
    on!(on_queue_load, |s, u, name| {
        let _ = &u;
        s.b.load_server_queue(name.as_str());
    });
    on!(on_queue_clear, |s, _u| {
        if !s.b.player.queue().is_empty() {
            s.b.clear_queue();
        }
    });
    on!(on_play_pause, |s, u| {
        if s.snap.track.is_none() && s.b.player.queue().is_empty() {
            s.b.note("Play something first");
        }
        s.b.player.send(Command::TogglePause);
    });
    on!(on_prev, |s, u| s.b.player.send(Command::Back));
    on!(on_next, |s, u| s.b.player.send(Command::Next));
    on!(on_toggle_shuffle, |s, u| s
        .b
        .player
        .send(Command::ToggleShuffle));
    on!(on_cycle_repeat, |s, u| s
        .b
        .player
        .send(Command::CycleRepeat));
    on!(on_seek, |s, u, f| {
        if let Some(d) = s.snap.duration {
            let to = d.mul_f64(f.clamp(0.0, 1.0) as f64);
            s.b.player.send(Command::Seek(to));
            s.seeking = Some((s.snap.current, to, Instant::now()));
            // Now, not at the next look: the bar was let go of.
            u.set_position(f.clamp(0.0, 1.0));
        }
    });
    on!(on_set_volume, |s, u, f| s
        .set_volume(f.clamp(0.0, 1.0) as f64));
    on!(on_toggle_mute, |s, u| s.b.player.send(Command::ToggleMute));
    on!(on_set_own_volume, |s, u, f| s
        .set_own_volume(f.clamp(0.0, 1.0) as f64));
    on!(on_toggle_own_mute, |s, u| s
        .home()
        .player
        .send(Command::ToggleMute));
    on!(on_toggle_queue, |s, u| s.toggle_queue_panel(&u));
    on!(on_speed_clicked, |s, u| {
        // Click cycles the common speeds.
        let next = match s.b.podcast_tempo {
            t if t < 1.15 => 1.2,
            t if t < 1.45 => 1.5,
            t if t < 1.95 => 2.0,
            _ => 1.0,
        };
        s.b.set_podcast_playback(next, s.b.podcast_trim);
    });
    on!(on_speed_set, |s, _u, v| s
        .b
        .set_podcast_playback(v as f64, s.b.podcast_trim));
    on!(on_trim_toggle, |s, _u| s.b.toggle_trim());
    on!(on_dlg_accept, |s, u| s.dlg_accept(&u));
    on!(on_cast_clicked, |s, u| s.open_cast(&u));
    on!(on_remote_clicked, |s, u| s.open_remote_menu(&u));
    on!(on_smart_name_edited, |s, _u, t| {
        if let Some(e) = &mut s.smart_edit {
            e.name = t.to_string();
        }
    });
    on!(on_smart_field, |s, u, i, f| s.smart_rows_change(
        &u,
        true,
        |e| {
            use patina_core::library::smart::form::FIELDS;
            if let (Some(r), Some(f)) = (e.form.rule_mut(i as usize), FIELDS.get(f as usize)) {
                r.set_field(f.0);
            }
        }
    ));
    on!(on_smart_op, |s, u, i, o| s.smart_rows_change(
        &u,
        true,
        |e| {
            if let Some(r) = e.form.rule_mut(i as usize)
                && let Some(op) = patina_core::library::smart::form::ops(r.field).get(o as usize)
            {
                let was = r.value_kind();
                r.op = *op;
                if r.value_kind() != was {
                    r.value.clear();
                    r.value2.clear();
                }
            }
        }
    ));
    on!(on_tag_edited, |s, _u, i, t| s
        .tag_typed(i as usize, t.as_str()));
    on!(on_smart_value, |s, u, i, t| {
        // Stars redraw; typing doesn't, so the box keeps its cursor.
        let stars = s.smart_edit.as_ref().is_some_and(|e| {
            e.form.rule(i as usize).is_some_and(|r| {
                r.value_kind() == patina_core::library::smart::form::ValueKind::Stars
            })
        });
        s.smart_rows_change(&u, stars, |e| {
            if let Some(r) = e.form.rule_mut(i as usize) {
                r.value = t.to_string();
            }
        })
    });
    on!(on_smart_value2, |s, u, i, t| s.smart_rows_change(
        &u,
        false,
        |e| {
            if let Some(r) = e.form.rule_mut(i as usize) {
                r.value2 = t.to_string();
            }
        }
    ));
    on!(on_smart_unit, |s, u, i, x| s.smart_rows_change(
        &u,
        true,
        |e| {
            if let Some(r) = e.form.rule_mut(i as usize) {
                r.unit = x.max(0) as usize;
            }
        }
    ));
    on!(on_smart_add, |s, u, i| s.smart_rows_change(&u, true, |e| e
        .form
        .add_rule(i.max(0) as usize)));
    on!(on_smart_add_group, |s, u, i| s.smart_rows_change(
        &u,
        true,
        |e| e.form.add_group(i.max(0) as usize)
    ));
    on!(on_smart_remove, |s, u, i| s.smart_rows_change(
        &u,
        true,
        |e| e.form.remove(i.max(0) as usize)
    ));
    on!(on_smart_group_any, |s, u, i, any| s.smart_rows_change(
        &u,
        true,
        |e| e.form.set_group_any(i.max(0) as usize, any)
    ));
    on!(on_smart_any_set, |s, u, any| s.smart_rows_change(
        &u,
        true,
        |e| e.form.any = any
    ));
    on!(on_smart_limit_toggle, |s, u| s.smart_rows_change(
        &u,
        true,
        |e| e.limit_on = !e.limit_on
    ));
    on!(on_smart_limit_n_edited, |s, u, t| s.smart_rows_change(
        &u,
        false,
        |e| {
            e.limit_n = t.to_string();
            // Typing a number means wanting the limit.
            if !t.trim().is_empty() {
                e.limit_on = true;
            }
        }
    ));
    on!(on_smart_limit_unit_set, |s, u, x| s.smart_rows_change(
        &u,
        true,
        |e| {
            e.limit_unit = x.max(0) as usize;
            e.limit_on = true;
        }
    ));
    on!(on_smart_order_set, |s, u, x| s.smart_rows_change(
        &u,
        true,
        |e| {
            e.form.order = x.max(0) as usize;
        }
    ));
    on!(on_smart_as_text, |s, u| s.smart_rows_to_text(&u));
    on!(on_dlg_alt_clicked, |s, u| s.smart_text_to_rows(&u));
    on!(on_vis_next, |s, u| {
        s.b.next_visualizer();
        s.vis_tick(&u);
        let v = s.b.config.appearance.visualizer;
        s.b.note(format!("Visualizer: {}", v.label()));
    });
    on!(on_sleep_act, |s, u, a| s.sleep_act(&u, a.as_str()));
    on!(on_dlg_pick, |s, u, i| s.dlg_pick(&u, i as usize));
    // Output On's panel and its buttons ask by themselves: they're in
    // every layout.
    macro_rules! on_rooms {
        ($setter:ident, |$s:ident, $u:ident $(, $arg:ident)*| $body:expr) => {{
            let st = st.clone();
            let weak = ui.as_weak();
            ui.global::<Rooms>().$setter(move |$($arg),*| {
                let Some($u) = weak.upgrade() else { return };
                let mut guard = st.borrow_mut();
                let $s = &mut *guard;
                $body;
                $s.tick(&$u);
            });
        }};
    }
    ui.global::<Rooms>()
        .set_lines(ModelRc::from(st.borrow().rooms.clone()));
    on_rooms!(on_open, |s, u| s.open_rooms(&u));
    on_rooms!(on_toggle, |s, u| s.rooms_toggle());
    on_rooms!(on_check, |s, u, i| s.room_check(&u, i as usize));
    on_rooms!(on_set_volume, |s, u, i, v| s.room_volume(i as usize, v));
    on_rooms!(on_set_delay, |s, u, i, ms| s.room_delay(i as usize, ms));
    on_rooms!(on_forget, |s, u, i| s.room_forget(i as usize));
    on_rooms!(on_toggle_clicks, |s, u| s.rooms_clicks());
    on_rooms!(on_look, |s, u| s.b.look_for_cast_targets());
    on_rooms!(on_by_address, |s, u| s.room_by_address(&u));
    on!(on_dlg_forget, |s, _u, i| s.player_forget(i as usize));
    on!(on_dlg_cancel, |s, u| {
        if matches!(s.dlg, Dlg::PlexCode(_) | Dlg::PlexChoose(_)) {
            s.b.cancel_plex_sign_in();
            s.plex_shown = s.b.plex_generation();
        }
        // Back to what was found before, not out of it altogether.
        if matches!(s.dlg, Dlg::CoverTerms(_)) {
            s.dlg = Dlg::Covers;
            u.set_dlg_note(SharedString::new());
            u.set_dialog(5);
            return;
        }
        if matches!(s.dlg, Dlg::RoomCode(_) | Dlg::RoomAddr) {
            return s.show_rooms(&u);
        }
        // The clicks are for the panel: they don't go on without it.
        if matches!(s.dlg, Dlg::Rooms) {
            s.b.set_test_clicks(false);
        }
        s.dlg = Dlg::None;
        s.smart_edit = None;
        u.set_dialog(0);
        u.invoke_focus_root();
    });
    on!(on_key, |s, u, text, ctrl, shift, alt| s.key(
        &u,
        text.as_str(),
        ctrl,
        shift,
        alt
    ));

    let timer = Timer::default();
    {
        let st = st.clone();
        let weak = ui.as_weak();
        timer.start(TimerMode::Repeated, Duration::from_millis(50), move || {
            if let Some(u) = weak.upgrade() {
                st.borrow_mut().tick(&u);
            }
        });
    }
    // The visualizer, smoother than the main tick: about 60 frames a
    // second while one shows (see sync_vis_timer), each showing what's
    // heard at that moment (see patina_core::visual), whatever the
    // output's buffer.
    let vis_timer = st.borrow().vis_timer.clone();
    {
        // Weak, since the state holds this timer.
        let st = Rc::downgrade(&st);
        let weak = ui.as_weak();
        vis_timer.start(TimerMode::Repeated, Duration::from_millis(16), move || {
            if let Some(u) = weak.upgrade()
                && let Some(st) = st.upgrade()
                && let Ok(mut s) = st.try_borrow_mut()
            {
                s.vis_tick(&u);
            }
        });
    }
    {
        let mut s = st.borrow_mut();
        // Files opened with the app are to be heard here.
        if !playing_files {
            s.start_remote(ui);
        }
        s.tick(ui);
    }
    ui.invoke_focus_root();
    Bridge {
        _timer: timer,
        _state: st,
    }
}
