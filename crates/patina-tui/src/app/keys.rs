//! The keyboard: what a key does first, before the part of the screen
//! that has focus gets it, and the sidebar's keys.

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
            Modal::Help => return,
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
            Modal::PickOwnDevice {
                options,
                mut selected,
            } => {
                match k.code {
                    KeyCode::Esc => return,
                    KeyCode::Enter => {
                        let home = self.home_mut();
                        home.cast_to(None);
                        return home.change_setting(&SettingKey::Device, Change::Choose(selected));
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
                    KeyCode::Enter => self.change_setting(key, Change::Choose(selected)),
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
            KeyCode::Char('?') => self.modal = Modal::Help,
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
