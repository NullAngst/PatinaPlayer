//! Settings, Leveling.

use super::*;

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    let Ctx { cfg, measuring, .. } = *c;
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));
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
}
