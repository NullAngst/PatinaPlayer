//! Where things live: the config, data and cache folders, and `~/`
//! in paths.

use super::*;
use crate::path_bytes::{path_bytes, tidy};

pub const APP_DIR: &str = "patinaplayer";

/// `~/.config/patinaplayer`
pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| home().join(".config"))
        .join(APP_DIR)
}

/// `~/.local/share/patinaplayer`, where the library index and pinned
/// offline files live. Kept out of `~/.cache` on purpose, since cleaners
/// like BleachBit wipe that.
pub fn data_dir() -> PathBuf {
    // The same as data_dir on Linux. Where there are two, the other one
    // follows you from computer to computer, and this one stays.
    dirs::data_local_dir()
        .unwrap_or_else(|| home().join(".local/share"))
        .join(APP_DIR)
}

/// `~/.cache/patinaplayer`
pub fn cache_dir() -> PathBuf {
    let d = dirs::cache_dir()
        .unwrap_or_else(|| home().join(".cache"))
        .join(APP_DIR);
    // Some systems have one place for both. Clearing the cache mustn't take
    // the library with it.
    if d == data_dir() { d.join("cache") } else { d }
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

pub fn library_db_path() -> PathBuf {
    data_dir().join("library.db")
}

/// Pinned and downloaded files. Kept out of ~/.cache so cleaners leave it.
pub fn offline_dir() -> PathBuf {
    data_dir().join("offline")
}

pub(super) fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

/// Expand a leading `~/` to the home directory.
pub fn expand_tilde(p: &str) -> PathBuf {
    if p == "~" {
        home()
    } else if let Some(rest) = p.strip_prefix("~/") {
        tidy(home().join(rest))
    } else {
        tidy(PathBuf::from(p))
    }
}

/// Write a path back with `~/` when it lives under home, so the file stays
/// readable and portable between accounts.
pub fn contract_tilde(p: &Path) -> String {
    let h = home();
    match p.strip_prefix(&h) {
        Ok(rest) if !rest.as_os_str().is_empty() => format!("~/{}", text(rest)),
        Ok(_) => "~".into(),
        Err(_) => text(p),
    }
}

/// A path as the config has it: parted by "/" everywhere, since a "\\" means
/// something else in TOML.
fn text(p: &Path) -> String {
    String::from_utf8_lossy(&path_bytes(p)).into_owned()
}
