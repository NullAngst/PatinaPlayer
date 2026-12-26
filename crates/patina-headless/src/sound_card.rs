//! Which sound card to play on. A server often has several: the jacks are
//! one, and each HDMI port is another.

use patina_core::audio::output::exclusive::HwDevice;

/// The card called `asked`, by its ALSA name or by any part of what the
/// log calls it, or with nothing asked, the first one that isn't HDMI.
/// What comes back is ALSA's name for it, with its conversions: the sound
/// comes at one rate, and not every card takes that.
pub fn pick(asked: Option<&str>, cards: &[HwDevice]) -> Result<String, String> {
    let Some(asked) = asked else {
        let first = cards.iter().find(|c| !is_hdmi(c)).or(cards.first());
        return first.map(|c| plug(&c.id)).ok_or_else(|| {
            "there's no sound card here. The container needs /dev/snd (devices: in the compose file), and only Linux has that".into()
        });
    };
    let part = asked.to_lowercase();
    let has = |c: &&HwDevice| {
        c.id.to_lowercase().contains(&part) || c.name.to_lowercase().contains(&part)
    };
    if let Some(c) = cards.iter().find(has) {
        return Ok(plug(&c.id));
    }
    // Any other name ALSA knows, one from an asound.conf included.
    if asked.contains(':') || asked == "default" {
        return Ok(plug(asked));
    }
    Err(format!(
        "no sound card here is called \"{asked}\". Set PATINA_SOUND_CARD to one of those above, or part of its name"
    ))
}

fn is_hdmi(c: &HwDevice) -> bool {
    let name = c.name.to_lowercase();
    ["hdmi", "displayport"].iter().any(|n| name.contains(n))
}

fn plug(id: &str) -> String {
    match id.strip_prefix("hw:") {
        Some(rest) => format!("plughw:{rest}"),
        None => id.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laptop() -> Vec<HwDevice> {
        [
            ("hw:CARD=HDMI,DEV=3", "HDA Intel HDMI: HDMI 0"),
            ("hw:CARD=PCH,DEV=0", "HDA Intel PCH: ALC257 Analog"),
            ("hw:CARD=DAC,DEV=0", "USB Audio DAC: USB Audio"),
        ]
        .map(|(id, name)| HwDevice {
            id: id.into(),
            name: name.into(),
        })
        .into()
    }

    #[test]
    fn the_jack_comes_before_hdmi() {
        assert_eq!(pick(None, &laptop()).unwrap(), "plughw:CARD=PCH,DEV=0");
        // With nothing else there, HDMI it is.
        assert_eq!(
            pick(None, &laptop()[..1]).unwrap(),
            "plughw:CARD=HDMI,DEV=3"
        );
        assert!(pick(None, &[]).unwrap_err().contains("/dev/snd"));
    }

    #[test]
    fn a_card_by_part_of_its_name() {
        let at = |asked| pick(Some(asked), &laptop());
        assert_eq!(at("usb").unwrap(), "plughw:CARD=DAC,DEV=0");
        assert_eq!(at("PCH").unwrap(), "plughw:CARD=PCH,DEV=0");
        assert_eq!(at("hw:CARD=HDMI,DEV=3").unwrap(), "plughw:CARD=HDMI,DEV=3");
        assert_eq!(at("hw:1,0").unwrap(), "plughw:1,0");
        assert_eq!(at("default").unwrap(), "default");
        assert!(at("Focusrite").is_err());
    }
}
