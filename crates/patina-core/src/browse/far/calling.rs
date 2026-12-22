//! Getting to another player, and what this device's own app still sees to
//! while that one is on screen.

use std::sync::atomic::Ordering;

use crossbeam_channel::{Receiver, SendError, bounded};

use super::Browser;
use crate::control::link::{Connected, connect};
use crate::control::{BUSY, WRONG_CODE};

/// A player being called on, off the front end's thread.
pub(in crate::browse) struct Call {
    addr: String,
    code: String,
    name: String,
    rx: Receiver<Result<Connected, String>>,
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
        let name = name.trim_end_matches(" (last time)").to_string();
        self.note(format!("Connecting to {name}…"));
        let (tx, rx) = bounded(1);
        let (addr, code) = (addr.to_string(), code.to_string());
        let (a, c) = (addr.clone(), code.clone());
        std::thread::spawn(move || {
            if let Err(SendError(Ok(c))) = tx.send(connect(&a, &c)) {
                // Another one was called on in the meantime.
                c.link.leave();
            }
        });
        self.call = Some(Call {
            addr,
            code,
            name,
            rx,
        });
    }

    /// What came of calling on a player, once.
    pub fn called(&mut self) -> Option<Called> {
        let r = self.call.as_ref()?.rx.try_recv().ok()?;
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
                self.remember_player(&c.link.addr(), &code);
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
        if let Some(code) = far.take_far_code()
            && let Some(l) = far.link()
        {
            self.remember_player(&l.addr(), &code);
        }
        if let Some(url) = far.take_far_page() {
            super::super::lastfm::open_url(&url);
        }
        far.far_over()
    }
}
