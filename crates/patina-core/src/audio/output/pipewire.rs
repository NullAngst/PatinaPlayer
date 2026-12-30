//! Native PipeWire output. The stream runs in RT_PROCESS mode, so the
//! process callback (and so the renderer) runs on PipeWire's data thread,
//! not the thread that set the stream up. The renderer sits in an
//! `Arc<Mutex>` for that: the callback only ever `try_lock`s it, and the
//! setup thread only touches it when startup failed, to hand it back.
//!
//! This path gets as close as PipeWire allows (f32 at the source rate, no
//! software volume on the node), but it is never called bit-perfect. Only
//! the ALSA hw path earns that badge.

use crate::locks::LockExt;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

use pipewire as pw;
use pw::spa;
use pw::spa::pod::Pod;
use pw::spa::sys as spa_sys;

use super::heard;
use super::tail::Tail;
use super::{Output, OutputConfig, OutputError, to_f32};
use crate::audio::StreamFormat;
use crate::audio::render::{MAX_BLOCK_FRAMES, Renderer};

pub struct PwOutput {
    quit: Option<pw::channel::Sender<()>>,
    thread: Option<JoinHandle<()>>,
    error: Arc<Mutex<Option<String>>>,
    target: Option<String>,
    sinks: Arc<Mutex<Sinks>>,
}

/// What the graph says about where sound goes: the default sink (which
/// follows the device you pick in Plasma or GNOME, and so where this
/// stream plays when no device is set), and every sink's description.
#[derive(Debug, Default)]
struct Sinks {
    default: Option<String>,
    names: HashMap<String, String>,
}

/// Startup's answer: ready, or why not.
type StartResult = Result<(), String>;
/// The renderer, shared with the process callback.
type Slot = Arc<Mutex<Option<Renderer>>>;

impl PwOutput {
    pub fn start(cfg: &OutputConfig, renderer: Renderer) -> Result<Self, OutputError> {
        Self::try_start(cfg, renderer).map_err(|(e, _)| e)
    }

    /// Like [`start`](Self::start), but hands the renderer back when the
    /// daemon can't be reached, so the caller can fall back to ALSA.
    #[allow(clippy::result_large_err)] // startup only, never on a hot path
    pub fn try_start(
        cfg: &OutputConfig,
        renderer: Renderer,
    ) -> Result<Self, (OutputError, Renderer)> {
        let (ready_tx, ready_rx) = mpsc::channel::<StartResult>();
        let (quit_tx, quit_rx) = pw::channel::channel::<()>();
        let error = Arc::new(Mutex::new(None));
        let error2 = error.clone();
        let sinks = Arc::new(Mutex::new(Sinks::default()));
        let sinks2 = sinks.clone();
        let cfg2 = cfg.clone();
        let fmt = renderer.format();
        // Kept here too, so a failed start (or a PipeWire thread that
        // died) can hand the renderer back for the ALSA fallback.
        let slot: Slot = Arc::new(Mutex::new(Some(renderer)));
        let slot2 = slot.clone();
        let give_back = |msg: String| {
            let r = slot
                .locked()
                .take()
                .expect("nothing but a failed start takes the renderer");
            Err((OutputError::PipeWire(msg), r))
        };
        let thread = match std::thread::Builder::new()
            .name("patina-pw-main".into())
            .spawn(move || run(cfg2, fmt, slot2, ready_tx, quit_rx, error2, sinks2))
        {
            Ok(t) => t,
            Err(e) => return give_back(format!("can't start its thread: {e}")),
        };

        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                quit: Some(quit_tx),
                thread: Some(thread),
                error,
                target: cfg.device.clone(),
                sinks,
            }),
            Ok(Err(msg)) => {
                let _ = thread.join();
                give_back(msg)
            }
            Err(_) => {
                let _ = thread.join();
                give_back("its thread died during startup".into())
            }
        }
    }
}

fn run(
    cfg: OutputConfig,
    fmt: StreamFormat,
    slot: Slot,
    ready: mpsc::Sender<StartResult>,
    quit: pw::channel::Receiver<()>,
    error: Arc<Mutex<Option<String>>>,
    sinks: Arc<Mutex<Sinks>>,
) {
    pw::init();
    let fail = |msg: String| {
        let _ = ready.send(Err(msg));
    };

    let mainloop = match pw::main_loop::MainLoopRc::new(None) {
        Ok(m) => m,
        Err(e) => return fail(format!("main loop: {e}")),
    };
    let context = match pw::context::ContextRc::new(&mainloop, None) {
        Ok(c) => c,
        Err(e) => return fail(format!("context: {e}")),
    };
    let core = match context.connect_rc(None) {
        Ok(c) => c,
        Err(e) => return fail(format!("can't reach the PipeWire daemon ({e})")),
    };

    // Follow the default sink and the sinks' names, for per-device EQ.
    // Failing here costs only that, never playback.
    let registry = core.get_registry_rc().ok();
    let held: Rc<RefCell<Vec<Box<dyn std::any::Any>>>> = Rc::new(RefCell::new(Vec::new()));
    let _reg_listener = registry.as_ref().map(|reg| {
        let reg2 = reg.clone();
        let held2 = held.clone();
        let sinks_g = sinks.clone();
        reg.add_listener_local()
            .global(move |g| {
                let props = g.props;
                match g.type_ {
                    pw::types::ObjectType::Node => {
                        let Some(p) = props else { return };
                        if p.get("media.class") != Some("Audio/Sink") {
                            return;
                        }
                        if let Some(name) = p.get("node.name") {
                            let desc = p
                                .get("node.description")
                                .or_else(|| p.get("node.nick"))
                                .unwrap_or(name);
                            sinks_g
                                .locked()
                                .names
                                .insert(name.to_string(), desc.to_string());
                        }
                    }
                    pw::types::ObjectType::Metadata => {
                        if props.and_then(|p| p.get("metadata.name")) != Some("default") {
                            return;
                        }
                        let Ok(md) = reg2.bind::<pw::metadata::Metadata, _>(g) else {
                            return;
                        };
                        let sinks_m = sinks_g.clone();
                        let l = md
                            .add_listener_local()
                            .property(move |_subject, key, _type, value| {
                                if key == Some("default.audio.sink") {
                                    sinks_m.locked().default = value.and_then(sink_name);
                                }
                                0
                            })
                            .register();
                        held2.borrow_mut().push(Box::new(l));
                        held2.borrow_mut().push(Box::new(md));
                    }
                    _ => {}
                }
            })
            .register()
    });

    let mut props = pw::properties::PropertiesBox::new();
    props.insert(*pw::keys::MEDIA_TYPE, "Audio");
    props.insert(*pw::keys::MEDIA_CATEGORY, "Playback");
    props.insert(*pw::keys::MEDIA_ROLE, "Music");
    props.insert(*pw::keys::APP_NAME, "PatinaPlayer");
    props.insert(*pw::keys::APP_ID, "patinaplayer");
    props.insert(*pw::keys::NODE_NAME, "patinaplayer");
    props.insert(*pw::keys::AUDIO_CHANNELS, fmt.channels.to_string());
    let latency_frames = (cfg.buffer_ms.clamp(50, 1000) as u64 * fmt.rate as u64 / 1000).max(64);
    props.insert(
        *pw::keys::NODE_LATENCY,
        format!("{latency_frames}/{}", fmt.rate),
    );
    // Ask the graph to run at our rate. Whether it does depends on
    // default.clock.allowed-rates in the user's PipeWire config.
    props.insert("node.rate", format!("1/{}", fmt.rate));
    if let Some(t) = &cfg.device {
        // PW_KEY_TARGET_OBJECT, spelled out since the constant is gated
        // behind newer PipeWire versions than the oldest build target.
        props.insert("target.object", t.as_str());
    }

    let stream = match pw::stream::StreamBox::new(&core, "PatinaPlayer", props) {
        Ok(s) => s,
        Err(e) => return fail(format!("stream: {e}")),
    };

    let ch = fmt.channels as usize;
    let stride = std::mem::size_of::<f32>() * ch;
    let slot_rt = slot.clone();
    let in_step = cfg.in_step;
    let error_cb = error.clone();
    let tail = Arc::new(Tail::new());
    let tail_rt = tail.clone();
    let closing = Arc::new(AtomicBool::new(false));
    let closing_rt = closing.clone();
    let played_out = mainloop.clone();
    let listener = stream
        .add_local_listener_with_user_data(())
        .state_changed(move |_, _, old, new| {
            use pw::stream::StreamState::{Error, Unconnected};
            let msg = match (old, new) {
                (_, Error(msg)) => msg,
                // The daemon went away (restarted, or crashed), and this
                // stream isn't coming back. Closing it ends up here too,
                // when nobody asks for the error any more.
                (Unconnected, _) => return,
                (_, Unconnected) => "PipeWire closed the stream".into(),
                _ => return,
            };
            log::info!("PipeWire stream: {msg}");
            *error_cb.locked() = Some(msg);
        })
        .drained(move |_, _| played_out.quit())
        .process(move |stream, _| {
            if closing_rt.load(Ordering::Acquire) {
                return;
            }
            // Before this block goes in the queue: when its first frame is
            // heard.
            let when = in_step.then(|| comes_out(stream, fmt.rate)).flatten();
            let Some(mut buffer) = stream.dequeue_buffer() else {
                return;
            };
            let asked = buffer.requested() as usize;
            let datas = buffer.datas_mut();
            let data = &mut datas[0];
            let mut written = 0usize;
            if let Some(slice) = data.data() {
                let cap = slice.len() / stride;
                // Fill up to our latency target. If the graph quantum is
                // smaller, the stream queues the rest, which costs latency,
                // not samples. In step, that's only as much as this cycle
                // takes: what's queued starts anywhere in a cycle, and
                // nothing says where.
                let want = match asked {
                    1.. if in_step => cap.min(asked),
                    _ => cap.min(latency_frames as usize),
                };
                // Never waits: only a failed start takes the lock, and by
                // then nothing calls this.
                let mut guard = slot_rt.try_locked();
                if let Some(r) = guard.as_mut().and_then(|g| g.as_mut()) {
                    while written < want {
                        let n = (want - written).min(MAX_BLOCK_FRAMES);
                        let block = r.render(n);
                        let base = written * stride;
                        for (i, s) in block.iter().enumerate() {
                            let off = base + i * 4;
                            slice[off..off + 4].copy_from_slice(&to_f32(*s).to_le_bytes());
                        }
                        written += block.len() / ch;
                        tail_rt.sent(r);
                    }
                    if let Some(when) = when {
                        r.heard(when + heard::ns(written as f64, fmt.rate));
                    }
                }
            }
            let chunk = data.chunk_mut();
            *chunk.offset_mut() = 0;
            *chunk.stride_mut() = stride as i32;
            *chunk.size_mut() = (stride * written) as u32;
        })
        .register();
    let _listener = match listener {
        Ok(l) => l,
        Err(e) => return fail(format!("listener: {e}")),
    };

    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(spa::param::audio::AudioFormat::F32LE);
    info.set_rate(fmt.rate);
    info.set_channels(fmt.channels as u32);
    info.set_position(positions(fmt.mask, fmt.channels));
    let pod_bytes: Vec<u8> = match spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(spa::pod::Object {
            type_: spa_sys::SPA_TYPE_OBJECT_Format,
            id: spa_sys::SPA_PARAM_EnumFormat,
            properties: info.into(),
        }),
    ) {
        Ok(v) => v.0.into_inner(),
        Err(e) => return fail(format!("format pod: {e:?}")),
    };
    let Some(pod) = Pod::from_bytes(&pod_bytes) else {
        return fail("format pod".into());
    };
    let mut params = [pod];

    if let Err(e) = stream.connect(
        spa::utils::Direction::Output,
        None,
        pw::stream::StreamFlags::AUTOCONNECT
            | pw::stream::StreamFlags::MAP_BUFFERS
            | pw::stream::StreamFlags::RT_PROCESS,
        &mut params,
    ) {
        return fail(format!("connect: {e}"));
    }

    let ml = mainloop.clone();
    let _quit = quit.attach(mainloop.loop_(), move |()| ml.quit());
    let _ = ready.send(Ok(()));
    mainloop.run();
    if tail.left(latency_frames as usize) && error.locked().is_none() {
        // The end of the last song, or of the one before a change of rate,
        // is still queued. The graph says when it has played, and a graph
        // that doesn't isn't waited for.
        closing.store(true, Ordering::Release);
        let ml = mainloop.clone();
        let limit = mainloop.loop_().add_timer(move |_| ml.quit());
        let most = Duration::from_millis(cfg.buffer_ms.clamp(50, 1000) as u64 + 100);
        let timed = limit.update_timer(Some(most), None).into_result().is_ok();
        if timed && stream.flush(true).is_ok() {
            mainloop.run();
        }
    }
    let _ = stream.disconnect();
}

/// When the first frame of a buffer queued now is heard: what's on its way
/// already comes first, then the way through the graph to the device.
fn comes_out(stream: &pw::stream::Stream, rate: u32) -> Option<i64> {
    let t = stream.time().ok()?;
    let tick = t.rate();
    if t.now() == 0 || tick.denom == 0 {
        // It hasn't run yet.
        return None;
    }
    let graph = t.delay() as f64 * f64::from(tick.num) * 1e9 / f64::from(tick.denom);
    Some(heard::from_monotonic(t.now()) + graph as i64 + heard::ns(t.buffered() as f64, rate))
}

/// The sink name out of a metadata value like `{ "name": "alsa_output..." }`.
fn sink_name(v: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(v)
        .ok()?
        .get("name")?
        .as_str()
        .map(str::to_string)
}

/// FFmpeg AV_CH_* bit order mapped to SPA channel positions.
fn positions(mask: u64, channels: u16) -> [u32; spa::param::audio::MAX_CHANNELS] {
    const MAP: [u32; 18] = [
        spa_sys::SPA_AUDIO_CHANNEL_FL,
        spa_sys::SPA_AUDIO_CHANNEL_FR,
        spa_sys::SPA_AUDIO_CHANNEL_FC,
        spa_sys::SPA_AUDIO_CHANNEL_LFE,
        spa_sys::SPA_AUDIO_CHANNEL_RL,
        spa_sys::SPA_AUDIO_CHANNEL_RR,
        spa_sys::SPA_AUDIO_CHANNEL_FLC,
        spa_sys::SPA_AUDIO_CHANNEL_FRC,
        spa_sys::SPA_AUDIO_CHANNEL_RC,
        spa_sys::SPA_AUDIO_CHANNEL_SL,
        spa_sys::SPA_AUDIO_CHANNEL_SR,
        spa_sys::SPA_AUDIO_CHANNEL_TC,
        spa_sys::SPA_AUDIO_CHANNEL_TFL,
        spa_sys::SPA_AUDIO_CHANNEL_TFC,
        spa_sys::SPA_AUDIO_CHANNEL_TFR,
        spa_sys::SPA_AUDIO_CHANNEL_TRL,
        spa_sys::SPA_AUDIO_CHANNEL_TRC,
        spa_sys::SPA_AUDIO_CHANNEL_TRR,
    ];
    let mut pos = [0u32; spa::param::audio::MAX_CHANNELS];
    if channels == 1 {
        pos[0] = spa_sys::SPA_AUDIO_CHANNEL_MONO;
        return pos;
    }
    let mut i = 0;
    for (bit, p) in MAP.iter().enumerate() {
        if i >= channels as usize {
            break;
        }
        if mask & (1 << bit) != 0 {
            pos[i] = *p;
            i += 1;
        }
    }
    // Anything unmapped gets an auxiliary position rather than a wrong one.
    for (k, slot) in pos.iter_mut().enumerate().take(channels as usize).skip(i) {
        *slot = spa_sys::SPA_AUDIO_CHANNEL_AUX0 + k as u32;
    }
    pos
}

impl Output for PwOutput {
    fn describe(&self) -> String {
        // The sink's own description once the graph has said it.
        match &self.target {
            Some(t) => {
                let s = self.sinks.locked();
                format!("PipeWire {}", s.names.get(t).unwrap_or(t))
            }
            None => "PipeWire".into(),
        }
    }
    fn error(&self) -> Option<String> {
        self.error.locked().clone()
    }
    fn device(&self) -> Option<crate::eq::OutputDevice> {
        let s = self.sinks.locked();
        let key = self.target.clone().or_else(|| s.default.clone())?;
        let name = s.names.get(&key).cloned().unwrap_or_else(|| key.clone());
        Some(crate::eq::OutputDevice { key, name })
    }
}

impl Drop for PwOutput {
    fn drop(&mut self) {
        if let Some(q) = self.quit.take() {
            let _ = q.send(());
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Every PipeWire sink: (node name, description), in the order the graph
/// lists them. Asks the daemon and waits for its answer, a few ms; gives
/// up after two seconds.
pub fn list_sinks() -> Result<Vec<(String, String)>, String> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("patina-pw-list".into())
        .spawn(move || {
            let _ = tx.send(list_sinks_here());
        })
        .map_err(|e| e.to_string())?;
    rx.recv_timeout(std::time::Duration::from_secs(2))
        .map_err(|_| "PipeWire didn't answer".to_string())?
}

fn list_sinks_here() -> Result<Vec<(String, String)>, String> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None).map_err(|e| e.to_string())?;
    let context = pw::context::ContextRc::new(&mainloop, None).map_err(|e| e.to_string())?;
    let core = context.connect_rc(None).map_err(|e| e.to_string())?;
    let registry = core.get_registry_rc().map_err(|e| e.to_string())?;
    let found: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let found2 = found.clone();
    let _reg = registry
        .add_listener_local()
        .global(move |g| {
            if g.type_ != pw::types::ObjectType::Node {
                return;
            }
            let Some(p) = g.props else { return };
            if p.get("media.class") != Some("Audio/Sink") {
                return;
            }
            if let Some(name) = p.get("node.name") {
                let desc = p
                    .get("node.description")
                    .or_else(|| p.get("node.nick"))
                    .unwrap_or(name);
                found2
                    .borrow_mut()
                    .push((name.to_string(), desc.to_string()));
            }
        })
        .register();
    // Every global has been announced once the daemon answers a sync
    // sent after the registry was bound.
    let pending = core.sync(0).map_err(|e| e.to_string())?;
    let ml = mainloop.clone();
    let _core_l = core
        .add_listener_local()
        .done(move |id, seq| {
            if id == pw::core::PW_ID_CORE && seq == pending {
                ml.quit();
            }
        })
        .register();
    mainloop.run();
    let v = found.borrow().clone();
    Ok(v)
}
