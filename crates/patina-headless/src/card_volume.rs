//! The sound card's own volume. On a desktop its sound system turns that
//! up. A server without one can start with the card muted, and then all
//! works and nothing is heard, so this at least says it.

use alsa::mixer::{Mixer, Selem};

/// What a card calls the volumes between it and the jack.
const ON_THE_WAY: [&str; 6] = ["Master", "PCM", "Speaker", "Headphone", "Front", "Line Out"];

/// Set the card behind `device` to `percent`, or with none given, warn if
/// it's muted or all the way down.
pub fn look_after(device: &str, percent: Option<u8>) {
    let Some(card) = card_of(device) else { return };
    // A card without a volume of its own is always at full.
    let Ok(mixer) = Mixer::new(&format!("hw:{card}"), false) else {
        return;
    };
    // Each one takes away from what the next gets, so with a Master the
    // others are out of its way: 80% of 80% would be very quiet.
    let master = mixer
        .iter()
        .filter_map(Selem::new)
        .any(|s| s.get_id().get_name() == Ok("Master") && s.has_playback_volume());
    for s in mixer.iter().filter_map(Selem::new) {
        let id = s.get_id();
        let Ok(name) = id.get_name() else { continue };
        if !ON_THE_WAY.contains(&name) {
            continue;
        }
        match percent {
            Some(p) => {
                if let Err(e) = set(&s, share(name, p, master)) {
                    log::warn!("couldn't set the card's {name} volume: {e}");
                }
            }
            // The others may well be off on purpose.
            None if name == "Master" && is_silent(&s) => log::warn!(
                "the card's {name} volume is off, so nothing will be heard. Set PATINA_CARD_VOLUME, to 80 for one"
            ),
            None => {}
        }
    }
}

/// What the volume called `name` is set to, for `percent` in all.
fn share(name: &str, percent: u8, master: bool) -> u8 {
    match percent {
        0 => 0,
        _ if master && name != "Master" => 100,
        p => p,
    }
}

fn set(s: &Selem, percent: u8) -> alsa::Result<()> {
    if s.has_playback_switch() {
        s.set_playback_switch_all(i32::from(percent > 0))?;
    }
    if s.has_playback_volume() {
        let (low, high) = s.get_playback_volume_range();
        s.set_playback_volume_all(low + (high - low) * i64::from(percent) / 100)?;
    }
    Ok(())
}

fn is_silent(s: &Selem) -> bool {
    let left = alsa::mixer::SelemChannelId::FrontLeft;
    let off = s.has_playback_switch() && s.get_playback_switch(left).is_ok_and(|on| on == 0);
    let (low, _) = s.get_playback_volume_range();
    let down = s.has_playback_volume() && s.get_playback_volume(left).is_ok_and(|v| v <= low);
    off || down
}

/// `PCH` of `plughw:CARD=PCH,DEV=0`, `1` of `plughw:1,0`.
fn card_of(device: &str) -> Option<&str> {
    let card = device.strip_prefix("plughw:")?.split(',').next()?;
    Some(card.strip_prefix("CARD=").unwrap_or(card))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volumes_dont_add_up() {
        assert_eq!(share("Master", 80, true), 80);
        assert_eq!(share("Headphone", 80, true), 100);
        assert_eq!(share("Headphone", 80, false), 80);
        assert_eq!(share("Headphone", 0, true), 0);
    }

    #[test]
    fn the_card_in_a_device() {
        assert_eq!(card_of("plughw:CARD=PCH,DEV=0"), Some("PCH"));
        assert_eq!(card_of("plughw:1,0"), Some("1"));
        assert_eq!(card_of("default"), None);
    }
}
