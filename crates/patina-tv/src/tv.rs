//! The TV as others see it: its name, its PIN, and what they play on it.

use std::path::Path;
use std::sync::Arc;

use patina_core::OutputConfig;
use patina_core::control::play_here::{Playing, Press};
use patina_core::control::{Receiver, Server};

use crate::address::own_address;
use crate::pin::Pin;

/// The port the app looks at when it's given only an address.
const PORT: u16 = 7373;
/// The ones after it, for when the whole player is on this TV too.
const OTHERS: std::ops::Range<u16> = PORT + 1..PORT + 8;

pub struct Tv {
    pub name: String,
    receiver: Arc<Receiver>,
    pin: Pin,
    server: Result<Server, String>,
}

impl Tv {
    /// Let others play here. `dir` keeps the PIN.
    pub fn start(name: &str, dir: &Path, output: OutputConfig) -> Self {
        let receiver = Arc::new(Receiver::new(output));
        let pin = Pin::open(dir);
        let server = listen(name, &pin, &receiver);
        Self {
            name: name.into(),
            receiver,
            pin,
            server,
        }
    }

    /// What's wrong, if others can't play here.
    pub fn trouble(&self) -> Option<String> {
        if let Err(e) = &self.server {
            return Some(format!("Others can't connect: {e}"));
        }
        own_address()
            .is_none()
            .then(|| "This TV isn't connected to a network".into())
    }

    /// For typing in: without the port, where that's the usual one.
    pub fn address(&self) -> String {
        let Some(ip) = own_address() else {
            return String::new();
        };
        match &self.server {
            Ok(s) if s.port() != PORT => format!("{ip}:{}", s.port()),
            _ => ip.to_string(),
        }
    }

    pub fn pin(&self) -> &str {
        self.pin.now()
    }

    /// Whoever has the old one has to type this one now.
    pub fn set_pin(&mut self, pin: &str) {
        if pin != self.pin.now() && self.pin.set(pin) {
            self.pin_changed();
        }
    }

    pub fn new_pin(&mut self) {
        self.pin.make_up();
        self.pin_changed();
    }

    fn pin_changed(&self) {
        if let Ok(s) = &self.server {
            s.set_code(self.pin.now());
        }
    }

    pub fn playing(&self) -> Option<Playing> {
        self.receiver.playing()
    }

    pub fn cover(&self) -> Option<(String, Arc<Vec<u8>>)> {
        self.receiver.cover()
    }

    pub fn press(&self, p: Press) {
        self.receiver.press(p);
    }

    /// Send whoever plays here away.
    pub fn show_out(&self) {
        self.receiver.show_out();
    }
}

fn listen(name: &str, pin: &Pin, to: &Arc<Receiver>) -> Result<Server, String> {
    let at = |port| Server::start(port, name, pin.now(), None, Some(to.clone()));
    at(PORT)
        .or_else(|first| OTHERS.into_iter().find_map(|p| at(p).ok()).ok_or(first))
        .map_err(|e| e.to_string())
}
