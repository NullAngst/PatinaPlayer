//! Letting other players control this one: the server they come in by, its
//! code, and who's there.

use std::time::Instant;

use super::{Browser, Section};
use crate::cast::Target;
use crate::config;

impl Browser {
    /// Start or stop what others come in by, to match the config: for
    /// controlling this player, for playing on this device, or both.
    pub(in crate::browse) fn apply_remote_control(&mut self) {
        let r = &self.config.remote;
        let (control, port) = (r.enabled, r.port);
        let code = r.code.clone();
        let play = self.receiver();
        if !(control || play.is_some()) || code.is_empty() {
            self.remote_server = None;
            return;
        }
        if let Some(s) = &self.remote_server
            && (s.port() == port || port == 0)
            && s.controls() == control
        {
            return s.set_play(play);
        }
        self.remote_server = None;
        let control = control.then(|| crate::control::Control {
            player: self.player.clone(),
            app: crate::control::App {
                asks: self.remote_asks.0.clone(),
                waker: self.remote_waker.clone(),
                library: self.settings_info.db_path.clone(),
                away: self.away.clone(),
            },
        });
        let name = self.config.remote.player_name();
        match crate::control::Server::start(port, name, &code, control, play) {
            Ok(s) => self.remote_server = Some(s),
            Err(e) => self.error(format!("Other players can't come in on port {port}: {e}")),
        }
    }

    /// Make up a code, if there's none yet.
    pub(in crate::browse) fn make_code(&mut self) -> Result<(), String> {
        if self.config.remote.code.is_empty() {
            let code = crate::control::new_code();
            config::set_value(&self.config_path, "remote", "code", code.as_str())
                .map_err(|e| e.to_string())?;
            self.config.remote.code = code;
        }
        Ok(())
    }

    /// A new code for the remote control: whoever had the old one is out.
    pub fn new_remote_code(&mut self) {
        far!(self, NewRemoteCode {});
        let code = crate::control::new_code();
        if let Err(e) = config::set_value(&self.config_path, "remote", "code", code.as_str()) {
            return self.error(format!("couldn't save to the config: {e}"));
        }
        self.config.remote.code = code.clone();
        // A running server takes the new code in place: no restart, so no
        // fight over the port and no gap in the network announcement.
        match &self.remote_server {
            Some(s) => s.set_code(&code),
            None => self.apply_remote_control(),
        }
        self.note(format!("This player's code is now {code}"));
        self.refresh_or_stale(Section::Settings);
    }

    /// The port remote control listens on, while it does.
    pub fn remote_port(&self) -> Option<u16> {
        self.remote_server.as_ref().map(|s| s.port())
    }

    /// Do what other players ask. Also for a front end to call when it's
    /// woken for that ([`Self::set_waker`]), without the rest of a poll.
    pub fn answer_controllers(&mut self) {
        self.see_controllers();
        let asks: Vec<_> = self.remote_asks.1.try_iter().collect();
        for a in asks {
            // Whoever asked was told that nothing came of it, and may have
            // asked again since.
            if a.until.is_some_and(|t| Instant::now() >= t) {
                continue;
            }
            let (sync, to) = a.sync.unzip();
            let r = self.answer(a.cmd, sync.unwrap_or_default(), a.from);
            if let Some(to) = to {
                let _ = to.send(r);
            }
        }
    }

    /// See who's controlling this player. If it played on one that's gone,
    /// the sound comes back here.
    fn see_controllers(&mut self) {
        let server = self.remote_server.as_ref();
        let here = server.map(|s| s.controllers()).unwrap_or_default();
        if here != self.controllers {
            self.greet(&here);
            self.controllers = here;
            self.cast_generation += 1;
            // It lists them.
            self.refresh_or_stale(Section::Settings);
        }
        self.take_sound_back();
        self.lend_again();
    }

    /// Say so when a player starts controlling this one, once: one that
    /// was only out of touch isn't new.
    fn greet(&mut self, here: &[Target]) {
        for c in here {
            if self.answering.met.insert(c.addr.clone()) {
                self.note(format!("{} is controlling this player now", c.name));
            }
        }
    }

    /// Have the controller `id` stop controlling this player. It can come
    /// back when somebody there starts anew, with the code.
    pub(in crate::browse) fn show_out(&mut self, id: &str) {
        let Some(s) = &self.remote_server else { return };
        s.show_out(id);
        self.lapsed = None;
        if let Some(c) = self.controllers.iter().find(|c| c.addr == id) {
            let name = c.name.clone();
            self.note(format!("{name} doesn't control this player any more"));
        }
        self.see_controllers();
    }

    /// Have `f` called, on another thread, whenever another player asks
    /// this one for something.
    pub fn set_waker(&self, f: impl Fn() + Send + 'static) {
        self.remote_waker.set(f);
    }
}
