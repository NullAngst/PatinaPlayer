//! Other devices: playing on one ([`crate::cast`]), letting another
//! player control this one, and finding one to control
//! ([`crate::control`]).

use std::time::Duration;

use super::Browser;
use super::settings::{Control, Key};
use crate::cast::{Kind, Target};
use crate::config::{self, KnownPlayer};
use crate::control::Found;
use crate::player::{Command, PlayState};

/// How long a search of the network takes.
pub(super) const LOOK: Duration = Duration::from_secs(3);

/// The sound went to a controller, and comes back when that's gone.
pub(super) struct Lent {
    to: Target,
    /// It was playing here before, so it goes on here then. Otherwise it
    /// waits: nobody may be here to hear it.
    aloud: bool,
}

impl Browser {
    // ----- Playing on another device -----

    /// Look for devices to play on, off this thread. What's found shows
    /// in [`Self::cast_targets`] as it comes in.
    pub fn look_for_cast_targets(&mut self) {
        far!(self, LookForCastTargets {});
        if self.cast_job.is_some() {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        std::thread::spawn(move || {
            let _ = tx.send(crate::cast::discover(LOOK));
        });
        self.cast_job = Some(rx);
        self.cast_generation += 1;
    }

    /// A search for devices is going.
    pub fn cast_looking(&self) -> bool {
        self.far_looking().unwrap_or(self.cast_job.is_some())
    }

    /// Devices to play on: whoever is controlling this player, those
    /// found, the snapserver typed in Settings, and the one playing now, if
    /// it's gone quiet on the network.
    pub fn cast_targets(&self) -> Vec<Target> {
        let mut v = self.controllers.clone();
        v.extend_from_slice(&self.cast_found);
        let typed = self
            .config
            .cast
            .snapcast
            .as_deref()
            .and_then(Target::snapcast);
        for t in typed.into_iter().chain(self.casting()) {
            if !v.iter().any(|f| f.kind == t.kind && f.addr == t.addr) {
                v.push(t);
            }
        }
        v
    }

    /// What to call `t` in a list: a controller is "this device" to whoever
    /// sits at it.
    pub fn cast_label(&self, t: &Target) -> String {
        if self.is_me(t) {
            return format!("This device  ·  {}", t.name);
        }
        // Two controllers can have the same name: number them.
        let mut same = self.controllers.iter().filter(|c| c.name == t.name);
        match same.position(|c| c == t) {
            Some(n) if n > 0 => {
                let name = format!("{} ({})", t.name, n + 1);
                Target { name, ..t.clone() }.label()
            }
            _ => t.label(),
        }
    }

    /// And after "Playing on".
    pub fn cast_name(&self, t: &Target) -> String {
        if self.is_me(t) {
            "this device".into()
        } else {
            t.name.clone()
        }
    }

    fn is_me(&self, t: &Target) -> bool {
        self.link().is_some_and(|l| l.me() == t)
    }

    /// The device playing now, when it isn't this one.
    pub fn casting(&self) -> Option<Target> {
        self.player.snapshot().cast
    }

    /// Play on `t`, or back here with None.
    pub fn cast_to(&mut self, t: Option<Target>) {
        far!(self, CastTo { t });
        let now = self.casting();
        if now == t {
            return;
        }
        let was = self.lent.take();
        match &t {
            Some(t) if t.kind == Kind::Controller => {
                if !self.controllers.contains(t) {
                    return self.error(format!("{} isn't controlling this player now", t.name));
                }
                let playing = self.player.snapshot().state == PlayState::Playing;
                self.lent = Some(Lent {
                    to: t.clone(),
                    // Or it was, before it went to another controller.
                    aloud: was.map_or(now.is_none() && playing, |l| l.aloud),
                });
                self.note(format!("Playing on {}", t.name));
            }
            // A snapserver is checked (and given a source if it has none)
            // straight away, so a wrong address or a closed port shows now
            // rather than at the next play.
            // Not while playing: the player connects straight away then,
            // and a second connection would knock its own off.
            Some(t)
                if t.kind == Kind::Snapcast
                    && self.player.snapshot().state != PlayState::Playing =>
            {
                self.note(format!("Setting up {}…", t.name));
                let (tx, rx) = crossbeam_channel::bounded(1);
                let t = t.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(crate::cast::snapcast::check(&t));
                });
                self.cast_check = Some(rx);
            }
            Some(t) if t.kind == Kind::Snapcast => self.note(format!("Playing on {}", t.name)),
            Some(t) => self.note(format!(
                "Playing on {}. It starts a few seconds behind, and pause takes as long.",
                t.name
            )),
            None => self.note("Playing here again"),
        }
        self.player.send(Command::SetCast(t));
        self.cast_generation += 1;
        self.touch();
    }

    // ----- Being controlled -----

    /// Start or stop the remote control server to match the config.
    pub(super) fn apply_remote_control(&mut self) {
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
        self.refresh_or_stale(super::Section::Settings);
    }

    pub(super) fn change_cast_setting(&mut self, key: &Key, new: &Control) -> Result<(), String> {
        let path = self.config_path.clone();
        let w = |r: Result<bool, config::ConfigError>| r.map(|_| ()).map_err(|e| e.to_string());
        match (key, new) {
            (Key::CastSnapcast, Control::Text { value, .. }) => {
                let v = value.trim();
                if !v.is_empty() && Target::snapcast(v).is_none() {
                    return Err(format!("\"{v}\" isn't a host or host:port"));
                }
                w(config::set_value(&path, "cast", "snapcast", v))?;
                self.config.cast.snapcast = (!v.is_empty()).then(|| v.to_string());
                self.cast_generation += 1;
            }
            (Key::PlayerName, Control::Text { value, .. }) => {
                let v = crate::control::name::tidy(value);
                w(config::set_value(&path, "remote", "name", v.as_str()))?;
                self.config.remote.name = v;
                if let Some(s) = &self.remote_server {
                    s.set_name(self.config.remote.player_name());
                }
            }
            (Key::RemoteStream, Control::Toggle(on)) => {
                w(config::set_value(
                    &path,
                    "remote",
                    "stream_to_controller",
                    *on,
                ))?;
                self.config.remote.stream_to_controller = *on;
            }
            (Key::ControlOnStart, Control::Choice { options, index }) => {
                let addr = options[*index].0.clone();
                let mut remote = self.config.remote.clone();
                remote.control_on_start = (!addr.is_empty()).then_some(addr);
                w(config::set_players(&path, &remote))?;
                self.config.remote = remote;
            }
            (Key::RemotePause, Control::Toggle(on)) => {
                w(config::set_value(
                    &path,
                    "remote",
                    "pause_when_controlling",
                    *on,
                ))?;
                self.config.remote.pause_when_controlling = *on;
            }
            (Key::RemoteEnabled, Control::Toggle(on)) => {
                if *on && self.config.remote.code.is_empty() {
                    let code = crate::control::new_code();
                    w(config::set_value(&path, "remote", "code", code.as_str()))?;
                    self.config.remote.code = code;
                }
                w(config::set_value(&path, "remote", "enabled", *on))?;
                self.config.remote.enabled = *on;
                self.apply_remote_control();
                if *on && self.remote_server.is_some() {
                    self.note(format!(
                        "Other players can control this one with code {}",
                        self.config.remote.code
                    ));
                }
            }
            _ => {}
        }
        Ok(())
    }

    // ----- Controlling another player -----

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
            }
        });
        before.chain(found.iter().filter(new).cloned()).collect()
    }

    // ----- Every poll -----

    pub(super) fn poll_cast(&mut self) {
        if let Some(rx) = &self.cast_check
            && let Ok(r) = rx.try_recv()
        {
            self.cast_check = None;
            match r {
                Ok(msg) => self.note(msg),
                Err(msg) => {
                    self.error(msg);
                    // Not left pointing at a snapserver that isn't there.
                    self.player.send(Command::SetCast(None));
                    self.cast_generation += 1;
                }
            }
        }
        if let Some(rx) = &self.cast_job
            && let Ok(found) = rx.try_recv()
        {
            self.cast_job = None;
            self.cast_found = found;
            self.cast_generation += 1;
        }
        if let Some(rx) = &self.control_job
            && let Ok(found) = rx.try_recv()
        {
            self.control_job = None;
            self.control_found = found;
            self.control_generation += 1;
        }
        self.answer_controllers();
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
            self.controllers = here;
            self.cast_generation += 1;
        }
        let gone = |l: &mut Lent| !self.controllers.contains(&l.to);
        let Some(l) = self.lent.take_if(gone) else {
            return;
        };
        if self.casting().as_ref() != Some(&l.to) {
            return;
        }
        if !l.aloud {
            self.player.send(Command::Pause);
        }
        self.player.send(Command::SetCast(None));
        self.note(format!("{} is gone: the sound is back here", l.to.name));
        self.cast_generation += 1;
        self.touch();
    }

    /// Have `f` called, on another thread, whenever another player asks
    /// this one for something.
    pub fn set_waker(&self, f: impl Fn() + Send + 'static) {
        self.remote_waker.set(f);
    }
}
