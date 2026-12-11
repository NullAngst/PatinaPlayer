//! The version the app reports, and the names it goes by on the network.
//! Worked out at build time by build.rs: the release tag, else `git
//! describe`, else Cargo.toml's version.

/// The project's page. A macro so `concat!` can take it.
macro_rules! repo_url {
    () => {
        "https://github.com/NullAngst/PatinaPlayer"
    };
}

/// This build's version, like 4.4.0, with no leading v.
pub const VERSION: &str = env!("PATINA_VERSION");

/// The project's page, for About and for services that want a contact.
pub const REPO_URL: &str = repo_url!();

/// The User-Agent every HTTP request goes out with.
pub const USER_AGENT: &str = concat!("PatinaPlayer/", env!("PATINA_VERSION"));

/// The User-Agent with a contact, which MusicBrainz and LRCLIB ask for.
pub const USER_AGENT_CONTACT: &str = concat!(
    "PatinaPlayer/",
    env!("PATINA_VERSION"),
    " ( ",
    repo_url!(),
    " )"
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_has_no_leading_v() {
        assert!(!VERSION.is_empty());
        assert!(!VERSION.starts_with(['v', 'V']));
        assert!(USER_AGENT.ends_with(VERSION));
        assert!(USER_AGENT_CONTACT.contains(REPO_URL));
    }
}
