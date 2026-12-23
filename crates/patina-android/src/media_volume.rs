//! Android's media volume as the player's: the phone's volume buttons, the
//! slider, and another player controlling this one all move the same one.

use std::sync::Arc;

use patina_core::player::DeviceVolume;
use patina_core::session::Options;

use crate::jni_glue;

#[derive(Debug)]
struct MediaVolume;

impl DeviceVolume for MediaVolume {
    fn get(&self) -> Option<f64> {
        jni_glue::music_volume().map(f64::from)
    }

    fn set(&self, volume: f64) {
        jni_glue::set_music_volume(volume as f32);
    }
}

/// How the player starts here, with the window or without it.
pub fn options() -> Options {
    Options {
        device_volume: Some(Arc::new(MediaVolume)),
        ..Default::default()
    }
}
