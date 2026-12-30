//! The rooms that play together: who's in, who's on the way, and who went
//! away and is tried again.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use crossbeam_channel::{Receiver, bounded};
use serde::{Deserialize, Serialize};

use super::clicks::Clicks;
use super::here::Here;
use super::patina::{No, Patina, connect};
use super::stream::Stream;
use super::{Connected, Sync, limits};
use crate::audio::output::OutputConfig;
use crate::audio::volume_to_gain;
use crate::cast::controller::Outlet;
use crate::cast::{Kind, Target};
use crate::control::play_here::ENDED;
use crate::control::play_there::Step;
use crate::player::Player;

/// A room to play in.
#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    /// None for this device.
    pub to: Option<Target>,
    pub code: String,
    /// 0 to 100.
    pub volume: u8,
    /// Later than the others, or sooner below 0.
    pub delay_ms: i32,
}

impl Spec {
    fn step(&self) -> Step {
        Step::new(self.delay_ns(), self.gain())
    }

    fn delay_ns(&self) -> i64 {
        i64::from(self.delay_ms) * 1_000_000
    }

    fn gain(&self) -> f64 {
        volume_to_gain(f64::from(self.volume) / 100.0)
    }
}

/// How a room is doing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomState {
    /// It isn't playing.
    #[default]
    Off,
    Connecting,
    /// Off by this many microseconds.
    InSync(i32),
    CatchingUp,
    /// As near as it gets with a device like that.
    Approximate,
    /// It stopped answering, or never did. It's tried again.
    Away(String),
}

/// Something that has to be acted on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// It's playing there, and that's what it calls itself.
    Joined { addr: String, name: String },
    /// Its code isn't that any more.
    WrongCode { addr: String },
    /// It's out: somebody else plays there, or it was ended there, or it
    /// can't do this.
    Out { addr: String, why: String },
}

enum Way {
    /// Being called on, off this thread.
    Calling(Receiver<Result<Connected, No>>),
    Here(Here),
    Patina(Patina),
    Stream(Stream),
    Away {
        why: String,
        since: Instant,
    },
}

pub struct Room {
    spec: Spec,
    step: Arc<Step>,
    way: Way,
    /// The first sound waits for this one.
    awaited: bool,
}

impl Room {
    fn is(&self, addr: Option<&str>) -> bool {
        self.spec.to.as_ref().map(|t| t.addr.as_str()) == addr
    }

    fn state(&self) -> RoomState {
        let of = |s: Sync| match s {
            Sync::In(us) => RoomState::InSync(us),
            Sync::CatchingUp => RoomState::CatchingUp,
            Sync::Unknown => RoomState::Approximate,
            Sync::Lost => RoomState::Connecting,
        };
        match &self.way {
            Way::Calling(_) => RoomState::Connecting,
            Way::Here(h) => of(h.sync()),
            Way::Patina(p) => of(p.sync()),
            Way::Stream(_) => RoomState::Approximate,
            Way::Away { why, .. } => RoomState::Away(why.clone()),
        }
    }
}

/// All of them. They stop when it's dropped.
pub struct Group {
    player: Player,
    outlet: Arc<Outlet>,
    /// What this device is called over there.
    me: String,
    /// Where this one's own sound goes.
    output: OutputConfig,
    rooms: Vec<Room>,
    clicks: Option<Clicks>,
}

impl Group {
    /// Begin with `rooms`. The player still has to be sent to
    /// [`super::target`].
    pub fn new(player: &Player, me: &str, output: OutputConfig, rooms: Vec<Spec>) -> Group {
        let outlet = player.outlet().clone();
        let far = rooms.iter().filter(|s| is_patina(s)).count();
        outlet.gather(far);
        let mut g = Group {
            player: player.clone(),
            outlet,
            me: me.into(),
            output,
            rooms: Vec::new(),
            clicks: None,
        };
        for spec in rooms {
            g.add(spec);
        }
        g.rooms
            .iter_mut()
            .for_each(|r| r.awaited = is_patina(&r.spec));
        g
    }

    pub fn add(&mut self, spec: Spec) {
        let addr = spec.to.as_ref().map(|t| t.addr.clone());
        self.remove(addr.as_deref());
        let step = Arc::new(spec.step());
        let way = self.begin(&spec, &step);
        self.rooms.push(Room {
            spec,
            step,
            way,
            awaited: false,
        });
    }

    fn begin(&self, spec: &Spec, step: &Arc<Step>) -> Way {
        let away = |why: String| Way::Away {
            why,
            since: Instant::now(),
        };
        let Some(t) = &spec.to else {
            let (outlet, cfg) = (self.outlet.clone(), self.output.clone());
            return Way::Here(Here::new(outlet, cfg, step.clone()));
        };
        if t.kind != Kind::Patina {
            return match Stream::new(t, self.outlet.clone(), step.clone()) {
                Ok(s) => Way::Stream(s),
                Err(why) => away(why),
            };
        }
        let (tx, rx) = bounded(1);
        let (addr, code, me) = (t.addr.clone(), spec.code.clone(), self.me.clone());
        std::thread::spawn(move || {
            // Unchecked again meanwhile: it isn't left waiting for sound.
            if let Err(e) = tx.send(connect(&addr, &code, &me))
                && let Ok(c) = e.into_inner()
            {
                c.client.bye();
            }
        });
        Way::Calling(rx)
    }

    /// Stop playing on the one at `addr`, or on this device with None.
    pub fn remove(&mut self, addr: Option<&str>) {
        self.rooms.retain(|r| !r.is(addr));
    }

    pub fn has(&self, addr: Option<&str>) -> bool {
        self.rooms.iter().any(|r| r.is(addr))
    }

    pub fn len(&self) -> usize {
        self.rooms.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rooms.is_empty()
    }

    pub fn state(&self, addr: Option<&str>) -> RoomState {
        let room = self.rooms.iter().find(|r| r.is(addr));
        room.map_or(RoomState::Off, Room::state)
    }

    /// How loud one is next to the others, and how much later it plays.
    pub fn tune(&mut self, addr: Option<&str>, volume: u8, delay_ms: i32) {
        if let Some(r) = self.rooms.iter_mut().find(|r| r.is(addr)) {
            r.spec.volume = volume;
            r.spec.delay_ms = delay_ms;
            r.step.gain.store(r.spec.gain());
            r.step.delay.store(r.spec.delay_ns(), Ordering::Relaxed);
        }
    }

    /// This device plays on another output now.
    pub fn set_output(&mut self, output: OutputConfig) {
        if self.output == output {
            return;
        }
        self.output = output;
        if let Some(r) = self.rooms.iter().find(|r| r.is(None)) {
            let spec = r.spec.clone();
            self.add(spec);
        }
    }

    pub fn set_clicks(&mut self, on: bool) {
        self.clicks = on.then(|| {
            let gain = volume_to_gain(self.player.snapshot().volume);
            Clicks::new(self.outlet.clone(), gain)
        });
    }

    pub fn clicking(&self) -> bool {
        self.clicks.is_some()
    }

    /// See who has answered, and who's gone. Often.
    pub fn poll(&mut self) -> Vec<News> {
        let mut news = Vec::new();
        let mut out = Vec::new();
        for i in 0..self.rooms.len() {
            let r = &mut self.rooms[i];
            let addr = r.spec.to.as_ref().map(|t| t.addr.clone());
            let gone = |why: String| Way::Away {
                why,
                since: Instant::now(),
            };
            let next = match &r.way {
                Way::Calling(rx) => match rx.try_recv() {
                    Ok(Ok(Connected { client, name })) => {
                        let (Some(t), Some(addr)) = (r.spec.to.clone(), addr) else {
                            continue;
                        };
                        news.push(News::Joined { addr, name });
                        Way::Patina(Patina::new(client, &self.player, t, r.step.clone()))
                    }
                    Ok(Err(No::Other(why))) => gone(why),
                    Ok(Err(no)) => {
                        let addr = addr.unwrap_or_default();
                        news.push(match no {
                            No::WrongCode => News::WrongCode { addr },
                            _ => News::Out {
                                addr,
                                why: "it needs PatinaPlayer 5.4 or newer".into(),
                            },
                        });
                        out.push(i);
                        gone(String::new())
                    }
                    Err(crossbeam_channel::TryRecvError::Empty) => continue,
                    Err(_) => gone("it didn't answer".into()),
                },
                Way::Patina(p) => match p.over() {
                    Some(why) if why == ENDED => {
                        let addr = addr.unwrap_or_default();
                        news.push(News::Out { addr, why });
                        out.push(i);
                        gone(String::new())
                    }
                    Some(why) => gone(why),
                    None => continue,
                },
                Way::Stream(s) => match s.over() {
                    Some(why) => gone(why),
                    None => continue,
                },
                Way::Away { since, .. } if since.elapsed() >= limits::AGAIN => {
                    let (spec, step) = (r.spec.clone(), r.step.clone());
                    let way = self.begin(&spec, &step);
                    self.rooms[i].way = way;
                    continue;
                }
                Way::Away { .. } | Way::Here(_) => continue,
            };
            if std::mem::take(&mut r.awaited) {
                self.outlet.gathered();
            }
            r.way = next;
        }
        for i in out.into_iter().rev() {
            self.rooms.remove(i);
        }
        news
    }
}

fn is_patina(s: &Spec) -> bool {
    s.to.as_ref().is_some_and(|t| t.kind == Kind::Patina)
}
