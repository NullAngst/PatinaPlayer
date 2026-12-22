//! How a few things cross the network between a controller and the player
//! it controls, where the plain JSON of them wouldn't do: file names that
//! aren't UTF-8, text built into the app, clock times, and numbers JSON
//! has no word for.

use std::collections::{BTreeSet, HashSet};
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::locks::LockExt;

// ----- Paths -----

/// A path: text where it is text, else its bytes. Linux file names can be
/// anything, and a song with an odd one has to come back as itself.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WirePath(pub PathBuf);

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum PathForm {
    Text(String),
    Bytes(Vec<u8>),
}

impl Serialize for WirePath {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        path::serialize(&self.0, s)
    }
}

impl<'de> Deserialize<'de> for WirePath {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        path::deserialize(d).map(WirePath)
    }
}

impl From<PathBuf> for WirePath {
    fn from(p: PathBuf) -> Self {
        WirePath(p)
    }
}

impl From<&Path> for WirePath {
    fn from(p: &Path) -> Self {
        WirePath(p.to_path_buf())
    }
}

/// Several, for a call that takes a list.
pub fn paths(v: &[PathBuf]) -> Vec<WirePath> {
    v.iter().cloned().map(WirePath).collect()
}

pub fn unpaths(v: Vec<WirePath>) -> Vec<PathBuf> {
    v.into_iter().map(|p| p.0).collect()
}

/// `#[serde(with = ...)]` for a [`PathBuf`].
pub mod path {
    use super::*;

    pub fn serialize<S: Serializer>(p: &Path, s: S) -> Result<S::Ok, S::Error> {
        match p.to_str() {
            Some(t) => s.serialize_str(t),
            None => p.as_os_str().as_bytes().serialize(s),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<PathBuf, D::Error> {
        Ok(match PathForm::deserialize(d)? {
            PathForm::Text(t) => t.into(),
            PathForm::Bytes(b) => OsString::from_vec(b).into(),
        })
    }
}

/// The same for an `Option<PathBuf>`.
pub mod path_opt {
    use super::*;

    pub fn serialize<S: Serializer>(p: &Option<PathBuf>, s: S) -> Result<S::Ok, S::Error> {
        p.clone().map(WirePath).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<PathBuf>, D::Error> {
        Ok(Option::<WirePath>::deserialize(d)?.map(|p| p.0))
    }
}

/// And for a set of them.
pub mod path_set {
    use super::*;

    pub fn serialize<S: Serializer>(p: &HashSet<PathBuf>, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(p.iter().cloned().map(WirePath))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<HashSet<PathBuf>, D::Error> {
        Ok(Vec::<WirePath>::deserialize(d)?
            .into_iter()
            .map(|p| p.0)
            .collect())
    }
}

// ----- Text built into the app -----

/// Text that's part of the app, like a setting's help. A name of its own
/// because serde takes a plain `&'static str` field to mean "borrow this
/// from the message", which nothing read off a network can.
pub type Fixed = &'static str;

/// One copy of each text heard, kept for good. The other player sends the
/// same few hundred over and over: its settings' names, help and units.
pub fn keep(t: String) -> Fixed {
    static KEPT: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut kept = KEPT.locked();
    if let Some(k) = kept.get(t.as_str()) {
        return k;
    }
    let k: Fixed = Box::leak(t.into_boxed_str());
    kept.insert(k);
    k
}

pub fn fixed<'de, D: Deserializer<'de>>(d: D) -> Result<Fixed, D::Error> {
    String::deserialize(d).map(keep)
}

pub fn fixed_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Fixed>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.map(keep))
}

// ----- Times and numbers -----

/// A moment, as how far off it is: the two players' clocks share no zero.
pub mod instant {
    use super::*;

    pub fn serialize<S: Serializer>(t: &Instant, s: S) -> Result<S::Ok, S::Error> {
        t.saturating_duration_since(Instant::now()).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Instant, D::Error> {
        Ok(Instant::now() + Duration::deserialize(d)?)
    }
}

/// A time of day, the same way: two devices' clocks can be minutes apart,
/// and a sleep timer has to end when the other player says it does.
pub mod wall_clock {
    use super::*;

    pub fn serialize<S: Serializer>(t: &SystemTime, s: S) -> Result<S::Ok, S::Error> {
        t.duration_since(SystemTime::now())
            .unwrap_or_default()
            .serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<SystemTime, D::Error> {
        Ok(SystemTime::now() + Duration::deserialize(d)?)
    }
}

/// Decibels: silence is minus infinity, which JSON can't say. It goes as
/// null and comes back as itself.
pub mod decibels {
    use super::*;

    pub fn serialize<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
        v.is_finite().then_some(*v).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        Ok(Option::<f64>::deserialize(d)?.unwrap_or(f64::NEG_INFINITY))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_file_names_come_back_as_themselves() {
        for bytes in [&b"/music/Bj\xf6rk.flac"[..], "/music/Björk.flac".as_bytes()] {
            let p = WirePath(OsString::from_vec(bytes.to_vec()).into());
            let s = serde_json::to_string(&p).unwrap();
            assert_eq!(serde_json::from_str::<WirePath>(&s).unwrap(), p, "{s}");
        }
    }

    #[test]
    fn built_in_text_is_kept_once() {
        let a = keep("dB".to_string());
        let b = keep("dB".to_string());
        assert!(std::ptr::eq(a, b));
    }

    #[test]
    fn silence_crosses_as_silence() {
        #[derive(Serialize, Deserialize)]
        struct T(#[serde(with = "decibels")] f64);
        for v in [f64::NEG_INFINITY, -4.5] {
            let s = serde_json::to_string(&T(v)).unwrap();
            assert_eq!(serde_json::from_str::<T>(&s).unwrap().0, v);
        }
    }
}
