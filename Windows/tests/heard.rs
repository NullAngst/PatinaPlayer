//! What comes out of a sound device, recorded from it. Needs one: CI has a
//! virtual sound card for it, and a silent one will do.
#![cfg(windows)]

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use patina_core::audio::output::BitPerfect;
use patina_core::level::{LevelConfig, LevelMode};
use patina_core::{Command, Event, OutputConfig, Player, PlayerConfig, Snapshot};
use wasapi::{
    AudioClient, DeviceEnumerator, Direction, SampleType, StreamMode, WasapiError, WaveFormat,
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
    /// What the default device plays, as floats at 44.1 kHz.
    fn of_the_default() -> Self {
        Self::start(|| {
            let d = DeviceEnumerator::new()?.get_default_device(Direction::Render)?;
            println!("recording {}", d.get_friendlyname()?);
            let mut c = d.get_iaudioclient()?;
            let f = WaveFormat::new(32, 32, SampleType::Float, RATE as usize, 2, None);
            let mode = StreamMode::PollingShared {
                autoconvert: true,
                buffer_duration_hns: 5_000_000,
            };
            // Recording a device that plays is what it plays.
            c.initialize_client(&f, Direction::Capture, mode, None)?;
            Ok(c)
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

    /// The far end of a virtual cable, as 16 bits at 48 kHz.
    fn of_the_cable() -> Result<Self, WasapiError> {
        Self::start(|| {
            let all = DeviceEnumerator::new()?;
            let d = all.get_default_device(Direction::Capture)?;
            let mut c = d.get_iaudioclient()?;
            println!(
                "recording {}, which runs at {:?}",
                d.get_friendlyname()?,
                c.get_mixformat()?
            );
            let f = WaveFormat::new(16, 16, SampleType::Int, 48_000, 2, None);
            let mode = StreamMode::PollingShared {
                autoconvert: true,
                buffer_duration_hns: 5_000_000,
            };
            c.initialize_client(&f, Direction::Capture, mode, None)?;
            Ok(c)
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

fn player(output: OutputConfig) -> Player {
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

/// A tone in three songs, cut where no wave ends.
fn songs(dir: &tempfile::TempDir) -> (Vec<PathBuf>, usize) {
    let whole = wav::tone(HZ, RATE as usize * 6);
    let cuts = [0, 77_777, 173_311, whole.len()];
    let paths = cuts.windows(2).enumerate().map(|(i, c)| {
        let p = dir.path().join(format!("{i}.wav"));
        wav::write(&p, &whole[c[0]..c[1]], RATE);
        p
    });
    (paths.collect(), whole.len())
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
    let (paths, frames) = songs(&dir);
    let silence = Recording::keep_awake();
    std::thread::sleep(Duration::from_millis(500));
    let rec = Recording::of_the_default();
    let snap = play(&p, paths);
    println!("{:?} on {:?}", snap.output, snap.output_device);
    assert!(snap.output.unwrap().starts_with("WASAPI"));
    let heard: Vec<f32> = rec.stop().as_chunks::<8>().0.iter().map(left).collect();
    silence.stop();
    p.send(Command::Quit);

    let loud = |s: &f32| s.abs() > 0.02;
    let first = heard.iter().position(loud).expect("nothing came out");
    let last = heard.iter().rposition(loud).unwrap();
    let tone = &heard[first..=last];
    let seconds = tone.len() as f64 / f64::from(RATE);
    println!("heard {seconds:.3} s of tone");
    // How loud each hundredth of a second is, at both ends.
    let loudest = |t: &[f32]| t.iter().fold(0f32, |m, s| m.max(s.abs()));
    let steps = |t: &[f32]| t.chunks(441).map(loudest).collect::<Vec<_>>();
    println!("it begins {:.2?}", steps(&tone[..4410]));
    println!("and ends {:.2?}", steps(&tone[tone.len() - 4410..]));
    // All of it: the end isn't cut off.
    let off = tone.len() as f64 - frames as f64;
    assert!(off.abs() < 0.02 * f64::from(RATE), "off by {off} frames");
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
    // And never quiet for longer than a wave is near zero.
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
    assert!(gaps.is_empty(), "{gaps:?}");
}

#[test]
#[ignore = "needs a sound device"]
fn bit_perfect_plays_or_says_why_not() {
    let p = player(OutputConfig {
        bit_perfect: BitPerfect::On,
        ..Default::default()
    });
    let dir = tempfile::tempdir().unwrap();
    let snap = play(&p, songs(&dir).0);
    p.send(Command::Quit);
    println!("{:?} / {:?}", snap.exclusive, snap.bit_perfect_refused);
    match (snap.exclusive, snap.bit_perfect_refused) {
        (Some(x), _) => assert!(x.exact),
        (None, Some(why)) => assert!(!why.is_empty()),
        (None, None) => panic!("neither"),
    }
}

/// Every bit of a song comes out of the other end of the cable. Noise, so
/// every bit is busy.
#[test]
#[ignore = "needs a virtual cable"]
fn bit_perfect_is_bit_for_bit() {
    let p = player(OutputConfig {
        bit_perfect: BitPerfect::On,
        ..Default::default()
    });
    let mut seed = 1u32;
    let noise: Vec<i16> = (0..48_000 * 4)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as i16
        })
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let song = dir.path().join("noise.wav");
    wav::write(&song, &noise, 48_000);
    let rec = match Recording::of_the_cable() {
        Ok(r) => r,
        Err(e) => {
            println!("there's no cable to listen to: {e}");
            return;
        }
    };
    let snap = play(&p, vec![song]);
    let heard = rec.stop();
    p.send(Command::Quit);
    println!("{:?} / {:?}", snap.exclusive, snap.bit_perfect_refused);
    let want: Vec<u8> = noise
        .iter()
        .flat_map(|s| [s.to_le_bytes(), s.to_le_bytes()].concat())
        .collect();
    let head = &want[..4096];
    let Some(at) = heard.windows(head.len()).position(|w| w == head) else {
        // Where it's most like the song, and what's different there.
        let pcm: Vec<i64> = heard
            .as_chunks::<4>()
            .0
            .iter()
            .map(|f| i16::from_le_bytes([f[0], f[1]]).into())
            .collect();
        let like = |w: &[i64]| -> i64 {
            let both = w.iter().zip(&noise);
            both.map(|(a, b)| a * i64::from(*b)).sum()
        };
        let best = pcm.windows(1000).enumerate().max_by_key(|(_, w)| like(w));
        let (i, w) = best.unwrap();
        println!("most like it at frame {i} of {}: {}", pcm.len(), like(w));
        let steps = pcm.chunks(4800).map(|c| c.iter().map(|s| s.abs()).max());
        println!("loudness {:?}", steps.collect::<Vec<_>>());
        println!("sent  {:?}", &noise[..24]);
        println!("heard {:?}", &w[..24]);
        panic!("the start of the song isn't in the recording");
    };
    let same = heard[at..].iter().zip(&want).take_while(|(a, b)| a == b);
    let same = same.count();
    println!("{same} of {} bytes the same, in a row", want.len());
    assert_eq!(same, want.len());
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
