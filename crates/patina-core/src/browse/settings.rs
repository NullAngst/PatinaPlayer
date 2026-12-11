//! The Settings view as data: every option in config.toml, with the kind
//! of control it needs and how a change applies. Both frontends draw these
//! rows and send changes back through [`super::Browser::change_setting`],
//! which writes the file (comments kept) and applies the change live where
//! it can.

use std::path::PathBuf;

use crate::audio::output::exclusive::HwDevice;
use crate::audio::output::{Backend, BitPerfect, OutDevice, RATES, SampleFormat};
use crate::config::{Backdrop, Config, SidebarMode, Theme, Visualizer};
use crate::dsp::resample::Quality;
use crate::remote::{ServerKind, ServerStatus, StreamFormat};

/// Which option a row is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    /// A library folder; its row removes it.
    Folder(PathBuf),
    AddFolder,
    Watch,
    /// Save a copy of the library database somewhere.
    BackupLibrary,
    /// Which source browsing shows.
    Scope,
    /// Which source an album shared by several comes from.
    SourceOrder,
    Theme,
    /// The GUI's sidebar with the window wider than it's tall.
    SidebarLandscape,
    /// And taller than it's wide.
    SidebarPortrait,
    /// The blurred cover behind the window.
    Backdrop,
    BackdropStrength,
    /// The cover's color on the transport and Now Playing.
    CoverAccent,
    MinimalUi,
    MinimalDriving,
    Visualizer,
    StartVolume,
    FadeMs,
    Backend,
    Device,
    BufferMs,
    /// Output sample rate: match the source, or a fixed rate.
    OutRate,
    Resampler,
    /// Sample format for ALSA.
    OutFormat,
    Dither,
    Crossfade,
    BitPerfect,
    BitPerfectDevice,
    PodcastSpeed,
    PodcastTrim,
    /// A music server, by name: sync, edit, remove.
    Server(String),
    /// What a server streams: the original file, or a transcode.
    ServerStream(String),
    AddServer,
    /// Look for DLNA servers on the network.
    FindDlna,
    /// A Plex server's Plex Pass features, on or off.
    ServerExtras(String),
    /// Sign in to Plex with a PIN. The window shows the code.
    PlexSignIn,
    /// Add a Plex server by its address and a token.
    AddPlex,
    AddIcecast,
    /// Look at the snapserver's rooms again.
    SnapRefresh,
    /// A snapclient: on Patina's stream or not.
    SnapClient(String),
    SnapVolume(String),
    /// Listen to one of the snapserver's streams here, as a station.
    SnapListen(String),
    /// The cache's size cap.
    CacheSize,
    /// Prefetch by size or by song count.
    Prefetch,
    /// How far ahead prefetch goes, in the unit `Prefetch` picks.
    PrefetchAmount,
    PauseMetered,
    /// What songs are kept as: the original, or a conversion.
    CacheFormat,
    /// Genre mixes match album tags or each song's tags.
    GenreMatch,
    /// Ask LRCLIB for lyrics.
    LyricsOnline,
    /// Synced lyrics keep the playing line in the middle.
    LyricsCenter,
    LastFmKey,
    /// Link to Last.fm, or unlink.
    LastFmLink,
    LastFmSecret,
    Scrobble,
    ScrobbleRadio,
    /// Love stars the song on its server too.
    LoveStars,
    /// Who scrobbles a server's songs.
    ServerScrobble(String),
    /// Who tells ListenBrainz about a server's songs.
    ServerListenBrainz(String),
    /// The ListenBrainz user token.
    LbToken,
    /// Another server with the ListenBrainz API.
    LbUrl,
    LbScrobble,
    /// Where the iPod's songs are converted to, when they need to be.
    IpodFormat,
    LevelMode,
    /// Target loudness, LUFS.
    LevelTarget,
    /// Gain for songs not measured yet.
    LevelFallback,
    ClipGuard,
    /// The live normalizer for music not measured yet.
    LiveMusic,
    /// The live normalizer for radio and podcasts.
    LiveRadio,
    /// Measure every untagged song now, or stop.
    MeasureLibrary,
    /// The true-peak limiter, and its ceiling.
    Limiter,
    LimiterCeiling,
    // Channel tools.
    ChannelOn,
    ChannelMono,
    ChannelWidth,
    ChannelCrossfeed,
    ChannelBalance,
    // The desktop app's tray icon.
    Tray,
    CloseToTray,
    /// Wayland or X11 for the window, from the next start.
    Display,
    // The EQ view's rows.
    EqOn,
    EqMode,
    /// Graphic band count.
    EqBands,
    EqPreset,
    EqPreamp,
    EqAutoPreamp,
    /// Give the output device its own EQ, or take it away.
    EqDevice,
    EqSavePreset,
    EqImport,
    EqDeletePreset,
    /// A graphic band's gain.
    EqGraphic(usize),
    /// A parametric band, as text.
    EqBand(usize),
    EqAddBand,
    // The Amp view's rows.
    AmpOn,
    AmpPreset,
    AmpOversample,
    /// Add a device to the rack.
    AmpAdd,
    AmpSavePreset,
    AmpDeletePreset,
    /// Give the output device its own stack, or take it away.
    AmpDevice,
    AmpUnitOn(crate::dsp::amp::Kind),
    /// A device's knob, by its place in [`crate::dsp::amp::Kind::params`].
    AmpParam(crate::dsp::amp::Kind, usize),
    AmpTrimIn(crate::dsp::amp::Kind),
    AmpTrimOut(crate::dsp::amp::Kind),
    AmpMoveUp(crate::dsp::amp::Kind),
    AmpMoveDown(crate::dsp::amp::Kind),
    AmpRemove(crate::dsp::amp::Kind),
    /// A snapserver to play on, typed in.
    CastSnapcast,
    /// Let other players control this one.
    RemoteEnabled,
    /// Make up a new remote control code.
    RemoteCode,
    /// Find another player to control. The window does it.
    ControlAnother,
    /// A PEM file of CAs to trust too.
    CaFile,
    /// Android: trust certificates installed on the phone.
    TrustPhoneCerts,
    /// Read-only facts: where files are.
    Info(&'static str),
}

impl Key {
    /// A row of the Amp view.
    pub fn is_amp(&self) -> bool {
        matches!(
            self,
            Key::AmpOn
                | Key::AmpPreset
                | Key::AmpOversample
                | Key::AmpAdd
                | Key::AmpSavePreset
                | Key::AmpDeletePreset
                | Key::AmpDevice
                | Key::AmpUnitOn(_)
                | Key::AmpParam(..)
                | Key::AmpTrimIn(_)
                | Key::AmpTrimOut(_)
                | Key::AmpMoveUp(_)
                | Key::AmpMoveDown(_)
                | Key::AmpRemove(_)
        )
    }

    /// A row of the EQ view rather than Settings.
    pub fn is_eq(&self) -> bool {
        matches!(
            self,
            Key::EqOn
                | Key::EqMode
                | Key::EqBands
                | Key::EqPreset
                | Key::EqPreamp
                | Key::EqAutoPreamp
                | Key::EqDevice
                | Key::EqSavePreset
                | Key::EqImport
                | Key::EqDeletePreset
                | Key::EqGraphic(_)
                | Key::EqBand(_)
                | Key::EqAddBand
        )
    }
}

/// How a row is edited.
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Toggle(bool),
    /// Pick one. `options` are (value written to the file, label shown).
    Choice {
        options: Vec<(String, String)>,
        index: usize,
    },
    /// A whole number shown as `value / scale` with a unit: podcast speed
    /// is stored as tenths and shown as "1.2x".
    Number {
        value: i64,
        min: i64,
        max: i64,
        step: i64,
        scale: i64,
        unit: &'static str,
    },
    /// Free text, like a device name. Empty means the default.
    Text {
        value: String,
        empty: &'static str,
    },
    /// A library folder, removable.
    Folder,
    /// A button.
    Action(&'static str),
    /// A music server: its status line. Sync, Edit and Remove go with it.
    Server(String),
    Info(String),
}

impl Control {
    /// The value as the row shows it.
    pub fn display(&self) -> String {
        match self {
            Control::Toggle(true) => "on".into(),
            Control::Toggle(false) => "off".into(),
            Control::Choice { options, index } => {
                options.get(*index).map(|o| o.1.clone()).unwrap_or_default()
            }
            Control::Number {
                value, scale, unit, ..
            } => {
                if *scale == 1 {
                    format!("{value}{unit}")
                } else {
                    format!("{:.1}{unit}", *value as f64 / *scale as f64)
                }
            }
            Control::Text { value, empty } => {
                if value.is_empty() {
                    (*empty).to_string()
                } else {
                    value.clone()
                }
            }
            Control::Folder => String::new(),
            Control::Action(a) => (*a).to_string(),
            Control::Server(s) => s.clone(),
            Control::Info(s) => s.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    pub key: Key,
    pub label: String,
    /// One line on what it does, for a tooltip or the TUI's hint line.
    pub help: &'static str,
    pub control: Control,
    /// Greyed out, and why: leveling while bit-perfect is on.
    pub disabled: Option<&'static str>,
}

/// A change to a setting, as a frontend expresses it.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Flip a toggle.
    Toggle,
    /// Next or previous choice, or a number up or down by its step.
    Step(i32),
    /// Pick a choice by index.
    Choose(usize),
    /// Typed text, or a typed number.
    Set(String),
}

/// What Settings shows besides the config: where things live, and the
/// sound cards there are to pick from.
#[derive(Debug, Clone, Default)]
pub struct SettingsInfo {
    pub config_path: PathBuf,
    pub db_path: PathBuf,
    pub offline_dir: PathBuf,
    /// Where cached songs go, and pinned ones.
    pub cache_dir: PathBuf,
    pub pinned_dir: PathBuf,
    pub no_library: bool,
    /// Options a command-line flag set for this run, and the flag, so the
    /// row can say why what's playing differs from what it shows.
    pub overrides: Vec<(Key, String)>,
}

/// The warning shown before bit-perfect is turned on.
pub const BIT_PERFECT_WARNING: &str = "Bit-perfect takes exclusive control of this device. \
Other apps won't be able to play sound through it until PatinaPlayer stops or you turn this off.";

/// Why leveling greys out.
pub const LEVELING_BIT_PERFECT: &str =
    "Bit-perfect is on, and it skips leveling. Set bit-perfect to Off or Auto to level.";

/// The Sources pages: one per kind of source, each showing its group of
/// rows, which Settings leaves out.
pub const GROUP_PLEX: &str = "Plex";
pub const GROUP_SUBSONIC: &str = "Subsonic & Ampache";
pub const GROUP_DLNA: &str = "DLNA";
pub const GROUP_ICECAST: &str = "Icecast";
pub const GROUP_SNAPCAST: &str = "Snapcast";
pub const SOURCE_GROUPS: [&str; 5] = [
    GROUP_PLEX,
    GROUP_SUBSONIC,
    GROUP_DLNA,
    GROUP_ICECAST,
    GROUP_SNAPCAST,
];

/// Which page a kind of server's rows go on.
pub fn group_of(kind: ServerKind) -> &'static str {
    match kind {
        ServerKind::Plex => GROUP_PLEX,
        ServerKind::Subsonic | ServerKind::Ampache => GROUP_SUBSONIC,
        ServerKind::Dlna => GROUP_DLNA,
        ServerKind::Icecast => GROUP_ICECAST,
    }
}

/// Plex converts to AAC where the others make Opus, so the same choices
/// read differently there.
pub const PLEX_STREAM_CHOICES: [(&str, &str); 6] = [
    ("raw", "Original file"),
    ("opus:96", "Opus 96 kbps"),
    ("opus:128", "Opus 128 kbps"),
    ("opus:192", "Opus 192 kbps"),
    ("opus:256", "Opus 256 kbps"),
    ("mp3:320", "MP3 320 kbps"),
];

/// Stream choices for a server: (value, label). The value is
/// "format" or "format:kbps".
pub const STREAM_CHOICES: [(&str, &str); 6] = [
    ("raw", "Original file"),
    ("opus:96", "Opus 96 kbps"),
    ("opus:128", "Opus 128 kbps"),
    ("opus:192", "Opus 192 kbps"),
    ("mp3:192", "MP3 192 kbps"),
    ("mp3:320", "MP3 320 kbps"),
];

/// Read a stream choice back.
pub fn parse_stream(v: &str) -> (StreamFormat, Option<u32>) {
    let (f, k) = v.split_once(':').unwrap_or((v, ""));
    (f.parse().unwrap_or_default(), k.parse().ok())
}

/// What the threads report that Settings shows.
#[derive(Debug, Clone, Default)]
pub struct Live {
    /// A whole-library loudness run is going; None without the library.
    pub measuring: Option<bool>,
    /// Last.fm's status; None without the library.
    pub lastfm: Option<crate::scrobble::ScrobbleStatus>,
    /// ListenBrainz's status; None without the library.
    pub listenbrainz: Option<crate::listenbrainz::LbStatus>,
    /// Devices the shared output can play to, as last looked up.
    pub outputs: Vec<OutDevice>,
    /// The remote control's port while it's on.
    pub remote_port: Option<u16>,
    /// The snapserver's rooms, for the Snapcast page.
    pub snap: SnapLive,
}

/// What the Snapcast page shows of the snapserver's rooms.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SnapLive {
    /// The snapserver they're on.
    pub server: Option<String>,
    pub clients: Vec<crate::cast::snapcast::SnapClient>,
    /// Its streams, to listen to here.
    pub streams: Vec<crate::cast::snapcast::SnapStream>,
    /// Why there are none, or how the last change went.
    pub note: Option<String>,
    pub loading: bool,
}

/// Device choices: the system default, then each device there is, then
/// the configured one if it isn't there now.
pub fn device_options(outputs: &[OutDevice], cur: Option<&str>) -> (Vec<(String, String)>, usize) {
    let mut opts: Vec<(String, String)> = vec![(String::new(), "System default".into())];
    opts.extend(outputs.iter().map(|d| (d.id.clone(), d.label.clone())));
    if let Some(cur) = cur
        && !outputs.iter().any(|d| d.id == cur)
    {
        opts.push((cur.to_string(), format!("{cur} (not connected)")));
    }
    let index = cur
        .and_then(|c| opts.iter().position(|o| o.0 == c))
        .unwrap_or(0);
    (opts, index)
}

/// "44.1 kHz", "48 kHz".
pub fn khz(rate: u32) -> String {
    format!("{} kHz", khz_num(rate))
}

/// "44.1→48k", for a resampling badge.
pub fn resample_badge((from, to): (u32, u32)) -> String {
    format!("{}→{}k", khz_num(from), khz_num(to))
}

fn khz_num(rate: u32) -> String {
    if rate.is_multiple_of(1000) {
        (rate / 1000).to_string()
    } else {
        format!("{:.1}", rate as f64 / 1000.0)
    }
}

/// Rows, grouped under headers, for the Settings view.
pub fn rows(
    cfg: &Config,
    info: &SettingsInfo,
    podcast_tempo: f64,
    podcast_trim: bool,
    devices: &[HwDevice],
    servers: &[ServerStatus],
    live: Live,
) -> Vec<(Option<&'static str>, Setting)> {
    let Live {
        measuring,
        lastfm,
        listenbrainz,
        outputs,
        remote_port,
        snap,
    } = live;
    let lastfm = lastfm.as_ref();
    let mut v: Vec<(Option<&'static str>, Setting)> = Vec::new();
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));

    // Library
    if !info.no_library {
        for f in &cfg.library.folders {
            push(
                "Library",
                Setting {
                    disabled: None,
                    key: Key::Folder(f.clone()),
                    label: f.display().to_string(),
                    help: "A library folder. Removing it takes its tracks out of the index; the files stay where they are.",
                    control: Control::Folder,
                },
            );
        }
        push(
            "Library",
            Setting {
                disabled: None,
                key: Key::AddFolder,
                label: "Add a music folder".into(),
                help: "Index another folder. The scan starts right away.",
                control: Control::Action("Add folder"),
            },
        );
        push(
            "Library",
            Setting {
                disabled: None,
                key: Key::Watch,
                label: "Watch for changes".into(),
                help: "Pick up added, changed and removed files while the player runs.",
                control: Control::Toggle(cfg.library.watch),
            },
        );
        let picks = super::scope::picks(cfg);
        push(
            "Library",
            Setting {
                disabled: None,
                key: Key::Scope,
                label: "Browse".into(),
                help: "Which source Artists, Albums, Songs, Genres, Folders, search, smart playlists and mixes show. The queue and playlists always show everything.",
                control: Control::Choice {
                    index: picks
                        .iter()
                        .position(|p| p == &cfg.library.scope)
                        .unwrap_or(0),
                    options: picks.iter().map(|p| (p.to_config(), p.label())).collect(),
                },
            },
        );
        push(
            "Library",
            Setting {
                disabled: None,
                key: Key::SourceOrder,
                label: "Source order".into(),
                help: "With all sources shown, an album more than one source has shows once, from the first of these. Comma separated: local, a kind of server (plex, subsonic, ampache, dlna) or a server's name. Sources not listed follow.",
                control: Control::Text {
                    value: cfg.library.source_order.join(", "),
                    empty: "local, plex",
                },
            },
        );
        push(
            "Library",
            Setting {
                disabled: None,
                key: Key::BackupLibrary,
                label: "Back up the library".into(),
                help: "Saves a copy of the library database: play counts, ratings, playlists, smart playlists, history, podcast positions. Passwords aren't in it; they're in the keyring.",
                control: Control::Action("Back up…"),
            },
        );
    }

    // Servers, each kind on its own Sources page.
    if !info.no_library {
        for sc in &cfg.servers {
            let group = group_of(sc.kind);
            let status = servers
                .iter()
                .find(|s| s.name == sc.name)
                .map(ServerStatus::summary)
                .unwrap_or_else(|| "starting".into());
            if !sc.kind.logs_in() {
                let host = url::Url::parse(&sc.url)
                    .ok()
                    .and_then(|u| {
                        u.host_str().map(|h| {
                            format!(
                                "{h}{}",
                                u.port().map(|p| format!(":{p}")).unwrap_or_default()
                            )
                        })
                    })
                    .unwrap_or_else(|| sc.url.clone());
                push(
                    group,
                    Setting {
                        disabled: None,
                        key: Key::Server(sc.name.clone()),
                        label: sc.name.clone(),
                        help: if sc.kind == ServerKind::Icecast {
                            "An Icecast server. Its live streams are listed here and in Radio, and read again every few minutes. Edit renames it."
                        } else {
                            "A DLNA server on your network. Sync reads its library again now. Edit renames it."
                        },
                        control: Control::Server(format!("{host} · {status}")),
                    },
                );
                continue;
            }
            let who = if sc.user.is_empty() {
                if sc.kind == ServerKind::Plex {
                    "token".to_string()
                } else {
                    "API key".to_string()
                }
            } else {
                sc.user.clone()
            };
            push(
                group,
                Setting {
                    disabled: None,
                    key: Key::Server(sc.name.clone()),
                    label: sc.name.clone(),
                    help: if sc.kind == ServerKind::Plex {
                        "Sync reads the server's library again now. Edit changes the name, or the address and token for one added by hand."
                    } else {
                        "Sync reads the server's library again now. Edit changes the address, user or password."
                    },
                    control: Control::Server(format!("{} · {who} · {status}", sc.url)),
                },
            );
            let current = match sc.stream {
                StreamFormat::Raw => "raw".to_string(),
                f => format!("{}:{}", f.as_str(), sc.bitrate),
            };
            let choices: &[(&str, &str)] = if sc.kind == ServerKind::Plex {
                &PLEX_STREAM_CHOICES
            } else {
                &STREAM_CHOICES
            };
            let mut options: Vec<(String, String)> = choices
                .iter()
                .map(|(v, l)| (v.to_string(), l.to_string()))
                .collect();
            if !options.iter().any(|o| o.0 == current) {
                options.push((
                    current.clone(),
                    format!("{} {} kbps", sc.stream.as_str(), sc.bitrate),
                ));
            }
            let index = options.iter().position(|o| o.0 == current).unwrap_or(0);
            if sc.kind == ServerKind::Plex {
                let pass = servers
                    .iter()
                    .find(|s| s.name == sc.name)
                    .and_then(|s| s.info.as_ref())
                    .map(|i| i.product.contains("Plex Pass"));
                push(
                    group,
                    Setting {
                        disabled: None,
                        key: Key::ServerExtras(sc.name.clone()),
                        label: format!("{}: Plex Pass features", sc.name),
                        help: match pass {
                            Some(false) => {
                                "Mixes from Plex's sonic analysis, lyrics from Plex, and loudness from Plex's analysis. This server's owner has no Plex Pass, so these stay off whatever this says."
                            }
                            _ => {
                                "Mixes from Plex's sonic analysis, lyrics from Plex, and loudness from Plex's analysis. They need Plex Pass on the server; without them Patina uses Last.fm, LRCLIB and its own measuring."
                            }
                        },
                        control: Control::Toggle(sc.extras),
                    },
                );
            }
            let mode = cfg.lastfm.mode(&sc.name);
            push(
                group,
                Setting {
                    disabled: None,
                    key: Key::ServerScrobble(sc.name.clone()),
                    label: format!("{}: scrobbles", sc.name),
                    help: "Who tells Last.fm about this server's songs. Pick the server if it scrobbles for you (Navidrome's Last.fm agent); both counts every play twice if it does.",
                    control: Control::Choice {
                        options: crate::config::ScrobbleMode::ALL
                            .iter()
                            .map(|m| (m.as_str().to_string(), m.label().to_string()))
                            .collect(),
                        index: crate::config::ScrobbleMode::ALL
                            .iter()
                            .position(|m| *m == mode)
                            .unwrap_or(0),
                    },
                },
            );
            if listenbrainz.as_ref().is_some_and(|l| l.has_token) {
                let mode = cfg.listenbrainz.mode(&sc.name);
                push(
                    group,
                    Setting {
                        disabled: None,
                        key: Key::ServerListenBrainz(sc.name.clone()),
                        label: format!("{}: ListenBrainz", sc.name),
                        help: "Who tells ListenBrainz about this server's songs. Pick the server if it sends them itself (Navidrome's ListenBrainz agent); both counts every play twice if it does.",
                        control: Control::Choice {
                            options: crate::config::ScrobbleMode::ALL
                                .iter()
                                .map(|m| (m.as_str().to_string(), m.label().to_string()))
                                .collect(),
                            index: crate::config::ScrobbleMode::ALL
                                .iter()
                                .position(|m| *m == mode)
                                .unwrap_or(0),
                        },
                    },
                );
            }
            push(
                group,
                Setting {
                    disabled: None,
                    key: Key::ServerStream(sc.name.clone()),
                    label: format!("{}: streaming", sc.name),
                    help: if sc.kind == ServerKind::Plex {
                        "The original file keeps the sound untouched (and lets bit-perfect work). A conversion by Plex saves data on a slow line; Plex makes AAC or MP3."
                    } else {
                        "The original file keeps the sound untouched (and lets bit-perfect work). A transcode saves data on a slow line."
                    },
                    control: Control::Choice { options, index },
                },
            );
        }
        push(
            GROUP_PLEX,
            Setting {
                disabled: None,
                key: Key::PlexSignIn,
                label: "Sign in with Plex".into(),
                help: "Shows a code to enter at plex.tv/link, then lists the servers on your account. Your password never passes through PatinaPlayer.",
                control: Control::Action("Sign in"),
            },
        );
        push(
            GROUP_PLEX,
            Setting {
                disabled: None,
                key: Key::AddPlex,
                label: "Add by address and token".into(),
                help: "A server's address (http://192.168.1.50:32400) and an X-Plex-Token, for a server you'd rather not reach through plex.tv.",
                control: Control::Action("Add by hand"),
            },
        );
        push(
            GROUP_SUBSONIC,
            Setting {
                disabled: None,
                key: Key::AddServer,
                label: "Add a music server".into(),
                help: "Navidrome, Gonic, Airsonic and other Subsonic servers, or Ampache. The password goes in your keyring.",
                control: Control::Action("Add server"),
            },
        );
        push(
            GROUP_DLNA,
            Setting {
                disabled: None,
                key: Key::FindDlna,
                label: "Find DLNA servers".into(),
                help: "MiniDLNA, Gerbera, Jellyfin, Plex, Serviio or a NAS on your network. No login needed.",
                control: Control::Action("Find servers"),
            },
        );
        push(
            GROUP_ICECAST,
            Setting {
                disabled: None,
                key: Key::AddIcecast,
                label: "Add an Icecast server".into(),
                help: "An Icecast 2.4 or newer server, \"host:8000\" or its web address. Its live streams play like radio stations.",
                control: Control::Action("Add server"),
            },
        );
    }

    // Cache and offline
    if !info.no_library {
        let c = &cfg.cache;
        push(
            "Cache and offline",
            Setting {
                disabled: None,
                key: Key::CacheSize,
                label: "Cache size".into(),
                help: "Room for recently played and prefetched songs from your servers. 0 turns it off; pinned songs don't count.",
                control: Control::Number {
                    value: ((c.size_mb * 10 + 512) / 1024) as i64,
                    min: 0,
                    max: (crate::config::MAX_CACHE_MB / 1024 * 10) as i64,
                    step: 10,
                    scale: 10,
                    unit: " GB",
                },
            },
        );
        push(
            "Cache and offline",
            Setting {
                disabled: None,
                key: Key::Prefetch,
                label: "Prefetch".into(),
                help: "Download songs coming up in the queue, nearest first. By size suits a mix of hi-res and MP3.",
                control: Control::Choice {
                    options: vec![
                        ("size".into(), "By size".into()),
                        ("tracks".into(), "By number of songs".into()),
                    ],
                    index: usize::from(c.prefetch == crate::cache::PrefetchMode::Tracks),
                },
            },
        );
        push(
            "Cache and offline",
            Setting {
                disabled: None,
                key: Key::PrefetchAmount,
                label: "Prefetch ahead".into(),
                help: "How far ahead to download. 0 turns prefetch off. It comes out of the cache size.",
                control: match c.prefetch {
                    crate::cache::PrefetchMode::Size => Control::Number {
                        value: c.prefetch_mb as i64,
                        min: 0,
                        max: crate::config::MAX_CACHE_MB as i64,
                        step: 256,
                        scale: 1,
                        unit: " MB",
                    },
                    crate::cache::PrefetchMode::Tracks => Control::Number {
                        value: i64::from(c.prefetch_tracks),
                        min: 0,
                        max: crate::cache::LOOKAHEAD as i64,
                        step: 5,
                        scale: 1,
                        unit: " songs",
                    },
                },
            },
        );
        push(
            "Cache and offline",
            Setting {
                disabled: None,
                key: Key::PauseMetered,
                label: "Hold on metered connections".into(),
                help: "Hold prefetch and offline downloads while NetworkManager says the connection is metered (a phone hotspot).",
                control: Control::Toggle(c.pause_on_metered),
            },
        );
        let current = c.format_label();
        let mut options: Vec<(String, String)> = STREAM_CHOICES
            .iter()
            .map(|(v, l)| (v.to_string(), l.to_string()))
            .collect();
        if !options.iter().any(|o| o.0 == current) {
            options.push((
                current.clone(),
                format!("{} {} kbps", c.format.as_str(), c.bitrate),
            ));
        }
        let index = options.iter().position(|o| o.0 == current).unwrap_or(0);
        push(
            "Cache and offline",
            Setting {
                disabled: None,
                key: Key::CacheFormat,
                label: "Keep songs as".into(),
                help: "The original file, or a conversion the server makes to save space. Converted songs can't play bit-perfect.",
                control: Control::Choice { options, index },
            },
        );
    }

    // Mixes
    if !info.no_library {
        push(
            "Mixes",
            Setting {
                disabled: None,
                key: Key::GenreMatch,
                label: "Genre mixes match".into(),
                help: "Album tags keeps half-tagged albums out; each song's tags follows the songs themselves.",
                control: Control::Choice {
                    options: vec![
                        ("album".into(), "Album tags".into()),
                        ("track".into(), "Each song's tags".into()),
                    ],
                    index: usize::from(cfg.mixes.by_track),
                },
            },
        );
    }

    // Last.fm
    if let Some(st) = lastfm {
        let lf = &cfg.lastfm;
        let (label, action) = if !st.user.is_empty() {
            (format!("Linked as {}", st.user), "Unlink")
        } else if st.linking {
            (
                "Waiting for you to approve it on Last.fm".to_string(),
                "Cancel",
            )
        } else {
            ("Not linked".to_string(), "Link")
        };
        let mut label = label;
        if st.waiting > 0 {
            label.push_str(&format!(
                " · {} scrobble{} waiting",
                st.waiting,
                if st.waiting == 1 { "" } else { "s" }
            ));
        }
        push(
            "Last.fm",
            Setting {
                disabled: None,
                key: Key::LastFmLink,
                label,
                help: "Opens Last.fm's page to approve PatinaPlayer, and finishes on its own once you do. The session key goes in your keyring.",
                control: Control::Action(action),
            },
        );
        let has_builtin = crate::lastfm::builtin().0.is_some();
        push(
            "Last.fm",
            Setting {
                disabled: None,
                key: Key::LastFmKey,
                label: "API key".into(),
                help: "Your own, from last.fm/api/account/create (free). Mixes use it to ask who's similar, and scrobbling needs it with its secret.",
                control: Control::Text {
                    value: lf.api_key.clone(),
                    empty: if has_builtin { "built in" } else { "not set" },
                },
            },
        );
        push(
            "Last.fm",
            Setting {
                disabled: None,
                key: Key::LastFmSecret,
                label: "API secret".into(),
                help: "The shared secret that came with your API key. Scrobbling signs its calls with it.",
                control: Control::Text {
                    value: if lf.api_secret.is_empty() {
                        String::new()
                    } else {
                        "••••••••".into()
                    },
                    empty: if has_builtin && lf.api_key.is_empty() {
                        "built in"
                    } else {
                        "not set"
                    },
                },
            },
        );
        push(
            "Last.fm",
            Setting {
                disabled: None,
                key: Key::Scrobble,
                label: "Scrobble".into(),
                help: "Send plays to Last.fm: half a song or four minutes, whichever is first, for songs over 30 seconds. Podcasts never.",
                control: Control::Toggle(lf.scrobble),
            },
        );
        push(
            "Last.fm",
            Setting {
                disabled: None,
                key: Key::ScrobbleRadio,
                label: "Scrobble radio".into(),
                help: "From the station's song titles (\"Artist - Title\"), once a song has been on a minute. Station metadata is often junk.",
                control: Control::Toggle(lf.scrobble_radio),
            },
        );
        push(
            "Last.fm",
            Setting {
                disabled: None,
                key: Key::LoveStars,
                label: "Love also stars it".into(),
                help: "Loving a song from a server (l, or the heart) also stars it there.",
                control: Control::Toggle(lf.love_stars),
            },
        );
    }

    // ListenBrainz
    if let Some(st) = &listenbrainz {
        let lb = &cfg.listenbrainz;
        let mut label = if !st.user.is_empty() {
            format!("Token · {}", st.user)
        } else if st.has_token {
            "Token · not checked yet".to_string()
        } else {
            "Token".to_string()
        };
        if st.waiting > 0 {
            label.push_str(&format!(
                " · {} listen{} waiting",
                st.waiting,
                if st.waiting == 1 { "" } else { "s" }
            ));
        }
        if let Some(p) = &st.problem {
            label.push_str(&format!(" · {p}"));
        }
        push(
            "ListenBrainz",
            Setting {
                disabled: None,
                key: Key::LbToken,
                label,
                help: "Your user token, from listenbrainz.org/settings. It's checked, then kept in your keyring. Clear it to stop.",
                control: Control::Text {
                    value: if st.has_token {
                        "••••••••".into()
                    } else {
                        String::new()
                    },
                    empty: "not set",
                },
            },
        );
        push(
            "ListenBrainz",
            Setting {
                disabled: None,
                key: Key::LbScrobble,
                label: "Send listens".into(),
                help: "Now Playing and listens, by the same rules as Last.fm: half a song or four minutes. Radio follows Scrobble radio under Last.fm.",
                control: Control::Toggle(lb.scrobble),
            },
        );
        push(
            "ListenBrainz",
            Setting {
                disabled: None,
                key: Key::LbUrl,
                label: "Server".into(),
                help: "Another server with the ListenBrainz API, like a self-hosted ListenBrainz, Maloja or Koito. Leave it empty for listenbrainz.org.",
                control: Control::Text {
                    value: lb.url.clone(),
                    empty: "api.listenbrainz.org",
                },
            },
        );
    }

    // iPod
    push(
        "iPod",
        Setting {
            disabled: None,
            key: Key::IpodFormat,
            label: "Songs it can't play".into(),
            help: "An iPod plays MP3, AAC, ALAC, WAV and AIFF. FLAC, Opus, Vorbis and the rest are converted with ffmpeg on the way. ALAC keeps them lossless; AAC and MP3 fit more on.",
            control: Control::Choice {
                options: crate::ipod::Target::ALL
                    .iter()
                    .map(|t| (t.as_str().to_string(), t.label().to_string()))
                    .collect(),
                index: crate::ipod::Target::ALL
                    .iter()
                    .position(|t| *t == cfg.ipod.target)
                    .unwrap_or(0),
            },
        },
    );

    // Appearance
    push(
        "Appearance",
        Setting {
            disabled: None,
            key: Key::Theme,
            label: "Theme".into(),
            help: if cfg!(target_os = "android") {
                "Runout, System (your phone's Material You colors, light or dark with the phone), plain Light or Dark, OLED true black (saves power on OLED screens), or the pastel kawaii pair."
            } else {
                "Runout, plain Light or Dark, OLED true black (saves power on OLED screens), or the pastel kawaii pair."
            },
            control: {
                // System follows Material You, which only Android has. A
                // config set to it elsewhere still shows it, as plain Dark.
                let themes: Vec<Theme> = Theme::ALL
                    .into_iter()
                    .filter(|t| {
                        *t != Theme::System
                            || cfg!(target_os = "android")
                            || cfg.appearance.theme == Theme::System
                    })
                    .collect();
                Control::Choice {
                    options: themes
                        .iter()
                        .map(|t| (t.as_str().to_string(), t.label().to_string()))
                        .collect(),
                    index: themes
                        .iter()
                        .position(|t| *t == cfg.appearance.theme)
                        .unwrap_or(0),
                }
            },
        },
    );
    let sidebar = |key: Key, label: &str, help: &'static str, now: SidebarMode| Setting {
        disabled: None,
        key,
        label: label.into(),
        help,
        control: Control::Choice {
            options: SidebarMode::ALL
                .iter()
                .map(|m| (m.as_str().to_string(), m.label().to_string()))
                .collect(),
            index: SidebarMode::ALL.iter().position(|m| *m == now).unwrap_or(0),
        },
    };
    push(
        "Appearance",
        sidebar(
            Key::SidebarLandscape,
            "Sidebar, landscape",
            "With the window wider than it's tall. By width: names when there's room, icons when not. The button at the bottom of the sidebar sets this too. Window only, not the TUI.",
            cfg.appearance.sidebar_landscape,
        ),
    );
    push(
        "Appearance",
        sidebar(
            Key::SidebarPortrait,
            "Sidebar, portrait",
            "With the window taller than it's wide. On a phone, Folded keeps the icons on screen instead of behind the menu button. Window only, not the TUI.",
            cfg.appearance.sidebar_portrait,
        ),
    );

    push(
        "Appearance",
        Setting {
            disabled: None,
            key: Key::Backdrop,
            label: "Cover backdrop".into(),
            help: "The playing song's cover, blurred, washed over the theme: behind Now Playing, or behind the views too. Window only, not the TUI.",
            control: Control::Choice {
                options: Backdrop::ALL
                    .iter()
                    .map(|b| (b.as_str().to_string(), b.label().to_string()))
                    .collect(),
                index: Backdrop::ALL
                    .iter()
                    .position(|b| *b == cfg.appearance.backdrop)
                    .unwrap_or(0),
            },
        },
    );
    push(
        "Appearance",
        Setting {
            disabled: (cfg.appearance.backdrop == Backdrop::Off)
                .then_some("Needs the cover backdrop"),
            key: Key::BackdropStrength,
            label: "Backdrop strength".into(),
            help: "How much of the cover shows through. Low keeps the theme's colors; high lets the cover take over.",
            control: Control::Number {
                value: cfg.appearance.backdrop_strength as i64,
                min: 10,
                max: 100,
                step: 10,
                scale: 1,
                unit: "%",
            },
        },
    );

    push(
        "Appearance",
        Setting {
            disabled: None,
            key: Key::CoverAccent,
            label: "Cover accent".into(),
            help: "Color the play button, the seek bar and Now Playing's buttons with a strong color from the playing cover, in place of the theme's. A cover with no strong color keeps the theme's. Window only.",
            control: Control::Toggle(cfg.appearance.cover_accent),
        },
    );
    push(
        "Appearance",
        Setting {
            disabled: None,
            key: Key::MinimalUi,
            label: "Minimal UX".into(),
            help: "Leave out the technical readouts: the bottom bar's limiter, EQ, amp, gain and format badges (the output device becomes a button beside cast and the sleep timer), and Now Playing's format, output and sound chain. The EQ, the amp stack and the limiter still work; they just aren't shown. Window only.",
            control: Control::Toggle(cfg.appearance.minimal),
        },
    );
    if cfg!(target_os = "android") {
        push(
            "Appearance",
            Setting {
                disabled: None,
                key: Key::MinimalDriving,
                label: "Minimal UX while driving".into(),
                help: "Switch to Minimal UX on its own while the phone is in car mode: when Android Auto runs, or a driving mode that puts the phone in car mode. Back to how it was after.",
                control: Control::Toggle(cfg.appearance.minimal_driving),
            },
        );
    }
    push(
        "Appearance",
        Setting {
            disabled: None,
            key: Key::Visualizer,
            label: "Visualizer".into(),
            help: "What Now Playing draws over the cover while a song plays. Clicking (tapping) the cover steps through them too. Window only.",
            control: Control::Choice {
                options: Visualizer::ALL
                    .iter()
                    .map(|v| (v.as_str().to_string(), v.label().to_string()))
                    .collect(),
                index: Visualizer::ALL
                    .iter()
                    .position(|v| *v == cfg.appearance.visualizer)
                    .unwrap_or(0),
            },
        },
    );

    // Snapcast, on its own Sources page.
    push(
        GROUP_SNAPCAST,
        Setting {
            disabled: None,
            key: Key::CastSnapcast,
            label: "Snapcast server".into(),
            help: "A snapserver to play on, \"host\" or \"host:port\", for one that doesn't announce itself. PatinaPlayer adds its stream there itself. Snapservers that announce themselves show up under Play on and here without this.",
            control: Control::Text {
                value: cfg.cast.snapcast.clone().unwrap_or_default(),
                empty: "none",
            },
        },
    );
    push(
        GROUP_SNAPCAST,
        Setting {
            disabled: None,
            key: Key::SnapRefresh,
            label: match &snap.server {
                Some(s) => format!("Rooms on {s}"),
                None => "Rooms".into(),
            },
            help: "The snapclients the snapserver knows. Turn one on to play PatinaPlayer there and nowhere else you haven't picked; turning it off puts it back on what it played before, or on a silent \"Patina-idle\" stream PatinaPlayer adds when the snapserver has nothing else.",
            control: Control::Action(if snap.loading {
                "Looking…"
            } else {
                "Refresh"
            }),
        },
    );
    if let Some(n) = &snap.note {
        push(
            GROUP_SNAPCAST,
            Setting {
                disabled: None,
                key: Key::Info("snapcast"),
                label: "Snapcast".into(),
                help: "",
                control: Control::Info(n.clone()),
            },
        );
    }
    for s in &snap.streams {
        push(
            GROUP_SNAPCAST,
            Setting {
                disabled: None,
                key: Key::SnapListen(s.id.clone()),
                label: format!("Stream: {} ({})", s.id, s.status),
                help: "Plays this stream on this device, as a station (it's added to Radio). It runs about a second ahead of the rooms: PatinaPlayer doesn't keep in step with them the way a snapclient does.",
                control: Control::Action("Listen here"),
            },
        );
    }
    for c in &snap.clients {
        push(
            GROUP_SNAPCAST,
            Setting {
                disabled: (!c.connected).then_some("This snapclient isn't connected right now."),
                key: Key::SnapClient(c.id.clone()),
                label: if c.connected {
                    c.name.clone()
                } else {
                    format!("{} (away)", c.name)
                },
                help: "Plays PatinaPlayer in this room when on. Others in its Snapcast group keep what they're playing.",
                control: Control::Toggle(c.on_patina),
            },
        );
        push(
            GROUP_SNAPCAST,
            Setting {
                disabled: (!c.connected).then_some("This snapclient isn't connected right now."),
                key: Key::SnapVolume(c.id.clone()),
                label: format!("{}: volume", c.name),
                help: "This room's own volume, on top of PatinaPlayer's.",
                control: Control::Number {
                    value: i64::from(c.volume),
                    min: 0,
                    max: 100,
                    step: 5,
                    scale: 1,
                    unit: "%",
                },
            },
        );
    }

    // Other devices
    push(
        "Other devices",
        Setting {
            disabled: None,
            key: Key::RemoteEnabled,
            label: "Remote control".into(),
            help: "Let PatinaPlayer on a phone or another computer on this network control this one: what's playing, volume, the queue. It has to give the code below.",
            control: Control::Toggle(cfg.remote.enabled),
        },
    );
    push(
        "Other devices",
        Setting {
            disabled: (!cfg.remote.enabled).then_some("Needs remote control on"),
            key: Key::RemoteCode,
            label: match (cfg.remote.code.as_str(), remote_port) {
                ("", _) => "Remote control code".into(),
                (c, Some(p)) => format!("Code {c}, port {p}"),
                (c, None) => format!(
                    "Code {c} (not listening: is port {} taken?)",
                    cfg.remote.port
                ),
            },
            help: "What the other player asks for. A new code shuts out anyone who had the old one.",
            control: Control::Action("New code"),
        },
    );
    push(
        "Other devices",
        Setting {
            disabled: None,
            key: Key::ControlAnother,
            label: "Control another player".into(),
            help: "Steer PatinaPlayer on another computer or phone on this network from here. It needs remote control on, and you'll need its code.",
            control: Control::Action("Find players"),
        },
    );

    // Desktop
    push(
        "Desktop",
        Setting {
            disabled: None,
            key: Key::Tray,
            label: "Tray icon".into(),
            help: "An icon in the system tray: click it to show or hide the window, middle-click to play or pause, right-click for a menu. Desktop app only.",
            control: Control::Toggle(cfg.desktop.tray),
        },
    );
    push(
        "Desktop",
        Setting {
            disabled: (!cfg.desktop.tray).then_some("Needs the tray icon"),
            key: Key::CloseToTray,
            label: "Close to tray".into(),
            help: "Closing the window hides it to the tray and keeps playing. Off, closing quits. Ctrl+Q always quits.",
            control: Control::Toggle(cfg.desktop.close_to_tray),
        },
    );
    push(
        "Desktop",
        Setting {
            disabled: None,
            key: Key::Display,
            label: "Display server".into(),
            help: "How the window reaches the screen. Automatic uses Wayland when the desktop has it, X11 otherwise. X11 goes through XWayland on a Wayland desktop, for when something works better there (a window position remembered, a screen recorder). Takes effect the next time the app starts.",
            control: Control::Choice {
                options: vec![
                    ("auto".into(), "Automatic (Wayland)".into()),
                    ("x11".into(), "X11".into()),
                ],
                index: usize::from(cfg.desktop.x11),
            },
        },
    );

    // Connections
    push(
        "Connections",
        Setting {
            disabled: None,
            key: Key::CaFile,
            label: "Extra trusted certificate".into(),
            help: "A PEM file with your own certificate authority, for servers whose HTTPS certificate it signed (a homelab CA, step-ca). Trusted on top of what the system trusts, for servers and for streams. Takes effect the next time the app starts.",
            control: Control::Text {
                value: cfg
                    .network
                    .ca_file
                    .as_deref()
                    .map(crate::config::contract_tilde)
                    .unwrap_or_default(),
                empty: "none",
            },
        },
    );
    if crate::extra_certs::phone_supported() {
        push(
            "Connections",
            Setting {
                disabled: None,
                key: Key::TrustPhoneCerts,
                label: "Trust certificates installed on this phone".into(),
                help: "Certificates you added in Android's settings (Security, Encryption & credentials, Install a certificate). Android keeps them from apps unless an app chooses to trust them, since anyone who gets one onto the phone can read its HTTPS. Takes effect the next time the app starts.",
                control: Control::Toggle(cfg.network.trust_phone_certs),
            },
        );
    }

    // Playback
    push(
        "Playback",
        Setting {
            disabled: None,
            key: Key::StartVolume,
            label: "Starting volume".into(),
            help: "Volume the player starts at.",
            control: Control::Number {
                value: cfg.playback.volume as i64,
                min: 0,
                max: 100,
                step: 5,
                scale: 1,
                unit: "%",
            },
        },
    );
    push(
        "Playback",
        Setting {
            disabled: None,
            key: Key::FadeMs,
            label: "Fades".into(),
            help: "Fade on pause, resume, seek and stop. 0 turns it off.",
            control: Control::Number {
                value: cfg.playback.fade_ms as i64,
                min: 0,
                max: 2000,
                step: 50,
                scale: 1,
                unit: " ms",
            },
        },
    );

    // Leveling
    let lv = &cfg.leveling;
    let off = (cfg.output.bit_perfect == BitPerfect::On).then_some(LEVELING_BIT_PERFECT);
    let mut lpush = |s: Setting| push("Leveling", Setting { disabled: off, ..s });
    lpush(Setting {
        key: Key::LevelMode,
        label: "Leveling".into(),
        help: "Evens out loudness between songs. Smart keeps an album's own dynamics while it plays in order and levels song by song on shuffle and in mixes.",
        control: Control::Choice {
            options: crate::level::LevelMode::ALL
                .iter()
                .map(|m| (m.as_str().to_string(), m.label().to_string()))
                .collect(),
            index: crate::level::LevelMode::ALL
                .iter()
                .position(|m| *m == lv.mode)
                .unwrap_or(3),
        },
        disabled: None,
    });
    lpush(Setting {
        key: Key::LevelTarget,
        label: "Target loudness".into(),
        help: "-18 LUFS is the ReplayGain reference. Higher is louder, with less room before peaks have to be held back.",
        control: Control::Number {
            value: lv.target.round() as i64,
            min: crate::level::TARGET_MIN as i64,
            max: crate::level::TARGET_MAX as i64,
            step: 1,
            scale: 1,
            unit: " LUFS",
        },
        disabled: None,
    });
    lpush(Setting {
        key: Key::LevelFallback,
        label: "Gain before measuring".into(),
        help: "For a song with no ReplayGain that hasn't been measured yet. It gets measured as it downloads or comes up in the queue.",
        control: Control::Number {
            value: lv.fallback.round() as i64,
            min: crate::level::FALLBACK_MIN as i64,
            max: crate::level::FALLBACK_MAX as i64,
            step: 1,
            scale: 1,
            unit: " dB",
        },
        disabled: None,
    });
    lpush(Setting {
        key: Key::ClipGuard,
        label: "Keep peaks from clipping".into(),
        help: "Holds the gain down so a song's loudest peak stays under full scale.",
        control: Control::Toggle(lv.clip_guard),
        disabled: None,
    });
    lpush(Setting {
        key: Key::LiveMusic,
        label: "Live normalizer: music".into(),
        help: "Follows songs not measured yet as they play, instead of the fixed gain. Audibly worse than a measured gain.",
        control: Control::Toggle(lv.live_music),
        disabled: None,
    });
    lpush(Setting {
        key: Key::LiveRadio,
        label: "Live normalizer: radio".into(),
        help: "Radio and podcasts can't be measured ahead, so this rides their level as they play.",
        control: Control::Toggle(lv.live_streams),
        disabled: None,
    });
    if let Some(running) = measuring {
        // Measuring only fills in the index, so it stays open either way.
        push(
            "Leveling",
            Setting {
                key: Key::MeasureLibrary,
                label: "Measure the library".into(),
                help: "Measure every local song without ReplayGain tags now, in the background, instead of as each comes up.",
                control: Control::Action(if running {
                    "Stop measuring"
                } else {
                    "Measure now"
                }),
                disabled: None,
            },
        );
    }

    // Limiter
    push(
        "Limiter",
        Setting {
            key: Key::Limiter,
            label: "True-peak limiter".into(),
            help: "Last in the chain, so EQ boosts and leveling never clip. Below the ceiling it leaves the sound alone, bit for bit.",
            control: Control::Toggle(cfg.limiter.on),
            disabled: None,
        },
    );
    push(
        "Limiter",
        Setting {
            key: Key::LimiterCeiling,
            label: "Ceiling".into(),
            help: "How high peaks may go, between samples included. -1 dBTP leaves room for DACs that clip a little early.",
            control: Control::Number {
                value: (cfg.limiter.ceiling_db * 10.0).round() as i64,
                min: -60,
                max: 0,
                step: 1,
                scale: 10,
                unit: " dBTP",
            },
            disabled: None,
        },
    );

    // Channel tools
    let chc = &cfg.channel;
    let ch_off = (!chc.on).then_some("Channel tools are off");
    push(
        "Channel tools",
        Setting {
            key: Key::ChannelOn,
            label: "Channel tools".into(),
            help: "Mono, width, crossfeed and balance, after the EQ. Off bypasses all four at once, for a quick A/B.",
            control: Control::Toggle(chc.on),
            disabled: None,
        },
    );
    push(
        "Channel tools",
        Setting {
            key: Key::ChannelMono,
            label: "Mono".into(),
            help: "Both speakers play the same thing. For one earbud, or a speaker in another room.",
            control: Control::Toggle(chc.mono),
            disabled: ch_off,
        },
    );
    push(
        "Channel tools",
        Setting {
            key: Key::ChannelWidth,
            label: "Stereo width".into(),
            help: "0% is mono, 100% untouched, 200% twice as wide. Wider makes the sides louder.",
            control: Control::Number {
                value: chc.width as i64,
                min: 0,
                max: 200,
                step: 10,
                scale: 1,
                unit: "%",
            },
            disabled: ch_off,
        },
    );
    push(
        "Channel tools",
        Setting {
            key: Key::ChannelCrossfeed,
            label: "Crossfeed".into(),
            help: "For headphones: a little of each side's bass reaches the other ear, the way speakers sound. Takes the edge off hard-panned old stereo.",
            control: Control::Choice {
                options: crate::dsp::channel::Crossfeed::ALL
                    .iter()
                    .map(|c| (c.as_str().to_string(), c.label().to_string()))
                    .collect(),
                index: crate::dsp::channel::Crossfeed::ALL
                    .iter()
                    .position(|c| *c == chc.crossfeed)
                    .unwrap_or(0),
            },
            disabled: ch_off,
        },
    );
    push(
        "Channel tools",
        Setting {
            key: Key::ChannelBalance,
            label: "Balance".into(),
            help: "Negative leans left, positive right. The far side is turned down; nothing is turned up.",
            control: Control::Number {
                value: chc.balance as i64,
                min: -100,
                max: 100,
                step: 5,
                scale: 1,
                unit: "",
            },
            disabled: ch_off,
        },
    );

    // Output
    #[cfg(not(target_os = "android"))]
    let backends = [
        (Backend::Auto, "auto", "PipeWire, else ALSA"),
        (Backend::PipeWire, "pipewire", "PipeWire"),
        (Backend::Alsa, "alsa", "ALSA"),
        (Backend::Null, "null", "None (silent)"),
    ];
    // Android has one way out.
    #[cfg(target_os = "android")]
    let backends = [
        (Backend::Auto, "auto", "Android (AAudio)"),
        (Backend::Null, "null", "None (silent)"),
    ];
    push(
        "Output",
        Setting {
            disabled: None,
            key: Key::Backend,
            label: "Output".into(),
            help: "Where sound goes when it isn't playing bit-perfect.",
            control: Control::Choice {
                options: backends
                    .iter()
                    .map(|(_, v, l)| (v.to_string(), l.to_string()))
                    .collect(),
                index: backends
                    .iter()
                    .position(|(b, _, _)| *b == cfg.output.backend)
                    .unwrap_or(0),
            },
        },
    );
    let (options, index) = device_options(&outputs, cfg.output.device.as_deref());
    push(
        "Output",
        Setting {
            disabled: (cfg.output.backend == Backend::Null)
                .then_some("Output is set to none: there's no device to pick."),
            key: Key::Device,
            label: "Device".into(),
            help: "Where the sound goes. Also on the bottom bar: click the output there.",
            control: Control::Choice { options, index },
        },
    );
    push(
        "Output",
        Setting {
            disabled: None,
            key: Key::BufferMs,
            label: "Buffer".into(),
            help: "Output latency. Raise it if you hear dropouts.",
            control: Control::Number {
                value: cfg.output.buffer_ms as i64,
                min: 50,
                max: 1000,
                step: 50,
                scale: 1,
                unit: " ms",
            },
        },
    );

    let mut rates: Vec<(String, String)> = vec![("match".into(), "Match the source".into())];
    rates.extend(RATES.iter().map(|r| (r.to_string(), khz(*r))));
    if cfg.output.rate != 0 && !RATES.contains(&cfg.output.rate) {
        rates.push((cfg.output.rate.to_string(), khz(cfg.output.rate)));
    }
    let index = rates
        .iter()
        .position(|(v, _)| v.parse::<u32>().unwrap_or(0) == cfg.output.rate)
        .unwrap_or(0);
    push(
        "Output",
        Setting {
            disabled: None,
            key: Key::OutRate,
            label: "Sample rate".into(),
            help: "Match plays each album at its own rate. A fixed rate resamples everything to it. Bit-perfect ignores this.",
            control: Control::Choice {
                options: rates,
                index,
            },
        },
    );
    push(
        "Output",
        Setting {
            disabled: None,
            key: Key::Resampler,
            label: "Resampler".into(),
            help: "Fast skips the anti-aliasing filter. Balanced is a short sinc filter. Best is a long one, run by FFT.",
            control: Control::Choice {
                options: Quality::ALL
                    .iter()
                    .map(|q| (q.as_str().to_string(), q.label().to_string()))
                    .collect(),
                index: Quality::ALL
                    .iter()
                    .position(|q| *q == cfg.output.resampler)
                    .unwrap_or(1),
            },
        },
    );
    push(
        "Output",
        Setting {
            disabled: (cfg.output.backend == Backend::PipeWire)
                .then_some("PipeWire takes float and picks the device's format itself."),
            key: Key::OutFormat,
            label: "Sample format".into(),
            help: "What ALSA is sent. Auto takes the best the device accepts. PipeWire always takes float.",
            control: Control::Choice {
                options: SampleFormat::ALL
                    .iter()
                    .map(|f| (f.as_str().to_string(), f.label().to_string()))
                    .collect(),
                index: SampleFormat::ALL
                    .iter()
                    .position(|f| *f == cfg.output.format)
                    .unwrap_or(0),
            },
        },
    );
    push(
        "Output",
        Setting {
            disabled: None,
            key: Key::Dither,
            label: "Dither".into(),
            help: "TPDF dither when ALSA gets 16 or 24-bit. Trades rounding distortion for a hiss far below hearing.",
            control: Control::Toggle(cfg.output.dither),
        },
    );
    push(
        "Output",
        Setting {
            disabled: None,
            key: Key::Crossfade,
            label: "Crossfade".into(),
            help: "Fade each song into the next. Never between songs that follow on from each other on an album.",
            control: Control::Number {
                value: (cfg.output.crossfade_ms / 100) as i64,
                min: 0,
                max: 120,
                step: 5,
                scale: 10,
                unit: " s",
            },
        },
    );

    // Bit-perfect
    let modes = [
        (BitPerfect::Off, "Off"),
        (BitPerfect::On, "On, for local files"),
        (
            BitPerfect::Auto,
            "Auto, whenever nothing changes the sound (leveling off)",
        ),
    ];
    push(
        "Bit-perfect",
        Setting {
            disabled: None,
            key: Key::BitPerfect,
            label: "Bit-perfect".into(),
            help: if cfg!(target_os = "android") {
                "Local files go straight to a USB DAC, untouched. Needs Android 14 or later, and a DAC Android offers bit-perfect for."
            } else {
                "Local files go straight to the DAC, untouched. Takes the card for itself while playing."
            },
            control: Control::Choice {
                options: modes
                    .iter()
                    .map(|(m, l)| (m.as_str().to_string(), l.to_string()))
                    .collect(),
                index: modes
                    .iter()
                    .position(|(m, _)| *m == cfg.output.bit_perfect)
                    .unwrap_or(0),
            },
        },
    );
    let first = if cfg!(target_os = "android") {
        "First USB DAC"
    } else {
        "First sound card"
    };
    let mut opts: Vec<(String, String)> = vec![(String::new(), first.into())];
    opts.extend(devices.iter().map(|d| (d.id.clone(), d.name.clone())));
    if let Some(cur) = &cfg.output.bit_perfect_device
        && !devices.iter().any(|d| &d.id == cur)
    {
        opts.push((cur.clone(), format!("{cur} (not connected)")));
    }
    let index = cfg
        .output
        .bit_perfect_device
        .as_ref()
        .and_then(|cur| opts.iter().position(|o| &o.0 == cur))
        .unwrap_or(0);
    push(
        "Bit-perfect",
        Setting {
            disabled: None,
            key: Key::BitPerfectDevice,
            label: "Bit-perfect device".into(),
            help: if cfg!(target_os = "android") {
                "The USB DAC bit-perfect playback takes over."
            } else {
                "The sound card bit-perfect playback takes over."
            },
            control: Control::Choice {
                options: opts,
                index,
            },
        },
    );

    // Lyrics
    push(
        "Lyrics",
        Setting {
            disabled: None,
            key: Key::LyricsOnline,
            label: "Look lyrics up online".into(),
            help: "Ask LRCLIB (lrclib.net) when the song, its folder and its server have none. Only ever when you press Lyrics.",
            control: Control::Toggle(cfg.lyrics.online),
        },
    );
    push(
        "Lyrics",
        Setting {
            disabled: None,
            key: Key::LyricsCenter,
            label: "Keep the playing line in the middle".into(),
            help: "Synced lyrics scroll so the line playing stays in the middle, larger, with the others dimmed. Off shows them from a couple of lines before it, at the top.",
            control: Control::Toggle(cfg.lyrics.center),
        },
    );

    // Podcasts
    push(
        "Podcasts",
        Setting {
            disabled: None,
            key: Key::PodcastSpeed,
            label: "Podcast speed".into(),
            help: "Speed with pitch kept. Podcasts only; music and radio never change speed.",
            control: Control::Number {
                value: (podcast_tempo * 10.0).round() as i64,
                min: 5,
                max: 30,
                step: 1,
                scale: 10,
                unit: "x",
            },
        },
    );
    push(
        "Podcasts",
        Setting {
            disabled: None,
            key: Key::PodcastTrim,
            label: "Trim silences".into(),
            help: "Cut pauses over 0.7 s down to a quarter second. Podcasts only.",
            control: Control::Toggle(podcast_trim),
        },
    );

    // Files
    let file = |label: &'static str, p: &PathBuf| Setting {
        disabled: None,
        key: Key::Info(label),
        label: label.into(),
        help: "",
        control: Control::Info(p.display().to_string()),
    };
    push("Files", file("Config file", &info.config_path));
    if !info.no_library {
        push("Files", file("Library index", &info.db_path));
        push("Files", file("Downloaded episodes", &info.offline_dir));
        push("Files", file("Song cache", &info.cache_dir));
        push("Files", file("Pinned songs", &info.pinned_dir));
    }
    // A flag on the command line wins over the file for this run.
    for (key, flag) in &info.overrides {
        for (_, s) in v.iter_mut().filter(|(_, s)| &s.key == key) {
            s.label = format!("{}  ({flag} this run)", s.label);
        }
    }
    if cfg!(target_os = "android") {
        v = for_android(v);
    }
    v
}

/// Groups that only mean something on the desktop: the tray, iPod sync
/// (libgpod, off on Android), and file paths inside the app's private
/// storage, which nothing on the phone can open.
const DESKTOP_GROUPS: &[&str] = &["Desktop", "iPod", "Files"];

/// Settings that do nothing on Android. AAudio always takes float, so
/// there's no sample format to pick and nothing to dither. Metered
/// connections are spotted through NetworkManager, which Android doesn't
/// have.
const DESKTOP_KEYS: &[Key] = &[Key::OutFormat, Key::Dither, Key::PauseMetered];

/// Help text endings that only tell the desktop app from the terminal one.
const WINDOW_ONLY: &[&str] = &[" Window only, not the TUI.", " Window only."];

/// The rows as the Android app shows them: without the desktop-only ones,
/// and without help text about the desktop. Not behind `cfg` so the tests
/// run it on any machine.
pub fn for_android(
    rows: Vec<(Option<&'static str>, Setting)>,
) -> Vec<(Option<&'static str>, Setting)> {
    rows.into_iter()
        .filter(|(g, s)| {
            !g.is_some_and(|g| DESKTOP_GROUPS.contains(&g)) && !DESKTOP_KEYS.contains(&s.key)
        })
        .map(|(g, mut s)| {
            for end in WINDOW_ONLY {
                if let Some(h) = s.help.strip_suffix(end) {
                    s.help = h;
                    break;
                }
            }
            (g, s)
        })
        .collect()
}

/// The new value for a numeric or choice control after `change`, or None
/// if it doesn't apply.
pub fn stepped(control: &Control, change: &Change) -> Option<Control> {
    match (control, change) {
        (Control::Toggle(b), Change::Toggle | Change::Step(_)) => Some(Control::Toggle(!b)),
        (Control::Choice { options, index }, Change::Step(d)) => {
            let n = options.len() as i64;
            if n == 0 {
                return None;
            }
            let i = (*index as i64 + *d as i64).rem_euclid(n) as usize;
            Some(Control::Choice {
                options: options.clone(),
                index: i,
            })
        }
        (Control::Choice { options, .. }, Change::Choose(i)) if *i < options.len() => {
            Some(Control::Choice {
                options: options.clone(),
                index: *i,
            })
        }
        (
            Control::Number {
                value,
                min,
                max,
                step,
                scale,
                unit,
            },
            change,
        ) => {
            let v = match change {
                Change::Step(d) => value + step * *d as i64,
                Change::Set(t) => {
                    let t = t.trim().trim_end_matches(unit.trim()).trim();
                    let f: f64 = t.parse().ok()?;
                    (f * *scale as f64).round() as i64
                }
                _ => return None,
            };
            Some(Control::Number {
                value: v.clamp(*min, *max),
                min: *min,
                max: *max,
                step: *step,
                scale: *scale,
                unit,
            })
        }
        (Control::Text { empty, .. }, Change::Set(t)) => Some(Control::Text {
            value: t.trim().to_string(),
            empty,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn num(value: i64) -> Control {
        Control::Number {
            value,
            min: 5,
            max: 30,
            step: 1,
            scale: 10,
            unit: "x",
        }
    }

    #[test]
    fn command_line_flags_are_named_on_their_rows() {
        let info = SettingsInfo {
            overrides: vec![(Key::Backend, "--backend null".into())],
            ..Default::default()
        };
        let v = rows(
            &Config::default(),
            &info,
            1.0,
            false,
            &[],
            &[],
            Live::default(),
        );
        let label = |k: Key| {
            v.iter()
                .find(|(_, s)| s.key == k)
                .map(|(_, s)| s.label.clone())
                .unwrap()
        };
        assert!(label(Key::Backend).ends_with("(--backend null this run)"));
        assert!(!label(Key::BufferMs).contains("this run"));
    }

    #[test]
    fn android_leaves_out_the_desktop_only_settings() {
        let all = rows(
            &Config::default(),
            &SettingsInfo::default(),
            1.0,
            false,
            &[],
            &[],
            Live::default(),
        );
        let phone = for_android(all.clone());
        let has =
            |v: &[(Option<&'static str>, Setting)], k: &Key| v.iter().any(|(_, s)| &s.key == k);
        for k in [
            Key::Tray,
            Key::CloseToTray,
            Key::Display,
            Key::IpodFormat,
            Key::OutFormat,
            Key::Dither,
            Key::PauseMetered,
            Key::Info("Config file"),
        ] {
            assert!(has(&all, &k), "{k:?} should be there on the desktop");
            assert!(!has(&phone, &k), "{k:?} shouldn't be on Android");
        }
        for g in DESKTOP_GROUPS {
            assert!(
                !phone.iter().any(|(pg, _)| pg == &Some(*g)),
                "{g} on Android"
            );
        }
        // What works on a phone stays.
        for k in [
            Key::Theme,
            Key::Backend,
            Key::BufferMs,
            Key::BitPerfect,
            Key::Backdrop,
        ] {
            assert!(has(&phone, &k), "{k:?} should stay on Android");
        }
        assert!(!phone.iter().any(|(_, s)| s.help.contains("Window only")));
        assert!(all.iter().any(|(_, s)| s.help.contains("Window only")));
    }

    #[test]
    fn numbers_step_clamp_and_parse() {
        assert_eq!(stepped(&num(10), &Change::Step(1)), Some(num(11)));
        assert_eq!(stepped(&num(30), &Change::Step(1)), Some(num(30)));
        assert_eq!(
            stepped(&num(10), &Change::Set("1.5x".into())),
            Some(num(15))
        );
        assert_eq!(stepped(&num(10), &Change::Set("nope".into())), None);
        assert_eq!(num(12).display(), "1.2x");
    }

    #[test]
    fn choices_wrap() {
        let c = Control::Choice {
            options: vec![("a".into(), "A".into()), ("b".into(), "B".into())],
            index: 1,
        };
        assert_eq!(stepped(&c, &Change::Step(1)).unwrap().display(), "A");
        assert_eq!(stepped(&c, &Change::Step(-1)).unwrap().display(), "A");
    }
}
