//! Settings, Podcasts: speed and trimming silence.

use super::*;

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    let Ctx {
        podcast_tempo,
        podcast_trim,
        ..
    } = *c;
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));
    push(
        "Podcasts",
        Setting {
            disabled: None,
            key: Key::PodcastSpeed,
            label: "Podcast speed".into(),
            help: "Speed with pitch kept. Podcasts only; music and radio never change speed.",
            control: Control::Number {
                value: (podcast_tempo * 10.0).round() as i64,
                min: 5,
                max: 30,
                step: 1,
                scale: 10,
                unit: "x",
            },
        },
    );
    push(
        "Podcasts",
        Setting {
            disabled: None,
            key: Key::PodcastTrim,
            label: "Trim silences".into(),
            help: "Cut pauses over 0.7 s down to a quarter second. Podcasts only.",
            control: Control::Toggle(podcast_trim),
        },
    );
}
