//! The volume: the window's slider, and this device's own beside it while
//! another player is controlled. On a phone this device's is the system's
//! media volume, so the volume buttons and the slider are one.

use super::*;

/// Where this device's own volume is kept: with the system on a phone, with
/// the player elsewhere.
#[derive(Default)]
pub(super) struct DeviceVolume {
    /// The system's, as last read, and when.
    system: Option<f32>,
    read: Option<Instant>,
    /// The app's own volume has been moved into the system's, once.
    moved: bool,
}

impl DeviceVolume {
    /// The system's media volume, where `own`'s volume is that one (a
    /// phone): read a few times a second, so the volume buttons show on
    /// the slider. None on the desktop, while casting (the slider is the
    /// other device's), and with bit-perfect's fixed volume.
    fn system(&mut self, own: &Player, s: &Snapshot) -> Option<f32> {
        if s.volume_locked || s.cast.is_some() {
            return None;
        }
        let now = Instant::now();
        if self
            .read
            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(250))
        {
            self.read = Some(now);
            self.system = platform::system_volume();
        }
        let v = self.system?;
        // The app's own volume steps aside, at 100%. Its old setting goes
        // into the system's once, so nothing gets louder for it. Only once
        // the player has its output, so its volume is the saved one.
        if !self.moved && s.output.is_some() {
            self.moved = true;
            if s.volume < 0.999 {
                let moved = v * s.volume as f32;
                platform::set_system_volume(moved);
                self.system = Some(moved);
                own.send(Command::SetVolume(1.0));
            }
        }
        self.system
    }

    fn get(&mut self, own: &Player, s: &Snapshot) -> f64 {
        self.system(own, s).map_or(s.volume, f64::from)
    }

    fn set(&mut self, own: &Player, s: &Snapshot, v: f64) {
        if self.system(own, s).is_none() {
            return own.send(Command::SetVolume(v));
        }
        platform::set_system_volume(v as f32);
        self.system = Some(v as f32);
        self.read = Some(Instant::now());
        if s.volume < 0.999 {
            self.moved = true;
            own.send(Command::SetVolume(1.0));
        }
    }
}

impl State {
    /// The volume of the player in the window.
    pub(super) fn volume_now(&mut self) -> f64 {
        if self.b.is_far() {
            return self.snap.volume;
        }
        self.own_volume.get(&self.b.player, &self.snap)
    }

    /// The slider moved, or + and -.
    pub(super) fn set_volume(&mut self, v: f64) {
        if self.b.is_far() {
            return self.b.player.send(Command::SetVolume(v));
        }
        self.own_volume.set(&self.b.player, &self.snap, v);
    }

    /// This device's own volume, beside the controlled player's, which it's
    /// also for while that plays here.
    pub(super) fn sync_own_volume(&mut self, ui: &AppWindow) {
        let Some(h) = &self.home else { return };
        let s = h.b.player.snapshot();
        let system = self.own_volume.system(&h.b.player, &s);
        self.b.set_volume_here(if s.muted {
            0.0
        } else if s.volume_locked || system.is_some() {
            // Full, and the system turns it down where it can.
            1.0
        } else {
            s.volume
        });
        ui.set_own_volume(VolumeState {
            level: system.unwrap_or(s.volume as f32),
            locked: s.volume_locked,
            muted: s.muted,
        });
    }

    pub(super) fn set_own_volume(&mut self, v: f64) {
        let Some(h) = &self.home else { return };
        let own = &h.b.player;
        self.own_volume.set(own, &own.snapshot(), v);
    }
}
