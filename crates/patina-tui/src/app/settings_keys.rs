//! Keys in Settings, and what changing a setting does from here.

use super::*;

/// A picker's row was picked, and what it stood for is gone.
pub(super) const CHOICE_GONE: &str = "That one isn't there any more";

/// Whether h and l step a setting. The rest are buttons, which take any
/// change for a press: h on an amp's Remove removed it, and on "Add a
/// device" it added one.
fn steps(st: &patina_core::browse::Setting) -> bool {
    match st.key {
        SettingKey::AmpAdd => false,
        // A line of text, whose gain they move.
        SettingKey::EqBand(_) => true,
        _ => matches!(
            st.control,
            Control::Toggle(_) | Control::Choice { .. } | Control::Number { .. }
        ),
    }
}

impl App {
    /// Settings: Enter flips, cycles or edits; h and l step back and
    /// forward; N adds a library folder; d removes one.
    pub(super) fn settings_key(&mut self, k: KeyEvent) -> bool {
        let st = self.b.selected_setting();
        match (k.code, st) {
            (KeyCode::Char('N'), _) => {
                self.modal = Modal::Input {
                    purpose: InputPurpose::AddFolder,
                    buf: "~/".into(),
                };
            }
            (KeyCode::Enter, Some(st)) if st.disabled.is_some() => {
                self.b.note(st.disabled.unwrap_or_default());
            }
            (KeyCode::Enter, Some(st)) if st.key == SettingKey::MeasureLibrary => {
                self.b.toggle_measure_library();
            }
            (KeyCode::Enter, Some(st)) if st.key == SettingKey::EqSavePreset => {
                let cur = self.b.eq_settings().preset.clone();
                self.modal = Modal::Input {
                    purpose: InputPurpose::EqPresetName,
                    buf: if patina_core::eq::presets::is_builtin(&cur) {
                        String::new()
                    } else {
                        cur
                    },
                };
            }
            (KeyCode::Enter, Some(st)) if st.key == SettingKey::AmpSavePreset => {
                self.modal = Modal::Input {
                    purpose: InputPurpose::AmpPresetName,
                    buf: String::new(),
                };
            }
            (KeyCode::Enter, Some(st))
                if matches!(
                    st.key,
                    SettingKey::AmpDevice
                        | SettingKey::AmpDeletePreset
                        | SettingKey::AmpMoveUp(_)
                        | SettingKey::AmpMoveDown(_)
                        | SettingKey::AmpRemove(_)
                ) =>
            {
                self.b.change_setting(&st.key, Change::Toggle);
            }
            (KeyCode::Char('o'), _) if self.b.section == Section::Amp => self.b.amp_toggle(),
            (KeyCode::Enter, Some(st)) if st.key == SettingKey::EqImport => {
                self.modal = Modal::Input {
                    purpose: InputPurpose::EqImport,
                    buf: "~/".into(),
                };
            }
            (KeyCode::Enter, Some(st))
                if matches!(
                    st.key,
                    SettingKey::EqDevice
                        | SettingKey::EqAddBand
                        | SettingKey::EqDeletePreset
                        | SettingKey::LastFmLink
                ) =>
            {
                self.b.change_setting(&st.key, Change::Toggle);
            }
            (KeyCode::Char('o'), _) if self.b.section == Section::Eq => self.b.eq_toggle(),
            (KeyCode::Char('H'), Some(st)) if matches!(st.key, SettingKey::EqBand(_)) => {
                if let SettingKey::EqBand(i) = st.key {
                    self.b.eq_nudge_freq(i, -1.0);
                }
            }
            (KeyCode::Char('L'), Some(st)) if matches!(st.key, SettingKey::EqBand(_)) => {
                if let SettingKey::EqBand(i) = st.key {
                    self.b.eq_nudge_freq(i, 1.0);
                }
            }
            (KeyCode::Char('d') | KeyCode::Delete, Some(st))
                if matches!(st.key, SettingKey::EqBand(_)) =>
            {
                if let SettingKey::EqBand(i) = st.key {
                    self.b.eq_remove_band(i);
                }
            }
            (KeyCode::Enter, Some(st)) => match &st.control {
                Control::Toggle(_) => self.change_setting(st.key, Change::Toggle),
                // A long list opens as a list to pick from; a short one
                // just steps.
                Control::Choice { options, index }
                    if options.len() > 3 || st.key == SettingKey::ControlOnStart =>
                {
                    self.modal = Modal::PickChoice {
                        title: format!("{}. Enter picks it", st.label),
                        key: st.key.clone(),
                        options: options.clone(),
                        selected: *index,
                    };
                }
                Control::Choice { .. } => self.change_setting(st.key, Change::Step(1)),
                Control::Number { value, scale, .. } => {
                    let buf = if *scale == 1 {
                        value.to_string()
                    } else {
                        format!("{:.1}", *value as f64 / *scale as f64)
                    };
                    self.modal = Modal::Input {
                        purpose: InputPurpose::SetValue {
                            key: st.key,
                            label: st.label,
                        },
                        buf,
                    };
                }
                Control::Text { value, .. } => {
                    // A secret is typed fresh, never shown.
                    let buf = if st.key == SettingKey::LastFmSecret {
                        String::new()
                    } else {
                        value.clone()
                    };
                    self.modal = Modal::Input {
                        purpose: InputPurpose::SetValue {
                            key: st.key,
                            label: st.label,
                        },
                        buf,
                    };
                }
                Control::Action(_) if st.key == SettingKey::FindDlna => self.b.find_dlna(),
                Control::Action(_) if st.key == SettingKey::RemoteCode => self.b.new_remote_code(),
                Control::Action(_) if st.key == SettingKey::ControlAnother => self.open_players(),
                Control::Action(_) if st.key == SettingKey::PlayOnDevice => self.open_cast(),
                Control::Action(_)
                    if matches!(
                        st.key,
                        SettingKey::PlexSignIn
                            | SettingKey::SnapRefresh
                            | SettingKey::SnapListen(_)
                            | SettingKey::EndGuest
                            | SettingKey::ShowOut(_)
                    ) =>
                {
                    self.b.change_setting(&st.key, Change::Toggle)
                }
                Control::Action(_) if st.key == SettingKey::BackupLibrary => {
                    self.b.change_setting(&st.key, Change::Toggle)
                }
                Control::Action(_) if st.key == SettingKey::AddPlex => {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::PlexByHand,
                        buf: "http://".into(),
                    };
                }
                Control::Action(_) if st.key == SettingKey::AddIcecast => {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::IcecastUrl,
                        buf: String::new(),
                    };
                }
                Control::Action(_) if st.key == SettingKey::AddServer => {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::ServerName(ServerForm::default()),
                        buf: String::new(),
                    };
                }
                Control::Action(_) => {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::AddFolder,
                        buf: "~/".into(),
                    };
                }
                Control::Server(_) => {
                    if let SettingKey::Server(name) = &st.key {
                        self.b.sync_server(Some(name));
                    }
                }
                Control::Folder | Control::Info(_) => {}
            },
            (KeyCode::Char('E'), Some(st)) => {
                let SettingKey::Server(name) = &st.key else {
                    return false;
                };
                let Some(sc) = self.b.server(name).cloned() else {
                    return false;
                };
                if !sc.kind.logs_in() || sc.kind == patina_core::remote::ServerKind::Plex {
                    self.modal = Modal::Input {
                        purpose: InputPurpose::RenameServer(sc.name.clone()),
                        buf: sc.name,
                    };
                    return true;
                }
                self.modal = Modal::Input {
                    purpose: InputPurpose::ServerName(ServerForm {
                        old: Some(sc.name.clone()),
                        name: sc.name.clone(),
                        url: sc.url,
                        user: sc.user,
                    }),
                    buf: sc.name,
                };
            }
            (KeyCode::Char('h'), Some(st)) if steps(&st) => {
                self.change_setting(st.key, Change::Step(-1));
            }
            (KeyCode::Char('l'), Some(st)) if steps(&st) => {
                self.change_setting(st.key, Change::Step(1));
            }
            (KeyCode::Char('d') | KeyCode::Delete, Some(st)) => match st.key {
                SettingKey::Folder(p) => {
                    self.modal = Modal::Confirm {
                        msg: format!(
                            "Take {} out of the library? The files stay where they are.",
                            p.display()
                        ),
                        action: ConfirmAction::RemoveFolder(p),
                    };
                }
                SettingKey::Server(name) => {
                    self.modal = Modal::Confirm {
                        msg: format!("Remove {name}? Its songs leave the library here."),
                        action: ConfirmAction::RemoveServer(name),
                    };
                }
                _ => {}
            },
            _ => return false,
        }
        true
    }

    /// Where the sound goes, picked from the devices there are now.
    pub(super) fn pick_device(&mut self) {
        let Some(st) = self.b.device_setting() else {
            return;
        };
        if let Some(why) = st.disabled {
            return self.b.note(why);
        }
        if let Control::Choice { options, index } = st.control {
            self.modal = Modal::PickChoice {
                title: "Output device. Enter picks it".into(),
                key: st.key,
                options,
                selected: index,
            };
        }
    }

    /// The same for this device's own player, while another one is
    /// controlled.
    pub(super) fn pick_own_device(&mut self) {
        let Some(st) = self.home_mut().device_setting() else {
            return;
        };
        if let Control::Choice { options, index } = st.control {
            self.modal = Modal::PickOwnDevice {
                options,
                selected: index,
            };
        }
    }

    /// Change a setting, asking first if it needs a yes.
    pub(super) fn change_setting(&mut self, key: SettingKey, change: Change) {
        match self.b.setting_warning(&key, &change) {
            Some(w) => {
                self.modal = Modal::Confirm {
                    msg: w.to_string(),
                    action: ConfirmAction::Setting(key, change),
                }
            }
            None => self.b.change_setting(&key, change),
        }
    }

    pub(super) fn ask_clear_cache(&mut self) {
        self.modal = Modal::Confirm {
            msg: "Clear the song cache? Pinned songs stay.".into(),
            action: ConfirmAction::ClearCache,
        };
    }
}
