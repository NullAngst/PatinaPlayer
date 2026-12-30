//! The file as it's written, before it's checked: every field optional,
//! unknown ones refused.

use super::*;

// Raw serde shapes. Everything optional, so a half-written file still
// loads and falls back to defaults for what it leaves out.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawConfig {
    pub(super) library: Option<RawLibrary>,
    pub(super) output: Option<RawOutput>,
    pub(super) playback: Option<RawPlayback>,
    pub(super) radio: Option<RawRadio>,
    pub(super) podcasts: Option<RawPodcasts>,
    pub(super) appearance: Option<RawAppearance>,
    pub(super) server: Option<Vec<RawServer>>,
    pub(super) cache: Option<RawCache>,
    pub(super) mixes: Option<RawMixes>,
    pub(super) lastfm: Option<RawLastFm>,
    pub(super) listenbrainz: Option<RawListenBrainz>,
    pub(super) leveling: Option<RawLeveling>,
    pub(super) eq: Option<toml::Value>,
    pub(super) amp: Option<toml::Value>,
    pub(super) limiter: Option<RawLimiter>,
    pub(super) lyrics: Option<RawLyrics>,
    pub(super) channel: Option<RawChannel>,
    pub(super) desktop: Option<RawDesktop>,
    pub(super) ipod: Option<RawIpod>,
    pub(super) cast: Option<RawCast>,
    pub(super) output_on: Option<output_on::RawOutputOn>,
    pub(super) remote: Option<RawRemote>,
    pub(super) network: Option<RawNetwork>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawNetwork {
    pub(super) ca_file: Option<String>,
    pub(super) trust_phone_certs: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawCast {
    pub(super) snapcast: Option<String>,
    #[serde(default)]
    pub(super) player: Vec<known_devices::RawDevice>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawRemote {
    pub(super) enabled: Option<bool>,
    pub(super) play_here: Option<bool>,
    pub(super) name: Option<String>,
    pub(super) port: Option<u16>,
    pub(super) code: Option<String>,
    pub(super) stream_to_controller: Option<bool>,
    pub(super) pause_when_controlling: Option<bool>,
    pub(super) control_on_start: Option<String>,
    #[serde(default)]
    pub(super) player: Vec<RawPlayer>,
    /// The one player there was room for before that list.
    pub(super) control: Option<String>,
    pub(super) control_code: Option<String>,
    pub(super) control_name: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawPlayer {
    #[serde(default)]
    pub(super) name: String,
    pub(super) addr: String,
    #[serde(default)]
    pub(super) code: String,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawIpod {
    pub(super) target: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawChannel {
    pub(super) on: Option<bool>,
    pub(super) mono: Option<bool>,
    pub(super) width: Option<u32>,
    pub(super) crossfeed: Option<String>,
    pub(super) balance: Option<i32>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawDesktop {
    pub(super) tray: Option<bool>,
    pub(super) close_to_tray: Option<bool>,
    pub(super) menu_entry: Option<bool>,
    /// "auto" (Wayland when there is one) or "x11".
    pub(super) display: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawLyrics {
    pub(super) online: Option<bool>,
    pub(super) center: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawLimiter {
    pub(super) on: Option<bool>,
    pub(super) ceiling_db: Option<f64>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawLeveling {
    pub(super) mode: Option<String>,
    pub(super) target_lufs: Option<f64>,
    pub(super) fallback_db: Option<f64>,
    pub(super) clip_guard: Option<bool>,
    pub(super) live_music: Option<bool>,
    pub(super) live_radio: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawMixes {
    pub(super) genre_match: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawLastFm {
    pub(super) api_key: Option<String>,
    pub(super) api_secret: Option<String>,
    pub(super) user: Option<String>,
    pub(super) scrobble: Option<bool>,
    pub(super) scrobble_radio: Option<bool>,
    pub(super) love_stars: Option<bool>,
    pub(super) servers: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawListenBrainz {
    pub(super) scrobble: Option<bool>,
    pub(super) user: Option<String>,
    pub(super) url: Option<String>,
    pub(super) servers: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawCache {
    pub(super) size_mb: Option<u64>,
    pub(super) prefetch: Option<String>,
    pub(super) prefetch_mb: Option<u64>,
    pub(super) prefetch_tracks: Option<u32>,
    pub(super) pause_on_metered: Option<bool>,
    pub(super) format: Option<String>,
    pub(super) bitrate: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawServer {
    pub(super) name: String,
    pub(super) url: String,
    #[serde(default)]
    pub(super) user: String,
    pub(super) kind: Option<String>,
    pub(super) stream: Option<String>,
    pub(super) bitrate: Option<u32>,
    pub(super) udn: Option<String>,
    /// Plex Pass features for a Plex server.
    pub(super) plex_pass: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawAppearance {
    pub(super) layout: Option<String>,
    pub(super) mini_player: Option<String>,
    pub(super) theme: Option<String>,
    pub(super) sidebar_landscape: Option<String>,
    pub(super) sidebar_portrait: Option<String>,
    pub(super) backdrop: Option<String>,
    pub(super) backdrop_strength: Option<i64>,
    pub(super) cover_accent: Option<bool>,
    pub(super) minimal: Option<bool>,
    pub(super) visualizer: Option<String>,
    pub(super) minimal_driving: Option<bool>,
    pub(super) sidebar_folded: Option<Vec<String>>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawRadio {
    pub(super) station: Option<Vec<RawStation>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawStation {
    pub(super) name: String,
    pub(super) url: String,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawPodcasts {
    pub(super) feeds: Option<Vec<String>>,
    pub(super) speed: Option<f64>,
    pub(super) trim_silence: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawLibrary {
    pub(super) folders: Option<Vec<String>>,
    pub(super) leave_out: Option<Vec<String>>,
    pub(super) watch: Option<bool>,
    pub(super) scope: Option<String>,
    pub(super) source_order: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawOutput {
    pub(super) backend: Option<String>,
    pub(super) device: Option<String>,
    pub(super) buffer_ms: Option<u32>,
    pub(super) bit_perfect: Option<String>,
    pub(super) bit_perfect_device: Option<String>,
    pub(super) rate: Option<RawRate>,
    pub(super) resampler: Option<String>,
    pub(super) format: Option<String>,
    pub(super) dither: Option<bool>,
    pub(super) crossfade_ms: Option<u32>,
}

/// `rate = "match"` or `rate = 48000`.
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum RawRate {
    Hz(u32),
    Word(String),
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct RawPlayback {
    pub(super) volume: Option<u8>,
    pub(super) fade_ms: Option<u32>,
}
