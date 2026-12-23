//! Settings: the rows' actions, their defaults, and the pickers they
//! open (source, output device, a library folder).

use super::*;

impl State {
    /// The sidebar's source picker: all sources, local, each server.
    pub(super) fn pick_scope(&mut self, ui: &AppWindow) {
        let picks = self.b.scope_choices();
        let now = self.b.scope().clone();
        let items = picks.iter().map(|p| {
            ss(if *p == now {
                format!("{}   (current)", p.label())
            } else {
                p.label()
            })
        });
        set_strings(&self.dlg_items, items);
        ui.set_dlg_title(ss("Browse which source?"));
        ui.set_dlg_new_first(false);
        ui.set_dialog(2);
        self.dlg = Dlg::Scope(picks);
    }

    /// Where the sound goes, from the output chip: the devices there are
    /// now, the current one marked.
    pub(super) fn pick_device(&mut self, ui: &AppWindow) {
        let Some(st) = self.b.device_setting() else {
            return;
        };
        if let Some(why) = st.disabled {
            return self.b.note(why);
        }
        if let Control::Choice { options, index } = &st.control {
            let items = options
                .iter()
                .enumerate()
                .map(|(i, (_, l))| {
                    ss(if i == *index && self.snap.cast.is_none() {
                        format!("{l}   (current)")
                    } else {
                        l.clone()
                    })
                })
                .chain(std::iter::once(ss(
                    "Another device: Chromecast, DLNA, Snapcast…",
                )));
            set_strings(&self.dlg_items, items);
            ui.set_dlg_title(ss("Output device"));
            ui.set_dlg_new_first(false);
            ui.set_dialog(2);
            self.dlg = Dlg::Choose(st.key.clone());
        }
    }

    /// Enter on a settings row: the obvious thing for its kind.
    pub(super) fn setting_default(&mut self, ui: &AppWindow) {
        let Some(st) = self.b.selected_setting() else {
            return;
        };
        let a = match st.control {
            Control::Toggle(_) => "toggle",
            Control::Choice { .. } => "choose",
            Control::Number { .. } | Control::Text { .. } => "edit",
            Control::Action(_) if st.key == SettingKey::AddServer => "add-server",
            Control::Action(_) if st.key == SettingKey::FindDlna => "find-dlna",
            Control::Action(_) if st.key == SettingKey::MeasureLibrary => "measure",
            Control::Action(_) if st.key.is_eq() || st.key.is_amp() => "measure",
            Control::Action(_) if st.key == SettingKey::LastFmLink => "measure",
            Control::Action(_) if st.key == SettingKey::BackupLibrary => "measure",
            Control::Action(_)
                if matches!(
                    st.key,
                    SettingKey::PlexSignIn
                        | SettingKey::AddPlex
                        | SettingKey::AddIcecast
                        | SettingKey::SnapRefresh
                        | SettingKey::SnapListen(_)
                ) =>
            {
                "measure"
            }
            Control::Action(_)
                if matches!(
                    st.key,
                    SettingKey::RemoteCode | SettingKey::ControlAnother | SettingKey::ShowOut(_)
                ) =>
            {
                "measure"
            }
            Control::Action(_) => "browse",
            Control::Server(_) => "sync",
            Control::Folder | Control::Info(_) => return,
        };
        self.setting_act(ui, a);
    }

    pub(super) fn setting_act(&mut self, ui: &AppWindow, a: &str) {
        let Some(st) = self.b.selected_setting() else {
            return;
        };
        if let Some(why) = st.disabled {
            return self.b.note(why);
        }
        let key = st.key.clone();
        if key == SettingKey::MeasureLibrary {
            return self.b.toggle_measure_library();
        }
        if key == SettingKey::LastFmLink {
            return self.b.lastfm_link();
        }
        if key == SettingKey::RemoteCode {
            return self.b.new_remote_code();
        }
        if key == SettingKey::ControlAnother {
            return self.open_players(ui);
        }
        match key {
            SettingKey::PlexSignIn
            | SettingKey::SnapRefresh
            | SettingKey::SnapListen(_)
            | SettingKey::ShowOut(_) => {
                return self.b.change_setting(&key, Change::Toggle);
            }
            SettingKey::AddPlex => return self.open_add_plex(ui),
            SettingKey::BackupLibrary => return self.start_backup(ui),
            SettingKey::AddIcecast => return self.open_add_icecast(ui),
            _ => {}
        }
        match key {
            SettingKey::EqSavePreset => return self.open_eq_save(ui),
            SettingKey::EqImport => return self.pick_eq_file(ui),
            SettingKey::EqDevice | SettingKey::EqAddBand | SettingKey::EqDeletePreset => {
                return self.b.change_setting(&key, Change::Toggle);
            }
            SettingKey::AmpSavePreset => return self.open_amp_save(ui),
            SettingKey::AmpDevice
            | SettingKey::AmpDeletePreset
            | SettingKey::AmpMoveUp(_)
            | SettingKey::AmpMoveDown(_)
            | SettingKey::AmpRemove(_) => {
                return self.b.change_setting(&key, Change::Toggle);
            }
            _ => {}
        }
        match a {
            "toggle" => self.change_setting(ui, key, Change::Toggle),
            "dec" => self.change_setting(ui, key, Change::Step(-1)),
            "inc" => self.change_setting(ui, key, Change::Step(1)),
            "choose" => {
                if let Control::Choice { options, index } = &st.control {
                    let items: Vec<SharedString> = options
                        .iter()
                        .enumerate()
                        .map(|(i, (_, l))| {
                            ss(if i == *index {
                                format!("{l}   (current)")
                            } else {
                                l.clone()
                            })
                        })
                        .collect();
                    set_strings(&self.dlg_items, items.into_iter());
                    ui.set_dlg_title(ss(&st.label));
                    ui.set_dlg_new_first(false);
                    ui.set_dialog(2);
                    self.dlg = Dlg::Choose(key);
                }
            }
            "add-server" => self.open_server(ui, None),
            "find-dlna" => self.b.find_dlna(),
            "sync" => {
                if let SettingKey::Server(n) = &key {
                    self.b.sync_server(Some(n));
                }
            }
            "srv-edit" => {
                if let SettingKey::Server(n) = &key {
                    self.open_server(ui, Some(n.clone()));
                }
            }
            "srv-remove" => {
                if let SettingKey::Server(n) = key {
                    let login = self.b.server(&n).is_some_and(|c| c.kind.logs_in());
                    let icecast = self
                        .b
                        .server(&n)
                        .is_some_and(|c| c.kind == patina_core::remote::ServerKind::Icecast);
                    self.confirm(
                        ui,
                        if icecast {
                            format!("Remove {n}? Its streams leave Radio here. Nothing changes on the server.")
                        } else if login {
                            format!("Remove {n}? Its songs and playlists leave the library here, and its password leaves the keyring. Nothing changes on the server.")
                        } else {
                            format!("Remove {n}? Its songs leave the library here. Nothing changes on the server, and Find servers can add it again.")
                        },
                        "Remove",
                        Confirm::RemoveServer(n),
                    );
                }
            }
            "edit" if key == SettingKey::AddFolder => self.folder_path_dialog(ui),
            "edit" => {
                let current = match &st.control {
                    Control::Number { value, scale, .. } if *scale == 1 => value.to_string(),
                    Control::Number { value, scale, .. } => {
                        format!("{:.1}", *value as f64 / *scale as f64)
                    }
                    // A secret is typed fresh, never shown.
                    Control::Text { .. } if key == SettingKey::LastFmSecret => String::new(),
                    Control::Text { value, .. } => value.clone(),
                    _ => return,
                };
                self.dlg = Dlg::SetValue(key);
                open_text(ui, &st.label, st.help, &current, None, "Save");
            }
            "remove" => {
                if let SettingKey::Folder(p) = key {
                    self.confirm(
                        ui,
                        format!(
                            "Take {} out of the library? Its tracks leave the index; the files stay where they are.",
                            p.display()
                        ),
                        "Remove",
                        Confirm::RemoveFolder(p),
                    );
                }
            }
            "browse" => self.pick_folder(ui),
            _ => {}
        }
    }

    /// Change a setting, asking first if it needs a yes.
    pub(super) fn change_setting(&mut self, ui: &AppWindow, key: SettingKey, change: Change) {
        match self.b.setting_warning(&key, &change) {
            Some(w) => {
                let (title, yes) = match key {
                    SettingKey::RemoteEnabled => ("Turn off remote control?", "Turn it off"),
                    _ => ("Turn on bit-perfect?", "Turn it on"),
                };
                self.confirm(ui, w.to_string(), yes, Confirm::Setting(key, change));
                ui.set_dlg_title(ss(title));
            }
            None => self.b.change_setting(&key, change),
        }
    }

    /// The desktop's own folder picker (through the XDG portal, so it's
    /// KDE's dialog on Plasma), on a thread so the window keeps drawing.
    pub(super) fn pick_folder(&mut self, ui: &AppWindow) {
        if self.b.is_far() {
            return self.folder_path_dialog(ui);
        }
        if self.folder_pick.is_some() {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.send(match platform::hooks() {
                Some(h) => h.pick_folder(),
                None => pick_folder_dialog(),
            });
        });
        self.folder_pick = Some((rx, Instant::now()));
    }

    fn folder_path_dialog(&mut self, ui: &AppWindow) {
        self.dlg = Dlg::AddFolder;
        let label = self.on_there("Folder");
        open_text(ui, "Add a music folder", &label, "~/", None, "Add");
    }

    pub(super) fn poll_folder_pick(&mut self) {
        let Some((rx, opened)) = &self.folder_pick else {
            return;
        };
        let Ok(picked) = rx.try_recv() else { return };
        let quick = opened.elapsed() < Duration::from_millis(700) && platform::hooks().is_none();
        self.folder_pick = None;
        match picked {
            Picked::Path(p) => {
                self.b.add_folder(&p.to_string_lossy());
            }
            Picked::Unavailable(why) => self.b.error(why),
            // Back that fast means no dialog ever showed up.
            Picked::Cancelled if quick => self
                .b
                .note("No folder picker is available here. Use \"Type a path\" instead."),
            Picked::Cancelled => {}
        }
    }

    // ----- The album grid -----
}
