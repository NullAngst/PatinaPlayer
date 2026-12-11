//! The [lastfm] and [listenbrainz] sections.

use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastFmConfig {
    /// Your own API key, in place of the built-in one (if this build has
    /// one). Free from last.fm/api/account/create.
    pub api_key: String,
    /// Its shared secret, which scrobbling signs with.
    pub api_secret: String,
    /// The Last.fm user linked. The session key is in the keyring.
    pub user: String,
    /// Scrobble at all. Linking turns it on.
    pub scrobble: bool,
    /// Scrobble radio from the stream's song titles. Station metadata is
    /// often junk, so off by default.
    pub scrobble_radio: bool,
    /// Love also stars the song on its server.
    pub love_stars: bool,
    /// Per server: who tells Last.fm about its songs.
    pub servers: std::collections::BTreeMap<String, ScrobbleMode>,
}

impl Default for LastFmConfig {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            api_secret: String::new(),
            user: String::new(),
            scrobble: true,
            scrobble_radio: false,
            love_stars: false,
            servers: Default::default(),
        }
    }
}

impl LastFmConfig {
    pub fn mode(&self, server: &str) -> ScrobbleMode {
        self.servers.get(server).copied().unwrap_or_default()
    }
}

/// ListenBrainz. The token is in the keyring; this is the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListenBrainzConfig {
    /// Send listens at all. Saving a token turns it on.
    pub scrobble: bool,
    /// The account the token belongs to. Settings fills it in.
    pub user: String,
    /// Another server with the same API, like a self-hosted ListenBrainz
    /// or Maloja. Empty is the public api.listenbrainz.org.
    pub url: String,
    /// Per server: who tells ListenBrainz about its songs.
    pub servers: std::collections::BTreeMap<String, ScrobbleMode>,
}

impl Default for ListenBrainzConfig {
    fn default() -> Self {
        Self {
            scrobble: true,
            user: String::new(),
            url: String::new(),
            servers: Default::default(),
        }
    }
}

impl ListenBrainzConfig {
    pub fn mode(&self, server: &str) -> ScrobbleMode {
        self.servers.get(server).copied().unwrap_or_default()
    }
}

/// Who scrobbles a server's songs. Navidrome and others can pass plays on
/// to Last.fm themselves when the player reports them; if both do it,
/// every play counts twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScrobbleMode {
    /// The app scrobbles; the server isn't told (unless Last.fm isn't
    /// linked here, when nothing can double up).
    #[default]
    App,
    /// The server is told, and passes it on if it's set up to.
    Server,
    /// Both. Counts twice if the server also scrobbles.
    Both,
}

impl ScrobbleMode {
    pub const ALL: [ScrobbleMode; 3] =
        [ScrobbleMode::App, ScrobbleMode::Server, ScrobbleMode::Both];

    pub fn as_str(self) -> &'static str {
        match self {
            ScrobbleMode::App => "app",
            ScrobbleMode::Server => "server",
            ScrobbleMode::Both => "both",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ScrobbleMode::App => "This app scrobbles",
            ScrobbleMode::Server => "The server scrobbles",
            ScrobbleMode::Both => "Both (may count twice)",
        }
    }
}

impl std::str::FromStr for ScrobbleMode {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        ScrobbleMode::ALL
            .into_iter()
            .find(|m| m.as_str().eq_ignore_ascii_case(s.trim()))
            .ok_or_else(|| format!("unknown \"{s}\" (app, server, both)"))
    }
}
