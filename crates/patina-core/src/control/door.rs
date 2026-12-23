//! Who gets in: pairing with whoever has the code, and turning away
//! whoever is guessing it.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::name::tidy;
use super::sealed::{End, Keys, Pairing};
use crate::locks::LockExt;

/// Wrong codes one address gets in a minute.
const MAX_MISSES: u32 = 10;
/// And everyone together. One computer can have thousands of addresses on
/// a big network: at this, trying every code takes nearly two years.
const ALL_MISSES: u32 = 100;
/// Pairings kept. A controller has one.
const MAX_SESSIONS: usize = 64;
/// How long one is kept after its last message. The controller pairs
/// again by itself if it comes back later.
const SESSION: Duration = Duration::from_secs(600);
/// A controller that's been quiet for this long is gone. Even with
/// nothing going on it asks what's new more often.
const GONE: Duration = Duration::from_secs(12);
/// How long it has to come back with a new code.
const RETURNS: Duration = Duration::from_secs(3);
/// How long to wait for a pairing's first message.
const FIRST: Duration = Duration::from_secs(20);

/// Wrong codes from one address lately: after too many, that address
/// waits a minute. Kept per address, so someone guessing can't lock out
/// the phone that has the right code.
struct Guard {
    misses: u32,
    since: Instant,
}

/// Someone who paired, and may or may not have had the right code.
struct Session {
    keys: Arc<Keys>,
    ip: IpAddr,
    standing: Standing,
    last: Instant,
    /// The controller's id, once it has said who it is.
    who: Option<String>,
}

/// A player controlling this one. Not a [`Session`]: it can have a few,
/// one after another.
struct Controller {
    id: String,
    name: String,
    last: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Standing {
    /// Nothing came yet that shows the code was right.
    New,
    /// The one message that gets to show it is being looked at.
    Trying,
    Proved,
}

/// Everyone who paired, and everyone who tried.
pub struct Door {
    /// Behind a lock so a new code takes effect without a restart.
    code: Mutex<String>,
    guards: Mutex<HashMap<IpAddr, Guard>>,
    sessions: Mutex<HashMap<String, Session>>,
    /// Who's controlling this player, in the order they came.
    controllers: Mutex<Vec<Controller>>,
}

impl Door {
    pub fn new(code: &str) -> Self {
        Self {
            code: Mutex::new(code.to_string()),
            guards: Mutex::default(),
            sessions: Mutex::default(),
            controllers: Mutex::default(),
        }
    }

    /// Swap the code. Whoever had the old one is out.
    pub fn set_code(&self, code: &str) {
        let mut now = self.code.locked();
        *now = code.to_string();
        // With the code still locked: nobody finishes pairing with the
        // old one after this.
        self.sessions.locked().clear();
        self.guards.locked().clear();
        // Whoever knows the new one, having asked for it, pairs again.
        let soon = Instant::now().checked_sub(GONE - RETURNS);
        for c in self.controllers.locked().iter_mut() {
            c.last = soon.map_or(c.last, |t| c.last.min(t));
        }
    }

    /// The controller at the other end of pairing `id` says who it is.
    pub fn introduce(&self, id: &str, who: &str, name: &str) {
        if who.is_empty() {
            return;
        }
        let mut all = self.sessions.locked();
        let Some(s) = all.get_mut(id) else { return };
        s.who = Some(who.to_string());
        let mut here = self.controllers.locked();
        // Or it paired again, and keeps its place.
        if !here.iter().any(|c| c.id == who) {
            here.push(Controller {
                id: who.to_string(),
                // It ends up on a screen, which may be a terminal.
                name: tidy(name),
                last: Instant::now(),
            });
        }
    }

    /// The controller at the other end of pairing `id`.
    pub fn who(&self, id: &str) -> Option<String> {
        self.sessions.locked().get(id)?.who.clone()
    }

    /// The controller at the other end of pairing `id` is done.
    pub fn leave(&self, id: &str) {
        if let Some(who) = self.sessions.locked().remove(id).and_then(|s| s.who) {
            self.controllers.locked().retain(|c| c.id != who);
        }
    }

    /// Who's controlling this player now: their ids and names.
    pub fn controllers(&self) -> Vec<(String, String)> {
        let mut all = self.controllers.locked();
        all.retain(|c| c.last.elapsed() < GONE);
        all.iter().map(|c| (c.id.clone(), c.name.clone())).collect()
    }

    /// Agree on a key with someone at `ip` who may have the code, from
    /// their share of it. Gives ours, and what the pairing is called.
    /// None if theirs isn't one.
    pub fn pair(&self, theirs: &[u8], ip: IpAddr) -> Option<(Vec<u8>, String)> {
        // Held until it's on the list, which a new code clears.
        let code = self.code.locked();
        let (half, ours) = Pairing::start(End::Player, &code);
        let keys = half.finish(theirs)?;
        let id = crate::random::hex::<16>();
        self.admit(id.clone(), keys, ip);
        Some((ours, id))
    }

    /// Pairing `id` had the wrong code.
    pub fn turn_away(&self, id: &str) {
        self.sessions.locked().remove(id);
    }

    /// True if `ip` may try a code now. It counts as a wrong one until
    /// [`Self::proved`]: someone guessing doesn't say how it went. With a
    /// lot of guessing going on, only an address that had the right code
    /// lately still gets to.
    pub fn may_try(&self, ip: IpAddr) -> bool {
        let known = self
            .sessions()
            .values()
            .any(|s| s.ip == ip && s.standing == Standing::Proved);
        let mut g = self.guards.locked();
        g.retain(|_, v| v.since.elapsed() <= Duration::from_secs(60));
        if !known && g.values().map(|v| v.misses).sum::<u32>() >= ALL_MISSES {
            return false;
        }
        let v = g.entry(ip).or_insert(Guard {
            misses: 0,
            since: Instant::now(),
        });
        let may = v.misses < MAX_MISSES;
        v.misses += u32::from(may);
        may
    }

    /// The pairings, without the ones that have been quiet too long.
    fn sessions(&self) -> MutexGuard<'_, HashMap<String, Session>> {
        let mut all = self.sessions.locked();
        all.retain(|_, s| {
            let long = match s.standing {
                Standing::Proved => SESSION,
                _ => FIRST,
            };
            s.last.elapsed() < long
        });
        all
    }

    /// Keep a new pairing.
    fn admit(&self, id: String, keys: Keys, ip: IpAddr) {
        let mut all = self.sessions();
        while all.len() >= MAX_SESSIONS {
            // Whoever is only guessing goes before a real controller.
            let least = all.iter().min_by_key(|(_, s)| (s.standing, s.last));
            let Some(id) = least.map(|(id, _)| id.clone()) else {
                break;
            };
            all.remove(&id);
        }
        all.insert(
            id,
            Session {
                keys: Arc::new(keys),
                ip,
                standing: Standing::New,
                last: Instant::now(),
                who: None,
            },
        );
    }

    /// The keys of pairing `id`, and whether it's known to have had the
    /// code. One that isn't gets a single message to show it: with more,
    /// each could try another code.
    pub fn session(&self, id: &str) -> Option<(Arc<Keys>, bool)> {
        let mut all = self.sessions();
        let s = all.get_mut(id)?;
        let proved = match s.standing {
            Standing::New => {
                s.standing = Standing::Trying;
                false
            }
            Standing::Trying => return None,
            Standing::Proved => true,
        };
        Some((s.keys.clone(), proved))
    }

    /// A message of pairing `id` opened, so it had the right code.
    pub fn proved(&self, id: &str) {
        let mut all = self.sessions.locked();
        // Not there if the code changed just now, and then it stays out.
        let Some(s) = all.get_mut(id) else { return };
        s.last = Instant::now();
        if let Some(who) = &s.who {
            let mut here = self.controllers.locked();
            if let Some(c) = here.iter_mut().find(|c| c.id == *who) {
                c.last = s.last;
            }
        }
        if s.standing != Standing::Proved {
            s.standing = Standing::Proved;
            if let Some(v) = self.guards.locked().get_mut(&s.ip) {
                v.misses = v.misses.saturating_sub(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Let someone in who says they're `who`.
    fn come(d: &Door, who: &str) -> String {
        let (_, share) = Pairing::start(End::Controller, "1");
        let ip = IpAddr::from([127, 0, 0, 1]);
        let (_, id) = d.pair(&share, ip).unwrap();
        d.proved(&id);
        d.introduce(&id, who, "Phone\u{1b}[2J");
        id
    }

    fn here(d: &Door) -> Vec<String> {
        d.controllers().into_iter().map(|(id, _)| id).collect()
    }

    fn quiet_for(d: &Door, t: Duration) {
        for c in d.controllers.locked().iter_mut() {
            c.last = c.last.checked_sub(t).unwrap();
        }
    }

    #[test]
    fn controllers_come_and_go() {
        let d = Door::new("1");
        let a = come(&d, "a");
        come(&d, "b");
        // The same one, pairing again.
        let again = come(&d, "a");
        assert_eq!(here(&d), ["a", "b"]);
        assert_eq!(d.controllers()[0].1, "Phone [2J", "fit for a terminal");
        assert_eq!(d.who(&a).as_deref(), Some("a"));

        // One of them is heard from.
        quiet_for(&d, GONE - Duration::from_secs(1));
        d.proved(&again);
        quiet_for(&d, Duration::from_secs(2));
        assert_eq!(here(&d), ["a"]);
        d.leave(&again);
        assert!(here(&d).is_empty());

        // A stranger isn't one.
        d.introduce("no such pairing", "c", "C");
        assert!(here(&d).is_empty());
    }

    #[test]
    fn guessing_from_many_addresses_is_slow_too() {
        let d = Door::new("1");
        come(&d, "a");
        let tries = |ip: [u8; 4]| (0..20).filter(|_| d.may_try(ip.into())).count();
        assert_eq!(tries([10, 0, 0, 0]), MAX_MISSES as usize);
        let all: usize = (1..=250).map(|n| tries([10, 0, 0, n])).sum();
        assert_eq!(all, (ALL_MISSES - MAX_MISSES) as usize);
        // Who was let in before can still come back.
        assert_eq!(tries([127, 0, 0, 1]), MAX_MISSES as usize);
    }

    #[test]
    fn a_new_code_gives_them_a_moment() {
        let d = Door::new("1");
        come(&d, "a");
        d.set_code("2");
        assert_eq!(here(&d), ["a"]);
        quiet_for(&d, RETURNS);
        assert!(here(&d).is_empty());
    }
}
