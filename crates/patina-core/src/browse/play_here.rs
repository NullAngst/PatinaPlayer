//! Letting others play their music on this device: the switch for it, and
//! keeping this player's own music out of the way meanwhile
//! ([`crate::control::play_here`]).

use std::sync::Arc;

use super::{Browser, Section};
use crate::audio::volume_to_gain;
use crate::config;
use crate::control::Receiver;
use crate::control::play_here::{Playing, Press};
use crate::player::{Command, PlayState};

/// Who plays here, as this player's app last saw it.
pub(super) struct Guest {
    pub name: String,
    /// This player has stopped for it. Playing again is a wish to have the
    /// device back.
    made_way: bool,
    /// And so has the player that's controlled, if it played here. The same
    /// goes for playing that again.
    far_made_way: bool,
}

impl Browser {
    /// What plays on this device from another one now, and who that is.
    pub fn plays_from(&self) -> Option<Playing> {
        self.receiver.as_ref()?.playing()
    }

    /// The cover with `key`, as a file, if that's what plays from another
    /// one and it's here yet.
    pub fn guest_cover(&self, key: &str) -> Option<std::path::PathBuf> {
        let (k, picture) = self.receiver.as_ref()?.cover()?;
        (k == key).then(|| crate::art::keep(&picture)).flatten()
    }

    /// The name of whoever plays on this device from another one.
    pub fn guest_name(&self) -> Option<String> {
        let far = self.far_guest();
        far.unwrap_or_else(|| self.guest.as_ref().map(|g| g.name.clone()))
    }

    pub(super) fn set_play_here(&mut self, on: bool) -> Result<(), String> {
        let path = self.config_path.clone();
        self.make_code()?;
        config::set_value(&path, "remote", "play_here", on).map_err(|e| e.to_string())?;
        self.config.remote.play_here = on;
        self.apply_remote_control();
        if on && self.remote_port().is_some() {
            self.note(format!(
                "Others can play here with code {}",
                self.config.remote.code
            ));
        }
        Ok(())
    }

    /// The one that plays what others send, while they may.
    pub(super) fn receiver(&mut self) -> Option<Arc<Receiver>> {
        if !self.config.remote.play_here {
            if let Some(r) = self.receiver.take() {
                r.show_out();
            }
            return None;
        }
        if self.receiver.is_none() {
            let cfg = self.player.output_config();
            let cfg = cfg.unwrap_or_else(|| self.config.output.clone());
            self.receiver = Some(Arc::new(Receiver::new(cfg)));
        }
        self.receiver.clone()
    }

    /// A button pressed here, for whoever plays here.
    pub fn press_for_guest(&self, p: Press) {
        if let Some(r) = &self.receiver {
            r.press(p);
        }
    }

    /// Have whoever plays here stop.
    pub fn end_guest(&mut self) {
        far!(self, EndGuest {});
        if let Some(r) = &self.receiver {
            r.show_out();
        }
        self.poll_play_here();
    }

    /// Whoever starts to play here is heard alone, also when it's the
    /// player `far`, controlled from here, that did until now.
    pub(super) fn far_makes_way(&mut self, far: &Browser) {
        let Some(g) = &mut self.guest else { return };
        let playing = far.plays_here() && far.player.snapshot().state == PlayState::Playing;
        if !g.far_made_way {
            if playing {
                far.player.send(Command::Pause);
            }
            g.far_made_way = !playing;
        } else if playing {
            self.end_guest();
        }
    }

    /// See who plays here, and make way for them.
    pub(super) fn poll_play_here(&mut self) {
        let name = self.plays_from().map(|p| p.name);
        if name.as_ref() != self.guest.as_ref().map(|g| &g.name) {
            match &name {
                Some(n) => self.note(format!("{n} plays on this device now")),
                None => {
                    let before = self.guest.as_ref().map(|g| g.name.clone());
                    let before = before.unwrap_or_default();
                    self.note(format!("{before} doesn't play on this device any more"));
                }
            }
            self.guest = name.map(|name| Guest {
                name,
                made_way: false,
                far_made_way: false,
            });
            self.cast_generation += 1;
            self.refresh_or_stale(Section::Settings);
        }
        let s = self.player.snapshot();
        if let Some(r) = &self.receiver {
            r.set_volume(match (s.muted, s.device_volume) {
                (true, _) => 0.0,
                // The device turns that down itself.
                (_, true) => 1.0,
                _ => volume_to_gain(s.volume),
            });
        }
        // Playing on another device is in nobody's way.
        let playing = s.state == PlayState::Playing && s.cast.is_none();
        let Some(g) = &mut self.guest else { return };
        if !g.made_way {
            // Paused, it may still hold the sound card.
            self.player.send(Command::LetGo);
            g.made_way = !playing;
        } else if playing {
            self.end_guest();
        }
    }
}
