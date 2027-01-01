//! Bit-perfect: the device for this app alone, past Windows' mixer, at the
//! song's own rate and depth.
//!
//! It asks for room every few milliseconds instead of being told when
//! there's some: with Windows' own USB driver, being told stutters.
//!
//! Nobody has heard this on a real DAC yet.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use patina_core::audio::output::exclusive::{
    ExclusiveInfo, Refused, Sample, candidates, describe, encode,
};
use patina_core::audio::output::{Output, OutputConfig, heard};
use patina_core::audio::render::{MAX_BLOCK_FRAMES, Renderer};
use patina_core::audio::{Depth, StreamFormat};
use patina_core::eq::OutputDevice;
use patina_core::locks::LockExt;
use wasapi::{
    AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED, AUDCLNT_E_DEVICE_IN_USE,
    AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED, AudioClient, AudioRenderClient, Device, DeviceEnumerator,
    Direction, SampleType, StreamMode, WasapiError, WaveFormat, calculate_period_100ns,
};

use crate::output_devices::pick;
use crate::playing_clock::PlayingClock;
use crate::sound::{code, hurry, wave_format};

/// How long a song may take to have enough to start with.
const WARM_UP: Duration = Duration::from_millis(300);

pub struct ExclusiveOutput {
    info: ExclusiveInfo,
    device: OutputDevice,
    stop: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl ExclusiveOutput {
    /// Hands the renderer back with the reason if the device won't have it.
    pub fn start(cfg: &OutputConfig, depth: Depth, renderer: Renderer) -> Result<Self, Refused> {
        let stop = Arc::new(AtomicBool::new(false));
        let error = Arc::new(Mutex::new(None));
        let (tell, opened) = crossbeam_channel::bounded(1);
        // The renderer follows once the device is open.
        let (hand, handed) = crossbeam_channel::bounded::<Renderer>(1);
        let (stop2, error2) = (stop.clone(), error.clone());
        let (cfg, f) = (cfg.clone(), renderer.format());
        let thread = std::thread::Builder::new()
            .name("patina-exclusive".into())
            .spawn(move || {
                hurry();
                let mut stream = match Stream::open(&cfg, depth, f) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = tell.send(Err(e));
                        return;
                    }
                };
                let _ = tell.send(Ok((stream.info.clone(), stream.device.clone())));
                let Ok(mut r) = handed.recv() else { return };
                if let Err(e) = stream.run(&mut r, &stop2) {
                    log::error!("bit-perfect output stopped: {e}");
                    *error2.locked() = Some(format!("{}: {e}", stream.info.device));
                }
            });
        let thread = match thread {
            Ok(t) => t,
            Err(e) => return Err(Box::new((e.to_string(), renderer))),
        };
        let (info, device) = match opened.recv() {
            Ok(Ok(v)) => v,
            Ok(Err(why)) => return Err(Box::new((why, renderer))),
            Err(_) => return Err(Box::new(("the sound thread ended".into(), renderer))),
        };
        let _ = hand.send(renderer);
        Ok(Self {
            info,
            device,
            stop,
            error,
            thread: Some(thread),
        })
    }
}

impl Output for ExclusiveOutput {
    fn describe(&self) -> String {
        format!("{} {}", self.info.device, self.info.format)
    }
    fn error(&self) -> Option<String> {
        self.error.locked().clone()
    }
    fn exclusive(&self) -> Option<ExclusiveInfo> {
        Some(self.info.clone())
    }
    fn device(&self) -> Option<OutputDevice> {
        Some(self.device.clone())
    }
}

impl Drop for ExclusiveOutput {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// How a sample goes to Windows: the room it gets, the bits that count, and
/// how it's written. 24 bits in 32 sit at the top there, where ALSA has
/// them at the bottom, so they're written as 32.
fn layout(s: Sample) -> (usize, usize, SampleType, Sample) {
    match s {
        Sample::S16 => (16, 16, SampleType::Int, Sample::S16),
        Sample::S24Packed => (24, 24, SampleType::Int, Sample::S24Packed),
        Sample::S24In32 => (32, 24, SampleType::Int, Sample::S32),
        Sample::S32 => (32, 32, SampleType::Int, Sample::S32),
        Sample::F32 => (32, 32, SampleType::Float, Sample::F32),
    }
}

fn label(s: Sample) -> &'static str {
    match s {
        Sample::S16 => "16-bit",
        Sample::S24Packed => "24-bit",
        Sample::S24In32 => "24-bit in 32",
        Sample::S32 => "32-bit",
        Sample::F32 => "float",
    }
}

struct Stream {
    client: AudioClient,
    render: AudioRenderClient,
    clock: Option<PlayingClock>,
    /// How samples are written.
    sample: Sample,
    f: StreamFormat,
    buffer: usize,
    /// Frames given to it since it was last emptied.
    written: u64,
    running: bool,
    bytes: Vec<u8>,
    info: ExclusiveInfo,
    device: OutputDevice,
}

impl Stream {
    fn open(cfg: &OutputConfig, depth: Depth, f: StreamFormat) -> Result<Self, String> {
        let all = DeviceEnumerator::new().map_err(|e| e.to_string())?;
        let wanted = cfg.bit_perfect_device.as_deref();
        let (d, picked) = pick(&all, wanted).map_err(|e| format!("no sound device: {e}"))?;
        if wanted.is_some() && !picked {
            return Err("the device picked for bit-perfect isn't connected".into());
        }
        let name = d.get_friendlyname().unwrap_or_else(|_| "device".into());
        let id = d.get_id().map_err(|e| e.to_string())?;
        let client = d.get_iaudioclient().map_err(|e| why(&e, &name))?;
        let (format, s, exact) = choose(&client, depth, f)
            .ok_or_else(|| format!("{name} doesn't support {}", describe(depth, f.rate)))?;
        let client = init(&d, client, &format, cfg.buffer_ms).map_err(|e| why(&e, &name))?;
        let buffer = client.get_buffer_size().map_err(|e| why(&e, &name))? as usize;
        let render = client.get_audiorenderclient().map_err(|e| why(&e, &name))?;
        log::info!(
            "bit-perfect: {name}, {} {}, {buffer} frames",
            f.rate,
            label(s)
        );
        Ok(Self {
            clock: PlayingClock::of(&client, f.rate),
            client,
            render,
            sample: layout(s).3,
            f,
            buffer,
            written: 0,
            running: false,
            bytes: Vec::new(),
            info: ExclusiveInfo {
                device: name.clone(),
                format: label(s).into(),
                exact,
                hw_volume: false,
            },
            device: OutputDevice {
                key: format!("wasapi:{id}"),
                name,
            },
        })
    }

    fn run(&mut self, r: &mut Renderer, stop: &AtomicBool) -> Result<(), WasapiError> {
        // Often enough that there's always most of a buffer left.
        let ms = self.buffer as u64 * 1000 / u64::from(self.f.rate.max(1));
        let nap = Duration::from_millis((ms / 8).clamp(1, 20));
        // A song starts with a tenth of a second of it there. With less it
        // would stop again after its first moments. One that's slow to come
        // starts with what it has.
        let enough = self.buffer.min(self.f.rate as usize / 10);
        let mut waiting = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            if self.written > 0 || !r.is_on() {
                waiting = Instant::now();
            } else if !r.is_urgent() && !r.has(enough) && waiting.elapsed() < WARM_UP {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            let room = self.client.get_available_space_in_frames()? as usize;
            if self.running && room == self.buffer && r.is_on() && !r.is_done() {
                log::warn!("the bit-perfect device ran dry");
            }
            if room == 0 {
                self.start()?;
                std::thread::sleep(nap);
                continue;
            }
            let block = r.render_exact(room.min(MAX_BLOCK_FRAMES));
            if !block.is_empty() {
                let frames = block.len() / self.f.channels as usize;
                self.bytes.resize(block.len() * self.sample.bytes(), 0);
                encode(block, self.sample, &mut self.bytes);
                self.render.write_to_device(&self.bytes, None)?;
                self.written += frames as u64;
                if let Some(at) = self.clock.as_ref().and_then(|c| c.next_heard(self.written)) {
                    r.heard(at);
                }
                // The buffer is full, or there was no more music: it's had
                // what there is for now.
                if frames == room || self.running {
                    self.start()?;
                    std::thread::sleep(nap);
                }
                continue;
            }
            if r.last_was_flush() {
                // A seek or a stop: nobody wants what's left.
                self.empty()?;
            } else if r.is_on() && !r.is_done() && self.has_time(nap)? {
                // Music that's late can still join what's playing.
                self.start()?;
            } else {
                self.play_out()?;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        // Closed before the loop saw that nothing more comes: the end of an
        // album before a change of rate, say.
        self.play_out()
    }

    fn start(&mut self) -> Result<(), WasapiError> {
        if !self.running && self.written > 0 {
            self.client.start_stream()?;
            self.running = true;
        }
        Ok(())
    }

    /// Whether what it has lasts a few more rounds.
    fn has_time(&self, nap: Duration) -> Result<bool, WasapiError> {
        let left = heard::ns(f64::from(self.client.get_current_padding()?), self.f.rate);
        Ok(left > 3 * nap.as_nanos() as i64)
    }

    /// Let what it has play to the end, then stop it. The rest of its
    /// buffer is made silent first, since a device can run on into it.
    fn play_out(&mut self) -> Result<(), WasapiError> {
        if self.written == 0 {
            return Ok(());
        }
        let left = heard::ns(f64::from(self.client.get_current_padding()?), self.f.rate);
        let left = Duration::from_nanos(left.max(0) as u64) + Duration::from_millis(10);
        let room = self.client.get_available_space_in_frames()? as usize;
        let frame = self.f.channels as usize * self.sample.bytes();
        self.bytes.clear();
        self.bytes.resize(room * frame, 0);
        self.render.write_to_device(&self.bytes, None)?;
        self.start()?;
        // By the device's own clock if that says longer, within reason.
        let clock = self.clock.as_ref();
        let heard = clock.and_then(|c| c.until_heard(self.written));
        let heard = heard
            .unwrap_or_default()
            .min(left + Duration::from_millis(200));
        std::thread::sleep(left.max(heard));
        self.empty()
    }

    fn empty(&mut self) -> Result<(), WasapiError> {
        if self.running {
            self.client.stop_stream()?;
            self.running = false;
        }
        if self.written > 0 {
            self.client.reset_stream()?;
            self.written = 0;
        }
        Ok(())
    }
}

/// The best format the device takes, and whether it has the song's exact
/// bits.
fn choose(c: &AudioClient, depth: Depth, f: StreamFormat) -> Option<(WaveFormat, Sample, bool)> {
    let (exact, close) = candidates(depth);
    let with = |list: Vec<Sample>, e: bool| list.into_iter().map(move |s| (s, e));
    with(exact, true)
        .chain(with(close, false))
        .find_map(|(s, e)| {
            let (store, valid, kind, _) = layout(s);
            let format = wave_format(f, store, valid, kind);
            let taken = c.is_supported_exclusive_with_quirks(&format).ok()?;
            Some((taken, s, e))
        })
}

/// Take the device. Its buffer has to be a size it likes, which it only
/// says once it has refused another.
fn init(
    d: &Device,
    mut c: AudioClient,
    format: &WaveFormat,
    buffer_ms: u32,
) -> Result<AudioClient, WasapiError> {
    let (usual, _) = c.get_device_period()?;
    // Intel's sound chips want multiples of 128 bytes, and nothing minds.
    let period_hns = c.calculate_aligned_period_near(usual, Some(128), format)?;
    let buffer = i64::from(buffer_ms.clamp(50, 500)) * 10_000;
    let buffer_duration_hns =
        c.calculate_aligned_period_near(buffer.max(period_hns * 2), Some(128), format)?;
    let mode = StreamMode::PollingExclusive {
        buffer_duration_hns,
        period_hns,
    };
    match c.initialize_client(format, Direction::Render, mode, None) {
        Err(e) if code(&e) == Some(AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED) => {
            let frames = c.get_buffer_size()?;
            drop(c);
            let mut c = d.get_iaudioclient()?;
            let mode = StreamMode::PollingExclusive {
                buffer_duration_hns: calculate_period_100ns(
                    frames.into(),
                    format.get_samplespersec().into(),
                ),
                period_hns,
            };
            c.initialize_client(format, Direction::Render, mode, None)?;
            Ok(c)
        }
        Err(e) => Err(e),
        Ok(()) => Ok(c),
    }
}

fn why(e: &WasapiError, name: &str) -> String {
    match code(e) {
        Some(AUDCLNT_E_DEVICE_IN_USE) => format!("another app has {name} to itself"),
        Some(AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED) => format!(
            "Windows is set to keep apps from taking over {name} (Sound settings, the device's \
             properties, Advanced)"
        ),
        _ => format!("{name}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twenty_four_bits_sit_at_the_top_of_thirty_two() {
        let (store, valid, _, write) = layout(Sample::S24In32);
        assert_eq!((store, valid), (32, 24));
        let v = 0x12_3456;
        let mut b = [0u8; 4];
        encode(&[f64::from(v) / f64::from(1 << 23)], write, &mut b);
        assert_eq!(i32::from_le_bytes(b), v << 8);
    }
}
