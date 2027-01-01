//! Windows' sound system for the core: WASAPI, shared with other apps or
//! taken over for bit-perfect.

use patina_core::audio::output::exclusive::{HwDevice, Refused};
use patina_core::audio::output::{OutDevice, Output, OutputConfig, OutputError};
use patina_core::audio::render::Renderer;
use patina_core::audio::{Depth, SharedRef};
use patina_core::system::Sound;
use wasapi::{SampleType, WasapiError, WaveFormat};
use windows::Win32::System::Threading::AvSetMmThreadCharacteristicsW;
use windows::core::w;

use crate::{exclusive_output, output_devices, shared_output};

pub struct Wasapi;

impl Sound for Wasapi {
    fn open(&self, cfg: &OutputConfig, r: Renderer) -> Result<Box<dyn Output>, OutputError> {
        Ok(Box::new(shared_output::SharedOutput::start(cfg, r)?))
    }

    fn devices(&self) -> Vec<OutDevice> {
        output_devices::all()
    }

    fn open_exclusive(
        &self,
        cfg: &OutputConfig,
        depth: Depth,
        r: Renderer,
        _shared: SharedRef,
    ) -> Result<Box<dyn Output>, Refused> {
        let out = exclusive_output::ExclusiveOutput::start(cfg, depth, r)?;
        Ok(Box::new(out))
    }

    fn exclusive_devices(&self) -> Vec<HwDevice> {
        output_devices::all()
            .into_iter()
            .map(|d| HwDevice {
                id: d.id,
                name: d.label,
            })
            .collect()
    }
}

/// What Windows said was wrong, to tell one thing from another.
pub fn code(e: &WasapiError) -> Option<windows::core::HRESULT> {
    match e {
        WasapiError::Windows(e) => Some(e.code()),
        _ => None,
    }
}

/// A format for the stream `f`. FFmpeg and Windows number the first 18
/// speakers the same.
pub fn wave_format(
    f: patina_core::audio::StreamFormat,
    store: usize,
    valid: usize,
    kind: SampleType,
) -> WaveFormat {
    const SPEAKERS: u64 = (1 << 18) - 1;
    let known = f.mask != 0 && f.mask & !SPEAKERS == 0;
    let same = f.mask.count_ones() == u32::from(f.channels);
    let mask = (known && same).then_some(f.mask as u32);
    WaveFormat::new(store, valid, kind, f.rate as usize, f.channels.into(), mask)
}

/// Put this thread ahead of everything that isn't sound, as Windows has it
/// for players. It goes back when the thread ends.
pub fn hurry() {
    let mut task = 0u32;
    // SAFETY: a fixed string, and a number that lives through the call.
    if let Err(e) = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task) } {
        log::info!("the sound thread has no priority: {e}");
    }
}
