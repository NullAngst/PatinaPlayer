//! Typing into a box, and what the typed text does when it's sent.

use super::*;

impl App {
    pub(super) fn input_key(&mut self, k: KeyEvent, purpose: InputPurpose, mut buf: String) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let search = matches!(purpose, InputPurpose::Search);
        match k.code {
            KeyCode::Esc => {
                if search {
                    self.b.pop();
                }
                return;
            }
            KeyCode::Enter => {
                // A password is taken exactly as typed.
                let text = if matches!(purpose, InputPurpose::ServerSecret(_)) {
                    buf
                } else {
                    buf.trim().to_string()
                };
                self.submit_input(purpose, text);
                return;
            }
            // Arrow keys move through live search results while typing.
            KeyCode::Up if search => self.move_sel(-1),
            KeyCode::Down if search => self.move_sel(1),
            KeyCode::Backspace => {
                buf.pop();
                if search {
                    self.b.set_search(&buf);
                }
            }
            KeyCode::Char('u') if ctrl => {
                buf.clear();
                if search {
                    self.b.set_search(&buf);
                }
            }
            KeyCode::Char(c) if !ctrl => {
                buf.push(c);
                if search {
                    self.b.set_search(&buf);
                }
            }
            _ => {}
        }
        // Settings narrows as you type.
        if matches!(purpose, InputPurpose::FindSetting) {
            self.b.set_settings_filter(buf.trim());
        }
        self.modal = Modal::Input { purpose, buf };
    }

    pub(super) fn submit_input(&mut self, purpose: InputPurpose, text: String) {
        match purpose {
            InputPurpose::StationName { edit } => {
                if text.is_empty() {
                    return;
                }
                let url = edit
                    .and_then(|i| self.b.stations.get(i))
                    .map(|s| s.url.clone())
                    .unwrap_or_default();
                self.modal = Modal::Input {
                    purpose: InputPurpose::StationUrl { name: text, edit },
                    buf: url,
                };
            }
            InputPurpose::StationUrl { name, edit } => {
                if !text.is_empty() {
                    self.b.save_station(edit, &name, &text);
                }
            }
            InputPurpose::FeedUrl => self.b.subscribe(&text),
            InputPurpose::AddFolder => {
                if !self.b.add_folder(&text) && !text.is_empty() {
                    // Keep the box up to fix a typo.
                    self.modal = Modal::Input {
                        purpose: InputPurpose::AddFolder,
                        buf: text,
                    };
                }
            }
            InputPurpose::SetValue { key, .. } => self.change_setting(key, Change::Set(text)),
            InputPurpose::EqPresetName => self.b.eq_save_preset(&text),
            InputPurpose::AmpPresetName => self.b.amp_save_preset(&text),
            // "~" is a different folder on another device: that one's
            // expanded there.
            InputPurpose::EqImport if self.b.is_far() => {
                self.b.eq_import(std::path::Path::new(&text))
            }
            InputPurpose::EqImport => self.b.eq_import(&patina_core::config::expand_tilde(&text)),
            // Enter keeps the results on screen for browsing.
            InputPurpose::Search => {}
            InputPurpose::NewPlaylist { add } => self.b.create_playlist(&text, &add),
            InputPurpose::ServerPlaylist { server, add } => {
                self.b.create_server_playlist(&server, &text, &add)
            }
            InputPurpose::RenameServer(old) => self.b.edit_server(&old, &text, "", "", None),
            InputPurpose::PlexByHand => {
                let mut parts = text.split_whitespace();
                match (parts.next(), parts.next()) {
                    (Some(url), Some(token)) => self.b.add_plex_by_token("", url, token),
                    _ => self.b.error("Type the address, a space, then the token"),
                }
            }
            InputPurpose::IcecastUrl => self.b.add_icecast("", &text),
            InputPurpose::ServerName(mut f) => {
                if text.is_empty() {
                    return;
                }
                f.name = text;
                let buf = f.url.clone();
                self.modal = Modal::Input {
                    purpose: InputPurpose::ServerUrl(f),
                    buf,
                };
            }
            InputPurpose::ServerUrl(mut f) => {
                if text.is_empty() {
                    return;
                }
                f.url = text;
                let buf = f.user.clone();
                self.modal = Modal::Input {
                    purpose: InputPurpose::ServerUser(f),
                    buf,
                };
            }
            InputPurpose::ServerUser(mut f) => {
                f.user = text;
                self.modal = Modal::Input {
                    purpose: InputPurpose::ServerSecret(f),
                    buf: String::new(),
                };
            }
            InputPurpose::ServerSecret(f) => match &f.old {
                Some(old) => {
                    let secret = (!text.is_empty()).then_some(text.as_str());
                    self.b.edit_server(old, &f.name, &f.url, &f.user, secret);
                }
                None => self.b.add_server(&f.name, &f.url, &f.user, &text),
            },
            InputPurpose::RenamePlaylist { id } => self.b.rename_playlist(id, &text),
            InputPurpose::RenameMix { id } => self.b.rename_mix(id, &text),
            InputPurpose::SmartName {
                edit,
                query,
                exclude,
            } => {
                if text.is_empty() {
                    return;
                }
                // Renaming keeps both sets of rules; a new one goes on to
                // ask for them.
                match edit {
                    Some(id) => {
                        self.b.update_smart(id, &text, &query, &exclude);
                    }
                    None => {
                        self.modal = Modal::Input {
                            purpose: InputPurpose::SmartQuery {
                                name: text,
                                edit: None,
                                exclude,
                            },
                            buf: query,
                        }
                    }
                }
            }
            InputPurpose::SmartQuery {
                name,
                edit,
                exclude,
            } => {
                if let Err(e) = patina_core::library::smart::parse(&text) {
                    // Keep the box up to fix it.
                    self.b.error(e.0);
                    self.modal = Modal::Input {
                        purpose: InputPurpose::SmartQuery {
                            name,
                            edit,
                            exclude,
                        },
                        buf: text,
                    };
                    return;
                }
                self.modal = Modal::Input {
                    purpose: InputPurpose::SmartExclude {
                        name,
                        edit,
                        query: text,
                    },
                    buf: exclude,
                };
            }
            InputPurpose::SmartExclude { name, edit, query } => {
                let ok = match edit {
                    Some(id) => self.b.update_smart(id, &name, &query, &text),
                    None => self.b.create_smart(&name, &query, &text),
                };
                if !ok {
                    // Keep the box up to fix it.
                    self.modal = Modal::Input {
                        purpose: InputPurpose::SmartExclude { name, edit, query },
                        buf: text,
                    };
                }
            }
            InputPurpose::Export { queue } => {
                let path = std::path::PathBuf::from(&text);
                if queue {
                    self.b.export_queue_to(&path);
                } else {
                    self.b.export_to(&path);
                }
            }
            InputPurpose::ExportRules => self.b.export_smart_to(std::path::Path::new(&text)),
            InputPurpose::FindSetting => self.b.set_settings_filter(text.trim()),
            InputPurpose::Import => self.b.import_playlist_file(std::path::Path::new(&text)),
            InputPurpose::CastSnapcast => match patina_core::cast::Target::snapcast(&text) {
                Some(t) => {
                    self.b
                        .change_setting(&SettingKey::CastSnapcast, Change::Set(text));
                    self.b.cast_to(Some(t));
                }
                None => self
                    .b
                    .note("Type the snapserver's address: host or host:port"),
            },
            InputPurpose::PlayerAddr => {
                if !text.is_empty() {
                    match self.b.player_code(&text) {
                        Some(code) => self.b.call_player(&text, &code, &text),
                        None => self.ask_player_code(text.clone(), text),
                    }
                }
            }
            InputPurpose::PlayerCode { addr, name } => {
                if !text.is_empty() {
                    self.b.call_player(&addr, &text, &name);
                }
            }
            InputPurpose::PlayAddr => {
                if !text.is_empty() {
                    self.ask_play_code(text.clone(), text);
                }
            }
            InputPurpose::PlayCode { addr, name } => {
                if !text.is_empty() {
                    self.b.play_on_device(&addr, &text, &name);
                }
            }
            InputPurpose::RoomAddr => {
                if !text.is_empty() {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::RoomCode {
                            addr: text.clone(),
                            name: text,
                        },
                        buf: String::new(),
                    };
                }
            }
            InputPurpose::RoomCode { addr, name } => {
                if !text.is_empty() {
                    self.b.check_room_with_code(&addr, &text, &name);
                }
                self.open_rooms();
            }
            InputPurpose::Sleep => {
                if self.b.set_sleep_text(&text).is_err() {
                    // Keep the box up to fix it; the note says what's wrong.
                    self.modal = Modal::Input {
                        purpose: InputPurpose::Sleep,
                        buf: text,
                    };
                }
            }
        }
    }
}
