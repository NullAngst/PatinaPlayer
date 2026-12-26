//! The PIN: six numbers, easy to type with a TV remote. Guessing it runs
//! into the limit on wrong ones ([`patina_core::control`]'s door).

use std::path::{Path, PathBuf};

use patina_core::random::digits;

const LENGTH: usize = 6;

pub struct Pin {
    file: PathBuf,
    now: String,
}

impl Pin {
    /// The one kept in `dir`, or a new one the first time.
    pub fn open(dir: &Path) -> Self {
        let file = dir.join("pin");
        let kept = std::fs::read_to_string(&file).unwrap_or_default();
        let kept = kept.trim();
        if is_one(kept) {
            return Self {
                file,
                now: kept.into(),
            };
        }
        let mut p = Self {
            file,
            now: String::new(),
        };
        p.set(&digits(LENGTH));
        p
    }

    pub fn now(&self) -> &str {
        &self.now
    }

    /// Use `pin` from now on. False if it isn't one.
    pub fn set(&mut self, pin: &str) -> bool {
        if !is_one(pin) {
            return false;
        }
        self.now = pin.into();
        if let Err(e) = patina_core::atomic_write::write(&self.file, pin) {
            log::warn!("can't keep the PIN: {e}");
        }
        true
    }

    pub fn make_up(&mut self) {
        let new = digits(LENGTH);
        self.set(&new);
    }
}

fn is_one(s: &str) -> bool {
    s.len() == LENGTH && s.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_kept() {
        let dir = std::env::temp_dir().join(format!("patina-tv-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Pin::open(&dir);
        assert!(is_one(p.now()));
        assert_eq!(Pin::open(&dir).now(), p.now());
        assert!(p.set("004217"));
        assert!(!p.set("12345") && !p.set("12345a"));
        assert_eq!(Pin::open(&dir).now(), "004217");
        std::fs::remove_dir_all(&dir).ok();
    }
}
