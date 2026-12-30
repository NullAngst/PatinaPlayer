//! What a Chromecast or a DLNA renderer says of how far it has come with
//! the stream, and muting it. Both take a stream seconds before they play
//! it, and neither says how many: only its place in the stream tells.
//!
//! On a connection of its own: the one that plays the stream waits for the
//! device most of the time.

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rust_cast::CastDevice;
use rust_cast::channels::media::PlayerState;
use rust_cast::channels::receiver::Volume;

use super::{Kind, Target, chromecast, dlna};
use crate::audio::output::heard;
use crate::locks::LockExt;

/// How often it asks.
const EVERY: Duration = Duration::from_millis(900);
/// Between two looks at whether it's to be muted.
const LOOK: Duration = Duration::from_millis(30);
/// Before trying again, when it didn't answer.
const AGAIN: Duration = Duration::from_secs(3);

/// Its place in the stream, and when it said so.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Place {
    pub secs: f64,
    /// On this device's clock ([`heard::now`]).
    pub at: i64,
    /// It only counts whole seconds.
    pub whole: bool,
}

#[derive(Debug, Default)]
struct State {
    mute: AtomicBool,
    stop: AtomicBool,
    place: Mutex<Option<Place>>,
}

pub(crate) struct Ear(Arc<State>);

impl Ear {
    /// Listen to `t` until this is dropped. Nothing to hear from others
    /// than Chromecasts and DLNA renderers.
    pub fn to(t: &Target) -> Ear {
        let state = Arc::new(State::default());
        if matches!(t.kind, Kind::Chromecast | Kind::Dlna) {
            let (s, t) = (state.clone(), t.clone());
            let thread = std::thread::Builder::new().name("patina-cast-ear".into());
            let started = thread.spawn(move || {
                while !s.stop.load(Ordering::Relaxed) {
                    let r = match t.kind {
                        Kind::Chromecast => chromecast(&t, &s),
                        _ => renderer(&t, &s),
                    };
                    if let Err(e) = r {
                        log::info!("cast: {} doesn't say where it is: {e}", t.name);
                    }
                    let until = Instant::now() + AGAIN;
                    while Instant::now() < until && !s.stop.load(Ordering::Relaxed) {
                        std::thread::sleep(LOOK);
                    }
                }
            });
            if let Err(e) = started {
                log::warn!("cast: {e}");
            }
        }
        Ear(state)
    }

    pub fn mute(&self, on: bool) {
        self.0.mute.store(on, Ordering::Relaxed);
    }

    /// The last it said, once.
    pub fn place(&self) -> Option<Place> {
        self.0.place.locked().take()
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        self.0.mute.store(false, Ordering::Relaxed);
        self.0.stop.store(true, Ordering::Relaxed);
    }
}

/// Ask `place` now and then, and `mute` when that's wanted, until it's over.
/// It's never left muted.
fn listen(
    s: &State,
    place: impl Fn() -> Result<Option<Place>, String>,
    mute: impl Fn(bool) -> Result<(), String>,
) -> Result<(), String> {
    let mut muted = false;
    let mut asked: Option<Instant> = None;
    loop {
        let over = s.stop.load(Ordering::Relaxed);
        let want = s.mute.load(Ordering::Relaxed) && !over;
        if want != muted {
            mute(want)?;
            muted = want;
        }
        if over {
            return Ok(());
        }
        if asked.is_none_or(|t| t.elapsed() >= EVERY) {
            asked = Some(Instant::now());
            match place() {
                Ok(p) => *s.place.locked() = p,
                Err(e) if !muted => return Err(e),
                Err(e) => {
                    let _ = mute(false);
                    return Err(e);
                }
            }
        }
        std::thread::sleep(LOOK);
    }
}

/// When something was so that was asked at `asked` and answered now: half
/// way, as far as anyone can tell.
fn between(asked: i64) -> i64 {
    asked + (heard::now() - asked) / 2
}

fn chromecast(t: &Target, s: &State) -> Result<(), String> {
    let e = |e: rust_cast::errors::Error| e.to_string();
    let (host, port) = chromecast::address(t);
    let dev = CastDevice::connect_without_host_verification(host, port).map_err(e)?;
    dev.connection.connect(chromecast::RECEIVER).map_err(e)?;
    let place = || {
        // It lets go of a sender it doesn't hear from.
        dev.heartbeat.ping().map_err(e)?;
        let apps = dev.receiver.get_status().map_err(e)?.applications;
        let Some(app) = apps.into_iter().next() else {
            return Ok(None);
        };
        let to: Cow<'static, str> = app.transport_id.into();
        dev.connection.connect(to.clone()).map_err(e)?;
        let asked = heard::now();
        let all = dev.media.get_status(to, None).map_err(e)?.entries;
        let at = between(asked);
        let on = all.iter().find(|m| m.player_state == PlayerState::Playing);
        Ok(on.and_then(|m| m.current_time).map(|secs| Place {
            secs: secs.into(),
            at,
            whole: false,
        }))
    };
    listen(s, place, |on| {
        let v = Volume {
            level: None,
            muted: Some(on),
        };
        dev.receiver.set_volume(v).map(|_| ()).map_err(e)
    })
}

fn renderer(t: &Target, s: &State) -> Result<(), String> {
    let controls = dlna::controls(&t.addr)?;
    let place = || {
        let asked = heard::now();
        let said = dlna::position(&controls)?;
        let at = between(asked);
        Ok(said.map(|(secs, whole)| Place { secs, at, whole }))
    };
    listen(s, place, |on| {
        // Not all of them can.
        if let Err(e) = dlna::mute(&controls, on) {
            log::info!("cast: {} can't be muted: {e}", t.name);
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_muted_when_asked_and_never_left_so() {
        let s = Arc::new(State::default());
        let said = Arc::new(Mutex::new(Vec::new()));
        let (s2, said2) = (s.clone(), said.clone());
        let t = std::thread::spawn(move || {
            let place = Place {
                secs: 2.5,
                at: 1,
                whole: false,
            };
            listen(
                &s2,
                || Ok(Some(place)),
                |on| {
                    said2.locked().push(on);
                    Ok(())
                },
            )
        });
        let ear = Ear(s);
        std::thread::sleep(LOOK * 3);
        assert_eq!(ear.place().map(|p| p.secs), Some(2.5));
        assert_eq!(ear.place(), None, "said once");
        ear.mute(true);
        std::thread::sleep(LOOK * 4);
        drop(ear);
        t.join().unwrap().unwrap();
        assert_eq!(*said.locked(), [true, false]);
    }
}
