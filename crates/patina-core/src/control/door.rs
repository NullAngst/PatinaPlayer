//! Who gets in: pairing with whoever has the code, and turning away
//! whoever is guessing it, or was shown out.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::name::tidy;
use super::sealed::{End, Keys, Pairing};
use super::{FULL, MAX_CONTROLLERS, SHOWN_OUT};
use crate::locks::LockExt;

/// Wrong codes one address gets in a minute.
const MAX_MISSES: u32 = 10;
/// And everyone together. One computer can have thousands of addresses on
/// a big network: at this, trying every code takes nearly two years.
const ALL_MISSES: u32 = 100;
/// The same for a code of fewer than [`LONG`] characters, like a TV's PIN:
/// there are far fewer of those to try. All of them take over a month.
const ALL_MISSES_SHORT: u32 = 20;
const LONG: usize = 8;
/// Addresses remembered for having had the code.
const FRIENDS: usize = 64;
/// Connections one address may have open before it has shown on them that
/// it has the code. Without this, anyone on the network could hold every
/// one there is, by opening them and saying nothing.
const MAX_STRANGERS: usize = 8;
/// And all addresses together, but for those that had the code before.
const ALL_STRANGERS: usize = 24;
/// Pairings kept. A controller has one.
const MAX_SESSIONS: usize = 64;
/// How long one is kept after its last message. The controller pairs
/// again by itself if it comes back later.
const SESSION: Duration = Duration::from_secs(600);
/// A controller that's been quiet for this long is gone. Even with
/// nothing going on it asks what's new more often. Longer than one tries
/// to get through ([`super::link::LOST`]): when Wi-Fi stops for a while, it
/// mustn't find that it was given up on, and its sound moved elsewhere.
const GONE: Duration = Duration::from_secs(15);
/// How many of those who left are remembered: it only matters for a moment.
const MAX_LEFT: usize = 8;
/// How long it has to come back with a new code.
const RETURNS: Duration = Duration::from_secs(3);
/// And with none of its connections open. It keeps one, so its app is
/// closed, or starting over on a new one. That can take a few tries on
/// Wi-Fi that's only just back.
const REOPENS: Duration = Duration::from_secs(5);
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
    /// The controller's id and name, once it has said who it is.
    who: Option<(String, String)>,
    /// It's here to play its own music, so it's no controller.
    plays: bool,
}

/// A player controlling this one. Not a [`Session`]: it can have a few,
/// one after another.
struct Controller {
    id: String,
    name: String,
    last: Instant,
    /// Its last connection closed: it holds no place another one needs.
    leaving: bool,
}

impl Controller {
    /// Gone, unless something comes from it `within` that.
    fn wait_only(&mut self, within: Duration) {
        if let Some(t) = Instant::now().checked_sub(GONE - within) {
            self.last = self.last.min(t);
        }
    }
}

/// How many connections each has open.
struct Tally<K>(Mutex<HashMap<K, usize>>);

impl<K: Eq + Hash> Tally<K> {
    /// One more, unless `k` has `most` already.
    fn add(&self, k: K, most: usize) -> bool {
        let mut all = self.0.locked();
        let n = all.entry(k).or_default();
        let room = *n < most;
        *n += usize::from(room);
        room
    }

    fn all(&self) -> usize {
        self.0.locked().values().sum()
    }

    /// One less. True if that was the last.
    fn take(&self, k: &K) -> bool {
        let mut all = self.0.locked();
        if let Some(n) = all.get_mut(k)
            && *n > 1
        {
            *n -= 1;
            return false;
        }
        all.remove(k);
        true
    }
}

/// A connection whose other end hasn't shown it has the code. Dropped
/// once it has, or it's closed.
pub struct Stranger<'a> {
    door: &'a Door,
    ip: IpAddr,
}

impl Drop for Stranger<'_> {
    fn drop(&mut self) {
        self.door.strangers.take(&self.ip);
    }
}

/// A connection of a controller's, for as long as it's open.
pub struct Line<'a> {
    door: &'a Door,
    who: String,
}

impl Drop for Line<'_> {
    fn drop(&mut self) {
        self.door.hung_up(&self.who);
    }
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
    /// The ids of those who were shown out.
    shown_out: Mutex<HashSet<String>>,
    /// Those who left by themselves last.
    left: Mutex<VecDeque<String>>,
    /// By controller, and by address.
    lines: Tally<String>,
    strangers: Tally<IpAddr>,
    /// The addresses that had this code: somebody guessing it from others
    /// doesn't keep them out.
    friends: Mutex<HashSet<IpAddr>>,
}

impl Door {
    pub fn new(code: &str) -> Self {
        Self {
            code: Mutex::new(code.to_string()),
            guards: Mutex::default(),
            sessions: Mutex::default(),
            controllers: Mutex::default(),
            shown_out: Mutex::default(),
            left: Mutex::default(),
            lines: Tally(Mutex::default()),
            strangers: Tally(Mutex::default()),
            friends: Mutex::default(),
        }
    }

    /// Someone at `ip` opened a connection. None if there are too many of
    /// those with nothing to show for it.
    pub fn knock(&self, ip: IpAddr) -> Option<Stranger<'_>> {
        if !self.friends.locked().contains(&ip) && self.strangers.all() >= ALL_STRANGERS {
            return None;
        }
        let room = self.strangers.add(ip, MAX_STRANGERS);
        // Not then_some: one that's made counts itself out again.
        room.then(|| Stranger { door: self, ip })
    }

    /// Swap the code. Whoever had the old one is out.
    pub fn set_code(&self, code: &str) {
        let mut now = self.code.locked();
        *now = code.to_string();
        // With the code still locked: nobody finishes pairing with the
        // old one after this.
        self.sessions.locked().clear();
        self.guards.locked().clear();
        self.friends.locked().clear();
        // Whoever knows the new one, having asked for it, pairs again.
        for c in self.controllers.locked().iter_mut() {
            c.wait_only(RETURNS);
        }
    }

    /// The controller at the other end of pairing `id` says who it is. As
    /// [`Self::heard_from`].
    pub fn introduce(
        &self,
        id: &str,
        who: &str,
        name: &str,
        plays: bool,
    ) -> Result<(), &'static str> {
        if let Some(s) = self.sessions.locked().get_mut(id)
            && !who.is_empty()
        {
            s.plays = plays;
            // It ends up on a screen, which may be a terminal.
            s.who = Some((who.to_string(), tidy(name)));
        }
        self.heard_from(id)
    }

    /// Something came from the controller at the other end of pairing
    /// `id`: it's here, or here again after it was quiet for long. An error
    /// is why it can't be: its place is taken, or it was shown out.
    pub fn heard_from(&self, id: &str) -> Result<(), &'static str> {
        let all = self.sessions.locked();
        let controls = all.get(id).filter(|s| !s.plays);
        let Some((who, name)) = controls.and_then(|s| s.who.as_ref()) else {
            return Ok(());
        };
        if self.shown_out.locked().contains(who) {
            return Err(SHOWN_OUT);
        }
        let mut here = self.controllers.locked();
        here.retain(|c| c.id == *who || c.last.elapsed() < GONE);
        let last = Instant::now();
        // Having paired again, it keeps its place.
        if let Some(c) = here.iter_mut().find(|c| c.id == *who) {
            c.last = last;
            c.leaving = false;
            return Ok(());
        }
        if here.len() >= MAX_CONTROLLERS
            && let Some(i) = here.iter().position(|c| c.leaving)
        {
            here.remove(i);
        }
        if here.len() >= MAX_CONTROLLERS {
            return Err(FULL);
        }
        here.push(Controller {
            id: who.clone(),
            name: name.clone(),
            last,
            leaving: false,
        });
        Ok(())
    }

    /// The controller `who` has been waiting for an answer until now. One
    /// that's off the list since stays off it.
    pub fn still_here(&self, who: &str) {
        if let Some(c) = self.controllers.locked().iter_mut().find(|c| c.id == who) {
            c.last = Instant::now();
        }
    }

    /// Whether whoever is at the other end of pairing `id` came to control
    /// this player, and said who they are. One that came to play its own
    /// music isn't on the list of controllers, so it doesn't get to.
    pub fn controls(&self, id: &str) -> bool {
        let all = self.sessions.locked();
        all.get(id).is_some_and(|s| !s.plays && s.who.is_some())
    }

    /// Show the controller `who` out. It doesn't come back by itself: only
    /// a remote control started anew has another id.
    pub fn show_out(&self, who: &str) {
        self.shown_out.locked().insert(who.to_string());
        self.controllers.locked().retain(|c| c.id != who);
    }

    /// The controller at the other end of pairing `id`.
    pub fn who(&self, id: &str) -> Option<String> {
        let all = self.sessions.locked();
        all.get(id)?.who.as_ref().map(|(who, _)| who.clone())
    }

    /// Who plays from the other end of pairing `id`: an id and a name.
    pub fn player(&self, id: &str) -> Option<(String, String)> {
        let all = self.sessions.locked();
        all.get(id).filter(|s| s.plays)?.who.clone()
    }

    /// The controller at the other end of pairing `id` is done.
    pub fn leave(&self, id: &str) {
        if let Some((who, _)) = self.sessions.locked().remove(id).and_then(|s| s.who) {
            self.controllers.locked().retain(|c| c.id != who);
            let mut left = self.left.locked();
            left.push_front(who);
            left.truncate(MAX_LEFT);
        }
    }

    /// The controller `who` left by itself, a moment ago. It wasn't its
    /// network.
    pub fn has_left(&self, who: &str) -> bool {
        self.left.locked().iter().any(|l| l == who)
    }

    /// The controller at the other end of pairing `id` has one more
    /// connection open.
    pub fn pick_up(&self, id: &str) -> Option<Line<'_>> {
        let who = self.who(id)?;
        self.lines.add(who.clone(), usize::MAX);
        Some(Line { door: self, who })
    }

    /// And one less. With none left it's gone, rather than only quiet.
    fn hung_up(&self, who: &String) {
        if !self.lines.take(who) {
            return;
        }
        let mut here = self.controllers.locked();
        if let Some(c) = here.iter_mut().find(|c| c.id == *who) {
            c.wait_only(REOPENS);
            c.leaving = true;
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

    /// Pairing `id` still holds: the code hasn't changed since.
    pub fn knows(&self, id: &str) -> bool {
        self.sessions.locked().contains_key(id)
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
        let most = match self.code.locked().chars().count() {
            0..LONG => ALL_MISSES_SHORT,
            _ => ALL_MISSES,
        };
        let known = self.friends.locked().contains(&ip);
        let mut g = self.guards.locked();
        g.retain(|_, v| v.since.elapsed() <= Duration::from_secs(60));
        if !known && g.values().map(|v| v.misses).sum::<u32>() >= most {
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
                plays: false,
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
            let mut friends = self.friends.locked();
            if friends.len() < FRIENDS {
                friends.insert(s.ip);
            }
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
        let _ = d.introduce(&id, who, "Phone\u{1b}[2J", false);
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
        assert!(d.heard_from(&again).is_ok());
        quiet_for(&d, Duration::from_secs(2));
        assert_eq!(here(&d), ["a"]);
        d.leave(&again);
        assert!(here(&d).is_empty());

        // A stranger isn't one.
        let _ = d.introduce("no such pairing", "c", "C", false);
        assert!(here(&d).is_empty());
    }

    /// It has the code, but nobody would see that it's here.
    #[test]
    fn one_that_plays_doesnt_control() {
        let d = Door::new("1");
        let a = come(&d, "a");
        assert!(d.controls(&a));
        let _ = d.introduce(&a, "a", "Phone", true);
        assert!(!d.controls(&a));
        assert!(!d.controls("no such pairing"));
    }

    #[test]
    fn theres_room_for_five() {
        let d = Door::new("1");
        let all: Vec<_> = ["a", "b", "c", "d", "e"].map(|w| come(&d, w)).into();
        let late = come(&d, "f");
        assert_eq!(here(&d), ["a", "b", "c", "d", "e"]);
        assert_eq!(d.heard_from(&late), Err(FULL));
        assert_eq!(d.heard_from(&all[4]), Ok(()));
        // One is quiet for too long, and the next one has its place.
        d.controllers.locked()[1].wait_only(Duration::ZERO);
        assert!(d.heard_from(&late).is_ok());
        assert_eq!(here(&d), ["a", "c", "d", "e", "f"]);
        assert!(d.heard_from(&all[1]).is_err(), "it can't come back now");
        d.leave(&late);
        assert!(d.heard_from(&all[1]).is_ok(), "or it can");
        assert_eq!(here(&d), ["a", "c", "d", "e", "b"]);
        // One that has closed its connections doesn't keep another out.
        drop(d.pick_up(&all[2]));
        assert_eq!(here(&d).len(), 5);
        come(&d, "g");
        assert_eq!(here(&d), ["a", "d", "e", "b", "g"]);
    }

    /// Its app was closed, or stopped, without a goodbye.
    #[test]
    fn with_its_connections_closed_its_gone() {
        let d = Door::new("1");
        let a = come(&d, "a");
        let (one, another) = (d.pick_up(&a), d.pick_up(&a));
        drop(one);
        quiet_for(&d, REOPENS);
        assert_eq!(here(&d), ["a"], "it has another");
        drop(another);
        assert_eq!(here(&d), ["a"], "it may be back in a moment");
        let again = d.pick_up(&a);
        assert!(d.heard_from(&a).is_ok());
        quiet_for(&d, REOPENS);
        assert_eq!(here(&d), ["a"]);
        drop(again);
        quiet_for(&d, REOPENS);
        assert!(here(&d).is_empty());
    }

    /// A controller goes on trying for a while. Given up on before that, it
    /// comes back to find its sound gone.
    #[test]
    fn it_waits_longer_than_a_controller_tries() {
        assert!(GONE > crate::control::link::LOST);
        let d = Door::new("1");
        let a = come(&d, "a");
        quiet_for(&d, GONE - Duration::from_secs(1));
        d.still_here("a");
        quiet_for(&d, GONE - Duration::from_secs(1));
        assert_eq!(here(&d), ["a"]);
        d.leave(&a);
        d.still_here("a");
        assert!(here(&d).is_empty());
    }

    #[test]
    fn guessing_from_many_addresses_is_slow_too() {
        for (code, most) in [("482913", ALL_MISSES_SHORT), ("48291357", ALL_MISSES)] {
            let d = Door::new(code);
            come(&d, "a");
            let tries = |ip: [u8; 4]| (0..20).filter(|_| d.may_try(ip.into())).count();
            assert_eq!(tries([10, 0, 0, 0]), MAX_MISSES as usize);
            let all: usize = (1..=250).map(|n| tries([10, 0, 0, n])).sum();
            assert_eq!(all, (most - MAX_MISSES) as usize);
            // Who was let in before can still come back, however long ago.
            d.sessions.locked().clear();
            assert_eq!(tries([127, 0, 0, 1]), MAX_MISSES as usize);
        }
    }

    #[test]
    fn who_was_shown_out_stays_out() {
        let d = Door::new("1");
        let all = ["a", "b"].map(|w| come(&d, w));
        d.show_out("a");
        assert_eq!(here(&d), ["b"]);
        assert_eq!(d.heard_from(&all[0]), Err(SHOWN_OUT));
        // Pairing again doesn't help it. The other one stays.
        let again = come(&d, "a");
        assert_eq!(d.heard_from(&again), Err(SHOWN_OUT));
        assert_eq!(d.heard_from(&all[1]), Ok(()));
        assert_eq!(here(&d), ["b"]);
    }

    #[test]
    fn one_address_cant_hold_every_connection() {
        let d = Door::new("1");
        let ip = |n| IpAddr::from([10, 0, 0, n]);
        let mut held: Vec<_> = (0..20).filter_map(|_| d.knock(ip(1))).collect();
        assert_eq!(held.len(), MAX_STRANGERS);
        assert!(d.knock(ip(2)).is_some(), "that's someone else");
        // One of them had the code after all, or went.
        held.pop();
        let more = d.knock(ip(1));
        assert!(more.is_some() && d.knock(ip(1)).is_none());
        // Nor can a few together, for one that had the code before.
        come(&d, "a");
        held.extend((3..30).filter_map(|n| d.knock(ip(n))));
        assert!(d.knock(ip(40)).is_none());
        assert!(d.knock([127, 0, 0, 1].into()).is_some());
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
