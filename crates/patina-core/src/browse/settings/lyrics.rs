//! Settings, Lyrics.

use super::*;

pub(super) fn rows(v: &mut Vec<(Option<&'static str>, Setting)>, c: &Ctx) {
    let Ctx { cfg, .. } = *c;
    let mut push = |group: &'static str, s: Setting| v.push((Some(group), s));
    push(
        "Lyrics",
        Setting {
            disabled: None,
            key: Key::LyricsOnline,
            label: "Look lyrics up online".into(),
            help: "Ask LRCLIB (lrclib.net) when the song, its folder and its server have none. Only ever when you press Lyrics.",
            control: Control::Toggle(cfg.lyrics.online),
        },
    );
    push(
        "Lyrics",
        Setting {
            disabled: None,
            key: Key::LyricsCenter,
            label: "Keep the playing line in the middle".into(),
            help: "Synced lyrics scroll so the line playing stays in the middle, larger, with the others dimmed. Off shows them from a couple of lines before it, at the top.",
            control: Control::Toggle(cfg.lyrics.center),
        },
    );
}
