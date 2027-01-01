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
use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

mod wav;

const RATE: u32 = 44_100;
const HZ: f64 = 441.0;

/// Records the left side of what the default device plays, until it's told
/// to stop.
struct Recording {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<Vec<f32>>,
}

impl Recording {
    fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let (ready, is_ready) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let d = DeviceEnumerator::new()
                .unwrap()
                .get_default_device(Direction::Render)
                .unwrap();
            println!("recording {}", d.get_friendlyname().unwrap());
            let mut c = d.get_iaudioclient().unwrap();
            let format = WaveFormat::new(32, 32, SampleType::Float, RATE as usize, 2, None);
            let mode = StreamMode::PollingShared {
                autoconvert: true,
                buffer_duration_hns: 5_000_000,
            };
            // Recording a device that plays is what it plays.
            c.initialize_client(&format, Direction::Capture, mode, None)
                .unwrap();
            let get = c.get_audiocaptureclient().unwrap();
            c.start_stream().unwrap();
            ready.send(()).unwrap();
            let mut bytes = VecDeque::new();
            while !stop2.load(Ordering::Relaxed) {
                while get.get_next_packet_size().unwrap().is_some_and(|n| n > 0) {
                    get.read_from_device_to_deque(&mut bytes).unwrap();
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let bytes: Vec<u8> = bytes.into();
            let left = bytes.as_chunks::<8>().0.iter();
            left.map(|f| f32::from_le_bytes([f[0], f[1], f[2], f[3]]))
                .collect()
        });
        is_ready.recv().unwrap();
        Self { stop, thread }
    }

    fn stop(self) -> Vec<f32> {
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
    let rec = Recording::start();
    let snap = play(&p, paths);
    println!("{:?} on {:?}", snap.output, snap.output_device);
    assert!(snap.output.unwrap().starts_with("WASAPI"));
    let heard = rec.stop();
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
    let (mut run, mut worst) = (0, 0);
    for s in tone {
        run = if loud(s) { 0 } else { run + 1 };
        worst = worst.max(run);
    }
    assert!(worst < RATE as usize / 1000, "a gap of {worst} frames");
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
