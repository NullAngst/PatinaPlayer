//! The TV's remote.

use android_activity::AndroidApp;
use android_activity::InputStatus;
use android_activity::input::{InputEvent, KeyAction, Keycode};
use patina_core::control::play_here::Press;
use slint::SharedString;
use slint::platform::{Key, WindowEvent};

use super::window::Window;
use crate::screen::Screen;

pub fn pass_on(app: &AndroidApp, window: &Window, screen: &Screen) {
    let mut events = match app.input_events_iter() {
        Ok(e) => e,
        Err(e) => return log::warn!("can't read the remote: {e}"),
    };
    while events.next(|e| {
        let InputEvent::KeyEvent(k) = e else {
            return InputStatus::Unhandled;
        };
        let down = match k.action() {
            KeyAction::Down => true,
            KeyAction::Up => false,
            _ => return InputStatus::Unhandled,
        };
        // The buttons made for this do it whatever the screen shows.
        if let Some(p) = media(k.key_code()) {
            if down && k.repeat_count() == 0 {
                screen.press(p);
            }
            return InputStatus::Handled;
        }
        // The rest, the volume for one, is the system's.
        let Some(text) = text(k.key_code()) else {
            return InputStatus::Unhandled;
        };
        // Holding one down moves through a PIN's numbers. It doesn't make up
        // one PIN after another, or skip a whole album.
        let moves = matches!(
            k.key_code(),
            Keycode::DpadUp | Keycode::DpadDown | Keycode::DpadLeft | Keycode::DpadRight
        );
        if k.repeat_count() > 0 && !moves {
            return InputStatus::Handled;
        }
        window
            .slint()
            .dispatch_event(match (down, k.repeat_count()) {
                (true, 0) => WindowEvent::KeyPressed { text },
                (true, _) => WindowEvent::KeyPressRepeated { text },
                (false, _) => WindowEvent::KeyReleased { text },
            });
        InputStatus::Handled
    }) {}
}

fn media(k: Keycode) -> Option<Press> {
    Some(match k {
        Keycode::MediaPlayPause => Press::Toggle,
        Keycode::MediaPlay => Press::Play,
        Keycode::MediaPause => Press::Pause,
        Keycode::MediaNext | Keycode::MediaFastForward => Press::Next,
        Keycode::MediaPrevious | Keycode::MediaRewind => Press::Previous,
        _ => return None,
    })
}

fn text(k: Keycode) -> Option<SharedString> {
    Some(match k {
        Keycode::DpadUp => Key::UpArrow.into(),
        Keycode::DpadDown => Key::DownArrow.into(),
        Keycode::DpadLeft => Key::LeftArrow.into(),
        Keycode::DpadRight => Key::RightArrow.into(),
        Keycode::DpadCenter | Keycode::Enter | Keycode::NumpadEnter | Keycode::ButtonA => {
            Key::Return.into()
        }
        Keycode::Back | Keycode::Escape | Keycode::ButtonB => Key::Escape.into(),
        Keycode::Keycode0 | Keycode::Numpad0 => "0".into(),
        Keycode::Keycode1 | Keycode::Numpad1 => "1".into(),
        Keycode::Keycode2 | Keycode::Numpad2 => "2".into(),
        Keycode::Keycode3 | Keycode::Numpad3 => "3".into(),
        Keycode::Keycode4 | Keycode::Numpad4 => "4".into(),
        Keycode::Keycode5 | Keycode::Numpad5 => "5".into(),
        Keycode::Keycode6 | Keycode::Numpad6 => "6".into(),
        Keycode::Keycode7 | Keycode::Numpad7 => "7".into(),
        Keycode::Keycode8 | Keycode::Numpad8 => "8".into(),
        Keycode::Keycode9 | Keycode::Numpad9 => "9".into(),
        _ => return None,
    })
}
