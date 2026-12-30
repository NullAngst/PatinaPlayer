//! Playing on another device ([`crate::cast`]), a player controlling this
//! one included.

use std::time::{Duration, Instant};

use super::Browser;
use super::play_there;
use super::settings::Control;
use crate::cast::{Kind, Target};
use crate::config;
use crate::output_on::is_group;
use crate::player::{Command, PlayState};

/// How long a search of the network takes.
pub(super) const LOOK: Duration = Duration::from_secs(3);

/// What a search finds: devices, and the addresses of the PatinaPlayers
/// among them that can't play in step.
pub(super) type Search = (Vec<Target>, Vec<String>);

/// The sound went to a controller, and comes back when that's gone.
pub(super) struct Lent {
    to: Target,
    /// It was playing here before, so it goes on here then. Otherwise it
    /// waits: nobody may be here to hear it.
    aloud: bool,
    /// Others of the same name, which it isn't when it comes back.
    others: Vec<String>,
}

/// The sound came back from a controller that was gone. That may have been
/// its network: if it's there again soon, the sound goes back to it.
pub(super) struct Lapsed {
    to: Target,
    aloud: bool,
    others: Vec<String>,
    /// It was playing, and was paused for not playing to nobody.
    paused: bool,
    at: Instant,
}

/// How soon that is. After that, it's no longer what anybody expects.
const SOON: Duration = Duration::from_secs(120);

/// What to call `t`. Two controllers can have the same name: the second is
/// numbered.
pub(super) fn numbered(controllers: &[Target], t: &Target) -> String {
    let mut same = controllers.iter().filter(|c| c.name == t.name);
    match same.position(|c| c == t) {
        Some(n) if n > 0 => format!("{} ({})", t.name, n + 1),
        _ => t.name.clone(),
    }
}

impl Browser {
    /// Look for devices to play on, off this thread. What's found shows
    /// in [`Self::cast_targets`] as it comes in.
    pub fn look_for_cast_targets(&mut self) {
        far!(self, LookForCastTargets {});
        if self.cast_job.is_some() {
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let me = self.remote_server.as_ref().map(|s| s.id().to_string());
        std::thread::spawn(move || {
            let players = std::thread::spawn(move || crate::control::discover(LOOK, me.as_deref()));
            let mut all = crate::cast::discover(LOOK);
            let players = players.join().unwrap_or_default();
            let old = players.iter().filter(|p| p.plays && !p.in_step);
            let old = old.map(|p| p.addr.clone()).collect();
            all.extend(players.iter().filter(|p| p.plays).map(play_there::target));
            let _ = tx.send((all, old));
        });
        self.cast_job = Some(rx);
        self.cast_generation += 1;
    }

    /// A search for devices is going.
    pub fn cast_looking(&self) -> bool {
        self.far_looking().unwrap_or(self.cast_job.is_some())
    }

    /// Devices to play on: whoever is controlling this player, other
    /// PatinaPlayers, those found, the snapserver typed in Settings, and the one playing now, if
    /// it's gone quiet on the network.
    pub fn cast_targets(&self) -> Vec<Target> {
        let mut v = self.controllers.clone();
        v.extend(self.play_devices());
        let found = self.cast_found.iter();
        v.extend(found.filter(|t| t.kind != Kind::Patina).cloned());
        let known: Vec<Target> = self.known_others().collect();
        let typed = self
            .config
            .cast
            .snapcast
            .as_deref()
            .and_then(Target::snapcast);
        let now = self.casting().filter(|t| !is_group(t));
        for t in known.into_iter().chain(typed).chain(now) {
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
        let name = numbered(&self.controllers, t);
        Target { name, ..t.clone() }.label()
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
            self.there_call = None;
            return;
        }
        if let Some(t) = t.as_ref().filter(|t| t.kind == Kind::Patina) {
            // It goes on where it is until that one answers.
            return self.play_on_known(t);
        }
        // Before anything else: the sound stays where it is then.
        if let Some(t) = t.as_ref().filter(|t| t.kind == Kind::Controller)
            && !self.controllers.contains(t)
        {
            return self.error(format!("{} isn't controlling this player now", t.name));
        }
        self.leave_there();
        self.end_output_on();
        if let Some(t) = t.as_ref().filter(|t| t.kind != Kind::Controller) {
            self.remember_device(t, "", false);
        }
        self.lapsed = None;
        let was = self.lent.take();
        match &t {
            Some(t) if t.kind == Kind::Controller => {
                let playing = self.player.snapshot().state == PlayState::Playing;
                self.lent = Some(Lent {
                    to: t.clone(),
                    // Or it was, before it went to another controller.
                    aloud: was.map_or(now.is_none() && playing, |l| l.aloud),
                    others: self.namesakes(t),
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

    /// The controller that had the sound is gone: it comes back here.
    pub(super) fn take_sound_back(&mut self) {
        let gone = |l: &mut Lent| !self.controllers.contains(&l.to);
        let Some(l) = self.lent.take_if(gone) else {
            return;
        };
        if self.casting().as_ref() != Some(&l.to) {
            return;
        }
        let playing = self.player.snapshot().state == PlayState::Playing;
        if !l.aloud {
            self.player.send(Command::Pause);
        }
        self.player.send(Command::SetCast(None));
        self.note(format!("{} is gone: the sound is back here", l.to.name));
        let left = |s: &crate::control::Server| s.has_left(&l.to.addr);
        // Whoever closed the app, and starts it again, picks anew.
        self.lapsed = (!self.remote_server.as_ref().is_some_and(left)).then(|| Lapsed {
            to: l.to,
            aloud: l.aloud,
            others: l.others,
            paused: playing && !l.aloud,
            at: Instant::now(),
        });
        self.cast_generation += 1;
        self.touch();
    }

    /// The controller that had the sound was only out of touch: it has it
    /// again, if nobody did anything about that here since.
    pub(super) fn lend_again(&mut self) {
        let Some(l) = &self.lapsed else { return };
        let back = self.back_again(l);
        if back.is_none() && l.at.elapsed() < SOON {
            return;
        }
        let (Some(l), Some(to)) = (self.lapsed.take(), back) else {
            return;
        };
        let playing = self.player.snapshot().state == PlayState::Playing;
        // Playing after it was paused: somebody here listens.
        let taken = playing && !l.aloud;
        if self.casting().is_some() || taken {
            return;
        }
        self.note(format!("Playing on {} again", to.name));
        self.lent = Some(Lent {
            to: to.clone(),
            aloud: l.aloud,
            others: self.namesakes(&to),
        });
        self.player.send(Command::SetCast(Some(to)));
        if l.paused {
            self.player.send(Command::Play);
        }
        self.cast_generation += 1;
        self.touch();
    }

    /// The controller that had the sound, if it's here. One that was away
    /// for longer connects anew, and only its name is still the same.
    fn back_again(&self, l: &Lapsed) -> Option<Target> {
        let all = &self.controllers;
        let same = all.iter().find(|c| **c == l.to);
        let by_name = |c: &&Target| c.name == l.to.name && !l.others.contains(&c.addr);
        same.or_else(|| all.iter().find(by_name)).cloned()
    }

    /// The other controllers called what `t` is.
    fn namesakes(&self, t: &Target) -> Vec<String> {
        let all = self.controllers.iter();
        all.filter(|c| c.name == t.name && *c != t)
            .map(|c| c.addr.clone())
            .collect()
    }

    /// The snapserver to play on, typed in Settings.
    pub(super) fn change_cast_setting(&mut self, new: &Control) -> Result<(), String> {
        let Control::Text { value, .. } = new else {
            return Ok(());
        };
        let v = value.trim();
        if !v.is_empty() && Target::snapcast(v).is_none() {
            return Err(format!("\"{v}\" isn't a host or host:port"));
        }
        config::set_value(&self.config_path, "cast", "snapcast", v).map_err(|e| e.to_string())?;
        self.config.cast.snapcast = (!v.is_empty()).then(|| v.to_string());
        self.cast_generation += 1;
        Ok(())
    }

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
            && let Ok((found, old)) = rx.try_recv()
        {
            self.cast_job = None;
            self.cast_found = found;
            self.together.too_old = old;
            self.cast_generation += 1;
        }
    }
}
