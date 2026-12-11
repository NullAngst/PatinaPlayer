//! Settings, Playback: starting volume and fades.

use super::*;

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    let Ctx { cfg, .. } = *c;
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));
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
}
