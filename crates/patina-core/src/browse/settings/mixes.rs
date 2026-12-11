//! Settings, Mixes, Last.fm and ListenBrainz, cache and offline, and iPod.

use super::*;

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    let Ctx {
        cfg,
        info,
        lastfm,
        listenbrainz,
        ..
    } = *c;
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));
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
}
