//! Settings as Windows has them: without what only means something on
//! Linux, and with the texts that name its sound system changed.

use patina_core::browse::settings::{Control, Key};
use patina_core::system::SettingsRow;

/// A group that's all about something Windows doesn't have: the iPod sync
/// goes through libgpod.
const GROUPS_LEFT_OUT: &[&str] = &["iPod"];

/// Rows that do nothing here. Sound always goes to Windows' mixer as
/// floats, so there's no format to pick and nothing to dither.
const LEFT_OUT: &[Key] = &[Key::Display, Key::MenuEntry, Key::OutFormat, Key::Dither];

pub fn for_windows(rows: Vec<SettingsRow>) -> Vec<SettingsRow> {
    rows.into_iter()
        .filter(|(g, s)| {
            !g.is_some_and(|g| GROUPS_LEFT_OUT.contains(&g)) && !LEFT_OUT.contains(&s.key)
        })
        .map(|(g, mut s)| {
            match s.key {
                Key::Backend => s.control = outputs(s.control),
                Key::BitPerfect => {
                    s.help = "Local files go straight to the DAC, untouched. Takes the device for itself while playing. Nobody has tried this on Windows with a real DAC yet.";
                }
                Key::BitPerfectDevice => {
                    s.help = "The device bit-perfect playback takes over.";
                    first_is(&mut s.control, "The default device");
                }
                Key::Tray => {
                    s.help = "An icon beside the clock: click it to show or hide the window, middle-click to play or pause, right-click for a menu. Windows may keep it behind the arrow there until you drag it out.";
                }
                _ => {}
            }
            (g, s)
        })
        .collect()
}

/// Windows' mixer, or nothing. A config from Linux can ask for another,
/// which plays through the mixer as well.
fn outputs(c: Control) -> Control {
    let Control::Choice { options, index } = c else {
        return c;
    };
    let silent = options.get(index).is_some_and(|(v, _)| v == "null");
    let none = options.into_iter().find(|(v, _)| v == "null");
    let mut options = vec![("auto".to_string(), "Windows (WASAPI)".to_string())];
    options.extend(none);
    Control::Choice {
        options,
        index: usize::from(silent),
    }
}

fn first_is(c: &mut Control, label: &str) {
    if let Control::Choice { options, .. } = c
        && let Some(first) = options.first_mut()
    {
        first.1 = label.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backend(index: usize) -> Control {
        let o = |v: &str| (v.to_string(), v.to_uppercase());
        Control::Choice {
            options: vec![o("auto"), o("pipewire"), o("alsa"), o("null")],
            index,
        }
    }

    #[test]
    fn linux_outputs_become_windows_own() {
        for (was, want) in [(0, 0), (1, 0), (2, 0), (3, 1)] {
            let Control::Choice { options, index } = outputs(backend(was)) else {
                panic!("still a choice");
            };
            assert_eq!(options.len(), 2);
            assert_eq!(options[0].0, "auto");
            assert_eq!(options[1].0, "null");
            assert_eq!(index, want);
        }
    }
}
