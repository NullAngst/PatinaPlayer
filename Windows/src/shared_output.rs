//! Sound through Windows' mixer, next to every other app's. It gets floats
//! at the song's own rate, and Windows converts to what the device runs at.
//!
//! When somebody makes another device the default, the sound moves there.
//! When the device it plays on is unplugged, it stops with an error, which
//! pauses the player: headphones pulled out don't turn into loudspeakers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use patina_core::audio::StreamFormat;
use patina_core::audio::output::exclusive::{Sample, encode};
use patina_core::audio::output::tail::Tail;
use patina_core::audio::output::{Output, OutputConfig, OutputError, heard};
use patina_core::audio::render::{MAX_BLOCK_FRAMES, Renderer};
use patina_core::eq::OutputDevice;
use patina_core::locks::LockExt;
use wasapi::{
    AUDCLNT_E_UNSUPPORTED_FORMAT, AudioClient, AudioRenderClient, Device, DeviceEnumerator,
    DeviceState, Direction, Handle, SampleType, StreamMode, WasapiError,
};

use crate::output_devices::{DefaultWatch, pick};
use crate::playing_clock::PlayingClock;
use crate::sound::{code, hurry, wave_format};

/// How long the device may take nothing before it's given up on.
const STUCK: Duration = Duration::from_secs(5);

/// How long a stream waits for the song to have enough to start with. A slow
/// radio station starts with what it has.
const WARM_UP: Duration = Duration::from_millis(300);
/// Hundredths of a second in the buffer below which there's no more waiting
/// for the song: silence is better than what the device makes of nothing.
const LOW: usize = 3;
/// What's still on its way once the buffer is empty, where the device has no
/// clock to tell.
const IN_THE_MIXER: Duration = Duration::from_millis(40);
/// And the longest to wait for it. Bluetooth takes a while.
const MOST_IN_THE_MIXER: Duration = Duration::from_millis(400);

pub struct SharedOutput {
    stop: Arc<AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    device: Arc<Mutex<OutputDevice>>,
    thread: Option<JoinHandle<()>>,
}

impl SharedOutput {
    pub fn start(cfg: &OutputConfig, renderer: Renderer) -> Result<Self, OutputError> {
        let stop = Arc::new(AtomicBool::new(false));
        let error = Arc::new(Mutex::new(None));
        let (tell, opened) = crossbeam_channel::bounded(1);
        let (stop2, error2) = (stop.clone(), error.clone());
        let cfg = cfg.clone();
        // All of it on one thread: what Windows hands out here isn't to be
        // passed around.
        let thread = std::thread::Builder::new()
            .name("patina-wasapi-out".into())
            .spawn(move || {
                hurry();
                let format = renderer.format();
                let (all, stream) = match open_first(&cfg, format) {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = tell.send(Err(e));
                        return;
                    }
                };
                let device = Arc::new(Mutex::new(stream.device.clone()));
                let _ = tell.send(Ok(device.clone()));
                let mut p = Playing {
                    watch: DefaultWatch::new(&all),
                    all,
                    cfg,
                    stream,
                    renderer,
                    tail: Tail::new(),
                    bytes: Vec::new(),
                    device,
                };
                if let Err(e) = p.run(&stop2) {
                    log::error!("sound output stopped: {e}");
                    *error2.locked() = Some(e);
                }
            })
            .map_err(|e| OutputError::System(e.to_string()))?;
        let device = opened
            .recv()
            .unwrap_or_else(|_| Err(OutputError::System("the sound thread ended".into())))?;
        Ok(Self {
            stop,
            error,
            device,
            thread: Some(thread),
        })
    }
}

impl Output for SharedOutput {
    fn describe(&self) -> String {
        format!("WASAPI {}", self.device.locked().name)
    }
    fn error(&self) -> Option<String> {
        self.error.locked().clone()
    }
    fn device(&self) -> Option<OutputDevice> {
        Some(self.device.locked().clone())
    }
}

impl Drop for SharedOutput {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn open_first(
    cfg: &OutputConfig,
    f: StreamFormat,
) -> Result<(DeviceEnumerator, Stream), OutputError> {
    let all = DeviceEnumerator::new().map_err(|e| failed(&e))?;
    let (device, _) = pick(&all, cfg.device.as_deref())
        .map_err(|e| OutputError::System(format!("no sound device: {e}")))?;
    let stream = Stream::open(device, cfg, f)?;
    Ok((all, stream))
}

fn failed(e: &WasapiError) -> OutputError {
    OutputError::System(format!("WASAPI: {e}"))
}

/// A device being played to.
struct Stream {
    raw: Device,
    client: AudioClient,
    render: AudioRenderClient,
    /// Set by Windows whenever there's room again.
    room: Handle,
    clock: Option<PlayingClock>,
    /// Frames the device's buffer holds.
    buffer: usize,
    /// Frames it has been given since it was last emptied.
    written: u64,
    running: bool,
    device: OutputDevice,
    rate: u32,
}

impl Stream {
    fn open(raw: Device, cfg: &OutputConfig, f: StreamFormat) -> Result<Self, OutputError> {
        let name = raw.get_friendlyname().unwrap_or_else(|_| "device".into());
        let wrong = |e: WasapiError| {
            // Windows converts nearly every rate. For the few it doesn't,
            // the player can.
            if code(&e) == Some(AUDCLNT_E_UNSUPPORTED_FORMAT)
                && let Ok(mix) = raw.get_iaudioclient().and_then(|c| c.get_mixformat())
                && mix.get_samplespersec() != f.rate
            {
                return OutputError::Rate {
                    device: name.clone(),
                    want: f.rate,
                    got: mix.get_samplespersec(),
                };
            }
            failed(&e)
        };
        let mut client = raw.get_iaudioclient().map_err(wrong)?;
        let mode = StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: i64::from(cfg.buffer_ms.clamp(50, 1000)) * 10_000,
        };
        client
            .initialize_client(
                &wave_format(f, 32, 32, SampleType::Float),
                Direction::Render,
                mode,
                None,
            )
            .map_err(wrong)?;
        let room = client.set_get_eventhandle().map_err(|e| failed(&e))?;
        let buffer = client.get_buffer_size().map_err(|e| failed(&e))? as usize;
        let render = client.get_audiorenderclient().map_err(|e| failed(&e))?;
        let id = raw.get_id().map_err(|e| failed(&e))?;
        log::info!("WASAPI: {name}, {} Hz, {buffer} frames", f.rate);
        Ok(Self {
            clock: PlayingClock::of(&client, f.rate),
            raw,
            client,
            render,
            room,
            buffer,
            written: 0,
            running: false,
            device: OutputDevice {
                key: key(&id),
                name,
            },
            rate: f.rate,
        })
    }

    /// Whether it's still plugged in and switched on.
    fn is_there(&self) -> bool {
        matches!(self.raw.get_state(), Ok(DeviceState::Active))
    }

    fn start(&mut self) -> Result<(), WasapiError> {
        if !self.running {
            self.client.start_stream()?;
            self.running = true;
        }
        Ok(())
    }

    /// Stop it and throw away what's still in it.
    fn empty(&mut self) -> Result<(), WasapiError> {
        if self.running {
            self.client.stop_stream()?;
            self.running = false;
        }
        self.client.reset_stream()?;
        self.written = 0;
        Ok(())
    }

    /// When the next frame it's given is heard.
    fn next_heard(&self) -> i64 {
        self.clock
            .as_ref()
            .and_then(|c| c.next_heard(self.written))
            .unwrap_or_else(|| {
                let queued = self.client.get_current_padding().unwrap_or(0);
                heard::now() + heard::ns(f64::from(queued), self.rate)
            })
    }
}

struct Playing {
    all: DeviceEnumerator,
    watch: Option<DefaultWatch>,
    cfg: OutputConfig,
    stream: Stream,
    renderer: Renderer,
    tail: Tail,
    bytes: Vec<u8>,
    /// What the app shows as the device.
    device: Arc<Mutex<OutputDevice>>,
}

impl Playing {
    /// Until it's told to stop, or the device fails.
    fn run(&mut self, stop: &AtomicBool) -> Result<(), String> {
        let mut took = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            if self.default_moved() {
                self.move_on()?;
                took = Instant::now();
            }
            if self.is_idle() {
                // An open stream that runs keeps the computer from going to
                // sleep, silent or not.
                if self.stream.written > 0 {
                    self.stream.empty().map_err(|e| e.to_string())?;
                }
                std::thread::sleep(Duration::from_millis(5));
                took = Instant::now();
                continue;
            }
            if self.stream.written == 0 && !self.has_enough() && took.elapsed() < WARM_UP {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            match self.fill() {
                Ok(0) => {}
                Ok(_) => took = Instant::now(),
                Err(e) => {
                    // Its settings were changed, and it has to be opened
                    // again. Or it's gone.
                    log::info!("the sound device stopped: {e}");
                    self.move_on()?;
                    took = Instant::now();
                    continue;
                }
            }
            if took.elapsed() > STUCK {
                return Err(format!("{} stopped taking sound", self.stream.device.name));
            }
            // Returns an error when it takes too long. The next round finds
            // out why.
            let _ = self.stream.room.wait_for_event(200);
        }
        self.finish();
        Ok(())
    }

    /// Paused, and the last of the fade has been heard.
    fn is_idle(&self) -> bool {
        !self.renderer.is_on()
            && !self.renderer.is_urgent()
            && (self.stream.written == 0 || !self.tail.left(self.stream.buffer))
    }

    /// The song is ready to start, with a twentieth of a second of it there.
    /// Starting with less would play its first moments, then silence, then
    /// the rest. In step with others it's their clock that says when to
    /// start.
    fn has_enough(&self) -> bool {
        self.cfg.in_step
            || self.renderer.is_urgent()
            || self.renderer.has(self.stream.rate as usize / 20)
    }

    /// Fill what room there is, a hundredth of a second at a time. What the
    /// song doesn't have yet is waited for as long as the device has enough
    /// left: the renderer would make it silence. Returns the frames it took.
    fn fill(&mut self) -> Result<usize, WasapiError> {
        let ch = self.renderer.format().channels as usize;
        let block = (self.stream.rate as usize / 100).min(MAX_BLOCK_FRAMES);
        let mut room = self.stream.client.get_available_space_in_frames()? as usize;
        if self.stream.running && room == self.stream.buffer && self.renderer.is_on() {
            log::warn!("the sound device ran dry");
        }
        let mut done = 0;
        while room >= block {
            let left = self.stream.buffer - room;
            let can_wait = left > LOW * block
                && !self.cfg.in_step
                && self.renderer.is_on()
                && !self.renderer.is_urgent();
            if can_wait && !self.renderer.has(block) {
                break;
            }
            let pcm = self.renderer.render(block);
            let frames = pcm.len() / ch;
            if frames == 0 {
                break;
            }
            self.bytes.resize(pcm.len() * Sample::F32.bytes(), 0);
            encode(pcm, Sample::F32, &mut self.bytes);
            self.stream.render.write_to_device(&self.bytes, None)?;
            self.stream.written += frames as u64;
            self.tail.sent(&self.renderer);
            done += frames;
            room -= frames;
        }
        self.stream.start()?;
        if done > 0 {
            self.renderer.heard(self.stream.next_heard());
        }
        Ok(done)
    }

    /// Another device was made the default, and this one plays on whichever
    /// that is.
    fn default_moved(&self) -> bool {
        let changed = self.watch.as_ref().is_some_and(DefaultWatch::changed);
        if !changed {
            return false;
        }
        let Ok((d, picked)) = pick(&self.all, self.cfg.device.as_deref()) else {
            return false;
        };
        let here = d
            .get_id()
            .is_ok_and(|id| self.stream.device.key == key(&id));
        !picked && !here
    }

    /// Go on with the device there should be now.
    fn move_on(&mut self) -> Result<(), String> {
        let gone = || format!("{} was disconnected", self.stream.device.name);
        if !self.stream.is_there() {
            return Err(gone());
        }
        let (d, _) = pick(&self.all, self.cfg.device.as_deref()).map_err(|e| e.to_string())?;
        // The old one first: some devices take one stream at a time.
        let _ = self.stream.empty();
        let f = self.renderer.format();
        let next = Stream::open(d, &self.cfg, f).map_err(|e| e.to_string())?;
        *self.device.locked() = next.device.clone();
        self.stream = next;
        Ok(())
    }

    /// Let the end of a song play out. Anything else is cut off: it's
    /// silence, or nobody wants it any more.
    fn finish(&mut self) {
        if self.stream.running && self.tail.left(self.stream.buffer) {
            let most = heard::ns(self.stream.buffer as f64, self.stream.rate).max(0) as u64;
            let until = Instant::now() + Duration::from_nanos(most) + Duration::from_millis(50);
            while Instant::now() < until
                && self
                    .stream
                    .client
                    .get_current_padding()
                    .is_ok_and(|n| n > 0)
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            // What the buffer had is still on its way through the mixer, and
            // stopping now would cut that off.
            let s = &self.stream;
            let rest = s.clock.as_ref().and_then(|c| c.until_heard(s.written));
            std::thread::sleep(rest.unwrap_or(IN_THE_MIXER).min(MOST_IN_THE_MIXER));
        }
        let _ = self.stream.empty();
    }
}

fn key(id: &str) -> String {
    format!("wasapi:{id}")
}
