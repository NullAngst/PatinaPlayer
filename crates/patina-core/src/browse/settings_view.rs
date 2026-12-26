//! The Settings view: its groups, the filter, and the row picked.

use super::*;

/// Before turning remote control off from a remote control.
const REMOTE_OFF_WARNING: &str = "This turns off what you're controlling it with. \
You can only turn it on again on that device itself.";

impl Browser {
    /// Open a Settings group, or fold it again.
    pub fn toggle_settings_group(&mut self, name: &str) {
        if !self.settings_open.remove(name) {
            self.settings_open.insert(name.to_string());
        }
        self.refresh_section(Section::Settings);
    }

    /// Open or fold every Settings group at once.
    pub fn set_settings_groups(&mut self, open: bool) {
        far!(self, SetSettingsGroups { open });
        self.settings_open.clear();
        if open && let Some(l) = self.stacks.get(&Section::Settings).and_then(|v| v.first()) {
            for i in &l.items {
                if let Item::Group { name, .. } = i {
                    self.settings_open.insert(name.clone());
                }
            }
        }
        self.refresh_section(Section::Settings);
    }

    /// The setting a row stands for, in the open Settings view.
    pub fn selected_setting(&self) -> Option<Setting> {
        match self.selected_item() {
            Some(Item::Setting(s)) => Some(s),
            _ => None,
        }
    }

    /// The change that picks one of a setting's choices, by its value. A
    /// picker can stay up for a while, and a device plugged in or out
    /// meanwhile moves the others. None: that choice is gone.
    pub fn choice(&mut self, key: &Key, value: &str) -> Option<Change> {
        let s = if *key == Key::Device {
            self.device_setting()
        } else {
            let shown = self.level().and_then(|l| {
                l.items.iter().find_map(|i| match i {
                    Item::Setting(s) if s.key == *key => Some(s.clone()),
                    _ => None,
                })
            });
            shown.or_else(|| self.settings_row(key))
        };
        match s?.control {
            Control::Choice { options, .. } => options
                .iter()
                .position(|(v, _)| v == value)
                .map(Change::Choose),
            _ => None,
        }
    }

    /// A warning to confirm before this change goes through, if it needs
    /// one: turning bit-perfect on takes the sound card away from other
    /// apps.
    pub fn setting_warning(&self, key: &Key, change: &Change) -> Option<&'static str> {
        if self.far.is_some() {
            if *key == Key::RemoteEnabled {
                return Some(REMOTE_OFF_WARNING);
            }
            let (key, change) = (key.clone(), change.clone());
            let why: Option<String> = self.look(far::Cmd::SettingWarning { key, change });
            return why.map(wire::keep);
        }
        if let Key::ServerScrobble(_) | Key::ServerListenBrainz(_) = key {
            let s = self.settings_row(key)?;
            return match settings::stepped(&s.control, change)? {
                Control::Choice { options, index } if options[index].0 == "both" => {
                    Some(lastfm::BOTH_WARNING)
                }
                _ => None,
            };
        }
        if *key != Key::BitPerfect || self.config.output.bit_perfect != BitPerfect::Off {
            return None;
        }
        let s = self.settings_row(key)?;
        match settings::stepped(&s.control, change)? {
            Control::Choice { index, .. } if index != 0 => Some(settings::BIT_PERFECT_WARNING),
            _ => None,
        }
    }

    pub(super) fn settings_row(&self, key: &Key) -> Option<Setting> {
        settings::rows(
            &self.config,
            &self.settings_info,
            self.podcast_tempo,
            self.podcast_trim,
            &self.devices,
            &self.servers,
            settings::Live {
                measuring: self.measuring_library(),
                lastfm: self.scrobble.as_ref().map(|s| s.status()),
                listenbrainz: self.listenbrainz.as_ref().map(|l| l.status()),
                outputs: self.outputs.clone(),
                remote_port: self.remote_port(),
                controllers: self.controllers.clone(),
                guest: self.guest_name(),
                snap: self.snap.live.clone(),
            },
        )
        .into_iter()
        .map(|(_, s)| s)
        .find(|s| &s.key == key)
    }

    /// The button at the bottom of the GUI's sidebar: fold it to icons, or
    /// expand it, for the way the screen is held now. Sticks, like the
    /// setting it changes.
    /// Narrow Settings to the settings with these words in their name or
    /// their help. Empty shows all of it again.
    pub fn set_settings_filter(&mut self, q: &str) {
        far!(self, SetSettingsFilter { q: q.to_string() });
        if self.settings_filter == q {
            return;
        }
        self.settings_filter = q.to_string();
        self.refresh_section(Section::Settings);
        self.touch();
    }

    pub fn settings_filter(&self) -> &str {
        &self.settings_filter
    }

    /// Settings shows live values; rebuild it after anything it shows
    /// changed.
    pub(super) fn sync_settings(&mut self) {
        self.refresh_section(Section::Settings);
    }
}
