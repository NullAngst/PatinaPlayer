//! What's asked for, from the environment. The compose file sets it.

/// What others may do with this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Play their own music on it.
    Play,
    /// Control the player on it, which plays the music that's on it.
    Control,
    Both,
}

#[derive(Debug, PartialEq)]
pub struct Wanted {
    pub mode: Mode,
    /// None for the server's own name.
    pub name: Option<String>,
    /// None to have one made up.
    pub key: Option<String>,
    pub port: u16,
    pub sound_card: Option<String>,
    /// Percent.
    pub card_volume: Option<u8>,
    /// Where the music is, for [`Mode::Control`].
    pub music: String,
}

const PORT: u16 = 7373;
const MUSIC: &str = "/music";
/// A shorter key is too easy to guess, even with only a few guesses a
/// minute.
const KEY_MIN: usize = 6;
/// The one in the compose file, which everybody knows.
const KEY_IN_COMPOSE: &str = "change-me";

impl Wanted {
    /// `var` gives a variable's value. An empty one counts as not set:
    /// that's how compose files leave one out.
    pub fn read(var: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let get = |name: &str| {
            let v = var(name)?.trim().to_string();
            (!v.is_empty()).then_some(v)
        };
        let mode = match get("CONTROL_PLAY").map(|m| m.to_lowercase()).as_deref() {
            None | Some("play") => Mode::Play,
            Some("control") => Mode::Control,
            Some("both") => Mode::Both,
            Some(m) => {
                return Err(format!(
                    "CONTROL_PLAY is \"{m}\", and it can be play, control or both"
                ));
            }
        };
        let key = get("PATINA_KEY");
        if key.as_deref() == Some(KEY_IN_COMPOSE) {
            return Err(format!(
                "PATINA_KEY is still \"{KEY_IN_COMPOSE}\": pick a key of your own, or leave it empty to have one made up"
            ));
        }
        if key.as_ref().is_some_and(|k| k.chars().count() < KEY_MIN) {
            return Err(format!(
                "PATINA_KEY is too easy to guess: make it {KEY_MIN} characters or more"
            ));
        }
        let port = match get("PATINA_PORT") {
            None => PORT,
            Some(p) => p
                .parse()
                .ok()
                .filter(|p| *p > 0)
                .ok_or(format!("PATINA_PORT is \"{p}\", which isn't a port"))?,
        };
        let card_volume = match get("PATINA_CARD_VOLUME") {
            None => None,
            Some(v) => Some(
                v.trim_end_matches('%')
                    .parse()
                    .ok()
                    .filter(|v| *v <= 100)
                    .ok_or(format!("PATINA_CARD_VOLUME is \"{v}\", not 0 to 100"))?,
            ),
        };
        Ok(Self {
            mode,
            name: get("PATINA_NAME"),
            key,
            port,
            sound_card: get("PATINA_SOUND_CARD"),
            card_volume,
            music: get("PATINA_MUSIC").unwrap_or_else(|| MUSIC.into()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(set: &[(&str, &str)]) -> Result<Wanted, String> {
        Wanted::read(|name| {
            let found = set.iter().find(|(n, _)| *n == name)?;
            Some(found.1.to_string())
        })
    }

    #[test]
    fn nothing_set_is_something_to_play_on() {
        let w = read(&[("PATINA_KEY", ""), ("PATINA_NAME", " ")]).unwrap();
        assert_eq!(w.mode, Mode::Play);
        assert_eq!((w.key, w.name, w.port), (None, None, 7373));
    }

    #[test]
    fn what_is_set_counts() {
        let w = read(&[
            ("CONTROL_PLAY", "Both"),
            ("PATINA_KEY", "surround"),
            ("PATINA_PORT", "8000"),
            ("PATINA_CARD_VOLUME", "80%"),
        ])
        .unwrap();
        assert_eq!(w.mode, Mode::Both);
        assert_eq!(w.key.as_deref(), Some("surround"));
        assert_eq!((w.port, w.card_volume), (8000, Some(80)));
    }

    #[test]
    fn a_mistake_says_what_to_do() {
        for (name, value) in [
            ("CONTROL_PLAY", "speaker"),
            ("PATINA_KEY", "1234"),
            ("PATINA_KEY", KEY_IN_COMPOSE),
            ("PATINA_PORT", "0"),
            ("PATINA_PORT", "http"),
            ("PATINA_CARD_VOLUME", "150"),
        ] {
            let why = read(&[(name, value)]).unwrap_err();
            assert!(why.starts_with(name), "{why}");
        }
    }
}
