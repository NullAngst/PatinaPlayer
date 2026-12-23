//! What changing a setting under Settings, Remote control does.

use super::Browser;
use crate::browse::settings::{Control, Key};
use crate::config;

impl Browser {
    pub(in crate::browse) fn change_remote_setting(
        &mut self,
        key: &Key,
        new: &Control,
    ) -> Result<(), String> {
        let path = self.config_path.clone();
        let w = |r: Result<bool, config::ConfigError>| r.map(|_| ()).map_err(|e| e.to_string());
        match (key, new) {
            (Key::PlayerName, Control::Text { value, .. }) => {
                let v = crate::control::name::tidy(value);
                w(config::set_value(&path, "remote", "name", v.as_str()))?;
                self.config.remote.name = v;
                if let Some(s) = &self.remote_server {
                    s.set_name(self.config.remote.player_name());
                }
            }
            (Key::RemoteStream, Control::Toggle(on)) => {
                w(config::set_value(
                    &path,
                    "remote",
                    "stream_to_controller",
                    *on,
                ))?;
                self.config.remote.stream_to_controller = *on;
            }
            (Key::ControlOnStart, Control::Choice { options, index }) => {
                let addr = options[*index].0.clone();
                let mut remote = self.config.remote.clone();
                remote.control_on_start = (!addr.is_empty()).then_some(addr);
                w(config::set_players(&path, &remote))?;
                self.config.remote = remote;
            }
            (Key::RemotePause, Control::Toggle(on)) => {
                w(config::set_value(
                    &path,
                    "remote",
                    "pause_when_controlling",
                    *on,
                ))?;
                self.config.remote.pause_when_controlling = *on;
            }
            (Key::RemoteEnabled, Control::Toggle(on)) => {
                if *on && self.config.remote.code.is_empty() {
                    let code = crate::control::new_code();
                    w(config::set_value(&path, "remote", "code", code.as_str()))?;
                    self.config.remote.code = code;
                }
                w(config::set_value(&path, "remote", "enabled", *on))?;
                self.config.remote.enabled = *on;
                self.apply_remote_control();
                if *on && self.remote_server.is_some() {
                    self.note(format!(
                        "Other players can control this one with code {}",
                        self.config.remote.code
                    ));
                }
            }
            _ => {}
        }
        Ok(())
    }
}
