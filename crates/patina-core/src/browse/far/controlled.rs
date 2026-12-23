//! Letting other players control this one: the server they come in by, its
//! code, and who's there.

use super::{Browser, Section};
use crate::cast::Target;
use crate::config;

impl Browser {
    /// Start or stop the remote control server to match the config.
    pub(in crate::browse) fn apply_remote_control(&mut self) {
        let want = self.config.remote.enabled && !self.config.remote.code.is_empty();
        let port = self.config.remote.port;
        let running = self.remote_server.as_ref().map(|s| s.port());
        if !want {
            self.remote_server = None;
            return;
        }
        if running == Some(port) {
            return;
        }
        self.remote_server = None;
        match crate::control::Server::start(
            self.player.clone(),
            port,
            self.config.remote.player_name(),
            &self.config.remote.code,
            crate::control::App {
                asks: self.remote_asks.0.clone(),
                waker: self.remote_waker.clone(),
                library: self.settings_info.db_path.clone(),
                away: self.away.clone(),
            },
        ) {
            Ok(s) => self.remote_server = Some(s),
            Err(e) => self.error(format!("Remote control can't listen on port {port}: {e}")),
        }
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
        self.note(format!("The remote control code is now {code}"));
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
