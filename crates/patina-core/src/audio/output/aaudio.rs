//! Android output: AAudio, the NDK's audio API.
//!
//! The shared output is a float stream at the source's rate; Android's
//! mixer takes it from there. The bit-perfect output needs Android 14 or
//! later and a USB DAC: the app (on the Java side) asks the system to put
//! the DAC's mixer into bit-perfect mode at the song's rate and depth, and
//! this opens a stream at exactly that format, so the samples reach the DAC
//! untouched. Older Android, or a DAC the system won't do that for, gets a
//! refusal with the reason, and the shared output plays instead.
//!
//! What devices there are comes from the Java side through
//! [`set_devices`], since only Java's AudioManager can list them.

use crate::locks::LockExt;
use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ndk::audio::{
    AudioCallbackResult, AudioContentType, AudioDirection, AudioFormat, AudioPerformanceMode,
    AudioSharingMode, AudioStream, AudioStreamBuilder, AudioStreamState, AudioUsage, Clockid,
};

use super::exclusive::{
    ExclusiveInfo, HwDevice, Refused, Sample, candidates, describe, encode, find_saved,
    find_saved_dac,
};
use super::heard;
use super::tail::Tail;
use super::{OutDevice, Output, OutputConfig, OutputError};
use crate::audio::render::Renderer;
use crate::audio::{Depth, SharedRef};

/// An output device as Android's AudioManager lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidDevice {
    /// AudioDeviceInfo.getId(): what AAudio's device id takes.
    pub id: i32,
    /// "USB-Audio - Modi 3", "Speaker", "Headphones".
    pub name: String,
    /// A USB audio device, the only kind bit-perfect works with.
    pub usb: bool,
}

static DEVICES: Mutex<Vec<AndroidDevice>> = Mutex::new(Vec::new());

/// Asks the system to put a USB device's mixer into bit-perfect mode for
/// a format: (device id, rate, bits, channels). Ok once it's set; Err with
/// a reason a person can read. Bits 0 means float. A rate of 0 hands the
/// device back to the mixer (device -1: every device). Installed by the app.
pub type BitPerfectHook = Box<dyn Fn(i32, u32, u32, u16) -> Result<(), String> + Send>;

static HOOK: Mutex<Option<BitPerfectHook>> = Mutex::new(None);

/// The output devices there are now. The app calls this whenever Android
/// says one came or went.
pub fn set_devices(devices: Vec<AndroidDevice>) {
    *DEVICES.locked() = devices;
}

pub fn set_bit_perfect_hook(hook: BitPerfectHook) {
    *HOOK.locked() = Some(hook);
}

/// Devices for the Device setting, by name: Android hands a device a new id
/// each time it's plugged in.
pub fn list_outputs() -> Vec<OutDevice> {
    DEVICES
        .locked()
        .iter()
        .map(|d| OutDevice {
            id: d.name.clone(),
            label: d.name.clone(),
        })
        .collect()
}

/// USB DACs, for the bit-perfect device setting: `usb:<name>`.
pub fn list_devices() -> Vec<HwDevice> {
    DEVICES
        .locked()
        .iter()
        .filter(|d| d.usb)
        .map(|d| HwDevice {
            id: format!("usb:{}", d.name),
            name: d.name.clone(),
        })
        .collect()
}

/// AAudio's stream handle, which the NDK allows calls on from any thread.
struct Stream(AudioStream);
// SAFETY: AAudio stream control calls (start, stop, close) are thread
// safe; the callbacks run on AAudio's own thread and only touch what they
// own.
unsafe impl Send for Stream {}

fn open_error(e: impl std::fmt::Display) -> OutputError {
    OutputError::AAudio(e.to_string())
}

/// The shared output.
pub struct AAudioOutput {
    stream: Stream,
    tail: Arc<Tail>,
    error: Arc<Mutex<Option<String>>>,
    label: String,
}

impl AAudioOutput {
    pub fn start(cfg: &OutputConfig, mut renderer: Renderer) -> Result<Self, OutputError> {
        // A USB DAC left in bit-perfect mode would play only this app, and
        // only at one format: hand it back to Android's mixer first.
        if let Some(hook) = HOOK.locked().as_ref() {
            let _ = hook(-1, 0, 0, 0);
        }
        let sf = renderer.format();
        let ch = sf.channels as usize;
        let error = Arc::new(Mutex::new(None));
        let err2 = error.clone();
        let tail = Arc::new(Tail::new());
        let tail2 = tail.clone();
        let mut b = AudioStreamBuilder::new()
            .map_err(open_error)?
            .direction(AudioDirection::Output)
            .format(AudioFormat::PCM_Float)
            .channel_count(sf.channels as i32)
            .sample_rate(sf.rate as i32)
            .sharing_mode(AudioSharingMode::Shared)
            // Music, not games: bigger buffers save battery.
            .performance_mode(AudioPerformanceMode::PowerSaving)
            .usage(AudioUsage::Media)
            .content_type(AudioContentType::Music)
            .buffer_capacity_in_frames((sf.rate as u64 * cfg.buffer_ms as u64 / 1000) as i32);
        // One that isn't there now: whatever Android plays on.
        let device = cfg.device.as_deref().and_then(|saved| {
            let devices = DEVICES.locked();
            let known: Vec<_> = devices.iter().map(|d| (d.id, d.name.as_str())).collect();
            find_saved(saved, &known)
        });
        if let Some(id) = device {
            b = b.device_id(id);
        }
        let b = b
            .data_callback(Box::new(move |s, data: *mut c_void, frames: i32| {
                let n = frames.max(0) as usize * ch;
                // SAFETY: AAudio hands a buffer of `frames` frames in the
                // stream's format, float here.
                let out = unsafe { std::slice::from_raw_parts_mut(data as *mut f32, n) };
                let mut done = 0;
                while done < n {
                    let want = (n - done) / ch;
                    let block = renderer.render(want);
                    for (o, s) in out[done..done + block.len()].iter_mut().zip(block) {
                        *o = *s as f32;
                    }
                    let made = block.len();
                    done += made;
                    tail2.sent(&renderer);
                    if made == 0 {
                        out[done..].fill(0.0);
                        break;
                    }
                }
                // Which frame came out when. There's no saying until the
                // first few have.
                if let Ok(t) = s.timestamp(Clockid::Monotonic) {
                    let ahead = s.frames_written() + i64::from(frames) - t.frame_position;
                    let at = heard::from_monotonic(t.time_nanoseconds);
                    renderer.heard(at + heard::ns(ahead as f64, sf.rate));
                }
                AudioCallbackResult::Continue
            }))
            .error_callback(Box::new(move |_s, e| {
                *err2.locked() = Some(format!("AAudio: {e}"));
            }));
        let stream = b.open_stream().map_err(open_error)?;
        stream.request_start().map_err(open_error)?;
        let label = DEVICES
            .locked()
            .iter()
            .find(|d| d.id == stream.device_id())
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "Android audio".into());
        Ok(Self {
            stream: Stream(stream),
            tail,
            error,
            label,
        })
    }
}

impl Output for AAudioOutput {
    fn describe(&self) -> String {
        format!("AAudio {}", self.label)
    }
    fn error(&self) -> Option<String> {
        self.error.locked().clone()
    }
    fn device(&self) -> Option<crate::eq::OutputDevice> {
        // By name: Android hands a device a new id each time it's plugged in.
        Some(crate::eq::OutputDevice {
            key: format!("android:{}", self.label),
            name: self.label.clone(),
        })
    }
}

impl Drop for AAudioOutput {
    fn drop(&mut self) {
        play_out(&self.stream.0, &self.tail);
    }
}

/// Stop, and wait for the end of the song if that's still in the buffer:
/// closing the stream throws it away.
fn play_out(stream: &AudioStream, tail: &Tail) {
    let buffer = stream.buffer_capacity_in_frames().max(0) as usize;
    let sound = tail.left(buffer);
    if stream.request_stop().is_err() || !sound {
        return;
    }
    let rate = stream.sample_rate().max(1) as u64;
    let most = Duration::from_millis(buffer as u64 * 1000 / rate + 100);
    let until = Instant::now() + most;
    while stream.state() == AudioStreamState::Stopping && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// AAudio's integer formats beyond 16 bits (API 31), which this version of
/// the bindings doesn't name.
const AAUDIO_FORMAT_PCM_I24_PACKED: i32 = 3;
const AAUDIO_FORMAT_PCM_I32: i32 = 4;

fn aaudio_format(s: Sample) -> AudioFormat {
    match s {
        Sample::S16 => AudioFormat::PCM_I16,
        Sample::S24Packed => AudioFormat::from(AAUDIO_FORMAT_PCM_I24_PACKED),
        Sample::S24In32 | Sample::S32 => AudioFormat::from(AAUDIO_FORMAT_PCM_I32),
        Sample::F32 => AudioFormat::PCM_Float,
    }
}

fn sample_name(s: Sample) -> &'static str {
    match s {
        Sample::S16 => "PCM 16",
        Sample::S24Packed => "PCM 24",
        Sample::S24In32 | Sample::S32 => "PCM 32",
        Sample::F32 => "float",
    }
}

/// The bit-perfect output on Android.
pub struct ExclusiveOutput {
    stream: Stream,
    tail: Arc<Tail>,
    info: ExclusiveInfo,
    error: Arc<Mutex<Option<String>>>,
}

impl ExclusiveOutput {
    pub fn try_start(
        cfg: &OutputConfig,
        depth: Depth,
        renderer: Renderer,
        _shared: SharedRef,
    ) -> Result<Self, Refused> {
        let sf = renderer.format();
        let want = describe(depth, sf.rate);
        let refuse = |why: String, r: Renderer| -> Refused { Box::new((why, r)) };
        let dev = {
            let devices = DEVICES.locked();
            let dacs: Vec<_> = devices
                .iter()
                .filter(|d| d.usb)
                .map(|d| (d.id, d.name.as_str()))
                .collect();
            let id = match cfg.bit_perfect_device.as_deref() {
                Some(saved) => find_saved_dac(saved, &dacs),
                None => dacs.first().map(|d| d.0),
            };
            devices.iter().find(|d| Some(d.id) == id).cloned()
        };
        let Some(dev) = dev else {
            return Err(refuse("no USB DAC is connected".into(), renderer));
        };
        // Ask for the DAC's mixer at this format: the system does the rest.
        // Formats that carry the source exactly come first.
        let (exact_list, close_list) = candidates(depth);
        let guard = HOOK.locked();
        let Some(hook) = guard.as_ref() else {
            return Err(refuse(
                "bit-perfect isn't set up in this build".into(),
                renderer,
            ));
        };
        let mut chosen = None;
        let mut last_err = String::new();
        'pick: for (list, exact) in [(exact_list, true), (close_list, false)] {
            for s in list {
                // Packed 24 and 24-in-32 are both "24 bits" to Android; it
                // picks the container. 32 means a 32-bit integer.
                let bits = match s {
                    Sample::S16 => 16,
                    Sample::S24Packed | Sample::S24In32 => 24,
                    Sample::S32 => 32,
                    Sample::F32 => 0,
                };
                match hook(dev.id, sf.rate, bits, sf.channels) {
                    Ok(()) => {
                        chosen = Some((s, exact));
                        break 'pick;
                    }
                    Err(e) => last_err = e,
                }
            }
        }
        drop(guard);
        let Some((sample, exact)) = chosen else {
            let why = if last_err.is_empty() {
                format!("{} doesn't support {want}", dev.name)
            } else {
                last_err
            };
            return Err(refuse(why, renderer));
        };

        let ch = sf.channels as usize;
        let bytes = sample.bytes();
        let error = Arc::new(Mutex::new(None));
        let err2 = error.clone();
        // The renderer goes to the callback through a slot, so a stream that
        // fails to open can hand it back for the shared output. The
        // callback only ever try-locks it, which never waits.
        let slot = Arc::new(Mutex::new(Some(renderer)));
        let slot2 = slot.clone();
        let tail = Arc::new(Tail::new());
        let tail2 = tail.clone();
        let opened = AudioStreamBuilder::new().and_then(|b| {
            b.direction(AudioDirection::Output)
                .device_id(dev.id)
                .format(aaudio_format(sample))
                .channel_count(sf.channels as i32)
                .sample_rate(sf.rate as i32)
                .sharing_mode(AudioSharingMode::Shared)
                .performance_mode(AudioPerformanceMode::PowerSaving)
                .usage(AudioUsage::Media)
                .content_type(AudioContentType::Music)
                .data_callback(Box::new(move |_s, data: *mut c_void, frames: i32| {
                    let n = frames.max(0) as usize * ch;
                    // SAFETY: AAudio hands `frames` frames in the stream's
                    // format, `bytes` per sample.
                    let out = unsafe { std::slice::from_raw_parts_mut(data as *mut u8, n * bytes) };
                    // Only the music: nothing while paused or flushed. The
                    // callback has to fill its buffer, so a short block is
                    // finished with digital silence.
                    let mut w = 0;
                    if let Some(mut g) = slot2.try_locked()
                        && let Some(r) = g.as_mut()
                    {
                        let block = r.render_exact(n / ch);
                        w = encode(block, sample, out);
                        tail2.sent(r);
                    }
                    out[w..].fill(0);
                    AudioCallbackResult::Continue
                }))
                .error_callback(Box::new(move |_s, e| {
                    *err2.locked() = Some(format!("AAudio: {e}"));
                }))
                .open_stream()
        });
        let back = |why: String| -> Refused {
            let r = slot.locked().take().expect("renderer still in its slot");
            Box::new((why, r))
        };
        let stream = match opened {
            Ok(s) => s,
            Err(e) => {
                return Err(back(format!(
                    "Android wouldn't open {want} on {}: {e}",
                    dev.name
                )));
            }
        };
        if stream.sample_rate() != sf.rate as i32 || stream.format() != aaudio_format(sample) {
            let got = format!("{} Hz, {:?}", stream.sample_rate(), stream.format());
            drop(stream);
            return Err(back(format!(
                "Android opened {} at {got}, not {want}",
                dev.name
            )));
        }
        if let Err(e) = stream.request_start() {
            drop(stream);
            return Err(back(format!("AAudio: {e}")));
        }
        Ok(Self {
            info: ExclusiveInfo {
                device: dev.name.clone(),
                format: sample_name(sample).into(),
                exact,
                hw_volume: false,
            },
            stream: Stream(stream),
            tail,
            error,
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
}

impl Drop for ExclusiveOutput {
    fn drop(&mut self) {
        play_out(&self.stream.0, &self.tail);
        // Until it's handed back, no other app can play on it.
        if let Some(hook) = HOOK.locked().as_ref() {
            let _ = hook(-1, 0, 0, 0);
        }
    }
}
