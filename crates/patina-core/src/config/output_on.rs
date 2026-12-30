//! `[output_on]`: playing in several rooms at once
//! ([`crate::output_on`]). The rooms themselves are the devices under
//! `[[cast.player]]` ([`super::KnownDevice`]).

use super::*;
use crate::output_on::limits::{DEVICES, DEVICES_MAX, DEVICES_MIN};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputOnConfig {
    /// Devices at once, this one included.
    pub max_devices: usize,
    /// This device is one of them.
    pub here: bool,
    /// 0 to 100, next to the others.
    pub here_volume: u8,
    /// Later than the others, or sooner below 0.
    pub here_delay_ms: i32,
}

impl Default for OutputOnConfig {
    fn default() -> Self {
        Self {
            max_devices: DEVICES,
            here: true,
            here_volume: 100,
            here_delay_ms: 0,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawOutputOn {
    max_devices: Option<usize>,
    here: Option<bool>,
    here_volume: Option<u8>,
    here_delay_ms: Option<i32>,
}

impl RawOutputOn {
    pub(super) fn checked(self) -> OutputOnConfig {
        let d = OutputOnConfig::default();
        let max = self.max_devices.unwrap_or(d.max_devices);
        OutputOnConfig {
            max_devices: max.clamp(DEVICES_MIN, DEVICES_MAX),
            here: self.here.unwrap_or(d.here),
            here_volume: self.here_volume.unwrap_or(d.here_volume).min(100),
            here_delay_ms: known_devices::delay(self.here_delay_ms, crate::cast::Kind::Patina),
        }
    }
}

pub fn set_output_on(path: &Path, c: &OutputOnConfig) -> Result<bool, ConfigError> {
    edit(path, |doc| {
        let t = table(doc, "output_on")?;
        t["max_devices"] = toml_edit::value(c.max_devices as i64);
        t["here"] = toml_edit::value(c.here);
        t["here_volume"] = toml_edit::value(i64::from(c.here_volume));
        t["here_delay_ms"] = toml_edit::value(i64::from(c.here_delay_ms));
        Ok(true)
    })
}
