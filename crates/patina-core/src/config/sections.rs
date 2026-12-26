//! The smaller sections' settings: library, playback, podcasts, radio,
//! mixes, limiter, channel tools, lyrics, desktop, iPod, casting, remote
//! control and network.

use super::*;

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
    /// The PatinaPlayers this one has played on, the last one first.
    pub players: Vec<KnownPlayer>,
}

/// Remote control, both ways: other players controlling this one, and
/// this one controlling another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteConfig {
    /// Let other players on the network control this one.
    pub enabled: bool,
    /// Let them play their own music on this device.
    pub play_here: bool,
    /// What this player is called on the other device. Empty for the
    /// device's own name: see [`Self::player_name`].
    pub name: String,
    pub port: u16,
    /// What they have to give. Made up when it's first turned on.
    pub code: String,
    /// Play on the one that controls this one from when it starts to.
    pub stream_to_controller: bool,
    /// While this one controls another, what it plays itself waits.
    pub pause_when_controlling: bool,
    /// The players this one has controlled, the last one first.
    pub players: Vec<KnownPlayer>,
    /// The one of them to control when the app starts, by its address.
    pub control_on_start: Option<String>,
}

/// A player this one has controlled, to pick again without its code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownPlayer {
    pub name: String,
    /// "host:port".
    pub addr: String,
    pub code: String,
}

impl RemoteConfig {
    /// What this player is called on the other device, both ways round.
    pub fn player_name(&self) -> &str {
        if self.name.is_empty() {
            crate::control::name::device_name()
        } else {
            &self.name
        }
    }
}

/// Where the remote control listens unless told otherwise.
pub const REMOTE_PORT: u16 = 7373;

impl Default for RemoteConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            play_here: false,
            name: String::new(),
            port: REMOTE_PORT,
            code: String::new(),
            stream_to_controller: false,
            pause_when_controlling: false,
            players: Vec::new(),
            control_on_start: None,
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
    /// Keep an entry for the AppImage in the app menu.
    pub menu_entry: bool,
    /// Open the window through X11 (XWayland, on a Wayland desktop)
    /// instead of Wayland. Read when the app starts.
    pub x11: bool,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            tray: true,
            close_to_tray: true,
            menu_entry: false,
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

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
    /// Folders inside them that stay out of the library: see
    /// [`crate::library::left_out`].
    pub leave_out: Vec<String>,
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
