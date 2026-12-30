//! The keyboard: what a key does first, before the part of the screen
//! that has focus gets it, and the sidebar's keys.

use super::settings_keys::CHOICE_GONE;
use super::*;

impl App {
    pub(super) fn key(&mut self, k: KeyEvent) {
        let waiting = self.crossing.take().is_some_and(|c| c.waiting);
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && matches!(k.code, KeyCode::Char('q') | KeyCode::Char('c')) {
            self.quit = true;
            return;
        }
        if waiting {
            // Any key: stay here after all.
            self.b.hang_up();
            self.toast = None;
            return;
        }
        if ctrl && k.code == KeyCode::Char('e') && matches!(self.modal, Modal::None) {
            self.b.switch(Section::Eq);
            self.focus = Focus::Content;
            return;
        }
        if ctrl && k.code == KeyCode::Char('l') && matches!(self.modal, Modal::None) {
            // Up: look the song playing up. Up already for this song:
            // close it.
            if self.b.lyrics().is_some() && !self.b.lyrics_stale() {
                self.b.lyrics_hide();
            } else {
                self.b.lyrics_show();
            }
            return;
        }
        if ctrl && k.code == KeyCode::Char('a') && matches!(self.modal, Modal::None) {
            self.b.switch(Section::Amp);
            self.focus = Focus::Content;
            return;
        }
        if ctrl && k.code == KeyCode::Char('o') && matches!(self.modal, Modal::None) {
            self.pick_device();
            return;
        }
        if ctrl && k.code == KeyCode::Char('n') {
            self.modal = match self.modal {
                Modal::NowPlaying => Modal::None,
                Modal::None => Modal::NowPlaying,
                _ => return,
            };
            return;
        }
        if ctrl && k.code == KeyCode::Char('z') && matches!(self.modal, Modal::None) {
            self.b.undo();
            return;
        }
        if ctrl && k.code == KeyCode::Char('t') && matches!(self.modal, Modal::None) {
            self.open_cast();
            return;
        }
        if ctrl && k.code == KeyCode::Char('g') && matches!(self.modal, Modal::None) {
            self.open_rooms();
            return;
        }
        if ctrl && k.code == KeyCode::Char('r') && matches!(self.modal, Modal::None) {
            self.open_players();
            return;
        }
        // Over anything: the way out always works.
        if ctrl && k.code == KeyCode::Char('x') {
            self.exit_remote();
            return;
        }
        if ctrl && k.code == KeyCode::Char('p') && matches!(self.modal, Modal::None) {
            if self.b.section == Section::Queue {
                return self.b.note("Send to iPod works on the library's lists");
            }
            self.b.send_selection_to_ipod();
            return;
        }
        match std::mem::replace(&mut self.modal, Modal::None) {
            Modal::None => {}
            Modal::Help => {
                let by = match k.code {
                    KeyCode::Up | KeyCode::Char('k') => -1,
                    KeyCode::Down | KeyCode::Char('j') => 1,
                    KeyCode::PageUp => -10,
                    KeyCode::PageDown | KeyCode::Char(' ') => 10,
                    // Any other key closes it.
                    _ => return,
                };
                self.modal = Modal::Help;
                self.help_top = self.help_top.saturating_add_signed(by);
                return;
            }
            Modal::Palette {
                mut query,
                mut selected,
            } => {
                let hits = crate::palette::matches(&query);
                match k.code {
                    KeyCode::Esc => {}
                    KeyCode::Enter => {
                        if let Some(c) = hits.get(selected) {
                            if c.wants_list() {
                                self.focus = Focus::Content;
                            }
                            self.key(c.event());
                        }
                    }
                    KeyCode::Up => {
                        selected = selected.saturating_sub(1);
                        self.modal = Modal::Palette { query, selected };
                    }
                    KeyCode::Down => {
                        selected = (selected + 1).min(hits.len().saturating_sub(1));
                        self.modal = Modal::Palette { query, selected };
                    }
                    KeyCode::Backspace => {
                        query.pop();
                        self.modal = Modal::Palette { query, selected: 0 };
                    }
                    KeyCode::Char(ch) if !ctrl => {
                        query.push(ch);
                        self.modal = Modal::Palette { query, selected: 0 };
                    }
                    _ => self.modal = Modal::Palette { query, selected },
                }
                return;
            }
            // The playback keys still work over the page; Esc closes it.
            Modal::NowPlaying => {
                if matches!(k.code, KeyCode::Esc | KeyCode::Backspace) {
                    return;
                }
                self.modal = Modal::NowPlaying;
                self.global_key(k);
                return;
            }
            Modal::Input { purpose, buf } => return self.input_key(k, purpose, buf),
            Modal::Tags(e) => return self.tags_key(k, e),
            Modal::PickPlaylist {
                title,
                add,
                servers,
                rows,
                selected,
            } => return self.pick_key(k, title, add, servers, rows, selected),
            Modal::PickDlna {
                found,
                mut selected,
            } => {
                match k.code {
                    KeyCode::Esc => {}
                    KeyCode::Enter => self.b.add_dlna_server(&found[selected]),
                    KeyCode::Up | KeyCode::Char('k') => {
                        selected = selected.saturating_sub(1);
                        self.modal = Modal::PickDlna { found, selected };
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        selected = (selected + 1).min(found.len() - 1);
                        self.modal = Modal::PickDlna { found, selected };
                    }
                    _ => self.modal = Modal::PickDlna { found, selected },
                }
                return;
            }
            Modal::PickRate {
                title,
                item,
                mut selected,
            } => {
                match k.code {
                    KeyCode::Esc => {}
                    KeyCode::Enter => self.rate(item, selected as u8),
                    KeyCode::Char(c @ '0'..='5') => self.rate(item, c as u8 - b'0'),
                    KeyCode::Up | KeyCode::Char('k') => {
                        selected = selected.saturating_sub(1);
                        self.modal = Modal::PickRate {
                            title,
                            item,
                            selected,
                        };
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        selected = (selected + 1).min(5);
                        self.modal = Modal::PickRate {
                            title,
                            item,
                            selected,
                        };
                    }
                    _ => {
                        self.modal = Modal::PickRate {
                            title,
                            item,
                            selected,
                        }
                    }
                }
                return;
            }
            Modal::PickCast {
                rows,
                mut selected,
                shown,
            } => {
                match k.code {
                    KeyCode::Esc => {}
                    KeyCode::Enter => self.cast_pick(rows.get(selected).cloned()),
                    KeyCode::Char('x') | KeyCode::Delete => {
                        if let Some(CastRow::To(t)) = rows.get(selected)
                            && self.b.known_addrs().contains(&t.addr)
                        {
                            self.b.forget_play_device(&t.addr);
                        }
                        self.modal = Modal::PickCast {
                            rows,
                            selected,
                            shown,
                        };
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        selected = selected.saturating_sub(1);
                        self.modal = Modal::PickCast {
                            rows,
                            selected,
                            shown,
                        };
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        selected = (selected + 1).min(rows.len().saturating_sub(1));
                        self.modal = Modal::PickCast {
                            rows,
                            selected,
                            shown,
                        };
                    }
                    _ => {
                        self.modal = Modal::PickCast {
                            rows,
                            selected,
                            shown,
                        }
                    }
                }
                return;
            }
            Modal::Rooms { rows, selected, .. } => return self.rooms_key(k, rows, selected),
            Modal::PickOwnDevice {
                options,
                mut selected,
            } => {
                match k.code {
                    KeyCode::Esc => return,
                    KeyCode::Enter => {
                        let home = self.home_mut();
                        home.cast_to(None);
                        let picked = options.get(selected);
                        let pick = picked.and_then(|o| home.choice(&SettingKey::Device, &o.0));
                        return match pick {
                            Some(c) => home.change_setting(&SettingKey::Device, c),
                            None => self.b.note(CHOICE_GONE),
                        };
                    }
                    KeyCode::Up | KeyCode::Char('k') => selected = selected.saturating_sub(1),
                    KeyCode::Down | KeyCode::Char('j') => {
                        selected = (selected + 1).min(options.len().saturating_sub(1));
                    }
                    _ => {}
                }
                self.modal = Modal::PickOwnDevice { options, selected };
                return;
            }
            Modal::PickPlayer {
                rows,
                mut selected,
                shown,
            } => {
                match k.code {
                    KeyCode::Esc => return,
                    KeyCode::Enter => return self.player_pick(rows.get(selected).cloned()),
                    KeyCode::Up | KeyCode::Char('k') => selected = selected.saturating_sub(1),
                    KeyCode::Down | KeyCode::Char('j') => {
                        selected = (selected + 1).min(rows.len().saturating_sub(1));
                    }
                    KeyCode::Char('x') | KeyCode::Delete => {
                        if let Some(PlayerRow::Found(p)) = rows.get(selected) {
                            self.b.forget_player(&p.addr);
                        }
                    }
                    _ => {}
                }
                self.modal = Modal::PickPlayer {
                    rows,
                    selected,
                    shown,
                };
                return;
            }
            Modal::PickChoice {
                title,
                key,
                options,
                mut selected,
            } => {
                match k.code {
                    KeyCode::Esc => {}
                    KeyCode::Enter => {
                        let picked = options.get(selected);
                        match picked.and_then(|o| self.b.choice(&key, &o.0)) {
                            Some(c) => self.change_setting(key, c),
                            None => self.b.note(CHOICE_GONE),
                        }
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        selected = selected.saturating_sub(1);
                        self.modal = Modal::PickChoice {
                            title,
                            key,
                            options,
                            selected,
                        };
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        selected = (selected + 1).min(options.len().saturating_sub(1));
                        self.modal = Modal::PickChoice {
                            title,
                            key,
                            options,
                            selected,
                        };
                    }
                    _ => {
                        self.modal = Modal::PickChoice {
                            title,
                            key,
                            options,
                            selected,
                        }
                    }
                }
                return;
            }
            Modal::Confirm { msg, action } => {
                match k.code {
                    KeyCode::Char('y') | KeyCode::Char('Y') => self.confirm(action),
                    KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {}
                    _ => self.modal = Modal::Confirm { msg, action },
                }
                return;
            }
        }
        // On a setting, l and H change it. Anywhere else they love the song
        // playing and open what was played.
        let steps = matches!(k.code, KeyCode::Char('l' | 'H')) && !ctrl;
        if steps
            && self.focus == Focus::Content
            && self.b.section.is_settings_page()
            && self.settings_key(k)
        {
            return;
        }
        if self.global_key(k) {
            return;
        }
        match self.focus {
            Focus::Sidebar => self.sidebar_key(k),
            Focus::Content => self.content_key(k),
        }
    }

    /// Keys that work the same everywhere.
    pub(super) fn global_key(&mut self, k: KeyEvent) -> bool {
        let shift = k.modifiers.contains(KeyModifiers::SHIFT);
        let p = &self.b.player;
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match k.code {
            // In a list, Space picks the row; anywhere else, and with Ctrl,
            // it pauses. c pauses from anywhere.
            KeyCode::Char(' ') if !ctrl && self.focus == Focus::Content && self.can_mark() => {
                self.mark_and_move();
            }
            KeyCode::Char(' ') | KeyCode::Char('c') => p.send(Command::TogglePause),
            KeyCode::Char('n') => p.send(Command::Next),
            KeyCode::Char('b') => p.send(Command::Back),
            KeyCode::Left => p.send(Command::SeekBy(if shift { -30.0 } else { -5.0 })),
            KeyCode::Right => p.send(Command::SeekBy(if shift { 30.0 } else { 5.0 })),
            KeyCode::Char('+') | KeyCode::Char('=') => self.nudge_volume(0.05),
            KeyCode::Char('-') | KeyCode::Char('_') => self.nudge_volume(-0.05),
            KeyCode::Char('m') => p.send(Command::ToggleMute),
            KeyCode::Char('s') => p.send(Command::ToggleShuffle),
            KeyCode::Char('r') => p.send(Command::CycleRepeat),
            KeyCode::Char('l') => self.b.toggle_love(),
            KeyCode::Char('Y') => self.pick_rate(None),
            KeyCode::Char('q') => self.queue_panel = !self.queue_panel,
            KeyCode::Char('?') => {
                self.help_top = 0;
                self.modal = Modal::Help;
            }
            KeyCode::Char(':') => {
                self.modal = Modal::Palette {
                    query: String::new(),
                    selected: 0,
                }
            }
            KeyCode::Char('/') if self.b.section == Section::Settings => {
                self.focus = Focus::Content;
                self.modal = Modal::Input {
                    purpose: InputPurpose::FindSetting,
                    buf: self.b.settings_filter().to_string(),
                };
            }
            KeyCode::Char('/') if self.b.has_library() => {
                let q = self.b.start_search();
                self.focus = Focus::Content;
                self.modal = Modal::Input {
                    purpose: InputPurpose::Search,
                    buf: q,
                };
            }
            KeyCode::Char(c @ '0'..='9') => {
                let i = if c == '0' {
                    9
                } else {
                    (c as u8 - b'1') as usize
                };
                self.b.switch(Section::NUMBERED[i]);
                self.focus = Focus::Content;
            }
            KeyCode::Tab | KeyCode::BackTab => {
                self.on_exit = false;
                self.focus = match self.focus {
                    Focus::Sidebar => Focus::Content,
                    Focus::Content => Focus::Sidebar,
                };
            }
            KeyCode::F(5) => self.b.rescan(),
            KeyCode::Char('H') => {
                self.b.switch(Section::History);
                self.focus = Focus::Content;
            }
            KeyCode::Char('[') => self.b.nudge_tempo(-0.1),
            KeyCode::Char(']') => self.b.nudge_tempo(0.1),
            KeyCode::Char('z') => self.b.toggle_trim(),
            KeyCode::Char('Z') => {
                self.modal = Modal::Input {
                    purpose: InputPurpose::Sleep,
                    buf: String::new(),
                };
            }
            KeyCode::Char('.') => {
                self.follow = true;
                if let Some(cur) = self.snap.current
                    && let Some(p) = self.b.player.queue().position(cur)
                {
                    self.queue_sel = p;
                }
                self.b.switch(Section::Queue);
                self.focus = Focus::Content;
            }
            _ => return false,
        }
        true
    }

    pub(super) fn sidebar_key(&mut self, k: KeyEvent) {
        // A favorite: move it along the list, or let it go.
        if let Some(SideEntry::Favorite { id, .. }) =
            self.b.sidebar.get(self.b.sidebar_sel).cloned()
            && !self.on_exit
        {
            match k.code {
                KeyCode::Char('J') => return self.b.favorite_move(id, 1),
                KeyCode::Char('K') => return self.b.favorite_move(id, -1),
                KeyCode::Char('d') | KeyCode::Delete => return self.b.unfavorite(id),
                _ => {}
            }
        }
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => self.sidebar_step(-1),
            KeyCode::Down | KeyCode::Char('j') => self.sidebar_step(1),
            KeyCode::Enter if self.on_exit => self.exit_remote(),
            KeyCode::Enter => {
                self.b.activate_sidebar(self.b.sidebar_sel);
                self.focus = Focus::Content;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::controlling::tests::{browser, press, row, screen};
    use super::*;

    fn app() -> App {
        App::new(browser(false), ArtView::new(crate::art::Mode::Off))
    }

    /// On the row of a setting, with the list holding the keyboard.
    fn on_setting(app: &mut App, page: Section, is: impl Fn(&SettingKey) -> bool) {
        app.b.switch(page);
        app.focus = Focus::Content;
        let rows = &app.b.level().unwrap().items;
        let at = rows
            .iter()
            .position(|i| matches!(i, Item::Setting(s) if is(&s.key)));
        assert!(app.b.select(at.expect("the setting is there")));
    }

    fn whole(app: &mut App, w: u16, h: u16) -> String {
        let b = screen(app, w, h);
        (0..h).map(|y| row(&b, y, w) + "\n").collect()
    }

    #[test]
    fn l_and_h_step_a_setting() {
        let mut app = app();
        on_setting(&mut app, Section::Eq, |k| *k == SettingKey::EqPreamp);
        let preamp = |app: &App| app.b.selected_setting().unwrap().control;
        let was = preamp(&app);
        press(&mut app, KeyCode::Char('h'));
        let lower = preamp(&app);
        assert_ne!(lower, was);
        press(&mut app, KeyCode::Char('l'));
        assert_eq!(preamp(&app), was);
        // Anywhere else H still opens what was played.
        app.b.switch(Section::Radio);
        press(&mut app, KeyCode::Char('H'));
        assert_eq!(app.b.section, Section::History);
    }

    #[test]
    fn h_doesnt_press_a_button() {
        let mut app = app();
        // The first says "Pick one".
        let first = Change::Choose(1);
        app.b.change_setting(&SettingKey::AmpAdd, first);
        // Stepping through what can be added would add it.
        on_setting(&mut app, Section::Amp, |k| *k == SettingKey::AmpAdd);
        let rows = app.b.level().unwrap().items.len();
        press(&mut app, KeyCode::Char('l'));
        assert_eq!(app.b.level().unwrap().items.len(), rows);
        let gone = |k: &SettingKey| matches!(k, SettingKey::AmpRemove(_));
        on_setting(&mut app, Section::Amp, gone);
        press(&mut app, KeyCode::Char('h'));
        press(&mut app, KeyCode::Char('l'));
        assert_eq!(app.b.level().unwrap().items.len(), rows);
        press(&mut app, KeyCode::Enter);
        assert!(app.b.level().unwrap().items.len() < rows);
    }

    #[test]
    fn the_help_scrolls_to_its_end() {
        let mut app = app();
        press(&mut app, KeyCode::Char('?'));
        assert!(!whole(&mut app, 80, 24).contains("Ctrl+Q"));
        for _ in 0..20 {
            press(&mut app, KeyCode::PageDown);
            whole(&mut app, 80, 24);
        }
        assert!(whole(&mut app, 80, 24).contains("Ctrl+Q"));
        // Up moves at once, however often Down was pressed at the end.
        press(&mut app, KeyCode::PageUp);
        assert!(!whole(&mut app, 80, 24).contains("Ctrl+Q"));
        press(&mut app, KeyCode::Char('x'));
        assert!(matches!(app.modal, Modal::None));
    }

    #[test]
    fn boxes_fit_a_small_terminal() {
        let mut app = app();
        let msg = "word ".repeat(40) + "end";
        let action = ConfirmAction::ClearCache;
        app.modal = Modal::Confirm { msg, action };
        let s = whole(&mut app, 80, 24);
        assert!(s.contains("end") && s.contains(" no"), "{s}");

        app.modal = Modal::Palette {
            query: String::new(),
            selected: 20,
        };
        let picked = crate::palette::matches("")[20].name;
        let s = whole(&mut app, 80, 12);
        assert!(s.contains(picked), "{picked} in {s}");
    }

    #[test]
    fn a_click_doesnt_go_through_a_box() {
        let mut app = app();
        on_setting(&mut app, Section::Eq, |k| *k == SettingKey::EqPreamp);
        whole(&mut app, 100, 40);
        let was = app.b.level().unwrap().selected;
        press(&mut app, KeyCode::Char('?'));
        let mouse = |kind| MouseEvent {
            kind,
            column: 50,
            row: 4,
            modifiers: KeyModifiers::NONE,
        };
        app.mouse(mouse(MouseEventKind::Down(MouseButton::Left)));
        app.mouse(mouse(MouseEventKind::ScrollDown));
        assert_eq!(app.b.level().unwrap().selected, was);
        assert_eq!(app.help_top, 1);
        app.mouse(mouse(MouseEventKind::Down(MouseButton::Right)));
        assert!(matches!(app.modal, Modal::None));
        app.mouse(mouse(MouseEventKind::ScrollDown));
        assert_ne!(app.b.level().unwrap().selected, was);
    }
}
