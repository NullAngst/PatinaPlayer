//! The devices this player has played on, under `[[cast.player]]`. Play on
//! and Output On share them: one forgotten in either is gone from both.

use super::*;
use crate::cast::{Kind, Target};
use crate::output_on::limits::{DELAY_MS, DELAY_STREAM_MS};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownDevice {
    pub name: String,
    /// As in [`Target`].
    pub addr: String,
    pub kind: Kind,
    /// Only a PatinaPlayer has one.
    pub code: String,
    /// It's one of the rooms of Output On.
    pub checked: bool,
    /// How loud it is there, 0 to 100.
    pub volume: u8,
    /// And how much later than the others it plays, or sooner below 0.
    pub delay_ms: i32,
}

impl KnownDevice {
    pub fn new(t: &Target, code: &str) -> Self {
        Self {
            name: t.name.clone(),
            addr: t.addr.clone(),
            kind: t.kind,
            code: code.into(),
            checked: false,
            volume: 100,
            delay_ms: 0,
        }
    }

    pub fn target(&self) -> Target {
        Target {
            kind: self.kind,
            name: self.name.clone(),
            addr: self.addr.clone(),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawDevice {
    #[serde(default)]
    name: String,
    addr: String,
    #[serde(default)]
    code: String,
    /// One from before 5.4 has none of the rest.
    kind: Option<String>,
    checked: Option<bool>,
    volume: Option<u8>,
    delay_ms: Option<i32>,
}

const KINDS: [(&str, Kind); 4] = [
    ("patina", Kind::Patina),
    ("chromecast", Kind::Chromecast),
    ("dlna", Kind::Dlna),
    ("snapcast", Kind::Snapcast),
];

/// A delay, as far as a device of that kind can have it.
pub(super) fn delay(ms: Option<i32>, kind: Kind) -> i32 {
    let most = delay_most(kind);
    ms.unwrap_or(0).clamp(-most, most)
}

/// The most a device's delay can be, either way.
pub fn delay_most(kind: Kind) -> i32 {
    match kind {
        Kind::Patina | Kind::Controller => DELAY_MS,
        _ => DELAY_STREAM_MS,
    }
}

/// As they're in the file, each address once.
pub(super) fn known_devices(all: Vec<RawDevice>) -> Vec<KnownDevice> {
    let mut devices: Vec<KnownDevice> = Vec::new();
    for d in all {
        let addr = d.addr.trim().to_string();
        let name = crate::control::name::tidy(&d.name);
        let kind = d.kind.as_deref().unwrap_or("patina").trim();
        let kind = KINDS.iter().find(|(k, _)| k.eq_ignore_ascii_case(kind));
        // One this version doesn't know is left out.
        let Some((_, kind)) = kind else { continue };
        if addr.is_empty() || devices.iter().any(|q| q.addr == addr) {
            continue;
        }
        devices.push(KnownDevice {
            name: if name.is_empty() { addr.clone() } else { name },
            addr,
            kind: *kind,
            code: d.code.trim().to_string(),
            checked: d.checked.unwrap_or(false),
            volume: d.volume.unwrap_or(100).min(100),
            delay_ms: delay(d.delay_ms, *kind),
        });
    }
    devices
}

/// Replace the devices this one has played on.
pub fn set_known_devices(path: &Path, all: &[KnownDevice]) -> Result<bool, ConfigError> {
    edit(path, |doc| {
        let cast = table(doc, "cast")?;
        let mut arr = toml_edit::ArrayOfTables::new();
        for d in all {
            let mut t = toml_edit::Table::new();
            let kind = KINDS.iter().find(|(_, k)| *k == d.kind);
            t.insert("name", toml_edit::value(&d.name));
            t.insert("addr", toml_edit::value(&d.addr));
            if !d.code.is_empty() {
                t.insert("code", toml_edit::value(&d.code));
            }
            t.insert("kind", toml_edit::value(kind.map_or("patina", |k| k.0)));
            t.insert("checked", toml_edit::value(d.checked));
            t.insert("volume", toml_edit::value(i64::from(d.volume)));
            t.insert("delay_ms", toml_edit::value(i64::from(d.delay_ms)));
            arr.push(t);
        }
        if arr.is_empty() {
            cast.remove("player");
        } else {
            cast.insert("player", toml_edit::Item::ArrayOfTables(arr));
        }
        Ok(true)
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// The devices played on, and their codes, are for you alone to read.
    #[test]
    fn devices_to_play_on_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[cast]\nsnapcast = \"den\" # mine\n").unwrap();
        let t = |kind, name: &str, addr: &str| Target {
            kind,
            name: name.into(),
            addr: addr.into(),
        };
        let all = [
            KnownDevice {
                checked: true,
                volume: 40,
                delay_ms: -120,
                ..KnownDevice::new(&t(Kind::Patina, "TV", "10.0.0.7:7373"), "12345678")
            },
            KnownDevice {
                delay_ms: 3000,
                ..KnownDevice::new(&t(Kind::Chromecast, "Kitchen", "10.0.0.8:8009"), "")
            },
        ];
        set_known_devices(&path, &all).unwrap();
        let cast = Config::load_from(&path).unwrap().cast;
        assert_eq!(cast.players, all);
        assert_eq!(cast.snapcast.as_deref(), Some("den"));
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        set_known_devices(&path, &[]).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("12345678") && text.contains("# mine"));
        assert!(Config::load_from(&path).unwrap().cast.players.is_empty());
    }

    #[test]
    fn a_list_from_before_carries_over() {
        let old = "[[cast.player]]\nname = \"TV\"\naddr = \"10.0.0.7:7373\"\ncode = \"12345678\"\n\
                   [[cast.player]]\naddr = \"x\"\nkind = \"toaster\"\n\
                   [[cast.player]]\naddr = \"y:1\"\nvolume = 200\ndelay_ms = 99999\n";
        let all = Config::parse(old, Path::new("x")).unwrap().cast.players;
        assert_eq!(all.len(), 2);
        let tv = &all[0];
        assert_eq!((tv.kind, tv.checked, tv.volume), (Kind::Patina, false, 100));
        assert_eq!(tv.code, "12345678");
        assert_eq!((all[1].volume, all[1].delay_ms), (100, DELAY_MS));
    }

    #[test]
    fn output_ons_own_settings_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let d = Config::load_from(&path).unwrap_or_default().output_on;
        assert_eq!((d.max_devices, d.here), (5, true));
        let c = OutputOnConfig {
            max_devices: 10,
            here: false,
            here_volume: 30,
            here_delay_ms: -7,
        };
        set_output_on(&path, &c).unwrap();
        assert_eq!(Config::load_from(&path).unwrap().output_on, c);
        let odd = "[output_on]\nmax_devices = 99\n";
        let odd = Config::parse(odd, Path::new("x")).unwrap().output_on;
        assert_eq!(odd.max_devices, 10);
    }
}
