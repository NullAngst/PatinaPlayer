//! This device as one of the rooms. It gets its sound the way the others
//! do, only without a network in between, so that all of them are off by
//! the same things.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use super::{Sync, limits};
use crate::audio::AtomicF64;
use crate::audio::output::OutputConfig;
use crate::cast::controller::{Ask, GROUP, Outlet};
use crate::control::play_there::Step;
use crate::control::speaker::Speaker;
use crate::locks::LockExt;

/// How long a look for sound takes when there's none, so that it's over
/// soon after it's told to be.
const HOLD: Duration = Duration::from_millis(200);
/// And how long to wait when nobody plays on the group yet.
const AGAIN: Duration = Duration::from_millis(20);
/// Before trying an output that doesn't work again.
const BROKEN: Duration = Duration::from_millis(500);

pub(super) struct Here {
    stop: Arc<AtomicBool>,
    step: Arc<Step>,
    thread: Option<JoinHandle<()>>,
}

impl Here {
    pub fn new(outlet: Arc<Outlet>, cfg: OutputConfig, step: Arc<Step>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (stop2, step2) = (stop.clone(), step.clone());
        let thread = std::thread::Builder::new()
            .name("patina-here".into())
            .spawn(move || run(&outlet, cfg, &step2, &stop2));
        if let Err(e) = &thread {
            log::warn!("output on: {e}");
        }
        Self {
            stop,
            step,
            thread: thread.ok(),
        }
    }

    pub fn sync(&self) -> Sync {
        if self.step.guessed.load(Ordering::Relaxed) {
            return Sync::Unknown;
        }
        match *self.step.off.locked() {
            Some(us) if us.abs() <= limits::IN_SYNC_US => Sync::In(us),
            _ => Sync::CatchingUp,
        }
    }
}

impl Drop for Here {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(outlet: &Outlet, cfg: OutputConfig, step: &Step, stop: &AtomicBool) {
    let volume = Arc::new(AtomicF64::new(1.0));
    let mut out = Speaker::new(cfg, Arc::default(), volume).wherever_it_is();
    while !stop.load(Ordering::Relaxed) {
        *step.off.locked() = out.off_us();
        step.guessed.store(out.is_guessed(), Ordering::Relaxed);
        let frames = match out.room() {
            Ok(frames) => frames,
            Err(wait) => {
                std::thread::sleep(wait.min(HOLD / 4));
                continue;
            }
        };
        let ask = Ask {
            marks: true,
            hold: HOLD,
            held: out.is_paused(),
            left: out.left_frames(),
        };
        let Some(mut p) = outlet.take(GROUP, out.next(), frames, ask, stop) else {
            std::thread::sleep(AGAIN);
            continue;
        };
        if let Some(l) = p.stamp.as_mut().and_then(|s| s.line.as_mut()) {
            l.due += step.delay.load(Ordering::Relaxed);
        }
        p.gain = p.gain.map(|g| g * step.gain.load() as f32);
        if out.play(&p).is_err() {
            // The speaker says so in the log, and tries again by itself.
            std::thread::sleep(BROKEN);
        }
    }
}
