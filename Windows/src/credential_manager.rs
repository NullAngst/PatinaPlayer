//! Saved passwords, in Windows' Credential Manager. They're encrypted there
//! for your Windows account, and listed under Generic Credentials as
//! "PatinaPlayer: <user> on <server>".

use keyring::{Entry, Error};
use patina_core::secrets::{Keyring, Result, SecretError};

pub fn store() -> Box<dyn Keyring> {
    Box::new(CredentialManager)
}

struct CredentialManager;

fn entry(server: &str, user: &str) -> Result<Entry> {
    let name = format!("PatinaPlayer: {user} on {server}");
    Entry::new_with_target(
        &name,
        "PatinaPlayer",
        if user.is_empty() { "-" } else { user },
    )
    .map_err(failed)
}

/// The file takes over after one of these. That's also where what's too
/// long goes: an entry holds 2,560 bytes.
fn failed(e: Error) -> SecretError {
    SecretError::Keyring(e.to_string())
}

impl Keyring for CredentialManager {
    fn get(&self, server: &str, user: &str) -> Result<Option<String>> {
        match entry(server, user)?.get_secret() {
            Ok(b) => String::from_utf8(b)
                .map(Some)
                .map_err(|_| SecretError::Keyring("what's saved there isn't text".into())),
            Err(Error::NoEntry) => Ok(None),
            Err(e) => Err(failed(e)),
        }
    }

    /// As bytes: as a password it would take twice the room.
    fn set(&self, server: &str, user: &str, secret: &str) -> Result<()> {
        entry(server, user)?
            .set_secret(secret.as_bytes())
            .map_err(failed)
    }

    fn delete(&self, server: &str, user: &str) -> Result<()> {
        match entry(server, user)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(e) => Err(failed(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_kept_changed_and_forgotten() {
        let s = store();
        let server = format!("http://test-{}.example", std::process::id());
        assert_eq!(s.get(&server, "me").unwrap(), None);
        s.set(&server, "me", "pässword").unwrap();
        s.set(&server, "you", "other").unwrap();
        assert_eq!(s.get(&server, "me").unwrap().as_deref(), Some("pässword"));
        s.set(&server, "me", "new").unwrap();
        assert_eq!(s.get(&server, "me").unwrap().as_deref(), Some("new"));
        // An API key has no user.
        s.set(&server, "", "key").unwrap();
        assert_eq!(s.get(&server, "").unwrap().as_deref(), Some("key"));
        for u in ["me", "you", ""] {
            s.delete(&server, u).unwrap();
            assert_eq!(s.get(&server, u).unwrap(), None);
        }
        // Forgetting what isn't there is fine.
        s.delete(&server, "me").unwrap();
    }

    #[test]
    fn a_login_as_long_as_plexs_fits_and_a_longer_one_says_so() {
        let s = store();
        let server = format!("http://long-{}.example", std::process::id());
        let long = "x".repeat(2400);
        s.set(&server, "me", &long).unwrap();
        assert_eq!(s.get(&server, "me").unwrap(), Some(long));
        s.delete(&server, "me").unwrap();
        let too_long = s.set(&server, "me", &"x".repeat(3000));
        assert!(matches!(too_long, Err(SecretError::Keyring(_))));
    }
}
