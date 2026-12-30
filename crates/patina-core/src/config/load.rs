//! Reading the config: its defaults, and the file checked and turned into
//! [`Config`].

use super::*;

impl Default for Config {
    fn default() -> Self {
        Self {
            library: LibraryConfig {
                folders: Vec::new(),
                leave_out: Vec::new(),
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
            output_on: OutputOnConfig::default(),
            remote: RemoteConfig::default(),
            network: NetworkConfig::default(),
        }
    }
}

/// Players as they're in the file, each address once.
fn known_players(all: impl IntoIterator<Item = RawPlayer>) -> Vec<KnownPlayer> {
    let mut players: Vec<KnownPlayer> = Vec::new();
    for p in all {
        let addr = p.addr.trim().to_string();
        let name = crate::control::name::tidy(&p.name);
        if addr.is_empty() || players.iter().any(|q| q.addr == addr) {
            continue;
        }
        players.push(KnownPlayer {
            name: if name.is_empty() { addr.clone() } else { name },
            addr,
            code: p.code.trim().to_string(),
        });
    }
    players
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
            let mut name = s.name.trim().to_string();
            if name.is_empty() || name.contains('/') || name.contains('#') {
                return Err(parse_err(format!(
                    "server name \"{}\": needs to be set, without / or #",
                    s.name
                )));
            }
            // Two of one name would share their songs. The second gets a
            // name of its own, since a player that won't start is worse.
            if servers.iter().any(|x| x.name == name) {
                name = (2..)
                    .map(|n| format!("{} {n}", s.name.trim()))
                    .find(|n| servers.iter().all(|x| &x.name != n))
                    .unwrap_or_default();
                log::warn!(
                    "two servers are called \"{}\"; one is \"{name}\" now",
                    s.name
                );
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
            menu_entry: rdesk.menu_entry.unwrap_or(false),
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
        let layout = match &look.layout {
            Some(l) => l.parse::<Layout>().map_err(|msg| ConfigError::Parse {
                path: path.to_path_buf(),
                msg: format!("appearance.layout: {msg}"),
            })?,
            None => Layout::default(),
        };
        let mini_player = match &look.mini_player {
            Some(l) => l.parse::<MiniLook>().map_err(|msg| ConfigError::Parse {
                path: path.to_path_buf(),
                msg: format!("appearance.mini_player: {msg}"),
            })?,
            None => MiniLook::default(),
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
                leave_out: lib.leave_out.unwrap_or_default(),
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
                in_step: false,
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
                layout,
                mini_player,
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
            cast: {
                let c = raw.cast.unwrap_or_default();
                CastConfig {
                    snapcast: c
                        .snapcast
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty()),
                    players: known_devices::known_devices(c.player),
                }
            },
            output_on: raw.output_on.unwrap_or_default().checked(),
            remote: {
                use crate::control::name::tidy;
                let r = raw.remote.unwrap_or_default();
                let before = r.control.map(|addr| RawPlayer {
                    name: r.control_name.unwrap_or_default(),
                    addr,
                    code: r.control_code.unwrap_or_default(),
                });
                let players = known_players(r.player.into_iter().chain(before));
                RemoteConfig {
                    enabled: r.enabled.unwrap_or(false),
                    play_here: r.play_here.unwrap_or(false),
                    name: tidy(&r.name.unwrap_or_default()),
                    port: r.port.filter(|&p| p != 0).unwrap_or(REMOTE_PORT),
                    code: r.code.unwrap_or_default().trim().to_string(),
                    stream_to_controller: r.stream_to_controller.unwrap_or(false),
                    pause_when_controlling: r.pause_when_controlling.unwrap_or(false),
                    control_on_start: r
                        .control_on_start
                        .map(|s| s.trim().to_string())
                        .filter(|s| players.iter().any(|p| p.addr == *s)),
                    players,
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
