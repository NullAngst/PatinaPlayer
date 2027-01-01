//! What's around the window: the media keys and the tray icon. The shared
//! window makes them once, and calls `tick` a few times a second.

use patina_core::browse::far::Heard;
use patina_gui::desktop::{Action, Parts};

use crate::media_keys::MediaKeys;
use crate::tray::Tray;

struct Desktop {
    keys: Option<MediaKeys>,
    tray: Option<Tray>,
    /// The tray setting as last applied, so one that failed isn't tried
    /// again every time.
    tray_wanted: bool,
}

pub fn make(heard: Heard, tray: bool) -> Box<dyn Parts> {
    Box::new(Desktop {
        keys: MediaKeys::start(heard),
        tray: tray.then(Tray::new).flatten(),
        tray_wanted: tray,
    })
}

impl Parts for Desktop {
    fn has_tray(&self) -> bool {
        self.tray.is_some()
    }

    fn set_tray(&mut self, on: bool) {
        if on != self.tray_wanted {
            self.tray_wanted = on;
            self.tray = on.then(Tray::new).flatten();
        }
    }

    fn tick(&mut self, heard: Heard) -> Vec<Action> {
        if let Some(k) = &mut self.keys {
            k.update(&heard);
        }
        match &mut self.tray {
            Some(t) => t.update(&heard),
            None => Vec::new(),
        }
    }
}
