//! The devices this player has played on: remembering one, forgetting it,
//! and putting it back. Play on ([`super::cast`]) and Output On
//! ([`super::output_on`]) share the list.

use super::Browser;
use super::undo::Undo;
use crate::cast::{Kind, Target};
use crate::config::{self, KnownDevice};

impl Browser {
    pub(super) fn known_device_mut(&mut self, addr: &str) -> Option<&mut KnownDevice> {
        let all = &mut self.config.cast.players;
        all.iter_mut().find(|d| d.addr == addr)
    }

    /// `t` takes `code`, or none. It's the last one used now, unless `stay`
    /// leaves it where it is in the list.
    pub(super) fn remember_device(&mut self, t: &Target, code: &str, stay: bool) {
        let all = &mut self.config.cast.players;
        // The same one, also when it has another address by now.
        let same = |d: &KnownDevice| {
            d.addr == t.addr || (!code.is_empty() && d.code == code && d.name == t.name)
        };
        let at = all.iter().position(same);
        let before = at.map(|i| all.remove(i));
        all.retain(|d| !same(d));
        let new = KnownDevice {
            name: t.name.clone(),
            addr: t.addr.clone(),
            kind: t.kind,
            code: code.into(),
            ..before.unwrap_or_else(|| KnownDevice::new(t, code))
        };
        let at = at.filter(|_| stay).unwrap_or(0).min(all.len());
        all.insert(at, new);
        self.save_devices();
    }

    /// Its code isn't that any more. The rest of what's known stays: it's
    /// asked for its code the next time.
    pub(super) fn forget_code(&mut self, addr: &str, code: &str) {
        if let Some(d) = self.known_device_mut(addr)
            && d.code == code
        {
            d.code.clear();
            self.save_devices();
        }
    }

    /// Forget the device at `addr`, with its code, volume and delay. If it
    /// plays now, it stops first.
    pub fn forget_play_device(&mut self, addr: &str) {
        far!(
            self,
            ForgetPlayDevice {
                addr: addr.to_string()
            }
        );
        if self.casting().is_some_and(|t| t.addr == addr) {
            self.cast_to(None);
        }
        self.leave_room(addr);
        let all = &mut self.config.cast.players;
        let Some(at) = all.iter().position(|d| d.addr == addr) else {
            return;
        };
        let device = all.remove(at);
        self.save_devices();
        let done = format!("Forgot {}", device.name);
        self.offer_undo(done, Undo::Device { at, device });
    }

    pub(super) fn put_device_back(&mut self, at: usize, mut device: KnownDevice) {
        // It doesn't start to play for that.
        device.checked = false;
        let all = &mut self.config.cast.players;
        all.retain(|d| d.addr != device.addr);
        let name = device.name.clone();
        all.insert(at.min(all.len()), device);
        self.save_devices();
        self.note(format!("Put back {name}"));
    }

    /// Devices of other kinds than PatinaPlayers, which have no code.
    pub(super) fn known_others(&self) -> impl Iterator<Item = Target> + '_ {
        let all = self.config.cast.players.iter();
        all.filter(|d| d.kind != Kind::Patina)
            .map(KnownDevice::target)
    }

    /// The addresses of all it knows, for the x beside them in a list.
    pub fn known_addrs(&self) -> Vec<String> {
        if let Some(all) = self.far_known_addrs() {
            return all;
        }
        let all = self.config.cast.players.iter();
        all.map(|d| d.addr.clone()).collect()
    }

    pub(super) fn save_devices(&mut self) {
        let saved = config::set_known_devices(&self.config_path, &self.config.cast.players);
        if let Err(e) = saved {
            self.error(format!("couldn't save to the config: {e}"));
        }
        self.cast_generation += 1;
    }
}
