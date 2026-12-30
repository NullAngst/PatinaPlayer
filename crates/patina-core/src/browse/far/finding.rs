//! Players to control: the ones that answer on the network, and the ones
//! controlled before, remembered with their codes.

use super::{Browser, Section};
use crate::browse::cast::LOOK;
use crate::config::{self, KnownPlayer};
use crate::control::Found;

impl Browser {
    /// Look for players to control, off this thread.
    pub fn look_for_players(&mut self) {
        if self.control_job.is_some() {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let me = self.remote_server.as_ref().map(|s| s.id().to_string());
        std::thread::spawn(move || {
            let _ = tx.send(crate::control::discover(LOOK, me.as_deref()));
        });
        self.control_job = Some(rx);
        self.control_generation += 1;
    }

    pub fn players_looking(&self) -> bool {
        self.control_job.is_some()
    }

    /// Players to control: the ones from before, the last one first, and
    /// then the others found.
    pub fn players_found(&self) -> Vec<Found> {
        let found = &self.control_found;
        let known = &self.config.remote.players;
        let at = |p: &KnownPlayer| found.iter().find(|f| f.addr == p.addr);
        // One that isn't where it was, but here by name, has another
        // address by now. Calling on it finds it there.
        let moved = |p: &KnownPlayer| {
            let new = |f: &&Found| f.name == p.name && known.iter().all(|k| k.addr != f.addr);
            at(p).is_none().then(|| found.iter().find(new)).flatten()
        };
        let new = |f: &&Found| {
            known
                .iter()
                .all(|p| p.addr != f.addr && moved(p) != Some(*f))
        };
        let before = known.iter().map(|p| {
            let now = at(p).or_else(|| moved(p));
            Found {
                name: now.map_or(&p.name, |f| &f.name).clone(),
                addr: p.addr.clone(),
                known: true,
                here: now.is_some() || self.players_looking(),
                controls: true,
                plays: now.is_some_and(|f| f.plays),
                in_step: now.is_some_and(|f| f.in_step),
            }
        });
        before.chain(found.iter().filter(new).cloned()).collect()
    }

    /// Take what a search found, once it's done.
    pub(in crate::browse) fn poll_players(&mut self) {
        if let Some(rx) = &self.control_job
            && let Ok(found) = rx.try_recv()
        {
            self.control_job = None;
            self.control_found = found.into_iter().filter(|f| f.controls).collect();
            self.control_generation += 1;
        }
    }

    // ----- The ones it knows -----

    /// The code of the player at `addr`, if it was controlled before.
    pub fn player_code(&self, addr: &str) -> Option<String> {
        let p = self.config.remote.players.iter().find(|p| p.addr == addr)?;
        (!p.code.is_empty()).then(|| p.code.clone())
    }

    /// Remember a player controlled, for next time.
    pub(in crate::browse) fn remember_player(&mut self, addr: &str, code: &str, name: &str) {
        let r = &mut self.config.remote;
        // The same one can have another code or name now, or another
        // address.
        let same = |p: &KnownPlayer| p.addr == addr || (p.code == code && p.name == name);
        let start = r.control_on_start.as_ref();
        if r.players.iter().any(|p| same(p) && Some(&p.addr) == start) {
            r.control_on_start = Some(addr.into());
        }
        r.players.retain(|p| !same(p));
        r.players.insert(
            0,
            KnownPlayer {
                name: name.into(),
                addr: addr.into(),
                code: code.into(),
            },
        );
        self.save_players();
    }

    /// Forget the player at `addr`, and its code.
    pub fn forget_player(&mut self, addr: &str) {
        let r = &mut self.config.remote;
        r.players.retain(|p| p.addr != addr);
        r.control_on_start.take_if(|a| a == addr);
        self.save_players();
    }

    fn save_players(&mut self) {
        if let Err(e) = config::set_players(&self.config_path, &self.config.remote) {
            self.error(format!("couldn't save to the config: {e}"));
        }
        self.control_generation += 1;
        // The one to start with is picked from them.
        self.refresh_or_stale(Section::Settings);
    }
}
