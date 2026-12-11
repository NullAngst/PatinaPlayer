//! Settings file and the standard places PatinaPlayer keeps things.
//!
//! The config is plain TOML at `~/.config/patinaplayer/config.toml`. It is
//! read with serde and edited with toml_edit, so a change made by the app
//! (adding a library folder, say) keeps your comments and layout.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::audio::output::{Backend, BitPerfect, OutputConfig};
use crate::cache::{CacheConfig, PrefetchMode};
use crate::remote::{ServerConfig, ServerKind, StreamFormat};

/// The biggest cache Settings offers: a terabyte.
pub const MAX_CACHE_MB: u64 = 1024 * 1024;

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

fn home() -> PathBuf {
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

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub library: LibraryConfig,
    pub output: OutputConfig,
    pub playback: PlaybackConfig,
    /// Your own radio stations, in the order you listed them.
    pub stations: Vec<Station>,
    pub podcasts: PodcastConfig,
    pub appearance: AppearanceConfig,
    /// Music servers, in the order they show. Passwords are in the keyring.
    pub servers: Vec<ServerConfig>,
    /// The track cache, prefetch and offline downloads.
    pub cache: CacheConfig,
    pub mixes: MixConfig,
    pub lastfm: LastFmConfig,
    pub listenbrainz: ListenBrainzConfig,
    pub leveling: crate::level::LevelConfig,
    /// The EQ, and which output device gets which preset.
    pub eq: crate::eq::EqConfig,
    /// The amp stack, and which output device gets which preset.
    pub amp: crate::amp::AmpConfig,
    pub limiter: LimiterConfig,
    pub lyrics: LyricsConfig,
    pub channel: ChannelConfig,
    pub desktop: DesktopConfig,
    pub ipod: IpodConfig,
    pub cast: CastConfig,
    pub remote: RemoteConfig,
    pub network: NetworkConfig,
}

/// HTTPS trust beyond the system's: see [`crate::extra_certs`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetworkConfig {
    /// A PEM file of CAs to trust too: your own, for a homelab server.
    pub ca_file: Option<PathBuf>,
    /// Android: trust the certificates installed in Android's settings.
    pub trust_phone_certs: bool,
}

/// Playing on another device.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CastConfig {
    /// A snapserver typed in, "host" or "host:port". Ones that announce
    /// themselves on the network are found without it.
    pub snapcast: Option<String>,
}

/// Remote control, both ways: other players controlling this one, and
/// this one controlling another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteConfig {
    /// Let other players on the network control this one.
    pub enabled: bool,
    pub port: u16,
    /// What they have to give. Made up when it's first turned on.
    pub code: String,
    /// The player this one controlled last, "host:port", and its code.
    pub control: Option<String>,
    pub control_code: String,
}

/// Where the remote control listens unless told otherwise.
pub const REMOTE_PORT: u16 = 7373;

impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: REMOTE_PORT,
            code: String::new(),
            control: None,
            control_code: String::new(),
        }
    }
}

/// Sending songs to an iPod.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IpodConfig {
    /// What songs the iPod can't play are converted to.
    pub target: crate::ipod::Target,
}

/// Channel tools: mono, width, crossfeed, balance. Off until turned on.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelConfig {
    pub on: bool,
    pub mono: bool,
    /// Stereo width in percent: 0 is mono, 100 untouched, 200 the widest.
    pub width: u32,
    pub crossfeed: crate::dsp::channel::Crossfeed,
    /// -100 (left only) to 100 (right only).
    pub balance: i32,
}

impl Default for ChannelConfig {
    fn default() -> Self {
        Self {
            on: false,
            mono: false,
            width: 100,
            crossfeed: crate::dsp::channel::Crossfeed::Off,
            balance: 0,
        }
    }
}

impl ChannelConfig {
    pub fn params(&self) -> crate::dsp::channel::ChannelParams {
        crate::dsp::channel::ChannelParams {
            on: self.on,
            mono: self.mono,
            width: self.width.min(200) as f64 / 100.0,
            crossfeed: self.crossfeed,
            balance: self.balance.clamp(-100, 100) as f64 / 100.0,
        }
    }
}

/// The desktop app's tray icon.
#[derive(Debug, Clone, PartialEq)]
pub struct DesktopConfig {
    /// Show an icon in the system tray.
    pub tray: bool,
    /// Closing the window hides it to the tray and keeps playing.
    pub close_to_tray: bool,
    /// Open the window through X11 (XWayland, on a Wayland desktop)
    /// instead of Wayland. Read when the app starts.
    pub x11: bool,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            tray: true,
            close_to_tray: true,
            x11: false,
        }
    }
}

/// Where lyrics may be looked up, and how they're shown.
#[derive(Debug, Clone, PartialEq)]
pub struct LyricsConfig {
    /// Ask LRCLIB, online, when the song, its folder and its server have
    /// none. Off until you turn it on.
    pub online: bool,
    /// Synced lyrics keep the playing line in the middle of the panel and
    /// dim the rest. Off: the old way, from a couple of lines before the
    /// playing one, at the top.
    pub center: bool,
}

impl Default for LyricsConfig {
    fn default() -> Self {
        LyricsConfig {
            online: false,
            center: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LimiterConfig {
    pub on: bool,
    /// dBTP, -6 to 0.
    pub ceiling_db: f64,
}

impl Default for LimiterConfig {
    fn default() -> Self {
        Self {
            on: true,
            ceiling_db: -1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MixConfig {
    /// Genre mixes match each song's own genre tags instead of its
    /// album's.
    pub by_track: bool,
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppearanceConfig {
    pub theme: Theme,
    /// The GUI's sidebar with the window wider than it's tall.
    pub sidebar_landscape: SidebarMode,
    /// And taller than it's wide.
    pub sidebar_portrait: SidebarMode,
    /// A blurred wash of the playing song's cover behind the window.
    pub backdrop: Backdrop,
    /// How strong it is, 10 to 100 percent.
    pub backdrop_strength: u8,
    /// Color the transport and Now Playing with the cover's own color.
    pub cover_accent: bool,
    /// Leave the technical readouts out: the bottom bar's limiter, EQ,
    /// amp, gain and format badges, and Now Playing's format, output and
    /// sound chain.
    pub minimal: bool,
    /// What Now Playing draws over the cover.
    pub visualizer: Visualizer,
    /// Minimal UX on its own while the phone is in car mode (Android Auto
    /// or a driving mode).
    pub minimal_driving: bool,
    /// The sidebar's groups folded to their heading ("Sources", "Play
    /// on"), in the window. None until one is folded or opened: then the
    /// window folds them once the library has somewhere to play from.
    pub sidebar_folded: Option<Vec<String>>,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            sidebar_landscape: SidebarMode::default(),
            sidebar_portrait: SidebarMode::default(),
            backdrop: Backdrop::default(),
            backdrop_strength: BACKDROP_STRENGTH,
            cover_accent: false,
            minimal: false,
            visualizer: Visualizer::Off,
            minimal_driving: true,
            sidebar_folded: None,
        }
    }
}

/// Where the GUI draws the blurred cover of the song playing, over the
/// theme's own colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Backdrop {
    #[default]
    Off,
    /// Behind Now Playing.
    NowPlaying,
    /// Behind the views too.
    Everywhere,
}

impl Backdrop {
    pub const ALL: [Backdrop; 3] = [Backdrop::Off, Backdrop::NowPlaying, Backdrop::Everywhere];

    pub fn as_str(self) -> &'static str {
        match self {
            Backdrop::Off => "off",
            Backdrop::NowPlaying => "now-playing",
            Backdrop::Everywhere => "everywhere",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Backdrop::Off => "Off",
            Backdrop::NowPlaying => "Now Playing",
            Backdrop::Everywhere => "Everywhere",
        }
    }

    /// The GUI's number for it.
    pub fn index(self) -> i32 {
        match self {
            Backdrop::Off => 0,
            Backdrop::NowPlaying => 1,
            Backdrop::Everywhere => 2,
        }
    }
}

impl std::str::FromStr for Backdrop {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let s = s.trim().replace('_', "-");
        Backdrop::ALL
            .into_iter()
            .find(|b| b.as_str().eq_ignore_ascii_case(&s))
            .ok_or_else(|| format!("unknown backdrop \"{s}\" (off, now-playing, everywhere)"))
    }
}

/// What Now Playing shows over its cover. Clicking the cover steps
/// through them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Visualizer {
    /// Just the cover.
    #[default]
    Off,
    /// Spectrum bars rising from the bottom.
    Bars,
    /// The same bars, mirrored about the middle.
    Mirror,
    /// The wave itself, like an oscilloscope.
    Scope,
    /// The spectrum as rays around a ring.
    Ring,
}

impl Visualizer {
    pub const ALL: [Visualizer; 5] = [
        Visualizer::Off,
        Visualizer::Bars,
        Visualizer::Mirror,
        Visualizer::Scope,
        Visualizer::Ring,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Visualizer::Off => "off",
            Visualizer::Bars => "bars",
            Visualizer::Mirror => "mirror",
            Visualizer::Scope => "scope",
            Visualizer::Ring => "ring",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Visualizer::Off => "Off (just the cover)",
            Visualizer::Bars => "Bars",
            Visualizer::Mirror => "Mirrored bars",
            Visualizer::Scope => "Oscilloscope",
            Visualizer::Ring => "Ring",
        }
    }

    /// The GUI's number for it.
    pub fn index(self) -> i32 {
        Visualizer::ALL.iter().position(|v| *v == self).unwrap_or(0) as i32
    }

    /// The next one, as a click on the cover steps.
    pub fn next(self) -> Visualizer {
        Visualizer::ALL[(self.index() as usize + 1) % Visualizer::ALL.len()]
    }
}

impl std::str::FromStr for Visualizer {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let s = s.trim();
        Visualizer::ALL
            .into_iter()
            .find(|v| v.as_str().eq_ignore_ascii_case(s))
            .ok_or_else(|| format!("unknown visualizer \"{s}\" (off, bars, mirror, scope, ring)"))
    }
}

/// The backdrop's strength when none is set.
pub const BACKDROP_STRENGTH: u8 = 60;

/// How the GUI's sidebar shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum SidebarMode {
    /// By the window's width: names when there's room, icons when not,
    /// and a drawer behind the menu button on a phone.
    #[default]
    Auto,
    /// Names, whatever the width (a drawer on a phone).
    Expanded,
    /// Icons only, whatever the width. A phone keeps them on screen
    /// instead of in a drawer.
    Folded,
}

impl SidebarMode {
    pub const ALL: [SidebarMode; 3] = [
        SidebarMode::Auto,
        SidebarMode::Expanded,
        SidebarMode::Folded,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SidebarMode::Auto => "auto",
            SidebarMode::Expanded => "expanded",
            SidebarMode::Folded => "folded",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SidebarMode::Auto => "By width",
            SidebarMode::Expanded => "Expanded",
            SidebarMode::Folded => "Folded to icons",
        }
    }

    /// The GUI's number for it.
    pub fn index(self) -> i32 {
        match self {
            SidebarMode::Auto => 0,
            SidebarMode::Expanded => 1,
            SidebarMode::Folded => 2,
        }
    }
}

impl std::str::FromStr for SidebarMode {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        SidebarMode::ALL
            .into_iter()
            .find(|m| m.as_str().eq_ignore_ascii_case(s.trim()))
            .ok_or_else(|| format!("unknown sidebar mode \"{s}\" (auto, expanded, folded)"))
    }
}

/// How both apps look. The TUI follows it as well as the GUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Theme {
    /// Dark verdigris and copper, Runout's palette.
    #[default]
    Runout,
    /// Pastel pink and cream, rounded, with Japanese labels.
    KawaiiLight,
    /// The same, on dreamy lavender.
    KawaiiDark,
    /// Plain light: white and grey, one blue accent.
    Light,
    /// Plain dark: charcoal grey, the same blue.
    Dark,
    /// True black, so an OLED screen switches those pixels off. Saves
    /// battery on phones and stops grey glow in a dark room.
    Oled,
    /// The system's own colors: Material You on Android 12 and later, in
    /// the phone's light or dark mode. Elsewhere (and on older Android),
    /// plain Dark.
    System,
}

impl Theme {
    pub const ALL: [Theme; 7] = [
        Theme::Runout,
        Theme::System,
        Theme::Light,
        Theme::Dark,
        Theme::Oled,
        Theme::KawaiiLight,
        Theme::KawaiiDark,
    ];

    /// As written in config.toml.
    pub fn as_str(self) -> &'static str {
        match self {
            Theme::Runout => "runout",
            Theme::KawaiiLight => "kawaii-light",
            Theme::KawaiiDark => "kawaii-dark",
            Theme::Light => "light",
            Theme::Dark => "dark",
            Theme::Oled => "oled",
            Theme::System => "system",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Theme::Runout => "Runout",
            Theme::KawaiiLight => "Kawaii Light",
            Theme::KawaiiDark => "Kawaii Dark",
            Theme::Light => "Light",
            Theme::Dark => "Dark",
            Theme::Oled => "OLED (true black)",
            Theme::System => "System (Material You)",
        }
    }

    /// The GUI's palette number.
    pub fn index(self) -> i32 {
        match self {
            Theme::Runout => 0,
            Theme::KawaiiLight => 1,
            Theme::KawaiiDark => 2,
            Theme::Light => 3,
            Theme::Dark => 4,
            Theme::Oled => 5,
            Theme::System => 6,
        }
    }

    pub fn is_kawaii(self) -> bool {
        matches!(self, Theme::KawaiiLight | Theme::KawaiiDark)
    }

    /// Dark text on a pale ground.
    pub fn is_light(self) -> bool {
        matches!(self, Theme::KawaiiLight | Theme::Light)
    }
}

impl std::str::FromStr for Theme {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        Theme::ALL
            .into_iter()
            .find(|t| t.as_str().eq_ignore_ascii_case(s.trim()))
            .ok_or_else(|| {
                format!(
                    "unknown theme \"{s}\" (runout, system, light, dark, oled, kawaii-light, kawaii-dark)"
                )
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Station {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PodcastConfig {
    pub feeds: Vec<String>,
    /// Speed with pitch kept, 0.5 to 3.
    pub speed: f64,
    pub trim_silence: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LibraryConfig {
    /// Local folder roots. Each one shows as its own source.
    pub folders: Vec<PathBuf>,
    /// Watch the folders for changes while running.
    pub watch: bool,
    /// Which source browsing shows: all of them, local, or one server.
    pub scope: crate::library::scope::Pick,
    /// Which source wins when more than one has an album: "local", a kind
    /// of server, or a server's name, first wins.
    pub source_order: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackConfig {
    /// Starting volume, 0 to 100.
    pub volume: u8,
    pub fade_ms: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            library: LibraryConfig {
                folders: Vec::new(),
                watch: true,
                scope: Default::default(),
                source_order: crate::library::scope::default_order(),
            },
            output: OutputConfig::default(),
            playback: PlaybackConfig {
                volume: 80,
                fade_ms: 100,
            },
            stations: Vec::new(),
            podcasts: PodcastConfig {
                feeds: Vec::new(),
                speed: 1.0,
                trim_silence: false,
            },
            appearance: AppearanceConfig::default(),
            servers: Vec::new(),
            cache: CacheConfig::default(),
            mixes: MixConfig::default(),
            lastfm: LastFmConfig::default(),
            listenbrainz: ListenBrainzConfig::default(),
            leveling: crate::level::LevelConfig::default(),
            eq: crate::eq::EqConfig::default(),
            amp: crate::amp::AmpConfig::default(),
            limiter: LimiterConfig::default(),
            lyrics: LyricsConfig::default(),
            channel: ChannelConfig::default(),
            desktop: DesktopConfig::default(),
            ipod: IpodConfig::default(),
            cast: CastConfig::default(),
            remote: RemoteConfig::default(),
            network: NetworkConfig::default(),
        }
    }
}

// Raw serde shapes. Everything optional, so a half-written file still
// loads and falls back to defaults for what it leaves out.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    library: Option<RawLibrary>,
    output: Option<RawOutput>,
    playback: Option<RawPlayback>,
    radio: Option<RawRadio>,
    podcasts: Option<RawPodcasts>,
    appearance: Option<RawAppearance>,
    server: Option<Vec<RawServer>>,
    cache: Option<RawCache>,
    mixes: Option<RawMixes>,
    lastfm: Option<RawLastFm>,
    listenbrainz: Option<RawListenBrainz>,
    leveling: Option<RawLeveling>,
    eq: Option<toml::Value>,
    amp: Option<toml::Value>,
    limiter: Option<RawLimiter>,
    lyrics: Option<RawLyrics>,
    channel: Option<RawChannel>,
    desktop: Option<RawDesktop>,
    ipod: Option<RawIpod>,
    cast: Option<RawCast>,
    remote: Option<RawRemote>,
    network: Option<RawNetwork>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawNetwork {
    ca_file: Option<String>,
    trust_phone_certs: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawCast {
    snapcast: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawRemote {
    enabled: Option<bool>,
    port: Option<u16>,
    code: Option<String>,
    control: Option<String>,
    control_code: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawIpod {
    target: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawChannel {
    on: Option<bool>,
    mono: Option<bool>,
    width: Option<u32>,
    crossfeed: Option<String>,
    balance: Option<i32>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawDesktop {
    tray: Option<bool>,
    close_to_tray: Option<bool>,
    /// "auto" (Wayland when there is one) or "x11".
    display: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawLyrics {
    online: Option<bool>,
    center: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawLimiter {
    on: Option<bool>,
    ceiling_db: Option<f64>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawLeveling {
    mode: Option<String>,
    target_lufs: Option<f64>,
    fallback_db: Option<f64>,
    clip_guard: Option<bool>,
    live_music: Option<bool>,
    live_radio: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawMixes {
    genre_match: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawLastFm {
    api_key: Option<String>,
    api_secret: Option<String>,
    user: Option<String>,
    scrobble: Option<bool>,
    scrobble_radio: Option<bool>,
    love_stars: Option<bool>,
    servers: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawListenBrainz {
    scrobble: Option<bool>,
    user: Option<String>,
    url: Option<String>,
    servers: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawCache {
    size_mb: Option<u64>,
    prefetch: Option<String>,
    prefetch_mb: Option<u64>,
    prefetch_tracks: Option<u32>,
    pause_on_metered: Option<bool>,
    format: Option<String>,
    bitrate: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawServer {
    name: String,
    url: String,
    #[serde(default)]
    user: String,
    kind: Option<String>,
    stream: Option<String>,
    bitrate: Option<u32>,
    udn: Option<String>,
    /// Plex Pass features for a Plex server.
    plex_pass: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawAppearance {
    theme: Option<String>,
    sidebar_landscape: Option<String>,
    sidebar_portrait: Option<String>,
    backdrop: Option<String>,
    backdrop_strength: Option<i64>,
    cover_accent: Option<bool>,
    minimal: Option<bool>,
    visualizer: Option<String>,
    minimal_driving: Option<bool>,
    sidebar_folded: Option<Vec<String>>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawRadio {
    station: Option<Vec<RawStation>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStation {
    name: String,
    url: String,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawPodcasts {
    feeds: Option<Vec<String>>,
    speed: Option<f64>,
    trim_silence: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawLibrary {
    folders: Option<Vec<String>>,
    watch: Option<bool>,
    scope: Option<String>,
    source_order: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawOutput {
    backend: Option<String>,
    device: Option<String>,
    buffer_ms: Option<u32>,
    bit_perfect: Option<String>,
    bit_perfect_device: Option<String>,
    rate: Option<RawRate>,
    resampler: Option<String>,
    format: Option<String>,
    dither: Option<bool>,
    crossfade_ms: Option<u32>,
}

/// `rate = "match"` or `rate = 48000`.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawRate {
    Hz(u32),
    Word(String),
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawPlayback {
    volume: Option<u8>,
    fade_ms: Option<u32>,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("can't read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path}: {msg}")]
    Parse { path: PathBuf, msg: String },
}

impl Config {
    /// Parse config text. `path` is only used in error messages.
    pub fn parse(text: &str, path: &Path) -> Result<Self, ConfigError> {
        let raw: RawConfig = toml::from_str(text).map_err(|e| ConfigError::Parse {
            path: path.to_path_buf(),
            msg: e.to_string(),
        })?;
        let d = Config::default();
        let lib = raw.library.unwrap_or_default();
        let out = raw.output.unwrap_or_default();
        let pb = raw.playback.unwrap_or_default();
        let radio = raw.radio.unwrap_or_default();
        let pods = raw.podcasts.unwrap_or_default();
        let look = raw.appearance.unwrap_or_default();
        let rc = raw.cache.unwrap_or_default();
        let parse_err = |msg: String| ConfigError::Parse {
            path: path.to_path_buf(),
            msg,
        };
        let mut servers: Vec<ServerConfig> = Vec::new();
        for s in raw.server.unwrap_or_default() {
            let name = s.name.trim().to_string();
            if name.is_empty() || name.contains('/') || name.contains('#') {
                return Err(parse_err(format!(
                    "server name \"{}\": needs to be set, without / or #",
                    s.name
                )));
            }
            if servers.iter().any(|x| x.name == name) {
                return Err(parse_err(format!("two servers are called \"{name}\"")));
            }
            let kind = match s.kind {
                Some(k) => k
                    .parse::<ServerKind>()
                    .map_err(|m| parse_err(format!("server.kind: {m}")))?,
                None => ServerKind::Subsonic,
            };
            servers.push(ServerConfig {
                name,
                // A DLNA address is the exact description URL.
                url: crate::remote::normalize_for(kind, &s.url),
                user: s.user.trim().to_string(),
                kind,
                stream: match s.stream {
                    Some(f) => f
                        .parse::<StreamFormat>()
                        .map_err(|m| parse_err(format!("server.stream: {m}")))?,
                    None => StreamFormat::Raw,
                },
                bitrate: s.bitrate.unwrap_or(192).clamp(32, 512),
                udn: s.udn.unwrap_or_default().trim().to_string(),
                extras: kind == ServerKind::Plex && s.plex_pass.unwrap_or(false),
            });
        }
        let dc = CacheConfig::default();
        let cache = CacheConfig {
            size_mb: rc.size_mb.unwrap_or(dc.size_mb).min(MAX_CACHE_MB),
            prefetch: match rc.prefetch {
                Some(m) => m
                    .parse::<PrefetchMode>()
                    .map_err(|m| parse_err(format!("cache.prefetch: {m}")))?,
                None => dc.prefetch,
            },
            prefetch_mb: rc.prefetch_mb.unwrap_or(dc.prefetch_mb).min(MAX_CACHE_MB),
            prefetch_tracks: rc
                .prefetch_tracks
                .unwrap_or(dc.prefetch_tracks)
                .min(crate::cache::LOOKAHEAD as u32),
            pause_on_metered: rc.pause_on_metered.unwrap_or(dc.pause_on_metered),
            format: match rc.format {
                Some(f) => f
                    .parse::<StreamFormat>()
                    .map_err(|m| parse_err(format!("cache.format: {m}")))?,
                None => dc.format,
            },
            bitrate: rc.bitrate.unwrap_or(dc.bitrate).clamp(32, 512),
        };
        let mixes = MixConfig {
            by_track: match raw
                .mixes
                .and_then(|m| m.genre_match)
                .as_deref()
                .map(|s| s.trim().to_ascii_lowercase())
                .as_deref()
            {
                None | Some("album") => false,
                Some("track") => true,
                Some(o) => {
                    return Err(parse_err(format!(
                        "mixes.genre_match: unknown \"{o}\" (album, track)"
                    )));
                }
            },
        };
        let rlf = raw.lastfm.unwrap_or_default();
        let mut modes = std::collections::BTreeMap::new();
        for (name, m) in rlf.servers.unwrap_or_default() {
            let mode = m
                .parse::<ScrobbleMode>()
                .map_err(|e| parse_err(format!("lastfm.servers.{name}: {e}")))?;
            modes.insert(name, mode);
        }
        let t = |o: Option<String>| o.unwrap_or_default().trim().to_string();
        let lastfm = LastFmConfig {
            api_key: t(rlf.api_key),
            api_secret: t(rlf.api_secret),
            user: t(rlf.user),
            scrobble: rlf.scrobble.unwrap_or(true),
            scrobble_radio: rlf.scrobble_radio.unwrap_or(false),
            love_stars: rlf.love_stars.unwrap_or(false),
            servers: modes,
        };
        let rlb = raw.listenbrainz.unwrap_or_default();
        let mut lb_modes = std::collections::BTreeMap::new();
        for (name, m) in rlb.servers.unwrap_or_default() {
            let mode = m
                .parse::<ScrobbleMode>()
                .map_err(|e| parse_err(format!("listenbrainz.servers.{name}: {e}")))?;
            lb_modes.insert(name, mode);
        }
        let listenbrainz = ListenBrainzConfig {
            scrobble: rlb.scrobble.unwrap_or(true),
            user: t(rlb.user),
            url: t(rlb.url),
            servers: lb_modes,
        };
        let rl = raw.leveling.unwrap_or_default();
        let dl = crate::level::LevelConfig::default();
        let leveling = crate::level::LevelConfig {
            mode: match rl.mode {
                Some(m) => m
                    .parse()
                    .map_err(|m| parse_err(format!("leveling.mode: {m}")))?,
                None => dl.mode,
            },
            target: rl
                .target_lufs
                .unwrap_or(dl.target)
                .clamp(crate::level::TARGET_MIN, crate::level::TARGET_MAX),
            fallback: rl
                .fallback_db
                .unwrap_or(dl.fallback)
                .clamp(crate::level::FALLBACK_MIN, crate::level::FALLBACK_MAX),
            clip_guard: rl.clip_guard.unwrap_or(dl.clip_guard),
            live_music: rl.live_music.unwrap_or(dl.live_music),
            live_streams: rl.live_radio.unwrap_or(dl.live_streams),
        };
        let eq = match raw.eq {
            Some(v) => {
                let mut e: crate::eq::EqConfig = v
                    .try_into()
                    .map_err(|e: toml::de::Error| parse_err(format!("eq: {}", e.message())))?;
                e.settings = e.settings.normalized();
                e
            }
            None => crate::eq::EqConfig::default(),
        };
        let amp = match raw.amp {
            Some(v) => v
                .try_into()
                .map_err(|e: toml::de::Error| parse_err(format!("amp: {}", e.message())))?,
            None => crate::amp::AmpConfig::default(),
        };
        let rch = raw.channel.unwrap_or_default();
        let channel = ChannelConfig {
            on: rch.on.unwrap_or(false),
            mono: rch.mono.unwrap_or(false),
            width: rch.width.unwrap_or(100).min(200),
            crossfeed: match rch.crossfeed.as_deref() {
                Some(c) => {
                    crate::dsp::channel::Crossfeed::parse(c).ok_or_else(|| ConfigError::Parse {
                        path: path.to_path_buf(),
                        msg: format!(
                            "channel.crossfeed: unknown \"{c}\" (off, light, medium, strong)"
                        ),
                    })?
                }
                None => crate::dsp::channel::Crossfeed::Off,
            },
            balance: rch.balance.unwrap_or(0).clamp(-100, 100),
        };
        let rdesk = raw.desktop.unwrap_or_default();
        let desktop = DesktopConfig {
            tray: rdesk.tray.unwrap_or(true),
            close_to_tray: rdesk.close_to_tray.unwrap_or(true),
            x11: rdesk
                .display
                .as_deref()
                .is_some_and(|d| d.trim().eq_ignore_ascii_case("x11")),
        };
        let rlim = raw.limiter.unwrap_or_default();
        let limiter = LimiterConfig {
            on: rlim.on.unwrap_or(true),
            ceiling_db: rlim.ceiling_db.unwrap_or(-1.0).clamp(-6.0, 0.0),
        };
        let theme = match look.theme {
            Some(t) => t.parse::<Theme>().map_err(|msg| ConfigError::Parse {
                path: path.to_path_buf(),
                msg: format!("appearance.theme: {msg}"),
            })?,
            None => Theme::default(),
        };
        let sidebar = |v: &Option<String>, key: &str| -> Result<SidebarMode, ConfigError> {
            match v {
                Some(t) => t.parse::<SidebarMode>().map_err(|msg| ConfigError::Parse {
                    path: path.to_path_buf(),
                    msg: format!("appearance.{key}: {msg}"),
                }),
                None => Ok(SidebarMode::default()),
            }
        };
        let sidebar_landscape = sidebar(&look.sidebar_landscape, "sidebar_landscape")?;
        let sidebar_portrait = sidebar(&look.sidebar_portrait, "sidebar_portrait")?;
        let backdrop = match &look.backdrop {
            Some(b) => b.parse::<Backdrop>().map_err(|msg| ConfigError::Parse {
                path: path.to_path_buf(),
                msg: format!("appearance.backdrop: {msg}"),
            })?,
            None => Backdrop::default(),
        };
        let visualizer = match &look.visualizer {
            Some(v) => v.parse::<Visualizer>().map_err(|msg| ConfigError::Parse {
                path: path.to_path_buf(),
                msg: format!("appearance.visualizer: {msg}"),
            })?,
            None => Visualizer::default(),
        };
        let backdrop_strength = look
            .backdrop_strength
            .map(|v| v.clamp(10, 100) as u8)
            .unwrap_or(BACKDROP_STRENGTH);
        let backend = match out.backend {
            Some(b) => b.parse::<Backend>().map_err(|msg| ConfigError::Parse {
                path: path.to_path_buf(),
                msg: format!("output.backend: {msg}"),
            })?,
            None => d.output.backend,
        };
        let bit_perfect = match out.bit_perfect {
            Some(b) => b.parse::<BitPerfect>().map_err(|msg| ConfigError::Parse {
                path: path.to_path_buf(),
                msg: format!("output.bit_perfect: {msg}"),
            })?,
            None => d.output.bit_perfect,
        };
        let perr = |key: &str, msg: String| ConfigError::Parse {
            path: path.to_path_buf(),
            msg: format!("output.{key}: {msg}"),
        };
        let rate = match out.rate {
            None => d.output.rate,
            Some(RawRate::Hz(0)) => 0,
            Some(RawRate::Hz(r)) if (8000..=768_000).contains(&r) => r,
            Some(RawRate::Hz(r)) => {
                return Err(perr(
                    "rate",
                    format!("{r} Hz is out of range (8000 to 768000)"),
                ));
            }
            Some(RawRate::Word(w)) => match w.trim().to_ascii_lowercase().as_str() {
                "match" | "source" | "" => 0,
                x => x
                    .parse::<u32>()
                    .ok()
                    .filter(|r| (8000..=768_000).contains(r))
                    .ok_or_else(|| {
                        perr("rate", format!("\"{w}\" isn't \"match\" or a rate in Hz"))
                    })?,
            },
        };
        let resampler = match out.resampler {
            Some(q) => q.parse().map_err(|m| perr("resampler", m))?,
            None => d.output.resampler,
        };
        let format = match out.format {
            Some(f) => f.parse().map_err(|m| perr("format", m))?,
            None => d.output.format,
        };
        Ok(Self {
            library: LibraryConfig {
                folders: lib
                    .folders
                    .unwrap_or_default()
                    .iter()
                    .map(|f| expand_tilde(f))
                    .collect(),
                watch: lib.watch.unwrap_or(d.library.watch),
                scope: lib
                    .scope
                    .as_deref()
                    .map(crate::library::scope::Pick::from_config)
                    .unwrap_or_default(),
                source_order: lib
                    .source_order
                    .as_deref()
                    .map(crate::library::scope::parse_order)
                    .unwrap_or(d.library.source_order),
            },
            output: OutputConfig {
                backend,
                device: out.device.filter(|d| !d.is_empty()),
                buffer_ms: out.buffer_ms.unwrap_or(d.output.buffer_ms).clamp(50, 1000),
                bit_perfect,
                bit_perfect_device: out.bit_perfect_device.filter(|d| !d.trim().is_empty()),
                rate,
                resampler,
                format,
                dither: out.dither.unwrap_or(d.output.dither),
                crossfade_ms: out
                    .crossfade_ms
                    .unwrap_or(d.output.crossfade_ms)
                    .min(12_000),
                cast: None,
            },
            playback: PlaybackConfig {
                volume: pb.volume.unwrap_or(d.playback.volume).min(100),
                fade_ms: pb.fade_ms.unwrap_or(d.playback.fade_ms).min(2000),
            },
            stations: radio
                .station
                .unwrap_or_default()
                .into_iter()
                .filter(|s| !s.url.trim().is_empty())
                .map(|s| Station {
                    name: s.name,
                    url: s.url.trim().to_string(),
                })
                .collect(),
            podcasts: PodcastConfig {
                feeds: pods
                    .feeds
                    .unwrap_or_default()
                    .into_iter()
                    .map(|f| f.trim().to_string())
                    .filter(|f| !f.is_empty())
                    .collect(),
                speed: pods.speed.unwrap_or(1.0).clamp(0.5, 3.0),
                trim_silence: pods.trim_silence.unwrap_or(false),
            },
            appearance: AppearanceConfig {
                theme,
                sidebar_landscape,
                sidebar_portrait,
                backdrop,
                backdrop_strength,
                cover_accent: look.cover_accent.unwrap_or(false),
                minimal: look.minimal.unwrap_or(false),
                visualizer,
                minimal_driving: look.minimal_driving.unwrap_or(true),
                sidebar_folded: look.sidebar_folded,
            },
            servers,
            cache,
            mixes,
            lastfm,
            listenbrainz,
            leveling,
            eq,
            amp,
            limiter,
            lyrics: {
                let l = raw.lyrics.unwrap_or_default();
                LyricsConfig {
                    online: l.online.unwrap_or(false),
                    center: l.center.unwrap_or(true),
                }
            },
            channel,
            desktop,
            ipod: IpodConfig {
                target: match raw.ipod.unwrap_or_default().target {
                    Some(t) => t
                        .parse()
                        .map_err(|e| parse_err(format!("ipod.target: {e}")))?,
                    None => crate::ipod::Target::default(),
                },
            },
            cast: CastConfig {
                snapcast: raw
                    .cast
                    .unwrap_or_default()
                    .snapcast
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
            },
            remote: {
                let r = raw.remote.unwrap_or_default();
                RemoteConfig {
                    enabled: r.enabled.unwrap_or(false),
                    port: r.port.filter(|&p| p != 0).unwrap_or(REMOTE_PORT),
                    code: r.code.unwrap_or_default().trim().to_string(),
                    control: r
                        .control
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty()),
                    control_code: r.control_code.unwrap_or_default().trim().to_string(),
                }
            },
            network: {
                let n = raw.network.unwrap_or_default();
                NetworkConfig {
                    ca_file: n
                        .ca_file
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .map(|s| expand_tilde(&s)),
                    trust_phone_certs: n.trust_phone_certs.unwrap_or(false),
                }
            },
        })
    }

    /// Load the config, writing a commented default first if there is none.
    pub fn load_or_create() -> Result<Self, ConfigError> {
        let path = config_path();
        if !path.exists() {
            let text = default_text();
            crate::atomic_write::write(&path, &text).map_err(|source| ConfigError::Io {
                path: path.clone(),
                source,
            })?;
            return Self::parse(&text, &path);
        }
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse(&text, path)
    }
}

/// The file written on first run. Your music folder goes in if the
/// system knows where it is.
pub fn default_text() -> String {
    let folder = dirs::audio_dir()
        .filter(|d| d.is_dir())
        .map(|d| format!("\"{}\"", contract_tilde(&d)))
        .unwrap_or_default();
    format!(
        r#"# PatinaPlayer settings. Edit freely; comments are kept when the app
# changes something here itself.

[library]
# Local folders to index. Each one shows up as its own source.
folders = [{folder}]
# Pick up added, changed and removed files while the player runs.
watch = true
# What browsing shows: "all", "local", or one server as "server:Name".
scope = "all"
# With all sources shown, an album more than one has comes from the first
# of these: "local", a kind of server (plex, subsonic, ampache, dlna) or a
# server's name. Sources not listed follow.
source_order = "local, plex"

[output]
# auto tries PipeWire, then ALSA. Also: pipewire, alsa, null.
backend = "auto"
# ALSA device ("default", "hw:1,0") or PipeWire node name. Empty is the
# system default.
device = ""
# Output buffer in milliseconds, 50 to 1000.
buffer_ms = 200
# Bit-perfect playback of local files: off, on, or auto (whenever no EQ or
# leveling is changing the sound). It takes the sound card for itself while
# it plays, so other apps can't use it until you pause or turn this off.
bit_perfect = "off"
# Card for bit-perfect playback, like "hw:CARD=DAC,DEV=0". Empty is the
# first sound card. Settings lists the ones you have.
bit_perfect_device = ""
# Output sample rate: "match" plays each song at its own rate, or a number
# (48000) resamples everything to that rate.
rate = "match"
# Resampler quality: fast, balanced or best.
resampler = "balanced"
# Sample format for ALSA: auto, f32, s32, s24 or s16. PipeWire takes float
# and picks the device format itself.
format = "auto"
# TPDF dither on 16 and 24-bit output.
dither = true
# Crossfade between songs in milliseconds, 0 (off) to 12000. Never between
# songs that follow on from each other on the same album.
crossfade_ms = 0

[channel]
# Channel tools, after the EQ. Off until on = true.
on = false
# Sum to mono.
mono = false
# Stereo width in percent: 0 is mono, 100 untouched, 200 the widest.
width = 100
# Headphone crossfeed: off, light, medium or strong.
crossfeed = "off"
# Balance: -100 (left only) to 100 (right only).
balance = 0

[ipod]
# What songs an iPod can't play (FLAC, Opus, Vorbis, hi-res) are converted
# to on the way: alac (Apple Lossless at 16 bits; lossy ones go to AAC),
# aac (AAC 256 kbps) or mp3 (MP3 320 kbps). Needs the ffmpeg command.
target = "alac"

[cast]
# A Snapcast server to play on, "host" or "host:port". Its TCP source has
# to be on, in server mode, at the port given (4953 unless you changed it):
#   source = tcp://0.0.0.0:4953?name=Patina&mode=server
# Chromecasts, DLNA renderers and snapservers that announce themselves are
# found on their own; this is for one that doesn't.
snapcast = ""

[remote]
# Let PatinaPlayer on a phone or another computer on this network control
# this one: what's playing, volume, the queue. Off until you turn it on.
enabled = false
port = 7373
# The code the other player asks for. Made up when you first turn this on.
code = ""
# The player this one last controlled, and its code. Set from the app.
control = ""
control_code = ""

[network]
# A PEM file with your own certificate authority, for servers whose HTTPS
# certificate it signed (a homelab CA, step-ca). Trusted on top of the
# system's. Read at start.
ca_file = ""
# Android: also trust certificates installed in Android's settings.
trust_phone_certs = false

[desktop]
# The desktop app's icon in the system tray.
tray = true
# Closing the window hides it to the tray and keeps playing. Quit from the
# tray menu, or with Ctrl+Q.
close_to_tray = true
# How the window reaches the screen: auto (Wayland when the desktop has it,
# X11 otherwise) or x11 (through XWayland on a Wayland desktop). Read when
# the app starts.
display = "auto"

[lyrics]
# Ask LRCLIB (lrclib.net) for lyrics the song, its folder and its server
# don't have. Nothing is looked up until you press Lyrics.
online = false
# Synced lyrics keep the playing line in the middle and dim the others.
# false shows them from a couple of lines before the playing one instead.
center = true

[appearance]
# How the app looks: runout (dark verdigris and copper), light or dark
# (plain grey with a blue accent), oled (true black, for OLED screens),
# kawaii-light (pastel pink and cream) or kawaii-dark (pastel on lavender).
# The TUI follows it too. On Android, system follows the phone's own
# colors (Material You, Android 12 and later) and its light or dark mode.
theme = "runout"
# The GUI's sidebar, with the window wider than it's tall and taller than
# it's wide: auto (names when there's room, icons when not, a drawer on a
# phone), expanded (names), or folded (icons; a phone keeps them on screen).
# The button at the bottom of the sidebar sets the one in use.
sidebar_landscape = "auto"
sidebar_portrait = "auto"
# The playing song's cover, blurred, washed over the theme: off,
# now-playing (behind Now Playing) or everywhere (behind the views too).
# Its strength is 10 to 100 percent. Window only, not the TUI.
backdrop = "off"
backdrop_strength = 60
# Color the play button, seek bar and Now Playing's buttons with the
# playing cover's own color. Window only.
cover_accent = false
# Minimal: no limiter, EQ, amp, gain or format badges on the bottom bar
# (the output device becomes a button beside cast), and no format, output
# or sound chain on Now Playing. Window only.
minimal = false
# What Now Playing draws over the cover: off, bars, mirror, scope or ring.
# Clicking the cover steps through them. Window only.
visualizer = "off"
# Android: Minimal UX on its own while the phone is in car mode (Android
# Auto, or a driving mode that turns car mode on).
minimal_driving = true
# The sidebar's groups folded to their heading, in the window: clicking a
# heading folds or opens it, and that's kept here. Left out, Sources and
# Play on start folded once the library has somewhere to play from.
# sidebar_folded = ["Sources", "Play on"]

[playback]
# Starting volume, 0 to 100.
volume = 80
# Fade on pause, resume, seek and stop, in milliseconds. 0 turns it off.
fade_ms = 100

[leveling]
# Evens out loudness between songs. off, track (every song on its own),
# album (an album keeps its own dynamics), or smart: album while an album
# plays in order, track on shuffle, in a mix or in a mixed playlist.
mode = "smart"
# Loudness to aim for, -23 to -10 LUFS. -18 is the ReplayGain reference;
# higher is louder (and leaves less room before peaks need taming).
target_lufs = -18
# Gain for a song not measured yet, -12 to 0 dB. It's measured as it
# downloads or as it comes up in the queue, and right from then on.
fallback_db = -6
# Keep the gain low enough that the song's loudest peak can't clip.
clip_guard = true
# The live normalizer: follows the sound as it plays. Worse than a
# measured gain, so for music it's only for songs not measured yet, and
# off by default. For radio and podcasts it's all there is.
live_music = false
live_radio = true

[limiter]
# The true-peak limiter, last in the chain, so EQ boosts and leveling never
# clip. Below the ceiling it doesn't touch the sound at all.
on = true
# How high peaks may go, -6 to 0 dBTP. -1 leaves room for lossy encoders
# and cheap DACs that clip a little early.
ceiling_db = -1.0

[podcasts]
# Feed URLs. The Podcasts view adds to this list for you.
feeds = []
# Speed with pitch kept, 0.5 to 3. Applies to podcasts only.
speed = 1.0
# Cut long silences down. Applies to podcasts only.
trim_silence = false

[cache]
# Room for songs from your servers: recently played ones, so a replay
# doesn't hit the server, and prefetched ones. In MB; 0 turns it off, and
# songs then stream without being kept. Songs you pin for offline live
# apart from this and don't count.
size_mb = 10240
# Download ahead in the queue, by "size" (prefetch_mb) or by "tracks"
# (prefetch_tracks). 0 turns prefetch off. It counts against size_mb.
prefetch = "size"
prefetch_mb = 1024
prefetch_tracks = 20
# Hold prefetch and offline downloads on a metered connection (a phone
# hotspot, as NetworkManager sees it).
pause_on_metered = true
# Keep songs as the original file (raw), or as opus or mp3 the server
# converts to, at bitrate kbps, to save space. Converted songs can't play
# bit-perfect.
format = "raw"
bitrate = 192

[mixes]
# Genre mixes take songs from albums tagged with every genre you pick
# ("album"), or only songs tagged with them themselves ("track").
genre_match = "album"

[lastfm]
# Scrobbling, Now Playing and love. Link your account in Settings, Last.fm:
# it opens Last.fm's approval page, and the session key goes in your
# keyring, never here.
# Your own API key and its secret (free from last.fm/api/account/create).
# Builds from the project come with one; yours wins when set. Artist and
# track mixes use the key too, to ask who's similar.
api_key = ""
api_secret = ""
# The account linked. Settings fills this in.
user = ""
scrobble = true
# Scrobble radio from the station's song titles ("Artist - Title"). Off by
# default, since station metadata is often junk.
scrobble_radio = false
# Loving a server song also stars it on the server.
love_stars = false

# Per server, who tells Last.fm about its songs: app (the default), server
# (if the server scrobbles for you, like Navidrome with its Last.fm agent),
# or both, which counts every play twice if the server scrobbles too.
# [lastfm.servers]
# Home = "server"

[listenbrainz]
# Listens and Now Playing for ListenBrainz. Paste your user token (from
# listenbrainz.org/settings) in Settings, ListenBrainz: it's checked and
# kept in your keyring, never here.
scrobble = true
# The account the token belongs to. Settings fills this in.
user = ""
# Another server with the same API (a self-hosted ListenBrainz, Maloja,
# Koito). Empty is the public api.listenbrainz.org.
url = ""

# Per server, who tells ListenBrainz about its songs, the same way as
# [lastfm.servers]: app, server or both.
# [listenbrainz.servers]
# Home = "server"

# Music servers: Subsonic (Navidrome, Gonic and the like) or Ampache. Add
# them in Settings, which checks the login and keeps the password in your
# keyring, never in this file.
#
# [[server]]
# name = "Home"                      # shown in the sidebar
# url = "https://music.example.com"
# user = "me"
# kind = "subsonic"                  # subsonic or ampache; Settings finds out
# stream = "raw"                     # raw (the original file), opus or mp3
# bitrate = 192                      # kbps, for opus and mp3

# Your own radio stations, in the order they show in the Radio view.
# The Radio view can add and edit these too.
#
# [[radio.station]]
# name = "Some Station"
# url = "https://example.com/listen.pls"
"#
    )
}

/// Load the config file as an editable document, let `f` change it, and
/// write it back if `f` says it changed something. Comments and layout
/// outside what `f` touches stay as they were.
fn edit(
    path: &Path,
    f: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<bool, String>,
) -> Result<bool, ConfigError> {
    let text = if path.exists() {
        std::fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?
    } else {
        default_text()
    };
    let mut doc: toml_edit::DocumentMut =
        text.parse()
            .map_err(|e: toml_edit::TomlError| ConfigError::Parse {
                path: path.to_path_buf(),
                msg: e.to_string(),
            })?;
    let changed = f(&mut doc).map_err(|msg| ConfigError::Parse {
        path: path.to_path_buf(),
        msg,
    })?;
    if changed {
        crate::atomic_write::write(path, doc.to_string()).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
    }
    Ok(changed)
}

fn table<'a>(
    doc: &'a mut toml_edit::DocumentMut,
    name: &str,
) -> Result<&'a mut toml_edit::Table, String> {
    let t = doc.entry(name).or_insert(toml_edit::table());
    // An implicit table (only sub-tables, like [[radio.station]]) is fine.
    t.as_table_mut()
        .ok_or_else(|| format!("[{name}] is not a table"))
}

/// Write the EQ: the `[eq]` table, rewritten whole. The EQ view changes it
/// often (every drag), so the app owns this table; everything else in the
/// file stays as you wrote it.
pub fn set_eq(path: &Path, eq: &crate::eq::EqConfig) -> Result<bool, ConfigError> {
    let text = toml::to_string(eq).map_err(|e| ConfigError::Parse {
        path: path.to_path_buf(),
        msg: e.to_string(),
    })?;
    let fresh: toml_edit::DocumentMut =
        text.parse()
            .map_err(|e: toml_edit::TomlError| ConfigError::Parse {
                path: path.to_path_buf(),
                msg: e.to_string(),
            })?;
    edit(path, move |doc| {
        let mut t = fresh.as_table().clone();
        t.set_implicit(false);
        // Where [eq] already is, or at the end of the file the first time.
        let pos = doc
            .get("eq")
            .and_then(|i| i.as_table())
            .and_then(|t| t.position())
            .unwrap_or(1 << 20);
        t.set_position(Some(pos));
        if let Some(d) = t.get_mut("devices").and_then(|i| i.as_table_mut()) {
            d.set_position(Some(pos));
        }
        let before = doc.to_string();
        let mut item = toml_edit::Item::Table(t);
        if let Some(tab) = item.as_table_mut() {
            tab.decor_mut().set_prefix(
                "\n# The EQ, as the EQ view leaves it. The app rewrites this table;\n# presets live in presets/eq/ next to this file.\n",
            );
        }
        doc.insert("eq", item);
        Ok(doc.to_string() != before)
    })
}

/// Write the amp stack: the `[amp]` table, rewritten whole, the same way
/// as the EQ's.
pub fn set_amp(path: &Path, amp: &crate::amp::AmpConfig) -> Result<bool, ConfigError> {
    let text = toml::to_string(amp).map_err(|e| ConfigError::Parse {
        path: path.to_path_buf(),
        msg: e.to_string(),
    })?;
    let fresh: toml_edit::DocumentMut =
        text.parse()
            .map_err(|e: toml_edit::TomlError| ConfigError::Parse {
                path: path.to_path_buf(),
                msg: e.to_string(),
            })?;
    edit(path, move |doc| {
        let mut t = fresh.as_table().clone();
        t.set_implicit(false);
        let pos = doc
            .get("amp")
            .and_then(|i| i.as_table())
            .and_then(|t| t.position())
            .unwrap_or(1 << 20);
        t.set_position(Some(pos));
        for key in ["devices", "units"] {
            match t.get_mut(key) {
                Some(toml_edit::Item::Table(d)) => d.set_position(Some(pos)),
                Some(toml_edit::Item::ArrayOfTables(a)) => {
                    for d in a.iter_mut() {
                        d.set_position(Some(pos));
                    }
                }
                _ => {}
            }
        }
        let before = doc.to_string();
        let mut item = toml_edit::Item::Table(t);
        if let Some(tab) = item.as_table_mut() {
            tab.decor_mut().set_prefix(
                "\n# The amp stack, as the Amp view leaves it. The app rewrites this\n# table; presets live in presets/amp/ next to this file.\n",
            );
        }
        doc.insert("amp", item);
        Ok(doc.to_string() != before)
    })
}

/// Who scrobbles one server's songs: `[lastfm.servers] name = "mode"`.
pub fn set_scrobble_mode(
    path: &Path,
    server: &str,
    mode: ScrobbleMode,
) -> Result<bool, ConfigError> {
    set_mode_in(path, "lastfm", server, mode)
}

/// Who tells ListenBrainz: `[listenbrainz.servers] name = "mode"`.
pub fn set_listenbrainz_mode(
    path: &Path,
    server: &str,
    mode: ScrobbleMode,
) -> Result<bool, ConfigError> {
    set_mode_in(path, "listenbrainz", server, mode)
}

fn set_mode_in(
    path: &Path,
    section: &'static str,
    server: &str,
    mode: ScrobbleMode,
) -> Result<bool, ConfigError> {
    edit(path, |doc| {
        let lf = table(doc, section)?;
        let servers = lf
            .entry("servers")
            .or_insert(toml_edit::table())
            .as_table_mut()
            .ok_or("the servers table there is not a table")?;
        let old = servers
            .get(server)
            .and_then(|v| v.as_str())
            .map(str::to_string);
        if old.as_deref() == Some(mode.as_str()) {
            return Ok(false);
        }
        servers.insert(server, toml_edit::value(mode.as_str()));
        Ok(true)
    })
}

/// Replace the station list with `stations`, in order.
pub fn set_stations(path: &Path, stations: &[Station]) -> Result<bool, ConfigError> {
    edit(path, |doc| {
        let radio = table(doc, "radio")?;
        radio.set_implicit(true);
        let mut arr = toml_edit::ArrayOfTables::new();
        for s in stations {
            let mut t = toml_edit::Table::new();
            t.insert("name", toml_edit::value(s.name.clone()));
            t.insert("url", toml_edit::value(s.url.clone()));
            arr.push(t);
        }
        if arr.is_empty() {
            radio.remove("station");
        } else {
            radio.insert("station", toml_edit::Item::ArrayOfTables(arr));
        }
        Ok(true)
    })
}

/// Replace the server list with `servers`, in order.
pub fn set_servers(path: &Path, servers: &[ServerConfig]) -> Result<bool, ConfigError> {
    edit(path, |doc| {
        let mut arr = toml_edit::ArrayOfTables::new();
        for s in servers {
            let mut t = toml_edit::Table::new();
            t.insert("name", toml_edit::value(s.name.clone()));
            t.insert("url", toml_edit::value(s.url.clone()));
            t.insert("kind", toml_edit::value(s.kind.as_str()));
            if s.kind.logs_in() {
                t.insert("user", toml_edit::value(s.user.clone()));
            }
            if s.kind.transcodes() {
                t.insert("stream", toml_edit::value(s.stream.as_str()));
                t.insert("bitrate", toml_edit::value(i64::from(s.bitrate)));
            }
            if !s.udn.is_empty() {
                t.insert("udn", toml_edit::value(s.udn.clone()));
            }
            if s.kind == ServerKind::Plex {
                t.insert("plex_pass", toml_edit::value(s.extras));
            }
            arr.push(t);
        }
        if arr.is_empty() {
            doc.remove("server");
        } else {
            doc.insert("server", toml_edit::Item::ArrayOfTables(arr));
        }
        Ok(true)
    })
}

/// Add or remove a podcast feed URL.
pub fn edit_podcast_feed(path: &Path, url: &str, add: bool) -> Result<bool, ConfigError> {
    edit(path, |doc| {
        let pods = table(doc, "podcasts")?;
        let arr = pods
            .entry("feeds")
            .or_insert(toml_edit::value(toml_edit::Array::new()))
            .as_array_mut()
            .ok_or("podcasts.feeds is not a list")?;
        let has = arr.iter().any(|v| v.as_str() == Some(url));
        if add && !has {
            arr.push(url);
            Ok(true)
        } else if !add && has {
            arr.retain(|v| v.as_str() != Some(url));
            Ok(true)
        } else {
            Ok(false)
        }
    })
}

/// Save podcast speed and silence trimming.
pub fn set_podcast_playback(path: &Path, speed: f64, trim: bool) -> Result<bool, ConfigError> {
    edit(path, |doc| {
        let pods = table(doc, "podcasts")?;
        let speed = (speed * 100.0).round() / 100.0;
        pods.insert("speed", toml_edit::value(speed));
        pods.insert("trim_silence", toml_edit::value(trim));
        Ok(true)
    })
}

/// Set one value, like `output.buffer_ms = 300`, keeping the rest of the
/// file as it was.
pub fn set_value(
    path: &Path,
    section: &str,
    key: &str,
    value: impl Into<toml_edit::Value>,
) -> Result<bool, ConfigError> {
    let value = value.into();
    edit(path, |doc| {
        let t = table(doc, section)?;
        let bare = |v: &toml_edit::Value| {
            let mut v = v.clone();
            v.decor_mut().clear();
            v.to_string()
        };
        let same = t
            .get(key)
            .and_then(|i| i.as_value())
            .is_some_and(|v| bare(v) == bare(&value));
        if same {
            return Ok(false);
        }
        // Keep a trailing comment on the line if there was one.
        let suffix = t
            .get(key)
            .and_then(|i| i.as_value())
            .and_then(|v| v.decor().suffix().cloned());
        let mut v = value;
        if let Some(sfx) = suffix {
            v.decor_mut().set_suffix(sfx);
        }
        t.insert(key, toml_edit::Item::Value(v));
        Ok(true)
    })
}

/// Add or remove a library folder in the config file, keeping the rest of
/// the file as you wrote it. Returns false if nothing needed changing.
pub fn edit_library_folder(path: &Path, folder: &Path, add: bool) -> Result<bool, ConfigError> {
    edit(path, |doc| edit_folders(doc, folder, add))
}

fn edit_folders(
    doc: &mut toml_edit::DocumentMut,
    folder: &Path,
    add: bool,
) -> Result<bool, String> {
    let lib = table(doc, "library")?;
    let arr = lib
        .entry("folders")
        .or_insert(toml_edit::value(toml_edit::Array::new()))
        .as_array_mut()
        .ok_or("library.folders is not a list")?;
    let same = |v: &toml_edit::Value| v.as_str().is_some_and(|s| expand_tilde(s) == folder);
    if add {
        if arr.iter().any(same) {
            return Ok(false);
        }
        arr.push(contract_tilde(folder));
        Ok(true)
    } else {
        let before = arr.len();
        arr.retain(|v| !same(v));
        Ok(arr.len() != before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_text_parses() {
        let c = Config::parse(&default_text(), Path::new("x")).unwrap();
        assert_eq!(c.playback.volume, 80);
        assert!(c.library.watch);
        assert_eq!(c.appearance.theme, Theme::Runout);
        assert_eq!(
            c.cache,
            CacheConfig::default(),
            "the file says the defaults"
        );
    }

    #[test]
    fn cache_section() {
        let c = Config::parse(
            "[cache]\nsize_mb = 2048\nprefetch = \"tracks\"\nprefetch_tracks = 50\n\
             format = \"opus\"\nbitrate = 128\npause_on_metered = false\n",
            Path::new("x"),
        )
        .unwrap();
        assert_eq!(c.cache.size_mb, 2048);
        assert_eq!(c.cache.prefetch, PrefetchMode::Tracks);
        assert_eq!(c.cache.prefetch_tracks, 50);
        assert_eq!(c.cache.format, StreamFormat::Opus);
        assert_eq!(c.cache.bitrate, 128);
        assert!(!c.cache.pause_on_metered);
        assert!(Config::parse("[cache]\nprefetch = \"soon\"\n", Path::new("x")).is_err());
        assert!(Config::parse("[cache]\nsize = 3\n", Path::new("x")).is_err());
    }

    #[test]
    fn servers_round_trip() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("c.toml");
        std::fs::write(&p, "# mine\n[playback]\nvolume = 50\n").unwrap();
        let s = ServerConfig {
            name: "Home".into(),
            url: "https://music.example.com".into(),
            user: "zack".into(),
            kind: ServerKind::Ampache,
            stream: StreamFormat::Opus,
            bitrate: 128,
            udn: String::new(),
            extras: false,
        };
        let dlna = ServerConfig {
            name: "NAS".into(),
            url: "http://192.168.1.5:8200/rootDesc.xml".into(),
            kind: ServerKind::Dlna,
            bitrate: 192,
            udn: "uuid:4d696e69-444c-164e-9d41-363da121361f".into(),
            ..Default::default()
        };
        set_servers(&p, &[s.clone(), dlna.clone()]).unwrap();
        let c = Config::load_from(&p).unwrap();
        assert_eq!(c.servers, vec![s, dlna]);
        assert_eq!(c.playback.volume, 50);
        assert!(std::fs::read_to_string(&p).unwrap().contains("# mine"));
        set_servers(&p, &[]).unwrap();
        assert!(Config::load_from(&p).unwrap().servers.is_empty());
        assert!(
            Config::parse("[[server]]\nname = \"a/b\"\nurl = \"x\"\n", &p).is_err(),
            "no slash in a name"
        );
    }

    #[test]
    fn themes_parse() {
        let c = Config::parse(
            "[appearance]\nsidebar_landscape = \"folded\"\nsidebar_portrait = \"Expanded\"\n",
            Path::new("x"),
        )
        .unwrap();
        assert_eq!(c.appearance.sidebar_landscape, SidebarMode::Folded);
        assert_eq!(c.appearance.sidebar_portrait, SidebarMode::Expanded);
        assert!(
            Config::parse(
                "[appearance]\nsidebar_portrait = \"wide\"\n",
                Path::new("x")
            )
            .is_err()
        );
        let c = Config::parse(
            "[appearance]\nbackdrop = \"now_playing\"\nbackdrop_strength = 500\n",
            Path::new("x"),
        )
        .unwrap();
        assert_eq!(c.appearance.backdrop, Backdrop::NowPlaying);
        assert_eq!(c.appearance.backdrop_strength, 100);
        assert_eq!(
            Config::default().appearance.backdrop_strength,
            BACKDROP_STRENGTH
        );
        assert!(Config::parse("[appearance]\nbackdrop = \"blur\"\n", Path::new("x")).is_err());
        let c = Config::parse("[appearance]\ntheme = \"kawaii-dark\"\n", Path::new("x")).unwrap();
        assert_eq!(c.appearance.theme, Theme::KawaiiDark);
        let c = Config::parse("[appearance]\ntheme = \"OLED\"\n", Path::new("x")).unwrap();
        assert_eq!(c.appearance.theme, Theme::Oled);
        assert!(Config::parse("[appearance]\ntheme = \"neon\"\n", Path::new("x")).is_err());
        for t in Theme::ALL {
            assert_eq!(t.as_str().parse::<Theme>(), Ok(t));
        }
    }

    #[test]
    fn partial_file_falls_back() {
        let c = Config::parse("[output]\nbuffer_ms = 5000\n", Path::new("x")).unwrap();
        assert_eq!(c.output.buffer_ms, 1000, "clamped");
        assert_eq!(c.playback.fade_ms, 100);
    }

    #[test]
    fn typo_is_an_error() {
        assert!(Config::parse("[output]\nbufer_ms = 5\n", Path::new("x")).is_err());
        assert!(Config::parse("[output]\nbackend = \"oss\"\n", Path::new("x")).is_err());
        let c = Config::parse(
            "[output]\nrate = 96000\nresampler = \"best\"\nformat = \"s24\"\ncrossfade_ms = 20000\n",
            Path::new("x"),
        )
        .unwrap();
        assert_eq!(c.output.rate, 96000);
        assert_eq!(c.output.resampler, crate::dsp::resample::Quality::Best);
        assert_eq!(c.output.format, crate::audio::output::SampleFormat::S24);
        assert_eq!(c.output.crossfade_ms, 12000, "clamped");
        let c = Config::parse("[output]\nrate = \"match\"\n", Path::new("x")).unwrap();
        assert_eq!(c.output.rate, 0);
        assert!(Config::parse("[output]\nrate = \"fast\"\n", Path::new("x")).is_err());
        assert!(Config::parse("[output]\nrate = 12\n", Path::new("x")).is_err());
    }

    #[test]
    fn channel_and_desktop_parse() {
        let c = Config::parse(
            "[channel]\non = true\nwidth = 250\ncrossfeed = \"Strong\"\nbalance = -120\n[desktop]\nclose_to_tray = false\n",
            Path::new("x"),
        )
        .unwrap();
        assert!(c.channel.on);
        assert_eq!(c.channel.width, 200, "clamped");
        assert_eq!(c.channel.crossfeed, crate::dsp::channel::Crossfeed::Strong);
        assert_eq!(c.channel.balance, -100);
        let p = c.channel.params();
        assert_eq!(p.width, 2.0);
        assert_eq!(p.balance, -1.0);
        assert!(c.desktop.tray);
        assert!(!c.desktop.close_to_tray);
        let d = Config::parse("", Path::new("x")).unwrap();
        assert!(!d.channel.params().changes_sound());
        assert!(d.desktop.close_to_tray);
        assert!(Config::parse("[channel]\ncrossfeed = \"loud\"\n", Path::new("x")).is_err());
    }

    #[test]
    fn tilde_expands() {
        let c = Config::parse("[library]\nfolders = [\"~/Music\"]\n", Path::new("x")).unwrap();
        assert_eq!(c.library.folders[0], home().join("Music"));
    }

    #[test]
    fn stations_and_feeds_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        std::fs::write(&p, default_text()).unwrap();
        let st = vec![
            Station {
                name: "One".into(),
                url: "http://a/1.pls".into(),
            },
            Station {
                name: "Two".into(),
                url: "http://b/2".into(),
            },
        ];
        set_stations(&p, &st).unwrap();
        assert!(edit_podcast_feed(&p, "https://x/feed.xml", true).unwrap());
        assert!(!edit_podcast_feed(&p, "https://x/feed.xml", true).unwrap());
        set_podcast_playback(&p, 1.25, true).unwrap();
        let c = Config::load_from(&p).unwrap();
        assert_eq!(c.stations, st);
        assert_eq!(c.podcasts.feeds, vec!["https://x/feed.xml"]);
        assert_eq!(c.podcasts.speed, 1.25);
        assert!(c.podcasts.trim_silence);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("# Starting volume"), "comments survive");
        // Removing every station leaves a valid file.
        set_stations(&p, &[]).unwrap();
        assert!(Config::load_from(&p).unwrap().stations.is_empty());
    }

    #[test]
    fn set_value_keeps_comments() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        std::fs::write(&p, "# top\n[output]\nbuffer_ms = 200 # latency\n").unwrap();
        assert!(set_value(&p, "output", "buffer_ms", 300i64).unwrap());
        assert!(!set_value(&p, "output", "buffer_ms", 300i64).unwrap());
        assert!(set_value(&p, "output", "bit_perfect", "on").unwrap());
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(
            text.contains("# top") && text.contains("# latency"),
            "{text}"
        );
        let c = Config::load_from(&p).unwrap();
        assert_eq!(c.output.buffer_ms, 300);
        assert_eq!(c.output.bit_perfect, BitPerfect::On);
    }

    #[test]
    fn add_folder_keeps_comments() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        std::fs::write(&p, "# mine\n[library]\nfolders = [] # roots\n").unwrap();
        assert!(edit_library_folder(&p, Path::new("/srv/music"), true).unwrap());
        assert!(!edit_library_folder(&p, Path::new("/srv/music"), true).unwrap());
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(
            text.contains("# mine") && text.contains("# roots"),
            "{text}"
        );
        assert!(text.contains("/srv/music"));
        assert!(edit_library_folder(&p, Path::new("/srv/music"), false).unwrap());
        let c = Config::load_from(&p).unwrap();
        assert!(c.library.folders.is_empty());
    }
}
