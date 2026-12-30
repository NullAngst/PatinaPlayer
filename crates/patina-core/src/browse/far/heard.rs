//! The other player playing on this device: getting its sound to come here,
//! keeping this device's own music out of its way, and pointing the media
//! keys at whichever of the two is heard.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::Browser;
use crate::audio::volume_to_gain;
use crate::control::Picture;
use crate::control::link::Link;
use crate::player::{Command, PlayState, Player};

/// A player as the desktop or the phone sees it, for the media keys and
/// what they show.
#[derive(Clone)]
pub struct Heard {
    pub player: Player,
    link: Option<Arc<Link>>,
    /// It plays in several rooms, and this device is one of them.
    room_here: bool,
}

/// One on this device.
impl From<Player> for Heard {
    fn from(player: Player) -> Self {
        Self {
            player,
            link: None,
            room_here: false,
        }
    }
}

impl Heard {
    /// It's another device's player: files on this one are nothing to it.
    pub fn is_elsewhere(&self) -> bool {
        self.link.is_some()
    }

    /// Its sound comes out of this device, so it has to get along with other
    /// apps' here.
    pub fn sounds_here(&self) -> bool {
        match &self.link {
            Some(l) => l.is_sounding(),
            None => self.room_here || self.player.snapshot().cast.is_none(),
        }
    }

    /// A picture file for one of its songs, `size` pixels square. Can be
    /// slow.
    pub fn art_file(&self, track: &Path, size: u32) -> Option<PathBuf> {
        match &self.link {
            Some(l) => l.picture_file(&Picture::Track(track.to_path_buf()), size),
            None => crate::art::cached_file(track, size),
        }
    }
}

impl Browser {
    /// Its player, for the media keys.
    pub fn heard(&self) -> Heard {
        Heard {
            player: self.player.clone(),
            link: self.link(),
            room_here: self.is_room_here(),
        }
    }

    /// This stands for a player that plays on this device now.
    pub fn plays_here(&self) -> bool {
        self.far.as_ref().is_some_and(|f| f.link.is_sounding())
    }

    /// This device's volume (0 to 1), for the other player to come out at,
    /// on top of its own, while it plays here.
    pub fn set_volume_here(&self, volume: f64) {
        if let Some(f) = &self.far {
            f.link.set_volume_here(volume_to_gain(volume));
        }
    }

    /// Done with the other player, if this stands for one: it hears of it
    /// now. For when the app quits. Otherwise dropping this is enough.
    pub fn let_go(&self) {
        if let Some(f) = &self.far {
            f.link.close();
        }
    }

    /// Have the other player play here, if it's set to do that for whoever
    /// starts controlling it: the first one, when there are more.
    pub(super) fn take_sound(&mut self) {
        let Some(f) = &mut self.far else { return };
        let me = f.link.me().clone();
        if std::mem::take(&mut f.arrived)
            && f.link.can_play()
            && self.config.remote.stream_to_controller
            && self.controllers.first() == Some(&me)
            && self.casting().is_none()
        {
            self.cast_to(Some(me));
        }
    }

    /// This device's own music waits.
    pub(super) fn hush(&mut self) {
        if self.player.snapshot().state == PlayState::Playing {
            self.player.send(Command::Pause);
            self.hushed = true;
        }
    }

    /// One at a time: it waits while `far` plays here, if it doesn't for as
    /// long as that's controlled.
    pub(super) fn make_way(&mut self, far: &Browser) {
        if !far.plays_here() {
            if !self.config.remote.pause_when_controlling {
                self.unhush();
            }
            return;
        }
        let there = far.player.snapshot().state == PlayState::Playing;
        if there && self.casting().is_none() {
            self.hush();
        }
    }

    /// And goes on after.
    pub(super) fn unhush(&mut self) {
        if std::mem::take(&mut self.hushed) {
            self.player.send(Command::Play);
        }
    }
}
