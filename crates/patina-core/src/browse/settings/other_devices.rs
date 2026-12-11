//! Settings, Other devices: Snapcast, casting and remote control.

use super::*;

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    let Ctx {
        cfg, remote_port, ..
    } = *c;
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));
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
}
