//! Settings, Library: folders, watching them, sources and their order, and
//! the pages for servers (Plex, Subsonic and Ampache, DLNA, Icecast).

use super::*;

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    let Ctx {
        cfg,
        info,
        servers,
        listenbrainz,
        ..
    } = *c;
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));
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
                key: Key::LeaveOut,
                label: "Folders to leave out".into(),
                help: "Folders inside those that aren't music you want here, with ; between: Podcasts; *demo*; Classical/Rehearsals; ~/Music/Old. A name counts wherever it is, and * stands for any letters. The files stay where they are, and plays and ratings come back with the folder.",
                control: Control::Text {
                    value: crate::library::left_out::shown(&cfg.library.leave_out),
                    empty: "none",
                },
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
        let picks = crate::browse::scope::picks(cfg);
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
}
