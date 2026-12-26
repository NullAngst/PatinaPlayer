//! Settings, Appearance: layout, theme, sidebar, backdrop, visualizer and the rest.

use super::*;

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    let Ctx { cfg, snap, .. } = *c;
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));
    let layout = cfg.appearance.layout;
    push(
        "Appearance",
        Setting {
            disabled: None,
            key: Key::Layout,
            label: "Layout".into(),
            help: "Library: the player on the left, your music beside it. Record Wall: covers edge to edge with big buttons, for a tablet on a stand or a wall. Classic: the sidebar and the bottom bar, as before version 5. It changes right away. Window only, not the TUI.",
            control: Control::Choice {
                options: Layout::ALL
                    .iter()
                    .map(|l| (l.as_str().to_string(), l.label().to_string()))
                    .collect(),
                index: Layout::ALL.iter().position(|l| *l == layout).unwrap_or(0),
            },
        },
    );
    let look = cfg.appearance.mini_player;
    push(
        "Appearance",
        Setting {
            disabled: None,
            key: MINI_PLAYER,
            label: "Mini Player".into(),
            help: "Normal: the waveform, the album, its format and stars, and what's next. Minimal: one flat color from the cover and a few big buttons, with the queue and the lyrics a tap away. It's Now Playing in a small window and on a phone too. Window only, not the TUI.",
            control: Control::Choice {
                options: MiniLook::ALL
                    .iter()
                    .map(|l| (l.as_str().to_string(), l.label().to_string()))
                    .collect(),
                index: MiniLook::ALL.iter().position(|l| *l == look).unwrap_or(0),
            },
        },
    );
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
        disabled: (layout != Layout::Classic).then_some("Only the Classic layout has a sidebar"),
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

    // The Record Wall always has it on Now Playing, so it can't be off.
    let wall = layout == Layout::RecordWall;
    let backdrops = &Backdrop::ALL[usize::from(wall)..];
    push(
        "Appearance",
        Setting {
            disabled: (layout == Layout::Library).then_some("The Library layout always shows it"),
            key: Key::Backdrop,
            label: "Cover backdrop".into(),
            help: "The playing song's cover, blurred, washed over the theme: behind Now Playing, or behind the views too. Window only, not the TUI.",
            control: Control::Choice {
                options: backdrops
                    .iter()
                    .map(|b| (b.as_str().to_string(), b.label().to_string()))
                    .collect(),
                index: backdrops
                    .iter()
                    .position(|b| *b == cfg.appearance.backdrop)
                    .unwrap_or(0),
            },
        },
    );
    push(
        "Appearance",
        Setting {
            disabled: (cfg.appearance.backdrop == Backdrop::Off && layout == Layout::Classic)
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
            disabled: match layout {
                Layout::Classic => None,
                _ if cfg.appearance.theme.is_kawaii() => {
                    Some("The Kawaii themes keep their pink in this layout")
                }
                _ => Some("This layout always has it"),
            },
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
}
