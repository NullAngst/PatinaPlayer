//! What keeps the remote control private: everything between two players
//! is encrypted, with a key both work out from the code.
//!
//! A code of eight digits makes a poor key as it is: whoever recorded the
//! traffic could try all hundred million at home. So the two pair first,
//! with SPAKE2. Each sends one number that says nothing about the code,
//! and both arrive at the same long random key only if they have the same
//! code. A guess takes a pairing of its own, which the server counts. The
//! key is new every time, so learning the code later doesn't open what
//! was recorded before.
//!
//! From then on it's ChaCha20-Poly1305: nobody without the key can read a
//! message, change one or make one up. Each has a number, and a number
//! works once, so a recorded message can't be sent again. An answer goes
//! by the number of what it answers.
//!
//! Someone watching still sees that two players talk, when, and how much.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use aws_lc_rs::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use aws_lc_rs::hkdf::{HKDF_SHA256, Salt};
use spake2::{Ed25519Group, Identity, Password, Spake2};

use crate::locks::LockExt;

/// How many message numbers are remembered. Several connections at once
/// bring them out of order, but never by this much.
const WINDOW: usize = 4096;
/// The number in front of a message.
const NUMBER: usize = size_of::<u64>();

/// The two ends. Each has a key of its own for what it sends.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum End {
    Controller,
    Player,
}

impl End {
    fn name(self) -> &'static [u8] {
        match self {
            End::Controller => b"PatinaPlayer remote control: controller",
            End::Player => b"PatinaPlayer remote control: player",
        }
    }
}

/// Half a pairing: waiting for the other end's share.
pub struct Pairing {
    end: End,
    half: Spake2<Ed25519Group>,
}

impl Pairing {
    /// Begin with `code`. Also gives the share to send.
    pub fn start(end: End, code: &str) -> (Pairing, Vec<u8>) {
        let code = Password::new(code);
        let a = Identity::new(End::Controller.name());
        let b = Identity::new(End::Player.name());
        let (half, share) = match end {
            End::Controller => Spake2::start_a(&code, &a, &b),
            End::Player => Spake2::start_b(&code, &a, &b),
        };
        (Pairing { end, half }, share)
    }

    /// Take the other end's share. None if it isn't one. The keys only
    /// match if the codes did, which shows with the first message.
    pub fn finish(self, share: &[u8]) -> Option<Keys> {
        let secret = self.half.finish(share).ok()?;
        Some(Keys::new(self.end, &secret))
    }
}

/// One end's keys, for as long as the pairing lasts.
pub struct Keys {
    ours: LessSafeKey,
    theirs: LessSafeKey,
    next: AtomicU64,
    heard: Mutex<Heard>,
}

/// The numbers that came in already.
#[derive(Default)]
struct Heard {
    /// Everything below this counts as heard.
    from: u64,
    since: BTreeSet<u64>,
}

impl Heard {
    /// True the first time for each number.
    fn first_time(&mut self, n: u64) -> bool {
        if n < self.from || !self.since.insert(n) {
            return false;
        }
        if self.since.len() > WINDOW
            && let Some(oldest) = self.since.pop_first()
        {
            self.from = oldest + 1;
        }
        true
    }
}

impl Keys {
    fn new(end: End, secret: &[u8]) -> Keys {
        let root = Salt::new(HKDF_SHA256, b"PatinaPlayer remote control").extract(secret);
        let key = |sender: End| {
            let info = [sender.name()];
            let okm = root
                .expand(&info, &CHACHA20_POLY1305)
                .expect("a key's length is one HKDF can give");
            LessSafeKey::new(UnboundKey::from(okm))
        };
        let other = match end {
            End::Controller => End::Player,
            End::Player => End::Controller,
        };
        Keys {
            ours: key(end),
            theirs: key(other),
            next: AtomicU64::new(0),
            heard: Mutex::default(),
        }
    }

    // ----- The controller's side -----

    /// Seal a request. Its number is what opens the answer.
    pub fn ask(&self, text: Vec<u8>) -> Option<(u64, Vec<u8>)> {
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        let mut out = n.to_le_bytes().to_vec();
        out.append(&mut seal(&self.ours, n, text)?);
        Some((n, out))
    }

    /// Open the answer to request `n`.
    pub fn answer(&self, n: u64, sealed: Vec<u8>) -> Option<Vec<u8>> {
        open(&self.theirs, n, sealed)
    }

    // ----- The controlled player's side -----

    /// Open a request, with its number. None if it wasn't sealed with the
    /// other end's key, or came before.
    pub fn hear(&self, mut sealed: Vec<u8>) -> Option<(u64, Vec<u8>)> {
        let n = u64::from_le_bytes(*sealed.first_chunk::<NUMBER>()?);
        let text = open(&self.theirs, n, sealed.split_off(NUMBER))?;
        // Only now: a made-up message mustn't use up a number.
        self.heard.locked().first_time(n).then_some((n, text))
    }

    /// Seal the answer to request `n`. Once for each, or two answers
    /// would share a nonce: [`Self::hear`] gives each number once.
    pub fn reply(&self, n: u64, text: Vec<u8>) -> Option<Vec<u8>> {
        seal(&self.ours, n, text)
    }
}

/// The nonce for message `n`. Never the same twice under one key: each
/// end has its own, and a new pairing makes new ones.
fn nonce(n: u64) -> Nonce {
    let mut b = [0; NONCE_LEN];
    b[..NUMBER].copy_from_slice(&n.to_le_bytes());
    Nonce::assume_unique_for_key(b)
}

fn seal(key: &LessSafeKey, n: u64, mut text: Vec<u8>) -> Option<Vec<u8>> {
    key.seal_in_place_append_tag(nonce(n), Aad::empty(), &mut text)
        .ok()?;
    Some(text)
}

fn open(key: &LessSafeKey, n: u64, mut sealed: Vec<u8>) -> Option<Vec<u8>> {
    let len = key
        .open_in_place(nonce(n), Aad::empty(), &mut sealed)
        .ok()?
        .len();
    sealed.truncate(len);
    Some(sealed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(theirs: &str, ours: &str) -> (Keys, Keys) {
        let (c, share) = Pairing::start(End::Controller, theirs);
        let (p, back) = Pairing::start(End::Player, ours);
        (c.finish(&back).unwrap(), p.finish(&share).unwrap())
    }

    #[test]
    fn the_same_code_understands_each_other() {
        let (c, p) = pair("12345678", "12345678");
        for text in ["", "next", &"long ".repeat(10_000)] {
            let (n, sealed) = c.ask(text.into()).unwrap();
            let (m, heard) = p.hear(sealed).unwrap();
            assert_eq!((m, heard), (n, text.as_bytes().to_vec()));
            let sealed = p.reply(n, b"done".to_vec()).unwrap();
            assert_eq!(c.answer(n, sealed).unwrap(), b"done");
        }
    }

    #[test]
    fn another_code_doesnt() {
        let (c, p) = pair("12345678", "12345679");
        assert!(p.hear(c.ask(b"next".to_vec()).unwrap().1).is_none());
        assert!(c.answer(0, p.reply(0, b"done".to_vec()).unwrap()).is_none());
    }

    /// The same code never makes the same key, so a recording is no use
    /// against a later pairing.
    #[test]
    fn every_pairing_is_new() {
        let (c, _) = pair("12345678", "12345678");
        let (_, p) = pair("12345678", "12345678");
        assert!(p.hear(c.ask(b"next".to_vec()).unwrap().1).is_none());
    }

    #[test]
    fn a_message_works_once_and_as_it_was() {
        let (c, p) = pair("12345678", "12345678");
        let (_, first) = c.ask(b"next".to_vec()).unwrap();
        for i in 0..first.len() {
            let mut bent = first.clone();
            bent[i] ^= 1;
            assert!(p.hear(bent).is_none(), "byte {i} changed");
            assert!(p.hear(first[..i].to_vec()).is_none(), "cut at {i}");
        }
        // Out of order is fine.
        let (_, second) = c.ask(b"prev".to_vec()).unwrap();
        assert_eq!(p.hear(second.clone()).unwrap().1, b"prev");
        assert_eq!(p.hear(first.clone()).unwrap().1, b"next");
        assert!(p.hear(first).is_none() && p.hear(second).is_none());
    }

    /// An answer can't pass for the answer to something else, or for a
    /// request.
    #[test]
    fn an_answer_is_to_its_request() {
        let (c, p) = pair("12345678", "12345678");
        let sealed = p.reply(1, b"yes".to_vec()).unwrap();
        assert!(c.answer(2, sealed.clone()).is_none());
        let mut as_request = 1u64.to_le_bytes().to_vec();
        as_request.extend(sealed);
        assert!(p.hear(as_request).is_none());
    }

    #[test]
    fn numbers_too_old_to_tell_are_refused() {
        let mut h = Heard::default();
        assert!(h.first_time(5));
        for n in 10..10 + WINDOW as u64 {
            assert!(h.first_time(n));
        }
        assert!(!h.first_time(5), "heard");
        assert!(!h.first_time(3), "older than what's remembered");
        assert!(h.first_time(6), "newer than that, and not heard yet");
        assert!(h.since.len() <= WINDOW);
    }

    #[test]
    fn a_bad_share_isnt_one() {
        for bad in [&b""[..], b"B", &[0x42; 5], &[0xff; 33], &[0x41; 33]] {
            let (c, _) = Pairing::start(End::Controller, "12345678");
            assert!(c.finish(bad).is_none(), "{bad:?}");
        }
        // Its own, sent back.
        let (c, share) = Pairing::start(End::Controller, "12345678");
        assert!(c.finish(&share).is_none());
    }
}
