//! Settings, Remote control: being controlled, and controlling another
//! player.

use super::*;
use crate::browse::cast::numbered;
use crate::config::KnownPlayer;
use crate::control::name::device_name;
use crate::control::named;

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    let Ctx {
        cfg,
        remote_port,
        controllers,
        ..
    } = *c;
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));
    push(
        "Remote control",
        Setting {
            disabled: None,
            key: Key::RemoteEnabled,
            label: "Remote control".into(),
            help: "Let PatinaPlayer on a phone or another computer on this network control this one: the whole app, settings too. It has to give the code below, which also encrypts what they say to each other.",
            control: Control::Toggle(cfg.remote.enabled),
        },
    );
    push(
        "Remote control",
        Setting {
            disabled: None,
            key: Key::PlayerName,
            label: "Player name".into(),
            help: "This player's name on other devices. Empty for this device's own name.",
            control: Control::Text {
                value: cfg.remote.name.clone(),
                empty: device_name(),
            },
        },
    );
    push(
        "Remote control",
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
    for t in controllers {
        push(
            "Remote control",
            Setting {
                disabled: None,
                key: Key::ShowOut(t.addr.clone()),
                label: numbered(controllers, t),
                help: "Is controlling this player now. Whoever has the code can come back: a new one keeps them out.",
                control: Control::Action("Disconnect"),
            },
        );
    }
    push(
        "Remote control",
        Setting {
            disabled: None,
            key: Key::ControlAnother,
            label: "Control another player".into(),
            help: "Use PatinaPlayer on another device from here. Its app takes this one's place until you exit. It needs remote control on, and its code.",
            control: Control::Action("Find players"),
        },
    );
    let start = cfg.remote.control_on_start.as_ref();
    let players = cfg.remote.players.iter();
    let at = players.clone().position(|p| Some(&p.addr) == start);
    let label = |p: &KnownPlayer| (p.addr.clone(), named(&p.name, &p.addr));
    push(
        "Remote control",
        Setting {
            disabled: None,
            key: Key::ControlOnStart,
            label: "Control player on startup".into(),
            help: "Starts remote control of the selected player when the app starts.",
            control: Control::Choice {
                options: std::iter::once((String::new(), "None".into()))
                    .chain(players.map(label))
                    .collect(),
                index: at.map_or(0, |i| i + 1),
            },
        },
    );
    push(
        "Remote control",
        Setting {
            disabled: (!cfg.remote.enabled).then_some("Needs remote control on"),
            key: Key::RemoteStream,
            label: "Stream to the controlling device".into(),
            help: "Plays music on the controlling device when remote control starts.",
            control: Control::Toggle(cfg.remote.stream_to_controller),
        },
    );
    push(
        "Remote control",
        Setting {
            disabled: None,
            key: Key::RemotePause,
            label: "Pause when controlling another player".into(),
            help: "Pauses current music playback when remote control starts.",
            control: Control::Toggle(cfg.remote.pause_when_controlling),
        },
    );
}
