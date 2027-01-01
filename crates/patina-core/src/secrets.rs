//! Server passwords and API keys, kept out of config.toml.
//!
//! They go in the desktop keyring through the freedesktop Secret Service
//! API, which KWallet speaks on Plasma 6 and GNOME Keyring speaks
//! everywhere else. With no keyring that works (a TTY, the TUI over SSH),
//! they go in `~/.config/patinaplayer/secrets.toml`, readable only by you,
//! and the caller is told so it can say where they went.
//!
//! A system with a store of its own puts that in place of the keyring
//! ([`crate::system`]).

#[cfg(unix)]
mod secret_service;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::locks::LockExt;
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    #[error("keyring: {0}")]
    Keyring(String),
    #[error("keyring: unlocking was cancelled")]
    Dismissed,
    #[error("{path}: {msg}")]
    File { path: PathBuf, msg: String },
}

pub type Result<T> = std::result::Result<T, SecretError>;

/// Where a secret ended up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stored {
    Keyring,
    /// No keyring took it, so it's in this file.
    File(PathBuf),
    /// Nothing to keep: the server has no login.
    NotNeeded,
}

/// The system's own store for passwords. One that's there but doesn't work
/// says so with [`SecretError::Keyring`], and the file takes over.
pub trait Keyring: Send + Sync {
    fn get(&self, server: &str, user: &str) -> Result<Option<String>>;
    /// Replaces an older one for the same server and user.
    fn set(&self, server: &str, user: &str, secret: &str) -> Result<()>;
    fn delete(&self, server: &str, user: &str) -> Result<()>;
}

/// Held while the file is read, changed and written. Each server has a
/// thread of its own that can save here, and of two at once the last would
/// undo the other.
static FILE: Mutex<()> = Mutex::new(());

/// The secrets store: the keyring when there is one, the file otherwise.
pub struct Secrets {
    keyring: Option<Box<dyn Keyring>>,
    file: PathBuf,
}

#[derive(Serialize, Deserialize, Default)]
struct SecretsFile {
    #[serde(default)]
    secret: Vec<FileEntry>,
}

#[derive(Serialize, Deserialize, Clone)]
struct FileEntry {
    server: String,
    user: String,
    secret: String,
}

impl Secrets {
    /// The default place: the session's keyring, and
    /// `~/.config/patinaplayer/secrets.toml` as the fallback.
    pub fn open() -> Self {
        let file = crate::config::config_dir().join("secrets.toml");
        if let Some(store) = crate::system::get().passwords {
            return Self {
                keyring: Some(store()),
                file,
            };
        }
        #[cfg(unix)]
        let keyring = zbus::blocking::Connection::session().ok();
        #[cfg(not(unix))]
        let keyring = None;
        Self::with(keyring, file)
    }

    /// A given bus (None for no keyring) and fallback file. For tests.
    #[cfg(unix)]
    pub fn with(bus: Option<zbus::blocking::Connection>, file: PathBuf) -> Self {
        let keyring = bus
            .and_then(secret_service::SecretService::on)
            .map(|k| Box::new(k) as Box<dyn Keyring>);
        Self { keyring, file }
    }

    /// Only the file: there's no bus here.
    #[cfg(not(unix))]
    pub fn with(_no_bus: Option<std::convert::Infallible>, file: PathBuf) -> Self {
        Self {
            keyring: None,
            file,
        }
    }

    /// True when a keyring answered.
    pub fn has_keyring(&self) -> bool {
        self.keyring.is_some()
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The secret for this server and user, if one was saved. The file
    /// first: one saved while the keyring was away or didn't work is newer
    /// than what the keyring has, since saving there takes it out of here.
    pub fn get(&self, server: &str, user: &str) -> Result<Option<String>> {
        let in_file = read_file(&self.file).map(|f| {
            let mut all = f.secret.into_iter();
            let own = all.find(|e| e.server == server && e.user == user);
            own.map(|e| e.secret)
        });
        match (&self.keyring, in_file) {
            (_, Ok(Some(s))) => Ok(Some(s)),
            (None, r) => r,
            // A file that can't be read is no reason not to ask the keyring.
            (Some(c), r) => match c.get(server, user)? {
                Some(s) => Ok(Some(s)),
                None => r,
            },
        }
    }

    /// Save a secret, replacing any older one for the same server and user.
    pub fn set(&self, server: &str, user: &str, secret: &str) -> Result<Stored> {
        match self.keyring.as_ref().map(|c| c.set(server, user, secret)) {
            Some(Ok(())) => {
                // A copy left in the file from a keyring-less day would win
                // over this one, and leak something; take it out.
                remove_from_file(&self.file, server, user)?;
                return Ok(Stored::Keyring);
            }
            // It's there but doesn't work: over SSH, say, where nobody can
            // unlock it.
            Some(Err(SecretError::Keyring(e))) => {
                log::warn!(
                    "the keyring doesn't work, using {}: {e}",
                    self.file.display()
                );
            }
            // Somebody was asked, and would rather not.
            Some(Err(e)) => return Err(e),
            None => {}
        }
        let _one_at_a_time = FILE.locked();
        let mut f = read_file(&self.file)?;
        f.secret.retain(|e| !(e.server == server && e.user == user));
        f.secret.push(FileEntry {
            server: server.into(),
            user: user.into(),
            secret: secret.into(),
        });
        write_file(&self.file, &f)?;
        Ok(Stored::File(self.file.clone()))
    }

    /// Forget a secret, wherever it was.
    pub fn delete(&self, server: &str, user: &str) -> Result<()> {
        // Out of both, whichever of them works.
        let from_file = remove_from_file(&self.file, server, user);
        if let Some(c) = &self.keyring {
            c.delete(server, user)?;
        }
        from_file
    }
}

fn read_file(path: &Path) -> Result<SecretsFile> {
    match std::fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).map_err(|e| SecretError::File {
            path: path.to_path_buf(),
            msg: e.to_string(),
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(SecretsFile::default()),
        Err(e) => Err(SecretError::File {
            path: path.to_path_buf(),
            msg: e.to_string(),
        }),
    }
}

fn write_file(path: &Path, f: &SecretsFile) -> Result<()> {
    let err = |e: std::io::Error| SecretError::File {
        path: path.to_path_buf(),
        msg: e.to_string(),
    };
    let body = toml::to_string(f).map_err(|e| SecretError::File {
        path: path.to_path_buf(),
        msg: e.to_string(),
    })?;
    let text = format!(
        "# Server passwords and API keys PatinaPlayer saved here because no\n\
         # keyring took them. Only you can read this file. Delete an entry\n\
         # and the app asks for that password again.\n\n{body}"
    );
    // 0600 from the moment it exists, so it's never readable by anyone
    // else, and replaced whole.
    crate::atomic_write::write_private(path, text).map_err(err)
}

fn remove_from_file(path: &Path, server: &str, user: &str) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let _one_at_a_time = FILE.locked();
    let mut f = read_file(path)?;
    let before = f.secret.len();
    f.secret.retain(|e| !(e.server == server && e.user == user));
    if f.secret.len() != before {
        write_file(path, &f)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_saved_at_once_are_all_kept() {
        let d = tempfile::tempdir().unwrap();
        let s = Secrets::with(None, d.path().join("secrets.toml"));
        std::thread::scope(|t| {
            for n in 0..16 {
                let s = &s;
                t.spawn(move || s.set(&format!("http://s{n}"), "me", "pw").unwrap());
            }
        });
        for n in 0..16 {
            let got = s.get(&format!("http://s{n}"), "me").unwrap();
            assert_eq!(got.as_deref(), Some("pw"), "server {n}");
        }
    }

    #[test]
    fn file_fallback_is_private_and_replaces() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("secrets.toml");
        let s = Secrets::with(None, path.clone());
        assert!(!s.has_keyring());
        assert_eq!(s.get("https://a", "me").unwrap(), None);
        assert_eq!(
            s.set("https://a", "me", "one").unwrap(),
            Stored::File(path.clone())
        );
        s.set("https://a", "me", "two").unwrap();
        s.set("https://b", "me", "three").unwrap();
        assert_eq!(s.get("https://a", "me").unwrap().as_deref(), Some("two"));
        assert_eq!(s.get("https://b", "me").unwrap().as_deref(), Some("three"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        s.delete("https://a", "me").unwrap();
        assert_eq!(s.get("https://a", "me").unwrap(), None);
        assert!(std::fs::read_to_string(&path).unwrap().contains("Only you"));
    }
}
