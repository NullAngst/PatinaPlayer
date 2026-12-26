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

mod appearance;
mod codes;
mod edit;
mod load;
mod paths;
mod raw;
mod scrobbling;
mod sections;
mod template;

pub use appearance::*;
pub use codes::close_to_others;
pub use edit::*;
pub use paths::*;
use raw::*;
pub use scrobbling::*;
pub use sections::*;
pub use template::*;

/// The biggest cache Settings offers: a terabyte.
pub const MAX_CACHE_MB: u64 = 1024 * 1024;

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

    /// Other people on this computer can read a config, but not one with a
    /// remote control code in it.
    #[test]
    fn a_config_with_a_code_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "# mine\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let mode = || std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        set_value(&path, "remote", "code", "").unwrap();
        assert_eq!(mode(), 0o644);
        let mut known = Config::default();
        known.remote.players.push(KnownPlayer {
            name: "Attic".into(),
            addr: "10.0.0.9:7373".into(),
            code: "12345678".into(),
        });
        set_players(&path, &known.remote).unwrap();
        assert_eq!(mode(), 0o600);
        set_value(&path, "playback", "volume", 50i64).unwrap();
        assert_eq!(mode(), 0o600);

        // One saved before that was seen to, or changed by hand since.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        close_to_others(&path, &Config::default()).unwrap();
        assert_eq!(mode(), 0o644, "no codes");
        close_to_others(&path, &known).unwrap();
        assert_eq!(mode(), 0o600);
    }

    /// The devices played on, and their codes, are kept like those.
    #[test]
    fn devices_to_play_on_are_kept() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[cast]\nsnapcast = \"den\" # mine\n").unwrap();
        let tv = KnownPlayer {
            name: "TV".into(),
            addr: "10.0.0.7:7373".into(),
            code: "12345678".into(),
        };
        set_play_devices(&path, std::slice::from_ref(&tv)).unwrap();
        let cast = Config::load_from(&path).unwrap().cast;
        assert_eq!(
            (cast.players, cast.snapcast.as_deref()),
            (vec![tv], Some("den"))
        );
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        set_play_devices(&path, &[]).unwrap();
        assert!(Config::load_from(&path).unwrap().cast.players.is_empty());
    }

    /// From when it was only the last player controlled.
    #[test]
    fn the_player_controlled_last_is_still_known() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let old = "[remote]\nport = 7374\ncontrol = \"10.0.0.9:7373\"\n\
                   control_code = \"12345678\"\ncontrol_name = \"Attic\"\n\n[network]\n# mine\n";
        std::fs::write(&path, old).unwrap();
        let mut r = Config::load_from(&path).unwrap().remote;
        let attic = KnownPlayer {
            name: "Attic".into(),
            addr: "10.0.0.9:7373".into(),
            code: "12345678".into(),
        };
        assert_eq!(r.players, std::slice::from_ref(&attic));
        r.players.insert(
            0,
            KnownPlayer {
                name: "Den".into(),
                addr: "den.local:7373".into(),
                ..attic
            },
        );
        r.control_on_start = Some("10.0.0.9:7373".into());
        set_players(&path, &r).unwrap();
        assert_eq!(Config::load_from(&path).unwrap().remote, r);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("control_name") && text.contains("# mine"),
            "{text}"
        );
        // None left, and one to start with that isn't there.
        r.players.clear();
        set_players(&path, &r).unwrap();
        let r = Config::load_from(&path).unwrap().remote;
        assert!(r.players.is_empty() && r.control_on_start.is_none());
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
            user: "user".into(),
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
    fn layouts_parse() {
        let of = |s: &str| Config::parse(s, Path::new("x")).map(|c| c.appearance.layout);
        // A config from before version 5 has none.
        assert_eq!(
            of("[appearance]\ntheme = \"dark\"\n").unwrap(),
            Layout::Library
        );
        assert_eq!(
            of("[appearance]\nlayout = \"Classic\"\n").unwrap(),
            Layout::Classic
        );
        assert!(of("[appearance]\nlayout = \"mini\"\n").is_err());
        for l in Layout::ALL {
            assert_eq!(l.as_str().parse::<Layout>(), Ok(l));
        }
        let of = |s: &str| Config::parse(s, Path::new("x")).map(|c| c.appearance.mini_player);
        assert_eq!(of("").unwrap(), MiniLook::Normal);
        let s = "[appearance]\nmini_player = \"minimal\"\n";
        assert_eq!(of(s).unwrap(), MiniLook::Minimal);
        assert!(of("[appearance]\nmini_player = \"tiny\"\n").is_err());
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

    /// Dotfiles kept somewhere else, with a link here.
    #[test]
    fn a_linked_config_stays_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let (real, link) = (dir.path().join("dots.toml"), dir.path().join("config.toml"));
        std::fs::write(&real, "# mine\n").unwrap();
        std::os::unix::fs::symlink("dots.toml", &link).unwrap();
        set_value(&link, "playback", "volume", 50i64).unwrap();
        assert!(link.is_symlink());
        let text = std::fs::read_to_string(&real).unwrap();
        assert!(text.contains("# mine") && text.contains("50"), "{text}");
    }
}
