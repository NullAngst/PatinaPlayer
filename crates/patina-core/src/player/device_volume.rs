//! A device whose media volume is the player's volume: a phone, where the
//! volume buttons, the slider and a remote control have to move the same
//! thing.

use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often it's read, so the volume buttons show on the slider.
const READ_EVERY: Duration = Duration::from_millis(250);

/// The device's media volume, 0 to 1. The device applies it itself.
pub trait DeviceVolume: Send + Sync + std::fmt::Debug {
    /// None when it can't be told. The player's own volume does it then.
    fn get(&self) -> Option<f64>;
    /// To the nearest step it has.
    fn set(&self, volume: f64);
}

/// The device's volume, as the player follows it.
pub(super) struct Followed {
    device: Arc<dyn DeviceVolume>,
    level: Option<f64>,
    read: Instant,
}

impl Followed {
    pub fn new(device: Arc<dyn DeviceVolume>) -> Self {
        Self {
            level: device.get(),
            read: Instant::now(),
            device,
        }
    }

    /// As last read or set.
    pub fn level(&self) -> Option<f64> {
        self.level
    }

    /// Read it again when it's time.
    pub fn follow(&mut self) {
        if self.read.elapsed() >= READ_EVERY {
            self.level = self.device.get();
            self.read = Instant::now();
        }
    }

    /// The next read has the step it came to. Not at once: a slider being
    /// dragged would jump between the steps.
    pub fn set(&mut self, volume: f64) {
        self.device.set(volume);
        self.level = Some(volume);
        self.read = Instant::now();
    }
}
