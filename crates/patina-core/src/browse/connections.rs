//! Settings, Connections: the extra CAs HTTPS trusts. Both take effect on
//! the next start, since every HTTP client and stream already made keeps
//! the trust it was made with.

use super::Browser;
use super::settings::{Control, Key};
use crate::config;

impl Browser {
    pub(super) fn change_connection_setting(
        &mut self,
        key: &Key,
        new: &Control,
    ) -> Result<(), String> {
        let path = self.config_path.clone();
        let w = |r: Result<bool, config::ConfigError>| r.map(|_| ()).map_err(|e| e.to_string());
        match (key, new) {
            (Key::CaFile, Control::Text { value, .. }) => {
                let v = value.trim();
                if v.is_empty() {
                    w(config::set_value(&path, "network", "ca_file", ""))?;
                    self.config.network.ca_file = None;
                    self.note("No extra certificate from the next start on.");
                } else {
                    let file = config::expand_tilde(v);
                    // Checked now, so a typo is said here, not at next start.
                    let n = crate::extra_certs::read_file(&file)?.len();
                    w(config::set_value(
                        &path,
                        "network",
                        "ca_file",
                        config::contract_tilde(&file),
                    ))?;
                    self.config.network.ca_file = Some(file);
                    self.note(format!(
                        "{n} certificate{} trusted from the next start on.",
                        if n == 1 { "" } else { "s" }
                    ));
                }
            }
            (Key::TrustPhoneCerts, Control::Toggle(on)) => {
                w(config::set_value(
                    &path,
                    "network",
                    "trust_phone_certs",
                    *on,
                ))?;
                self.config.network.trust_phone_certs = *on;
                self.note("Takes effect the next time PatinaPlayer starts.");
            }
            _ => {}
        }
        self.refresh_or_stale(super::Section::Settings);
        Ok(())
    }
}
