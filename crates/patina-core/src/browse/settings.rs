//! The Settings view as data: every option in config.toml, with the kind
//! of control it needs and how a change applies. Both frontends draw these
//! rows and send changes back through [`super::Browser::change_setting`],
//! which writes the file (comments kept) and applies the change live where
//! it can.

use std::path::PathBuf;

use crate::audio::output::exclusive::HwDevice;
use crate::audio::output::{Backend, BitPerfect, OutDevice, RATES, SampleFormat};
use crate::config::{Backdrop, Config, Layout, MiniLook, SidebarMode, Theme, Visualizer};
use crate::control::wire::Fixed;
use crate::dsp::resample::Quality;
use crate::remote::{ServerKind, ServerStatus, StreamFormat};

mod appearance;
mod channel;
mod connections;
mod desktop;
mod files;
mod leveling;
mod library;
mod limiter;
mod lyrics;
mod mixes;
mod output;
mod output_on;
mod playback;
mod podcasts;
mod remote_control;

/// How the Mini Player looks. It goes by a name rather than as a key of its
/// own: a player from before 5.3 that controls this one couldn't read
/// that, and Settings wouldn't open there.
pub const MINI_PLAYER: Key = Key::Info("mini-player");

/// The most devices Output On plays on at once. By a name for the same
/// reason.
pub const MOST_ROOMS: Key = Key::Info("output-on-most");

/// Which option a row is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Key {
    /// A library folder; its row removes it.
    Folder(#[serde(with = "crate::control::wire::path")] PathBuf),
    AddFolder,
    /// Folders that stay out of the library.
    LeaveOut,
    Watch,
    /// Save a copy of the library database somewhere.
    BackupLibrary,
    /// Which source browsing shows.
    Scope,
    /// Which source an album shared by several comes from.
    SourceOrder,
    Theme,
    /// How the window is laid out.
    Layout,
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
    /// The AppImage's entry in the app menu.
    MenuEntry,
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
    /// Let them play their own music on this device.
    PlayHere,
    /// Whoever does now: its row ends that.
    EndGuest,
    /// What this player is called on the other device.
    PlayerName,
    /// Make up a new remote control code.
    RemoteCode,
    /// A player controlling this one, by its id: its row ends that.
    ShowOut(String),
    /// Find another player to control. The window does it.
    ControlAnother,
    /// Find another device to play on. The window does it.
    PlayOnDevice,
    /// Which one to control as soon as the app starts.
    ControlOnStart,
    /// Play on whoever starts controlling this one.
    RemoteStream,
    /// Pause while this one controls another.
    RemotePause,
    /// A PEM file of CAs to trust too.
    CaFile,
    /// Android: trust certificates installed on the phone.
    TrustPhoneCerts,
    /// Rows that go by a name: read-only facts, such as where files are, and
    /// what came after others were already asking for these ([`MINI_PLAYER`]).
    Info(#[serde(deserialize_with = "crate::control::wire::fixed")] Fixed),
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
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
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
        #[serde(deserialize_with = "crate::control::wire::fixed")]
        unit: Fixed,
    },
    /// Free text, like a device name. Empty means the default.
    Text {
        value: String,
        #[serde(deserialize_with = "crate::control::wire::fixed")]
        empty: Fixed,
    },
    /// A library folder, removable.
    Folder,
    /// A button.
    Action(#[serde(deserialize_with = "crate::control::wire::fixed")] Fixed),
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

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Setting {
    pub key: Key,
    pub label: String,
    /// One line on what it does, for a tooltip or the TUI's hint line.
    #[serde(deserialize_with = "crate::control::wire::fixed")]
    pub help: Fixed,
    pub control: Control,
    /// Greyed out, and why: leveling while bit-perfect is on.
    #[serde(deserialize_with = "crate::control::wire::fixed_opt")]
    pub disabled: Option<Fixed>,
}

impl Setting {
    /// The value as its row shows it.
    pub fn display(&self) -> String {
        let all = self.control.display();
        match &self.control {
            // Which player: where it is only shows in the list.
            Control::Choice { options, index } if self.key == Key::ControlOnStart => {
                let addr = options.get(*index).map_or("", |o| &o.0);
                let name = all.strip_suffix(&format!(" - {addr}"));
                name.map_or_else(|| all.clone(), str::to_string)
            }
            _ => all,
        }
    }
}

/// A change to a setting, as a frontend expresses it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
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
    /// The players controlling this one.
    pub controllers: Vec<crate::cast::Target>,
    /// Who plays on this device from another one.
    pub guest: Option<String>,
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

/// What every group of rows is made from: [`rows`]'s arguments.
#[derive(Clone, Copy)]
struct Ctx<'a> {
    cfg: &'a Config,
    info: &'a SettingsInfo,
    podcast_tempo: f64,
    podcast_trim: bool,
    devices: &'a [HwDevice],
    servers: &'a [ServerStatus],
    measuring: Option<bool>,
    lastfm: Option<&'a crate::scrobble::ScrobbleStatus>,
    listenbrainz: &'a Option<crate::listenbrainz::LbStatus>,
    outputs: &'a [OutDevice],
    remote_port: Option<u16>,
    controllers: &'a [crate::cast::Target],
    guest: Option<&'a str>,
    snap: &'a SnapLive,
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
        controllers,
        guest,
        snap,
    } = live;
    let lastfm = lastfm.as_ref();
    let c = Ctx {
        cfg,
        info,
        podcast_tempo,
        podcast_trim,
        devices,
        servers,
        measuring,
        lastfm,
        listenbrainz: &listenbrainz,
        outputs: &outputs,
        remote_port,
        controllers: &controllers,
        guest: guest.as_deref(),
        snap: &snap,
    };
    let mut v: Vec<(Option<&'static str>, Setting)> = Vec::new();
    library::rows(&mut v, &c);
    mixes::rows(&mut v, &c);
    appearance::rows(&mut v, &c);
    output_on::rows(&mut v, &c);
    remote_control::rows(&mut v, &c);
    desktop::rows(&mut v, &c);
    connections::rows(&mut v, &c);
    playback::rows(&mut v, &c);
    leveling::rows(&mut v, &c);
    limiter::rows(&mut v, &c);
    channel::rows(&mut v, &c);
    output::rows(&mut v, &c);
    lyrics::rows(&mut v, &c);
    podcasts::rows(&mut v, &c);
    files::rows(&mut v, &c);
    // A flag on the command line wins over the file for this run.
    for (key, flag) in &info.overrides {
        for (_, s) in v.iter_mut().filter(|(_, s)| &s.key == key) {
            s.label = format!("{}  ({flag} this run)", s.label);
        }
    }
    if cfg!(target_os = "android") {
        v = for_android(v);
    }
    if let Some(shown_here) = crate::system::get().settings {
        v = shown_here(v);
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
const DESKTOP_KEYS: &[Key] = &[
    Key::OutFormat,
    Key::Dither,
    Key::PauseMetered,
    // A phone's own media volume is the volume.
    Key::StartVolume,
];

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
            Key::StartVolume,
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
            Key::Layout,
            MINI_PLAYER,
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
