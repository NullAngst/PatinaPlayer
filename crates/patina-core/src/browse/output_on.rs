//! Output On: which rooms there are, which of them play, and what a front
//! end shows of each ([`crate::output_on`]).

use serde::{Deserialize, Serialize};

use super::Browser;
use crate::Command;
use crate::cast::{Kind, Target};
use crate::config::{self, KnownDevice, OutputOnConfig, delay_most};
use crate::output_on::group::News;
use crate::output_on::{Group, RoomState, Spec, is_group, limits, target};
use crate::player::PlayState;

/// What this device is called in the list.
const HERE: &str = "This device";
/// A change of how far off it is that's worth showing, in microseconds.
const NOTICED: i32 = 500;

/// One line of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomRow {
    /// None for this device.
    pub to: Option<Target>,
    pub name: String,
    /// It has played here before, and can be forgotten.
    pub known: bool,
    pub checked: bool,
    pub needs_code: bool,
    /// Why it can't be checked at all.
    pub cant: Option<String>,
    pub state: RoomState,
    pub volume: u8,
    pub delay_ms: i32,
    /// The most that can be, either way.
    pub delay_most: i32,
}

impl RoomRow {
    pub fn addr(&self) -> Option<&str> {
        self.to.as_ref().map(|t| t.addr.as_str())
    }

    /// How it's doing, in a word or two. Empty for nothing to say.
    pub fn says(&self) -> String {
        if let Some(why) = &self.cant {
            return why.clone();
        }
        match &self.state {
            RoomState::Off if self.needs_code => "Needs its code".into(),
            RoomState::Off => String::new(),
            RoomState::Connecting => "Connecting".into(),
            RoomState::InSync(_) => "In sync".into(),
            RoomState::CatchingUp => "Catching up".into(),
            RoomState::Approximate => "Approximate".into(),
            RoomState::Away(_) => "Away".into(),
        }
    }

    /// The same at length.
    pub fn explains(&self) -> String {
        match &self.state {
            RoomState::InSync(us) => {
                let (ms, way) = (
                    f64::from(us.abs()) / 1000.0,
                    if *us > 0 { "late" } else { "early" },
                );
                format!("{ms:.1} ms {way}")
            }
            RoomState::Approximate => {
                "It doesn't say when it plays. Set its delay by ear, with the test clicks".into()
            }
            RoomState::Away(why) if !why.is_empty() => format!("{why}. It's tried again"),
            _ => String::new(),
        }
    }

    /// Its delay in words.
    pub fn delay_says(&self) -> String {
        match self.delay_ms {
            0 => "On time".into(),
            ms @ 1.. => format!("Plays {ms} ms later"),
            ms => format!("Plays {} ms sooner", -ms),
        }
    }
}

/// All of it, as a front end draws it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputOnState {
    /// The player there can do this. One from before 5.4 can't.
    pub can: bool,
    pub on: bool,
    pub clicks: bool,
    pub max: usize,
    pub rooms: Vec<RoomRow>,
}

impl OutputOnState {
    pub fn checked(&self) -> usize {
        self.rooms.iter().filter(|r| r.checked).count()
    }

    pub fn is_full(&self) -> bool {
        self.checked() >= self.max
    }

    /// "4 of 5".
    pub fn count(&self) -> String {
        format!("{} of {}", self.checked(), self.max)
    }
}

/// What the browser keeps of it.
#[derive(Default)]
pub(super) struct OutputOn {
    group: Option<Group>,
    /// What each room said when it was last looked at.
    states: Vec<(Option<String>, RoomState)>,
    /// PatinaPlayers found that are too old for this.
    pub(super) too_old: Vec<String>,
    /// The music waits for the test clicks: where it was, and whether it
    /// was playing.
    waits: Option<(std::time::Duration, bool)>,
    /// The player has got round to it.
    begun: bool,
}

impl Browser {
    /// Everything there is to show of it.
    pub fn output_on(&self) -> OutputOnState {
        if let Some(there) = self.far_output_on() {
            return there;
        }
        let c = &self.config.output_on;
        let state = |addr: Option<&str>| {
            let mut all = self.together.states.iter();
            let s = all.find(|(a, _)| a.as_deref() == addr);
            s.map(|(_, s)| s.clone()).unwrap_or_default()
        };
        let mut rooms = vec![RoomRow {
            to: None,
            name: HERE.into(),
            known: false,
            checked: c.here,
            needs_code: false,
            cant: None,
            state: state(None),
            volume: c.here_volume,
            delay_ms: c.here_delay_ms,
            delay_most: limits::DELAY_MS,
        }];
        rooms.extend(self.known_now().into_iter().map(|(d, t)| RoomRow {
            state: state(Some(&t.addr)),
            name: d.name.clone(),
            known: true,
            checked: d.checked,
            needs_code: d.kind == Kind::Patina && d.code.is_empty(),
            cant: self.cant(&t),
            volume: d.volume,
            delay_ms: d.delay_ms,
            delay_most: delay_most(d.kind),
            to: Some(t),
        }));
        let new = self.cast_targets().into_iter();
        let new = new.filter(|t| t.kind != Kind::Controller && !is_group(t));
        for t in new {
            if rooms.iter().any(|r| r.addr() == Some(&t.addr)) {
                continue;
            }
            rooms.push(RoomRow {
                name: t.name.clone(),
                known: false,
                checked: false,
                needs_code: self.needs_code(&t),
                cant: self.cant(&t),
                state: RoomState::Off,
                volume: 100,
                delay_ms: 0,
                delay_most: delay_most(t.kind),
                to: Some(t),
            });
        }
        OutputOnState {
            can: true,
            on: self.together.group.is_some(),
            clicks: self.is_clicking(),
            max: c.max_devices,
            rooms,
        }
    }

    fn cant(&self, t: &Target) -> Option<String> {
        let old = self.together.too_old.contains(&t.addr);
        old.then(|| "Needs PatinaPlayer 5.4".into())
    }

    /// The devices it knows, each with where it is now.
    fn known_now(&self) -> Vec<(&KnownDevice, Target)> {
        // PatinaPlayers come first there, in the same order.
        let mut moved = self.play_devices().into_iter();
        let all = self.config.cast.players.iter();
        all.map(|d| {
            let now = (d.kind == Kind::Patina).then(|| moved.next()).flatten();
            (d, now.unwrap_or_else(|| d.target()))
        })
        .collect()
    }

    /// Playing in several rooms.
    pub fn is_output_on(&self) -> bool {
        match self.far_output_on() {
            Some(there) => there.on,
            None => self.together.group.is_some(),
        }
    }

    /// And this device is one of them.
    pub fn is_room_here(&self) -> bool {
        self.together.group.as_ref().is_some_and(|g| g.has(None))
    }

    /// The one at `addr` is.
    pub(super) fn is_room(&self, addr: &str) -> bool {
        let g = self.together.group.as_ref();
        g.is_some_and(|g| g.has(Some(addr)))
    }

    fn is_clicking(&self) -> bool {
        self.together.group.as_ref().is_some_and(Group::clicking)
    }

    /// Turn it on or off.
    pub fn set_output_on(&mut self, on: bool) {
        far!(self, SetOutputOn { on });
        if on == self.together.group.is_some() {
            return;
        }
        if !on {
            self.end_output_on();
            self.player.send(Command::SetCast(None));
            return self.note("Playing only on this device again");
        }
        let specs = self.specs();
        if specs.is_empty() {
            return self.error("Check a device first");
        }
        let n = specs.len();
        self.leave_there();
        self.lent = None;
        self.lapsed = None;
        let cfg = self.player.output_config();
        let cfg = cfg.unwrap_or_else(|| self.config.output.clone());
        let me = self.config.remote.player_name().to_string();
        self.together.group = Some(Group::new(&self.player, &me, cfg, specs));
        self.together.begun = false;
        self.player.send(Command::SetCast(Some(target(n))));
        self.note(match n {
            1 => "Playing on 1 device".to_string(),
            n => format!("Playing on {n} devices"),
        });
        self.rooms_changed();
    }

    /// Stop the rooms. Where the player plays from then on is somebody
    /// else's to say.
    pub(super) fn end_output_on(&mut self) {
        if self.together.group.is_some() {
            self.set_test_clicks(false);
            self.together.group = None;
            self.rooms_changed();
        }
    }

    /// The rooms that are checked.
    fn specs(&self) -> Vec<Spec> {
        let c = &self.config.output_on;
        let here = c.here.then(|| Spec {
            to: None,
            code: String::new(),
            volume: c.here_volume,
            delay_ms: c.here_delay_ms,
        });
        let known = self.known_now().into_iter().filter(|(d, _)| d.checked);
        let far = known.map(|(d, t)| spec(d, t));
        here.into_iter().chain(far).take(c.max_devices).collect()
    }

    /// Check a room, or uncheck it. None is this device.
    pub fn check_room(&mut self, to: Option<Target>, on: bool) {
        far!(self, CheckRoom { t: to, on });
        let now = self.output_on();
        let addr = to.as_ref().map(|t| t.addr.as_str());
        let row = now.rooms.iter().find(|r| r.addr() == addr);
        if row.is_some_and(|r| r.checked == on) {
            return;
        }
        if on && now.is_full() {
            return self.error(format!(
                "{}. Change it in Settings, under Output On",
                now.count()
            ));
        }
        if on && let Some(why) = row.and_then(|r| r.cant.clone()) {
            return self.error(why);
        }
        let Some(t) = to else {
            self.config.output_on.here = on;
            self.save_output_on();
            return self.room_checked(None, on);
        };
        if on {
            if self.needs_code(&t) {
                return self.error(format!("{} needs its code first", t.name));
            }
            self.uncheck_twin(&t);
            if self.known_at(&t.addr).is_none() {
                // One with a code is known by now, by way of that.
                let code = self.play_code(&t).unwrap_or_default();
                self.remember_device(&t, &code, true);
            }
        }
        if let Some(d) = self.known_at(&t.addr) {
            d.checked = on;
            self.save_devices();
        }
        self.room_checked(Some(&t), on);
    }

    /// The device that's at `addr` now.
    fn known_at(&mut self, addr: &str) -> Option<&mut KnownDevice> {
        let all = self.known_now();
        let at = all.iter().position(|(_, t)| t.addr == addr)?;
        self.config.cast.players.get_mut(at)
    }

    /// A Google TV with the TV app on it is there twice: as that, and as a
    /// Chromecast. It would play everything double.
    fn uncheck_twin(&mut self, t: &Target) {
        let host = t.host();
        let twin = self.known_now().into_iter().find(|(d, other)| {
            d.checked && other.addr != t.addr && other.kind != t.kind && other.host() == host
        });
        let local = matches!(host.as_str(), "127.0.0.1" | "::1" | "localhost");
        if let Some(twin) = twin.map(|(_, t)| t).filter(|_| !local) {
            self.note(format!("{} is the same device: it's unchecked", twin.name));
            self.check_room(Some(twin), false);
        }
    }

    fn room_checked(&mut self, t: Option<&Target>, on: bool) {
        let addr = t.map(|t| t.addr.as_str());
        let spec = self.specs().into_iter();
        let spec = spec.filter(|_| on);
        let spec = spec.into_iter().find(|s| {
            let of = s.to.as_ref().map(|t| t.addr.as_str());
            of == addr
        });
        let Some(g) = &mut self.together.group else {
            return self.rooms_changed();
        };
        match spec {
            Some(s) => g.add(s),
            None => g.remove(addr),
        }
        if g.is_empty() {
            return self.set_output_on(false);
        }
        let n = g.len();
        // The same way out under another name: nothing starts over.
        self.player.send(Command::SetCast(Some(target(n))));
        self.rooms_changed();
    }

    /// Take the one at `addr` out, before it's forgotten.
    pub(super) fn leave_room(&mut self, addr: &str) {
        let at = self.known_now();
        let row = at.into_iter().find(|(d, _)| d.addr == addr);
        if let Some((_, t)) = row.filter(|(d, _)| d.checked) {
            self.check_room(Some(t), false);
        }
    }

    /// Check a PatinaPlayer that takes a code, by its address.
    pub fn check_room_with_code(&mut self, addr: &str, code: &str, name: &str) {
        far!(
            self,
            CheckRoomWithCode {
                addr: addr.to_string(),
                code: code.to_string(),
                name: name.to_string()
            }
        );
        let addr = with_port(addr);
        let t = Target {
            kind: Kind::Patina,
            name: if name.is_empty() { &addr } else { name }.to_string(),
            addr,
        };
        self.other_code.remove(&t.addr);
        self.remember_device(&t, code.trim(), true);
        self.check_room(Some(t), true);
    }

    /// How loud a room is next to the others, 0 to 100, and how much later
    /// it plays.
    pub fn tune_room(&mut self, to: Option<Target>, volume: u8, delay_ms: i32) {
        far!(
            self,
            TuneRoom {
                t: to,
                volume,
                delay_ms
            }
        );
        let most = delay_most(to.as_ref().map_or(Kind::Patina, |t| t.kind));
        let (volume, delay_ms) = (volume.min(100), delay_ms.clamp(-most, most));
        match &to {
            None => {
                self.config.output_on.here_volume = volume;
                self.config.output_on.here_delay_ms = delay_ms;
                self.save_output_on();
            }
            Some(t) => {
                let Some(d) = self.known_at(&t.addr) else {
                    return;
                };
                (d.volume, d.delay_ms) = (volume, delay_ms);
                self.save_devices();
            }
        }
        if let Some(g) = &mut self.together.group {
            g.tune(to.as_ref().map(|t| t.addr.as_str()), volume, delay_ms);
        }
        self.rooms_changed();
    }

    /// Clicks in every room instead of the music, for setting the delays by
    /// ear.
    pub fn set_test_clicks(&mut self, on: bool) {
        far!(self, SetTestClicks { on });
        if on == self.is_clicking() {
            return;
        }
        if on && self.together.group.is_none() {
            self.set_output_on(true);
        }
        let Some(g) = &mut self.together.group else {
            return;
        };
        if on {
            let s = self.player.snapshot();
            let playing = s.state == PlayState::Playing;
            self.together.waits = Some((s.position, playing));
            if playing {
                self.player.send(Command::Pause);
            }
        }
        g.set_clicks(on);
        if let Some((at, playing)) = self.together.waits.take_if(|_| !on) {
            // What had been sent ahead is gone.
            if self.player.snapshot().state != PlayState::Stopped {
                self.player.send(Command::Seek(at));
                if playing {
                    self.player.send(Command::Play);
                }
            }
        }
        self.rooms_changed();
    }

    /// The most devices at once.
    pub(super) fn set_most_rooms(&mut self, n: usize) -> Result<bool, config::ConfigError> {
        self.config.output_on.max_devices = n.clamp(limits::DEVICES_MIN, limits::DEVICES_MAX);
        self.cast_generation += 1;
        config::set_output_on(&self.config_path, &self.config.output_on)
    }

    fn save_output_on(&mut self) {
        let c: &OutputOnConfig = &self.config.output_on;
        if let Err(e) = config::set_output_on(&self.config_path, c) {
            self.error(format!("couldn't save to the config: {e}"));
        }
        self.cast_generation += 1;
    }

    fn rooms_changed(&mut self) {
        self.look_at_rooms();
        self.cast_generation += 1;
        self.touch();
    }

    /// Note how each room is doing. True if that's news.
    fn look_at_rooms(&mut self) -> bool {
        let addrs: Vec<Option<String>> = std::iter::once(None)
            .chain(self.known_now().into_iter().map(|(_, t)| Some(t.addr)))
            .collect();
        let g = self.together.group.as_ref();
        let now: Vec<_> = addrs
            .into_iter()
            .filter_map(|a| {
                let s = g?.state(a.as_deref());
                (s != RoomState::Off).then_some((a, s))
            })
            .collect();
        let same = |(a, b): (&(_, RoomState), &(_, RoomState))| match (&a.1, &b.1) {
            (RoomState::InSync(x), RoomState::InSync(y)) => (x - y).abs() < NOTICED && a.0 == b.0,
            _ => a == b,
        };
        let was = &self.together.states;
        let news = now.len() != was.len() || !now.iter().zip(was).all(same);
        if news {
            self.together.states = now;
        }
        news
    }

    pub(super) fn poll_output_on(&mut self) {
        let Some(g) = &mut self.together.group else {
            return;
        };
        let news = g.poll();
        for n in news {
            self.room_news(n);
        }
        // Somebody else plays on this device now, which goes for its sound
        // card too.
        if self.guest.is_some() && self.is_room_here() {
            self.check_room(None, false);
        }
        let on_it = self.player.snapshot().cast.is_some_and(|t| is_group(&t));
        if on_it {
            self.together.begun = true;
        } else if self.together.begun {
            // It plays elsewhere: that was picked, or it couldn't go on.
            self.end_output_on();
        }
        if self.look_at_rooms() {
            self.cast_generation += 1;
        }
    }

    fn room_news(&mut self, n: News) {
        match n {
            News::Joined { addr, name } => {
                if let Some(d) = self.known_at(&addr)
                    && (d.name != name || d.addr != addr)
                {
                    (d.name, d.addr) = (name, addr);
                    self.save_devices();
                }
            }
            News::WrongCode { addr } => {
                self.other_code.insert(addr.clone());
                let known = self
                    .known_at(&addr)
                    .map(|d| (d.name.clone(), d.code.clone()));
                if let Some((name, code)) = known {
                    let at = self.known_at(&addr).map(|d| d.addr.clone());
                    self.forget_code(&at.unwrap_or(addr.clone()), &code);
                    self.error(format!("{name} says that's the wrong code"));
                }
                self.room_out(&addr);
            }
            // It's about to be the only one: that's why it left.
            News::Out { addr, .. } if self.is_calling(&addr) => {}
            News::Out { addr, why } => {
                let name = self.known_at(&addr).map(|d| d.name.clone());
                self.error(format!("{}: {why}", name.unwrap_or(addr.clone())));
                self.room_out(&addr);
            }
        }
    }

    /// The group has let go of the one at `addr`.
    fn room_out(&mut self, addr: &str) {
        let t = self.known_now().into_iter();
        let t = t.map(|(_, t)| t).find(|t| t.addr == addr);
        if let Some(t) = t {
            self.check_room(Some(t), false);
        }
    }

    /// The output here was set to another one.
    pub(super) fn move_room_here(&mut self, cfg: &crate::OutputConfig) {
        if let Some(g) = &mut self.together.group {
            g.set_output(cfg.clone());
        }
    }
}

fn spec(d: &KnownDevice, now: Target) -> Spec {
    Spec {
        to: Some(now),
        code: d.code.clone(),
        volume: d.volume,
        delay_ms: d.delay_ms,
    }
}

/// An address typed without its port, with the usual one.
fn with_port(addr: &str) -> String {
    let addr = addr.trim();
    let has = addr
        .rsplit_once(':')
        .is_some_and(|(_, p)| p.parse::<u16>().is_ok());
    if has {
        addr.into()
    } else {
        format!("{addr}:{}", config::REMOTE_PORT)
    }
}
