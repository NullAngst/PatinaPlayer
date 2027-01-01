//! The icon beside the clock. It lives on the window's thread, whose
//! messages it gets its clicks from.

use patina_core::browse::far::Heard;
use patina_core::{Command, PlayState};
use patina_gui::desktop::Action;
use patina_gui::tray_picture::TrayPictures;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Windows shows this many characters of a tooltip.
const TOOLTIP: usize = 127;
/// And a menu gets unwieldy with a long title in it.
const MENU_TITLE: usize = 60;

pub struct Tray {
    icon: TrayIcon,
    pictures: TrayPictures,
    title: MenuItem,
    play: MenuItem,
    next: MenuItem,
    back: MenuItem,
    show: MenuItem,
    quit: MenuItem,
    /// What it shows now, so it's only touched on a change.
    shown: Option<(PlayState, String)>,
}

impl Tray {
    /// None if Windows won't have it, with the reason in the log.
    pub fn new() -> Option<Self> {
        Self::make()
            .inspect_err(|e| log::info!("no tray icon: {e}"))
            .ok()
    }

    fn make() -> Result<Self, Box<dyn std::error::Error>> {
        let item = |label: &str| MenuItem::new(label, true, None);
        let (title, play) = (MenuItem::new("PatinaPlayer", false, None), item("Play"));
        let (next, back) = (item("Next"), item("Back"));
        let (show, quit) = (item("Show PatinaPlayer"), item("Quit"));
        let line = PredefinedMenuItem::separator;
        let menu =
            Menu::with_items(&[&title, &line(), &play, &next, &back, &line(), &show, &quit])?;
        let pictures = TrayPictures::new();
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("PatinaPlayer")
            .with_icon(picture(&pictures, PlayState::Stopped)?)
            .build()?;
        // Clicks on an icon that's gone since.
        while TrayIconEvent::receiver().try_recv().is_ok() {}
        while MenuEvent::receiver().try_recv().is_ok() {}
        Ok(Self {
            icon,
            pictures,
            title,
            play,
            next,
            back,
            show,
            quit,
            shown: None,
        })
    }

    /// Show what's playing, and do what was clicked. What the window has to
    /// do itself comes back.
    pub fn update(&mut self, heard: &Heard) -> Vec<Action> {
        let snap = heard.player.snapshot();
        let song = snap.track.as_ref().map_or_else(String::new, |t| {
            let title = t.display_title();
            match &t.artist {
                Some(a) => format!("{title} · {a}"),
                None => title,
            }
        });
        let now = (snap.state, song);
        if self.shown.as_ref() != Some(&now) {
            self.show_state(now.0, &now.1);
            self.shown = Some(now);
        }
        let mut out = Vec::new();
        for e in TrayIconEvent::receiver().try_iter() {
            if let TrayIconEvent::Click {
                button,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                match button {
                    MouseButton::Left => out.push(Action::Toggle),
                    MouseButton::Middle => heard.player.send(Command::TogglePause),
                    MouseButton::Right => {}
                }
            }
        }
        for e in MenuEvent::receiver().try_iter() {
            if e.id == *self.play.id() {
                heard.player.send(Command::TogglePause);
            } else if e.id == *self.next.id() {
                heard.player.send(Command::Next);
            } else if e.id == *self.back.id() {
                heard.player.send(Command::Back);
            } else if e.id == *self.show.id() {
                out.push(Action::Show);
            } else if e.id == *self.quit.id() {
                out.push(Action::Quit);
            }
        }
        out
    }

    fn show_state(&self, state: PlayState, song: &str) {
        let what = match state {
            PlayState::Playing => "Playing",
            PlayState::Paused => "Paused",
            PlayState::Stopped => "Stopped",
        };
        let tip = if song.is_empty() {
            format!("PatinaPlayer\n{what}")
        } else {
            format!("PatinaPlayer\n{what}: {song}")
        };
        if let Err(e) = self.icon.set_tooltip(Some(cut(&tip, TOOLTIP))) {
            log::debug!("tray tooltip: {e}");
        }
        match picture(&self.pictures, state) {
            Ok(i) => {
                if let Err(e) = self.icon.set_icon(Some(i)) {
                    log::debug!("tray icon: {e}");
                }
            }
            Err(e) => log::debug!("tray icon: {e}"),
        }
        self.title.set_text(if song.is_empty() {
            "PatinaPlayer".into()
        } else {
            // One & underlines the letter after it.
            cut(song, MENU_TITLE).replace('&', "&&")
        });
        self.play.set_text(if state == PlayState::Playing {
            "Pause"
        } else {
            "Play"
        });
    }
}

/// The 32 pixel one: Windows makes it smaller where it has to.
fn picture(p: &TrayPictures, state: PlayState) -> Result<Icon, Box<dyn std::error::Error>> {
    let img = p
        .for_state(state)
        .into_iter()
        .find(|i| i.width() == 32)
        .ok_or("no picture of that size")?;
    let (w, h) = img.dimensions();
    Ok(Icon::from_rgba(img.into_raw(), w, h)?)
}

/// At most `most` of what Windows counts as characters.
fn cut(s: &str, most: usize) -> String {
    if s.encode_utf16().count() <= most {
        return s.into();
    }
    let mut left = most - 1;
    let mut out: String = s
        .chars()
        .take_while(|c| {
            let fits = c.len_utf16() <= left;
            left = left.saturating_sub(c.len_utf16());
            fits
        })
        .collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_titles_are_cut() {
        assert_eq!(cut("Blew", 10), "Blew");
        assert_eq!(cut("Negative Creep", 9), "Negative…");
        let notes = cut(&"🎵".repeat(100), TOOLTIP);
        assert!(notes.encode_utf16().count() <= TOOLTIP);
    }

    #[test]
    fn every_state_has_a_picture() {
        let p = TrayPictures::new();
        for s in [PlayState::Playing, PlayState::Paused, PlayState::Stopped] {
            assert!(picture(&p, s).is_ok());
        }
    }
}
