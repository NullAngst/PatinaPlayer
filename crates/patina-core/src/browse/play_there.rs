//! Playing on another PatinaPlayer that lets others do that: calling on
//! it, remembering its code, and noticing when it's over
//! ([`crate::control::play_there`]). It's one more device under Play on.

use crossbeam_channel::{Receiver, bounded};

use super::Browser;
use crate::cast::{Kind, Target};
use crate::config::{KnownDevice, KnownPlayer};
use crate::control::name::tidy;
use crate::control::{Client, Found, PlayThere, WRONG_CODE, play_there};
use crate::player::Command;

/// A device being called on, off the front end's thread.
pub(super) struct Calling {
    to: KnownPlayer,
    rx: Receiver<Result<(Client, String), String>>,
}

/// The device this player's sound goes to.
pub(super) struct There {
    way: PlayThere,
    /// The player has got round to it.
    begun: bool,
}

/// What `f` is, as a device to play on.
pub(super) fn target(f: &Found) -> Target {
    Target {
        kind: Kind::Patina,
        name: f.name.clone(),
        addr: f.addr.clone(),
    }
}

/// Ask the device `to` to play what comes from here, as `me`. Also gives
/// its name.
fn call(to: &KnownPlayer, me: &str) -> Result<(Client, String), String> {
    let client = Client::new(&to.addr, &to.code)?.called(me).to_play();
    let there = client.hello()?;
    if !there.play {
        return Err(if there.api < 12 {
            "it needs PatinaPlayer 5.1 or newer".into()
        } else {
            "\"Let others play here\" is off there (Settings, Remote control)".into()
        });
    }
    play_there::start(&client)?;
    Ok((client, tidy(&there.name)))
}

impl Browser {
    /// PatinaPlayers to play on: the ones from before, and the others the
    /// last search found.
    pub(super) fn play_devices(&self) -> Vec<Target> {
        if let Some(all) = self.far_play_devices() {
            return all;
        }
        let known = self.config.cast.players.iter();
        let known = known.filter(|d| d.kind == Kind::Patina);
        let mut all: Vec<Target> = known.map(KnownDevice::target).collect();
        for t in self.cast_found.iter().filter(|t| t.kind == Kind::Patina) {
            // One that isn't where it was has another address by now.
            if all.iter().any(|k| k.addr == t.addr) {
                continue;
            }
            let gone = |k: &Target| !self.cast_found.iter().any(|f| f.addr == k.addr);
            match all.iter_mut().find(|k| k.name == t.name && gone(k)) {
                // It answers at two, or was typed by its name: it plays
                // now, so the one from before is good.
                Some(same) if self.plays_at(&same.addr) => {}
                Some(moved) => moved.addr.clone_from(&t.addr),
                None => all.push(t.clone()),
            }
        }
        all
    }

    /// The code of the device at `t`, if it was played on before.
    pub(super) fn play_code(&self, t: &Target) -> Option<String> {
        let known = &self.config.cast.players;
        let at = known.iter().find(|p| p.addr == t.addr);
        // One that has moved is known by its name. But two can have the
        // same, and then it's not this one's code.
        let named = |p: &&KnownDevice| p.name == t.name && !self.other_code.contains(&t.addr);
        let p = at.or_else(|| known.iter().find(named))?;
        (!p.code.is_empty()).then(|| p.code.clone())
    }

    /// Playing on `t` takes a code that isn't known here: ask for it, and
    /// give it to [`Self::play_on_device`].
    pub fn needs_code(&self, t: &Target) -> bool {
        if t.kind != Kind::Patina {
            return false;
        }
        match self.far_locked() {
            Some(locked) => locked.contains(&t.addr),
            None => self.play_code(t).is_none(),
        }
    }

    /// The addresses of the devices that take a code nobody here knows.
    pub(super) fn locked_devices(&self) -> Vec<String> {
        let all = self.play_devices().into_iter();
        all.filter(|t| self.needs_code(t)).map(|t| t.addr).collect()
    }

    /// Play on the PatinaPlayer at `addr` ("host" or "host:port"), once it
    /// answers.
    pub fn play_on_device(&mut self, addr: &str, code: &str, name: &str) {
        far!(
            self,
            PlayOnDevice {
                addr: addr.to_string(),
                code: code.to_string(),
                name: name.to_string()
            }
        );
        let name = if name.is_empty() { addr } else { name };
        self.note(format!("Connecting to {name}…"));
        let to = KnownPlayer {
            name: name.into(),
            addr: addr.trim().into(),
            code: code.trim().into(),
        };
        let (tx, rx) = bounded(1);
        let (call_to, me) = (to.clone(), self.config.remote.player_name().to_string());
        std::thread::spawn(move || {
            // Nobody waits for it any more: it isn't left waiting for sound.
            if let Err(e) = tx.send(call(&call_to, &me))
                && let Ok((client, _)) = e.into_inner()
            {
                client.bye();
            }
        });
        self.there_call = Some(Calling { to, rx });
    }

    /// The same for one in the list, with the code from before.
    pub(super) fn play_on_known(&mut self, t: &Target) {
        match self.play_code(t) {
            Some(code) => self.play_on_device(&t.addr, &code, &t.name),
            None => self.error(format!("{} needs its code first", t.name)),
        }
    }

    /// This player's sound goes to the device at `addr` now.
    fn plays_at(&self, addr: &str) -> bool {
        let there = self.there.as_ref();
        there.is_some_and(|t| t.way.target().addr == addr) || self.is_room(addr)
    }

    /// The one at `addr` is being called on, to play there alone.
    pub(super) fn is_calling(&self, addr: &str) -> bool {
        self.there_call.as_ref().is_some_and(|c| c.to.addr == addr)
    }

    /// Playing on another PatinaPlayer is over, or never began.
    pub(super) fn leave_there(&mut self) {
        self.there_call = None;
        self.there = None;
    }

    /// See whether a device called on answered, and whether the one played
    /// on is still there.
    pub(super) fn poll_play_there(&mut self) {
        if let Some(c) = &self.there_call
            && let Ok(r) = c.rx.try_recv()
        {
            let to = self.there_call.take().map(|c| c.to);
            match (r, to) {
                (Ok((client, name)), Some(to)) => {
                    self.now_there(client, KnownPlayer { name, ..to })
                }
                (Err(why), Some(to)) => self.not_there(&why, &to),
                _ => {}
            }
        }
        let now = self.casting();
        let Some(t) = &mut self.there else { return };
        let here = now.as_ref() == Some(t.way.target());
        t.begun |= here;
        if let Some(why) = t.way.over() {
            let name = t.way.target().name.clone();
            self.there = None;
            if here {
                // Nobody may be here to hear it.
                self.player.send(Command::Pause);
                self.player.send(Command::SetCast(None));
            }
            self.error(format!("Not playing on {name} any more: {why}"));
            self.cast_generation += 1;
            self.touch();
        } else if t.begun && !here {
            // The player turned to something else by itself.
            self.there = None;
        }
    }

    fn now_there(&mut self, client: Client, to: KnownPlayer) {
        let t = Target {
            kind: Kind::Patina,
            name: to.name.clone(),
            addr: client.addr().into(),
        };
        self.remember_device(&t, &to.code, false);
        self.lent = None;
        // Now, not when the player gets round to it: a room that leaves
        // until then would have it turn back to the others.
        self.end_output_on();
        self.there = Some(There {
            way: PlayThere::new(client, &self.player, t.clone()),
            begun: false,
        });
        self.note(format!("Playing on {}", t.name));
        self.player.send(Command::SetCast(Some(t)));
        self.cast_generation += 1;
        self.touch();
    }

    fn not_there(&mut self, why: &str, to: &KnownPlayer) {
        if why == WRONG_CODE {
            // Asked for again when it's picked again. A slip in one that was
            // typed doesn't cost the one that's kept.
            self.forget_code(&to.addr, &to.code);
            self.other_code.insert(to.addr.clone());
            self.cast_generation += 1;
            return self.error(format!("{} says that's the wrong code", to.name));
        }
        self.error(format!("Can't play on {}: {why}", to.name));
    }
}
