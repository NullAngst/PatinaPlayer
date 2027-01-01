//! What comes out of a sound device, recorded from it. Needs one: CI has a
//! virtual sound card for it, and a silent one will do.
#![cfg(windows)]

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use patina_core::audio::output::BitPerfect;
use patina_core::level::{LevelConfig, LevelMode};
use patina_core::{Command, Event, OutputConfig, Player, PlayerConfig, Snapshot};
use wasapi::{
    AudioClient, Device, DeviceEnumerator, Direction, SampleType, StreamMode, WasapiError,
    WaveFormat,
};

mod wav;

const RATE: u32 = 44_100;
const HZ: f64 = 441.0;

/// What a device sends out, until it's told to stop.
struct Recording {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<Vec<u8>>,
}

impl Recording {
    /// What the default device plays.
    fn of_the_default() -> Self {
        Self::start(|| {
            let d = DeviceEnumerator::new()?.get_default_device(Direction::Render)?;
            // Recording a device that plays is what it plays.
            listen(&d)
        })
        .unwrap()
    }

    /// Silence on the default device for as long as this is kept. It doesn't
    /// run otherwise until a song starts, and its first moments are its own.
    fn keep_awake() -> Self {
        Self::run(|stop| {
            let d = DeviceEnumerator::new()?.get_default_device(Direction::Render)?;
            let mut c = d.get_iaudioclient()?;
            let f = c.get_mixformat()?;
            let mode = StreamMode::PollingShared {
                autoconvert: true,
                buffer_duration_hns: 2_000_000,
            };
            c.initialize_client(&f, Direction::Render, mode, None)?;
            let out = c.get_audiorenderclient()?;
            let frame = f.get_blockalign() as usize;
            c.start_stream()?;
            while !stop.load(Ordering::Relaxed) {
                let room = c.get_available_space_in_frames()? as usize;
                out.write_to_device(&vec![0; room * frame], None)?;
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(Vec::new())
        })
    }

    fn run(go: impl FnOnce(&AtomicBool) -> Result<Vec<u8>, WasapiError> + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let thread = std::thread::spawn(move || go(&stop2).unwrap());
        Self { stop, thread }
    }

    /// The far end of a virtual cable.
    fn of_the_cable() -> Result<Self, WasapiError> {
        Self::start(|| {
            let d = DeviceEnumerator::new()?.get_default_device(Direction::Capture)?;
            listen(&d)
        })
    }

    fn start(
        open: impl FnOnce() -> Result<AudioClient, WasapiError> + Send + 'static,
    ) -> Result<Self, WasapiError> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let (ready, is_ready) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let c = match open() {
                Ok(c) => c,
                Err(e) => {
                    ready.send(Err(e)).unwrap();
                    return Vec::new();
                }
            };
            let get = c.get_audiocaptureclient().unwrap();
            c.start_stream().unwrap();
            ready.send(Ok(())).unwrap();
            let mut bytes = VecDeque::new();
            while !stop2.load(Ordering::Relaxed) {
                while c.get_current_padding().unwrap() > 0 {
                    get.read_from_device_to_deque(&mut bytes).unwrap();
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            bytes.into()
        });
        is_ready.recv().unwrap()?;
        Ok(Self { stop, thread })
    }

    fn stop(self) -> Vec<u8> {
        std::thread::sleep(Duration::from_millis(500));
        self.stop.store(true, Ordering::Relaxed);
        self.thread.join().unwrap()
    }
}

/// What comes out of it, as floats at 44.1 kHz.
fn listen(d: &Device) -> Result<AudioClient, WasapiError> {
    println!("recording {}", d.get_friendlyname()?);
    let mut c = d.get_iaudioclient()?;
    let f = WaveFormat::new(32, 32, SampleType::Float, RATE as usize, 2, None);
    let mode = StreamMode::PollingShared {
        autoconvert: true,
        buffer_duration_hns: 5_000_000,
    };
    c.initialize_client(&f, Direction::Capture, mode, None)?;
    Ok(c)
}

/// What the app logged as wrong.
static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

struct Listener;

impl log::Log for Listener {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            println!("log: {}", r.args());
            SAID.lock().unwrap().push(r.args().to_string());
        }
    }
    fn flush(&self) {}
}

fn player(output: OutputConfig) -> Player {
    if log::set_logger(&Listener).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
    SAID.lock().unwrap().clear();
    patina_windows::start_with_windows();
    Player::spawn(PlayerConfig {
        output,
        volume: 1.0,
        fade_ms: 0,
        leveling: LevelConfig {
            mode: LevelMode::Off,
            ..Default::default()
        },
        ..Default::default()
    })
}

/// The left side of a frame.
fn left(f: &[u8; 8]) -> f32 {
    f32::from_le_bytes([f[0], f[1], f[2], f[3]])
}

const FRAMES: usize = RATE as usize * 6;
/// Where the tone is cut into songs: in the middle of a wave.
const CUTS: [usize; 2] = [77_777, 173_311];

/// A tone in three songs.
fn songs(dir: &tempfile::TempDir) -> Vec<PathBuf> {
    let whole = wav::tone(HZ, FRAMES);
    let cuts = [0, CUTS[0], CUTS[1], FRAMES];
    let paths = cuts.windows(2).enumerate().map(|(i, c)| {
        let p = dir.path().join(format!("{i}.wav"));
        wav::write(&p, &whole[c[0]..c[1]], RATE);
        p
    });
    paths.collect()
}

/// Play to the end. What it was doing halfway comes back.
fn play(p: &Player, paths: Vec<PathBuf>) -> Snapshot {
    p.send(Command::SetQueue { paths, start: 0 });
    let start = Instant::now();
    let mut halfway = None;
    loop {
        match p.events().recv_timeout(Duration::from_millis(100)) {
            Ok(Event::Finished) => break,
            // Bit-perfect being refused is one, and it plays on.
            Ok(Event::Error(e)) => println!("it says: {e}"),
            _ => {}
        }
        if halfway.is_none() && start.elapsed() > Duration::from_secs(3) {
            halfway = Some(p.snapshot());
        }
        assert!(start.elapsed() < Duration::from_secs(30), "never finished");
    }
    let took = start.elapsed().as_secs_f64();
    println!("six seconds took {took:.2}");
    halfway.expect("it finished too soon")
}

#[test]
#[ignore = "needs a sound device"]
fn three_songs_come_out_as_one_whole_tone() {
    let p = player(OutputConfig::default());
    let dir = tempfile::tempdir().unwrap();
    let silence = Recording::keep_awake();
    std::thread::sleep(Duration::from_millis(500));
    let rec = Recording::of_the_default();
    let snap = play(&p, songs(&dir));
    println!("{:?} on {:?}", snap.output, snap.output_device);
    assert!(snap.output.unwrap().starts_with("WASAPI"));
    let heard = rec.stop();
    silence.stop();
    p.send(Command::Quit);
    check(&heard, false);
}

/// It's the tone, in one piece. What goes through the cable is `lossy`: it
/// keeps the last of it, a sixth of a second, until something else plays.
fn check(heard: &[u8], lossy: bool) {
    let most_lost = if lossy { 11_025.0 } else { 882.0 };
    let heard: Vec<f32> = heard.as_chunks::<8>().0.iter().map(left).collect();
    let loud = |s: &f32| s.abs() > 0.02;
    let mut first = heard.iter().position(loud).expect("nothing came out");
    // The cable starts with a click now and then: a few frames of what went
    // through it before, then nothing. The song has to start from its own
    // beginning after that, or the click was a piece of it.
    let soon = &heard[first..][..220];
    if !soon[20..].iter().any(loud) {
        println!("a click first: {:.2?}", &soon[..20]);
        first += 220;
        first += heard[first..].iter().position(loud).expect("only a click");
        println!("then {:.2?}", &heard[first..][..20]);
        assert!(heard[first].abs() < 0.1, "the song goes on in the middle");
    }
    let mut last = heard.iter().rposition(loud).unwrap();
    // And it ends with one.
    let before = &heard[last - 220..last - 20];
    if !before.iter().any(loud) {
        println!("a click last: {:.2?}", &heard[last - 20..=last]);
        last -= 220;
        last = heard[..last].iter().rposition(loud).unwrap();
    }
    let tone = &heard[first..=last];
    let seconds = tone.len() as f64 / f64::from(RATE);
    println!("heard {seconds:.3} s of tone");
    // How loud each hundredth of a second is, at both ends.
    let loudest = |t: &[f32]| t.iter().fold(0f32, |m, s| m.max(s.abs()));
    let steps = |t: &[f32]| t.chunks(441).map(loudest).collect::<Vec<_>>();
    println!("it begins {:.2?}", steps(&tone[..4410]));
    println!("and ends {:.2?}", steps(&tone[tone.len() - 4410..]));
    // Never quiet for longer than a wave is near zero.
    let mut gaps = Vec::new();
    let mut run = 0;
    for (i, s) in tone.iter().enumerate() {
        if loud(s) {
            if run >= RATE as usize / 1000 {
                gaps.push((i - run, run));
            }
            run = 0;
        } else {
            run += 1;
        }
    }
    println!("gaps, as where and how long in frames: {gaps:?}");
    // The machines this runs on stall now and then, with nobody at fault for
    // a hole. What the app can be blamed for is a device that ran dry, a
    // hole where songs meet, counted from the end, and music that's missing.
    let said = SAID.lock().unwrap().clone();
    assert!(!said.iter().any(|l| l.contains("ran dry")), "{said:?}");
    for cut in CUTS {
        let join = tone.len().saturating_sub(FRAMES - cut);
        let near = |(at, n): &&(usize, usize)| at + n + 220 > join && *at < join + 220;
        let hole = gaps.iter().find(near);
        // With some of it lost there's no telling where they met.
        assert!(hole.is_none() || lossy, "a gap where songs meet: {hole:?}");
    }
    let held: usize = gaps.iter().map(|g| g.1).sum();
    let seconds = (tone.len() - held) as f64 / f64::from(RATE);
    // At its own pitch. A wave counts once it has been well below zero and
    // well above it: right at zero a little noise crosses it many times.
    let (mut waves, mut low) = (0, false);
    for s in tone {
        if *s < -0.1 {
            low = true;
        } else if *s > 0.1 && low {
            low = false;
            waves += 1;
        }
    }
    let hz = f64::from(waves) / seconds;
    assert!((hz - HZ).abs() < 2.0, "{hz} Hz");
    let off = (tone.len() - held) as f64 - FRAMES as f64;
    println!("off by {off} frames, without the gaps");
    assert!(off < 882.0 && off > -most_lost, "off by {off} frames");
}

#[test]
#[ignore = "needs a sound device"]
fn bit_perfect_plays_or_says_why_not() {
    let p = player(OutputConfig {
        bit_perfect: BitPerfect::On,
        ..Default::default()
    });
    let dir = tempfile::tempdir().unwrap();
    let snap = play(&p, songs(&dir));
    p.send(Command::Quit);
    println!("{:?} / {:?}", snap.exclusive, snap.bit_perfect_refused);
    match (snap.exclusive, snap.bit_perfect_refused) {
        (Some(x), _) => assert!(x.exact),
        (None, Some(why)) => assert!(!why.is_empty()),
        (None, None) => panic!("neither"),
    }
}

/// The same past Windows' mixer. The cable changes the rate on the way
/// through, so its bits can't be compared.
#[test]
#[ignore = "needs a virtual cable"]
fn three_songs_come_out_as_one_when_bit_perfect() {
    let p = player(OutputConfig {
        bit_perfect: BitPerfect::On,
        ..Default::default()
    });
    let dir = tempfile::tempdir().unwrap();
    let rec = match Recording::of_the_cable() {
        Ok(r) => r,
        Err(e) => {
            println!("there's no cable to listen to: {e}");
            return;
        }
    };
    // What the cable still has from before comes out first.
    Recording::keep_awake().stop();
    let snap = play(&p, songs(&dir));
    let heard = rec.stop();
    p.send(Command::Quit);
    println!("{:?} / {:?}", snap.exclusive, snap.bit_perfect_refused);
    assert!(snap.exclusive.is_some_and(|x| x.exact));
    check(&heard, true);
}

/// Paused, it lets the device go quiet, and goes on where it was.
#[test]
#[ignore = "needs a sound device"]
fn a_pause_keeps_its_place() {
    let p = player(OutputConfig::default());
    let dir = tempfile::tempdir().unwrap();
    let song = dir.path().join("long.wav");
    wav::write(&song, &wav::tone(HZ, RATE as usize * 6), RATE);
    p.send(Command::SetQueue {
        paths: vec![song],
        start: 0,
    });
    std::thread::sleep(Duration::from_millis(1500));
    p.send(Command::Pause);
    std::thread::sleep(Duration::from_millis(700));
    let at = p.snapshot().position;
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(p.snapshot().position, at);
    p.send(Command::Play);
    std::thread::sleep(Duration::from_millis(1000));
    let snap = p.snapshot();
    p.send(Command::Quit);
    println!(
        "paused at {at:?}, and a second later at {:?}",
        snap.position
    );
    assert_eq!(snap.last_error, None);
    let on = snap.position.saturating_sub(at);
    assert!(on > Duration::from_millis(600) && on < Duration::from_millis(1400));
}
