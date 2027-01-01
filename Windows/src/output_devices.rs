//! The devices sound can go to, and the one it goes to unless somebody
//! picked another.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use patina_core::audio::output::OutDevice;
use wasapi::{
    Device, DeviceEnumerator, DeviceEventCallbacks, DeviceEventRegistration, DeviceState,
    Direction, Role, WasapiError,
};

type Result<T> = std::result::Result<T, WasapiError>;

/// Every device that's there now, by what Windows calls it.
pub fn all() -> Vec<OutDevice> {
    // Windows' sound system may be asked from any thread, but the window's
    // is set up for other things.
    let list = std::thread::spawn(|| -> Result<Vec<OutDevice>> {
        let found = DeviceEnumerator::new()?.get_device_collection(Direction::Render)?;
        let n = found.get_nbr_devices()?;
        Ok((0..n)
            .filter_map(|i| {
                let d = found.get_device_at_index(i).ok()?;
                Some(OutDevice {
                    id: d.get_id().ok()?,
                    label: d.get_friendlyname().ok()?,
                })
            })
            .collect())
    });
    match list.join() {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => {
            log::warn!("can't list the sound devices: {e}");
            Vec::new()
        }
        Err(_) => Vec::new(),
    }
}

/// The device that was picked, or the default one: also when what was
/// picked isn't there now. True if it's the one that was picked.
pub fn pick(all: &DeviceEnumerator, picked: Option<&str>) -> Result<(Device, bool)> {
    if let Some(id) = picked {
        match all.get_device(id) {
            Ok(d) if matches!(d.get_state(), Ok(DeviceState::Active)) => return Ok((d, true)),
            _ => log::info!("the sound device that was picked isn't there, using the default"),
        }
    }
    Ok((all.get_default_device(Direction::Render)?, false))
}

/// Says when Windows has made another device the default.
pub struct DefaultWatch {
    changed: Arc<AtomicBool>,
    _watching: DeviceEventRegistration,
}

impl DefaultWatch {
    pub fn new(all: &DeviceEnumerator) -> Option<Self> {
        let changed = Arc::new(AtomicBool::new(false));
        let tell = changed.clone();
        let mut calls = DeviceEventCallbacks::new();
        calls.set_default_device_callback(move |direction, role, _id| {
            if direction == Direction::Render && role == Role::Console {
                tell.store(true, Ordering::Release);
            }
        });
        let watching = all
            .register_notification_callback(calls)
            .inspect_err(|e| log::info!("won't follow the default sound device: {e}"))
            .ok()?;
        Some(Self {
            changed,
            _watching: watching,
        })
    }

    /// Whether it has changed since this was last asked.
    pub fn changed(&self) -> bool {
        self.changed.swap(false, Ordering::AcqRel)
    }
}
