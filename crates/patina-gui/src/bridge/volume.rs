//! The volume: the window's slider, and this device's own beside it while
//! another player is controlled. On a phone each player's is its device's
//! media volume, which the player sees to (`DeviceVolume` in the core).

use super::*;

impl State {
    /// The slider moved, or + and -.
    pub(super) fn set_volume(&mut self, v: f64) {
        self.b.player.send(Command::SetVolume(v));
    }

    /// This device's own volume, beside the controlled player's, which it's
    /// also for while that plays here.
    pub(super) fn sync_own_volume(&mut self, ui: &AppWindow) {
        let Some(h) = &self.home else { return };
        let s = h.b.player.snapshot();
        self.b.set_volume_here(if s.muted {
            0.0
        } else if s.volume_locked || s.device_volume {
            // Full, and the device turns it down where it can.
            1.0
        } else {
            s.volume
        });
        ui.set_own_volume(VolumeState {
            level: s.volume as f32,
            locked: s.volume_locked,
            muted: s.muted,
        });
    }

    pub(super) fn set_own_volume(&mut self, v: f64) {
        if let Some(h) = &self.home {
            h.b.player.send(Command::SetVolume(v));
        }
    }
}
