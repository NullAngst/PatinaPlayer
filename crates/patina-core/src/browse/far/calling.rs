//! Getting to another player, and what this device's own app still sees to
//! while that one is on screen.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, SendError, bounded};

use super::Browser;
use super::Section;
use crate::browse::cast::LOOK;
use crate::config::{self, KnownPlayer};
use crate::control::link::{Connected, LOST, connect};
use crate::control::{BUSY, Found, UNREACHED, WRONG_CODE, discover};

/// A player being called on, off the front end's thread.
pub(in crate::browse) struct Call {
    addr: String,
    code: String,
    name: String,
    rx: Receiver<Result<Connected, String>>,
    /// Gone once nobody waits for it.
    _wanted: Arc<()>,
    /// Called on from the start: how long to try for.
    until: Option<Instant>,
}

/// Before trying again.
const AGAIN: Duration = Duration::from_millis(500);

/// Nothing answered, as opposed to a player that said no.
fn unreached(r: &Result<Connected, String>) -> bool {
    matches!(r, Err(e) if e.starts_with(UNREACHED))
}

/// Connect to `call`. If it was controlled before, look for it by its name
/// too: it can have another address by now. `own` is what this player is
/// announced as.
fn reach(
    call: &KnownPlayer,
    me: &str,
    known: bool,
    own: Option<&str>,
) -> Result<Connected, String> {
    let r = connect(&call.addr, &call.code, me);
    if !known || !unreached(&r) {
        return r;
    }
    let moved = |f: &Found| f.name == call.name && f.addr != call.addr;
    match discover(LOOK, own).into_iter().find(moved) {
        Some(f) => connect(&f.addr, &call.code, me),
        None => r,
    }
}

/// What came of calling on a player.
pub enum Called {
    /// It answered: [`Browser::go_over`] to it.
    Ready(Box<Connected>),
    /// That's not its code. Ask the person for it.
    WrongCode { addr: String, name: String },
}

impl Browser {
    /// Call on the player at `addr`. What comes of it is in
    /// [`Self::called`], once it answers.
    pub fn call_player(&mut self, addr: &str, code: &str, name: &str) {
        self.call(addr, code, name, None);
    }

    fn call(&mut self, addr: &str, code: &str, name: &str, until: Option<Instant>) {
        self.note(format!("Connecting to {name}…"));
        let (tx, rx) = bounded(1);
        let wanted = Arc::new(());
        let still = Arc::downgrade(&wanted);
        let call = KnownPlayer {
            name: name.into(),
            addr: addr.into(),
            code: code.into(),
        };
        let me = self.config.remote.player_name().to_string();
        let known = self.player_code(addr).is_some();
        let own = self.remote_server.as_ref().map(|s| s.id().to_string());
        std::thread::spawn(move || {
            let r = loop {
                let r = reach(&call, &me, known, own.as_deref());
                let again = unreached(&r)
                    && until.is_some_and(|t| Instant::now() < t)
                    && still.strong_count() > 0;
                if !again {
                    break r;
                }
                std::thread::sleep(AGAIN);
            };
            if let Err(SendError(Ok(c))) = tx.send(r) {
                // Another one was called on in the meantime.
                c.link.leave();
            }
        });
        self.call = Some(Call {
            addr: addr.into(),
            code: code.into(),
            name: name.into(),
            rx,
            _wanted: wanted,
            until,
        });
    }

    /// Call on the player this one is set to control from the start, if
    /// there is one, for as long as one being controlled may be out of
    /// touch: the network can still be coming up too. Gives its name.
    pub fn call_on_start(&mut self) -> Option<String> {
        let r = &self.config.remote;
        let addr = r.control_on_start.as_ref()?;
        let p = r.players.iter().find(|p| p.addr == *addr)?.clone();
        let until = Instant::now() + LOST;
        self.call(&p.addr, &p.code, &p.name, Some(until));
        Some(p.name)
    }

    /// A player was called on, and hasn't answered yet.
    pub fn calling(&self) -> bool {
        self.call.is_some()
    }

    /// Don't wait for it any more.
    pub fn hang_up(&mut self) {
        self.call = None;
    }

    /// What came of calling on a player, once.
    pub fn called(&mut self) -> Option<Called> {
        let call = self.call.as_ref()?;
        let r = match call.rx.try_recv() {
            Ok(r) => r,
            Err(_) if call.until.is_some_and(|t| Instant::now() >= t) => {
                Err("no answer".to_string())
            }
            Err(_) => return None,
        };
        let Call {
            addr, code, name, ..
        } = self.call.take()?;
        match r {
            Ok(c) if c.first.boot == self.answering.boot => {
                self.error("That's this player itself");
                std::thread::spawn(move || c.link.leave());
                None
            }
            Ok(c) => {
                self.remember_player(&c.link.addr(), &code, &c.link.name());
                Some(Called::Ready(Box::new(c)))
            }
            Err(e) if e == WRONG_CODE => {
                self.error(format!("{name} says that's the wrong code"));
                Some(Called::WrongCode { addr, name })
            }
            Err(e) => {
                let first = if e == BUSY {
                    ". Exit that there first"
                } else {
                    ""
                };
                self.error(format!("Can't control {name}: {e}{first}"));
                None
            }
        }
    }

    /// Go over to a player that answered. What this gives stands for its
    /// app, to show in place of this one's until [`Self::come_back`]. In
    /// the meantime nobody controls this player, and whoever did is told:
    /// players controlling each other, or a ring of them, can't happen.
    pub fn go_over(&mut self, to: Connected) -> Browser {
        self.away.store(true, Ordering::Relaxed);
        if self.config.remote.pause_when_controlling {
            self.hush();
        }
        if let Some(cfg) = self.player.output_config() {
            to.link.set_output(cfg);
        }
        Browser::controlling(to)
    }

    /// Back from another player.
    pub fn come_back(&mut self) {
        self.away.store(false, Ordering::Relaxed);
        self.unhush();
    }

    /// Keep this device's own app going behind `far`, the one it controls,
    /// and take care of what that has for this device rather than its own.
    /// Says why controlling it is over, once it is.
    pub fn poll_behind(&mut self, far: &mut Browser) -> Option<String> {
        self.poll();
        self.make_way(far);
        let code = far.take_far_code();
        if let Some(l) = far.link() {
            let (addr, name) = (l.addr(), l.name());
            let known = self.config.remote.players.iter().find(|p| p.addr == addr);
            let renamed = known.filter(|p| p.name != name).map(|p| p.code.clone());
            if let Some(code) = code.or(renamed) {
                self.remember_player(&addr, &code, &name);
            }
        }
        if let Some(url) = far.take_far_page() {
            super::super::lastfm::open_url(&url);
        }
        far.far_over()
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
