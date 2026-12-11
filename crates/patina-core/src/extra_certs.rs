//! Certificate authorities trusted on top of the system's: your own CA
//! from a PEM file (Settings, Connections), and on Android, optionally,
//! the certificates installed on the phone in Android's settings, which
//! apps don't trust unless they choose to.
//!
//! Set once at start, before any HTTP client or stream is made: see
//! [`apply`]. [`crate::net`] adds them to both reqwest's trust and the CA
//! file FFmpeg gets.

use std::path::Path;
use std::sync::{OnceLock, RwLock};

use crate::locks::RwLockExt;

/// The extra CAs, one PEM block each.
static BLOCKS: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Where the phone's own installed certificates come from: Java, on
/// Android. Set by the Android glue; nothing elsewhere.
static PHONE_SOURCE: OnceLock<fn() -> Option<String>> = OnceLock::new();

const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const END: &str = "-----END CERTIFICATE-----";

/// Every certificate block in a PEM text, in order.
pub fn pem_blocks(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(b) = rest.find(BEGIN) {
        let Some(e) = rest[b..].find(END) else { break };
        out.push(rest[b..b + e + END.len()].to_string());
        rest = &rest[b + e + END.len()..];
    }
    out
}

/// Read a PEM file's certificates, checking each one parses.
pub fn read_file(path: &Path) -> Result<Vec<String>, String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("Can't read {}: {e}", path.display()))?;
    let blocks = pem_blocks(&text);
    if blocks.is_empty() {
        return Err(format!("{} has no certificate in it", path.display()));
    }
    for b in &blocks {
        reqwest::Certificate::from_pem(b.as_bytes())
            .map_err(|e| format!("A certificate in {} doesn't read: {e}", path.display()))?;
    }
    Ok(blocks)
}

/// The Android glue says where the phone's installed certificates come
/// from.
pub fn set_phone_source(f: fn() -> Option<String>) {
    let _ = PHONE_SOURCE.set(f);
}

/// True where there are phone-installed certificates to trust at all.
pub fn phone_supported() -> bool {
    PHONE_SOURCE.get().is_some()
}

/// Take up what the config asks for. Returns what went wrong, for the
/// window to say; what did load is trusted either way.
pub fn apply(cfg: &crate::config::NetworkConfig) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut errors = Vec::new();
    if let Some(p) = &cfg.ca_file {
        match read_file(p) {
            Ok(b) => {
                log::info!("trusting {} certificate(s) from {}", b.len(), p.display());
                blocks.extend(b);
            }
            Err(e) => errors.push(e),
        }
    }
    if cfg.trust_phone_certs
        && let Some(src) = PHONE_SOURCE.get()
    {
        let b = src().map(|t| pem_blocks(&t)).unwrap_or_default();
        log::info!("trusting {} certificate(s) installed on the phone", b.len());
        blocks.extend(b);
    }
    *BLOCKS.write_locked() = blocks;
    errors
}

/// The extra CAs as PEM blocks.
pub fn blocks() -> Vec<String> {
    BLOCKS.read_locked().clone()
}

/// The extra CAs, for reqwest.
pub fn certificates() -> Vec<reqwest::Certificate> {
    BLOCKS
        .read_locked()
        .iter()
        .filter_map(|b| reqwest::Certificate::from_pem(b.as_bytes()).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_blocks_among_other_text() {
        let text =
            format!("Subject: x\n{BEGIN}\nAAAA\n{END}\nmore\n{BEGIN}\nBBBB\n{END}\n{BEGIN}\ncut");
        let b = pem_blocks(&text);
        assert_eq!(b.len(), 2);
        assert!(b[0].contains("AAAA") && b[1].contains("BBBB"));
    }

    #[test]
    fn a_file_without_certificates_says_so() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("ca.pem");
        std::fs::write(&p, "nothing").unwrap();
        assert!(read_file(&p).unwrap_err().contains("no certificate"));
        assert!(read_file(&d.path().join("missing.pem")).is_err());
    }
}
