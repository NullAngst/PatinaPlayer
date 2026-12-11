//! Settings, Channel tools: mono, width, crossfeed and balance.

use super::*;

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    let Ctx { cfg, .. } = *c;
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));
    let chc = &cfg.channel;
    let ch_off = (!chc.on).then_some("Channel tools are off");
    push(
        "Channel tools",
        Setting {
            key: Key::ChannelOn,
            label: "Channel tools".into(),
            help: "Mono, width, crossfeed and balance, after the EQ. Off bypasses all four at once, for a quick A/B.",
            control: Control::Toggle(chc.on),
            disabled: None,
        },
    );
    push(
        "Channel tools",
        Setting {
            key: Key::ChannelMono,
            label: "Mono".into(),
            help: "Both speakers play the same thing. For one earbud, or a speaker in another room.",
            control: Control::Toggle(chc.mono),
            disabled: ch_off,
        },
    );
    push(
        "Channel tools",
        Setting {
            key: Key::ChannelWidth,
            label: "Stereo width".into(),
            help: "0% is mono, 100% untouched, 200% twice as wide. Wider makes the sides louder.",
            control: Control::Number {
                value: chc.width as i64,
                min: 0,
                max: 200,
                step: 10,
                scale: 1,
                unit: "%",
            },
            disabled: ch_off,
        },
    );
    push(
        "Channel tools",
        Setting {
            key: Key::ChannelCrossfeed,
            label: "Crossfeed".into(),
            help: "For headphones: a little of each side's bass reaches the other ear, the way speakers sound. Takes the edge off hard-panned old stereo.",
            control: Control::Choice {
                options: crate::dsp::channel::Crossfeed::ALL
                    .iter()
                    .map(|c| (c.as_str().to_string(), c.label().to_string()))
                    .collect(),
                index: crate::dsp::channel::Crossfeed::ALL
                    .iter()
                    .position(|c| *c == chc.crossfeed)
                    .unwrap_or(0),
            },
            disabled: ch_off,
        },
    );
    push(
        "Channel tools",
        Setting {
            key: Key::ChannelBalance,
            label: "Balance".into(),
            help: "Negative leans left, positive right. The far side is turned down; nothing is turned up.",
            control: Control::Number {
                value: chc.balance as i64,
                min: -100,
                max: 100,
                step: 5,
                scale: 1,
                unit: "",
            },
            disabled: ch_off,
        },
    );
}
