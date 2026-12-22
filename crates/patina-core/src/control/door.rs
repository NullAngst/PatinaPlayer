//! Who gets in: pairing with whoever has the code, and turning away
//! whoever is guessing it.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::sealed::{End, Keys, Pairing};
use crate::locks::LockExt;

/// Wrong codes one address gets in a minute.
const MAX_MISSES: u32 = 10;
/// Pairings kept. A controller has one.
const MAX_SESSIONS: usize = 64;
/// How long one is kept after its last message. The controller pairs
/// again by itself if it comes back later.
const SESSION: Duration = Duration::from_secs(600);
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
}

impl Door {
    pub fn new(code: &str) -> Self {
        Self {
            code: Mutex::new(code.to_string()),
            guards: Mutex::default(),
            sessions: Mutex::default(),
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
    /// [`Self::proved`]: someone guessing doesn't say how it went.
    pub fn may_try(&self, ip: IpAddr) -> bool {
        let mut g = self.guards.locked();
        g.retain(|_, v| v.since.elapsed() <= Duration::from_secs(60));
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
        if s.standing != Standing::Proved {
            s.standing = Standing::Proved;
            if let Some(v) = self.guards.locked().get_mut(&s.ip) {
                v.misses = v.misses.saturating_sub(1);
            }
        }
    }
}
