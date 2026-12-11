//! Where things live: the config, data and cache folders, and `~/`
//! in paths.

use super::*;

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
    dirs::data_dir()
        .unwrap_or_else(|| home().join(".local/share"))
        .join(APP_DIR)
}

/// `~/.cache/patinaplayer`
pub fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| home().join(".cache"))
        .join(APP_DIR)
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
        home().join(rest)
    } else {
        PathBuf::from(p)
    }
}

/// Write a path back with `~/` when it lives under home, so the file stays
/// readable and portable between accounts.
pub fn contract_tilde(p: &Path) -> String {
    let h = home();
    match p.strip_prefix(&h) {
        Ok(rest) if !rest.as_os_str().is_empty() => format!("~/{}", rest.display()),
        Ok(_) => "~".into(),
        Err(_) => p.display().to_string(),
    }
}
