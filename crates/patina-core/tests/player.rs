//! Player behavior in real time, with the null output pacing itself like a
//! sound card. Needs the `ffmpeg` command on PATH.

use std::path::PathBuf;
use std::process::Command as Proc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use patina_core::audio::output::Output;
use patina_core::audio::output::null::NullOutput;
use patina_core::player::{Hooks, OutputFactory, Snapshot};
use patina_core::{Backend, Command, Event, OutputConfig, Player, PlayerConfig, TrackInfo};

fn tone(dir: &std::path::Path, name: &str, secs: f32) -> PathBuf {
    let p = dir.join(name);
    let st = Proc::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
        ])
        .arg(format!("sine=f=440:r=44100:d={secs}"))
        .arg(&p)
        .status()
        .expect("ffmpeg must be installed");
    assert!(st.success());
    p
}

fn player(played: Arc<Mutex<Vec<PathBuf>>>) -> Player {
    Player::spawn_with(
        PlayerConfig {
            output: OutputConfig {
                backend: Backend::Null,
                ..Default::default()
            },
            fade_ms: 10,
            ..Default::default()
        },
        Hooks {
            played: Some(Box::new(move |t: &TrackInfo| {
                played.lock().unwrap().push(t.path.clone())
            })),
            ..Default::default()
        },
    )
}

fn wait(p: &Player, secs: u64, mut f: impl FnMut(&Event) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline {
        if let Ok(e) = p.events().recv_timeout(Duration::from_millis(50))
            && f(&e)
        {
            return;
        }
    }
    panic!("timed out");
}

#[test]
fn listening_counts_each_track_once() {
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 1.5);
    let b = tone(dir.path(), "b.flac", 1.5);
    let played = Arc::new(Mutex::new(Vec::new()));
    let p = player(played.clone());
    p.send(Command::SetQueue {
        paths: vec![a.clone(), b.clone()],
        start: 0,
    });
    wait(&p, 10, |e| matches!(e, Event::Finished));
    assert_eq!(*played.lock().unwrap(), vec![a, b]);
    p.send(Command::Quit);
}

#[test]
fn removing_the_playing_track_moves_on() {
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 5.0);
    let b = tone(dir.path(), "b.flac", 5.0);
    let p = player(Arc::new(Mutex::new(Vec::new())));
    p.send(Command::SetQueue {
        paths: vec![a, b.clone()],
        start: 0,
    });
    wait(&p, 5, |e| matches!(e, Event::TrackChanged(Some(_))));
    let first = p.snapshot().current;
    let first = first.or_else(|| p.queue().first()).unwrap();
    p.send(Command::RemoveEntry(first));
    wait(
        &p,
        5,
        |e| matches!(e, Event::TrackChanged(Some(id)) if *id != first),
    );
    std::thread::sleep(Duration::from_millis(100));
    let snap = p.snapshot();
    assert_eq!(snap.track.unwrap().path, b);
    assert_eq!(p.queue().len(), 1);
    p.send(Command::Quit);
}

#[test]
fn clearing_the_queue_lets_the_song_finish_then_shows_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 1.5);
    let b = tone(dir.path(), "b.flac", 1.5);
    let c = tone(dir.path(), "c.flac", 1.5);
    let played = Arc::new(Mutex::new(Vec::new()));
    let p = player(played.clone());
    p.send(Command::SetQueue {
        paths: vec![a.clone(), b, c],
        start: 0,
    });
    wait(&p, 5, |e| matches!(e, Event::TrackChanged(Some(_))));
    std::thread::sleep(Duration::from_millis(300));
    p.send(Command::ClearQueue);
    std::thread::sleep(Duration::from_millis(200));
    // What was coming up is gone; the song playing isn't, and still plays.
    assert_eq!(p.queue().len(), 1);
    let s = p.snapshot();
    assert_eq!(s.state, patina_core::PlayState::Playing);
    assert_eq!(s.track.as_ref().map(|t| t.path.clone()), Some(a.clone()));
    wait(&p, 10, |e| matches!(e, Event::Finished));
    std::thread::sleep(Duration::from_millis(100));
    // It played out, nothing followed, and nothing shows.
    assert_eq!(*played.lock().unwrap(), vec![a]);
    assert!(p.queue().is_empty());
    let s = p.snapshot();
    assert!(s.track.is_none(), "still showing {:?}", s.track);
    assert!(s.current.is_none());
    p.send(Command::Quit);
}

#[test]
fn clearing_a_stopped_queue_shows_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 1.0);
    let p = player(Arc::new(Mutex::new(Vec::new())));
    p.send(Command::SetQueue {
        paths: vec![a],
        start: 0,
    });
    wait(&p, 5, |e| matches!(e, Event::TrackChanged(Some(_))));
    p.send(Command::Stop);
    std::thread::sleep(Duration::from_millis(200));
    assert!(p.snapshot().track.is_some(), "a stopped song still shows");
    p.send(Command::ClearQueue);
    std::thread::sleep(Duration::from_millis(200));
    assert!(p.queue().is_empty());
    assert!(p.snapshot().track.is_none());
    p.send(Command::Quit);
}

#[test]
fn clearing_near_the_end_drops_a_song_already_lined_up() {
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 1.5);
    let b = tone(dir.path(), "b.flac", 1.5);
    let played = Arc::new(Mutex::new(Vec::new()));
    let p = player(played.clone());
    p.send(Command::SetQueue {
        paths: vec![a.clone(), b],
        start: 0,
    });
    wait(&p, 5, |e| matches!(e, Event::TrackChanged(Some(_))));
    // By now the decoder is well into the next song.
    std::thread::sleep(Duration::from_millis(1250));
    p.send(Command::ClearQueue);
    wait(&p, 10, |e| matches!(e, Event::Finished));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(*played.lock().unwrap(), vec![a]);
    assert!(p.queue().is_empty());
    assert!(p.snapshot().track.is_none());
    p.send(Command::Quit);
}

#[test]
fn sleep_timer_pauses_on_time_and_plays_again_after() {
    use patina_core::player::PlayState;
    use patina_core::sleep::SleepTimer;
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 30.0);
    let p = player(Arc::new(Mutex::new(Vec::new())));
    p.send(Command::SetQueue {
        paths: vec![a],
        start: 0,
    });
    wait(&p, 10, |e| {
        matches!(e, Event::StateChanged(PlayState::Playing))
    });
    let set = Instant::now();
    p.send(Command::SetSleep(Some(SleepTimer::after(
        Duration::from_millis(1500),
    ))));
    std::thread::sleep(Duration::from_millis(300));
    assert!(p.snapshot().sleep.is_some(), "the snapshot shows the timer");
    wait(&p, 10, |e| matches!(e, Event::SleepEnded));
    let took = set.elapsed();
    assert!(
        took >= Duration::from_millis(1400) && took < Duration::from_millis(2500),
        "paused after {took:?}"
    );
    std::thread::sleep(Duration::from_millis(200));
    let s = p.snapshot();
    assert_eq!(s.state, PlayState::Paused);
    assert!(s.sleep.is_none(), "the timer is gone once it's done");
    // And play works again, with nothing left to stop it.
    let at = s.position;
    p.send(Command::Play);
    std::thread::sleep(Duration::from_millis(800));
    let s = p.snapshot();
    assert_eq!(s.state, PlayState::Playing);
    assert!(s.position > at, "playing on from where it paused");
    p.send(Command::Quit);
}

#[test]
fn sleep_timer_end_of_song_stops_before_the_next_one() {
    use patina_core::player::PlayState;
    use patina_core::sleep::SleepTimer;
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 2.0);
    let b = tone(dir.path(), "b.flac", 2.0);
    let p = player(Arc::new(Mutex::new(Vec::new())));
    p.send(Command::SetQueue {
        paths: vec![a, b],
        start: 0,
    });
    // The first song's own change of track, so only a later one counts.
    let mut first = None;
    wait(&p, 10, |e| match e {
        Event::TrackChanged(Some(id)) => {
            first = Some(*id);
            true
        }
        _ => false,
    });
    p.send(Command::SetSleep(Some(SleepTimer::EndOfSong)));
    let mut changed = false;
    wait(&p, 10, |e| {
        if matches!(e, Event::TrackChanged(Some(_))) {
            changed = true;
        }
        matches!(e, Event::SleepEnded)
    });
    assert!(!changed, "the next song never started");
    std::thread::sleep(Duration::from_millis(200));
    let s = p.snapshot();
    assert_eq!(s.state, PlayState::Paused);
    assert_eq!(s.current, first, "still on the first song");
    let left = s.duration.unwrap().saturating_sub(s.position);
    assert!(
        left < Duration::from_millis(300),
        "{left:?} left of the song"
    );
    p.send(Command::Quit);
}

#[test]
fn sleep_timer_running_out_while_paused_does_nothing() {
    use patina_core::player::PlayState;
    use patina_core::sleep::SleepTimer;
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 30.0);
    let p = player(Arc::new(Mutex::new(Vec::new())));
    p.send(Command::SetQueue {
        paths: vec![a],
        start: 0,
    });
    wait(&p, 10, |e| {
        matches!(e, Event::StateChanged(PlayState::Playing))
    });
    p.send(Command::Pause);
    p.send(Command::SetSleep(Some(SleepTimer::after(
        Duration::from_millis(300),
    ))));
    std::thread::sleep(Duration::from_millis(700));
    assert!(p.snapshot().sleep.is_none(), "dropped once its time passed");
    p.send(Command::Play);
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(
        p.snapshot().state,
        PlayState::Playing,
        "it doesn't pause later"
    );
    p.send(Command::Quit);
}

/// Songs on a server that isn't connected fail in a millisecond each.
/// Skipping on ran through a whole queue of them; now three in a row stop
/// playback, with one message, and they aren't marked as broken.
#[test]
fn a_run_of_songs_on_a_server_thats_away_stops_playback() {
    let dir = tempfile::tempdir().unwrap();
    let local = tone(dir.path(), "after.flac", 1.0);
    let played = Arc::new(Mutex::new(Vec::new()));
    let p = player(played.clone());
    let away = |i: usize| TrackInfo {
        path: PathBuf::from(format!("server://Nowhere/song{i}.flac")),
        remote: Some(patina_core::remote::RemoteRef {
            server: "Nowhere".into(),
            id: i.to_string(),
            episode: false,
        }),
        ..Default::default()
    };
    let mut tracks: Vec<TrackInfo> = (0..5).map(away).collect();
    tracks.push(TrackInfo {
        path: local.clone(),
        ..Default::default()
    });
    p.send(Command::SetQueueTracks {
        tracks,
        start: 0,
        pos: Duration::ZERO,
    });
    let mut errors = Vec::new();
    wait(&p, 5, |e| {
        if let Event::Error(m) = e {
            errors.push(m.clone());
        }
        errors
            .iter()
            .any(|m| m.starts_with("Stopped: Nowhere isn't connected"))
    });
    std::thread::sleep(Duration::from_millis(800));
    assert!(
        played.lock().unwrap().is_empty(),
        "it stopped, not skipped on"
    );
    assert_eq!(errors.len(), 1, "one message, not one a song: {errors:?}");
    p.send(Command::Quit);
}

/// An output that fails, the way a stream does when Android moves the sound
/// to a Bluetooth headset, once `fail` is set.
struct Failing {
    _inner: patina_core::audio::output::null::NullOutput,
    fail: Arc<std::sync::atomic::AtomicBool>,
}

impl patina_core::audio::output::Output for Failing {
    fn describe(&self) -> String {
        "failing".into()
    }
    fn error(&self) -> Option<String> {
        self.fail
            .load(std::sync::atomic::Ordering::Relaxed)
            .then(|| "disconnected".to_string())
    }
}

#[test]
fn a_lost_output_pauses_where_it_was() {
    let dir = std::env::temp_dir().join(format!("patina-lost-out-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let song = tone(&dir, "long.wav", 20.0);
    let fail = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let opened = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (f2, o2) = (fail.clone(), opened.clone());
    let factory: patina_core::player::OutputFactory = Box::new(move |_, renderer| {
        o2.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // Only the first output fails; the one after it is the new device.
        let first = o2.load(std::sync::atomic::Ordering::Relaxed) == 1;
        Ok(Box::new(Failing {
            _inner: patina_core::audio::output::null::NullOutput::start(renderer, None),
            fail: if first {
                f2.clone()
            } else {
                Arc::new(std::sync::atomic::AtomicBool::new(false))
            },
        }))
    });
    let p = Player::spawn_with(
        PlayerConfig {
            fade_ms: 0,
            ..Default::default()
        },
        Hooks {
            output: Some(factory),
            ..Default::default()
        },
    );
    p.send(Command::SetQueue {
        paths: vec![song],
        start: 0,
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while p.snapshot().position < Duration::from_millis(1500) {
        assert!(Instant::now() < deadline, "it never got going");
        std::thread::sleep(Duration::from_millis(50));
    }
    fail.store(true, std::sync::atomic::Ordering::Relaxed);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let s = p.snapshot();
        assert!(
            s.position >= Duration::from_millis(1200),
            "it went back to {:?}, not where it was",
            s.position
        );
        if s.state == patina_core::PlayState::Paused
            && opened.load(std::sync::atomic::Ordering::Relaxed) >= 2
        {
            break;
        }
        assert!(Instant::now() < deadline, "it never paused: {:?}", s.state);
        std::thread::sleep(Duration::from_millis(1));
    }
    // Play goes on from there, on the new output.
    let at = p.snapshot().position;
    p.send(Command::Play);
    std::thread::sleep(Duration::from_millis(800));
    let s = p.snapshot();
    assert_eq!(s.state, patina_core::PlayState::Playing);
    assert!(s.position > at, "{:?} should be past {at:?}", s.position);
    p.send(Command::Quit);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Until the decoder gets to the new place, that's where the song is: not
/// at 0:00, and the next skip counts from it.
#[test]
fn skips_add_up_and_never_show_the_start() {
    let dir = std::env::temp_dir().join(format!("patina-skips-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let song = tone(&dir, "long.wav", 60.0);
    let p = player(Arc::default());
    p.send(Command::SetQueue {
        paths: vec![song],
        start: 0,
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while p.snapshot().position < Duration::from_millis(500) {
        assert!(Instant::now() < deadline, "it never got going");
        std::thread::sleep(Duration::from_millis(5));
    }
    let mut last = p.snapshot().position;
    for _ in 0..3 {
        p.send(Command::SeekBy(5.0));
    }
    let until = Instant::now() + Duration::from_millis(600);
    while Instant::now() < until {
        let at = p.snapshot().position;
        assert!(at >= last, "from {last:?} back to {at:?}");
        last = at;
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(last >= Duration::from_secs(15), "only at {last:?}");
    p.send(Command::Quit);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Near the end of a song the decoder is already into the next one, but a
/// seek is still in the song that's playing.
#[test]
fn seeking_near_the_end_stays_in_the_song() {
    let dir = std::env::temp_dir().join(format!("patina-near-end-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let paths = vec![tone(&dir, "a.wav", 6.0), tone(&dir, "b.wav", 30.0)];
    let p = player(Arc::default());
    p.send(Command::SetQueue { paths, start: 0 });
    p.send(Command::Seek(Duration::from_secs(5)));
    let deadline = Instant::now() + Duration::from_secs(10);
    while p.snapshot().position < Duration::from_millis(5300) {
        assert!(Instant::now() < deadline, "it never got going");
        std::thread::sleep(Duration::from_millis(5));
    }
    let song = p.snapshot().current;
    p.send(Command::Seek(Duration::from_secs(2)));
    std::thread::sleep(Duration::from_millis(500));
    let s = p.snapshot();
    assert_eq!(s.current, song, "it went into the next song");
    assert!(s.position < Duration::from_secs(3), "{:?}", s.position);
    p.send(Command::Quit);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Watch the player for a while: `f` has to hold every time it's looked at.
fn always(p: &Player, ms: u64, what: &str, f: impl Fn(&Snapshot) -> bool) {
    let until = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < until {
        let s = p.snapshot();
        assert!(
            f(&s),
            "{what}: {:?} at {:?} of {:?}, entry {:?}",
            s.track.map(|t| t.path),
            s.position,
            s.duration,
            s.current
        );
    }
}

/// The decoder takes a moment to answer a seek, or to open another song.
/// The song has to stay up through that: without it, all that shows what's
/// playing blinks to nothing and back.
#[test]
fn a_seek_or_another_song_never_shows_nothing_playing() {
    let dir = std::env::temp_dir().join(format!("patina-blink-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let paths = vec![tone(&dir, "a.wav", 30.0), tone(&dir, "b.wav", 40.0)];
    let p = player(Arc::default());
    p.send(Command::SetQueue {
        paths: paths.clone(),
        start: 0,
    });
    wait(&p, 10, |e| matches!(e, Event::TrackChanged(Some(_))));
    let deadline = Instant::now() + Duration::from_secs(10);
    while p.snapshot().track.is_none() || p.queue().get(2).is_none() {
        assert!(Instant::now() < deadline, "it never started");
    }
    let (a, b) = {
        let q = p.queue();
        let order = q.play_order();
        (order[0], order[1])
    };
    let on = |s: &Snapshot, path: &PathBuf, id| {
        s.current == Some(id)
            && s.track.as_ref().is_some_and(|t| t.path == *path)
            && s.duration.is_some_and(|d| !d.is_zero())
    };
    for to in [20, 3, 12, 0, 25, 8] {
        p.send(Command::Seek(Duration::from_secs(to)));
        always(&p, 60, "seeking", |s| on(s, &paths[0], a));
    }
    // Paused, a seek stays paused and shows the song too.
    p.send(Command::Pause);
    for to in [20, 3, 12] {
        p.send(Command::Seek(Duration::from_secs(to)));
        always(&p, 60, "seeking while paused", |s| on(s, &paths[0], a));
    }
    p.send(Command::Play);
    // From one song to the other there's one or the other.
    for _ in 0..3 {
        p.send(Command::PlayEntry(b));
        always(&p, 60, "to the next song", |s| {
            on(s, &paths[0], a) || on(s, &paths[1], b)
        });
        p.send(Command::PlayEntry(a));
        always(&p, 60, "and back", |s| {
            on(s, &paths[0], a) || on(s, &paths[1], b)
        });
    }
    p.send(Command::Quit);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A song the queue knows shows as soon as it's picked. One it only has the
/// file name of shows once it has opened, whole.
#[test]
fn a_song_that_opens_shows_whole_or_not_yet() {
    let dir = std::env::temp_dir().join(format!("patina-opens-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let titles = ["First", "Second", "Third"];
    let paths = [30, 40, 50].map(|secs| {
        let p = dir.join(format!("{secs}.flac"));
        let title = titles[(secs / 10 - 3) as usize];
        let st = Proc::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("sine=f=440:r=44100:d={secs}"))
            .args(["-metadata", &format!("title={title}")])
            .arg(&p)
            .status()
            .expect("ffmpeg must be installed");
        assert!(st.success());
        p
    });
    let known = |i: usize| TrackInfo {
        path: paths[i].clone(),
        title: Some(titles[i].into()),
        duration: Some(Duration::from_secs(30 + 10 * i as u64)),
        ..Default::default()
    };
    let bare = TrackInfo {
        path: paths[2].clone(),
        ..Default::default()
    };
    let p = player(Arc::default());
    p.send(Command::SetQueueTracks {
        tracks: vec![known(0), known(1), bare],
        start: 0,
        pos: Duration::ZERO,
    });
    wait(&p, 10, |e| matches!(e, Event::TrackChanged(Some(_))));
    let ids: Vec<_> = p.queue().play_order().to_vec();
    let title = |s: &Snapshot| s.track.as_ref().and_then(|t| t.title.clone());

    p.send(Command::PlayEntry(ids[1]));
    // From the first look that isn't the old song, it's the new one.
    let mut there = false;
    let until = Instant::now() + Duration::from_millis(300);
    while Instant::now() < until {
        let s = p.snapshot();
        there |= s.current == Some(ids[1]);
        let is = if there { "Second" } else { "First" };
        assert_eq!(title(&s).as_deref(), Some(is), "entry {:?}", s.current);
    }
    assert!(there, "the second song never came up");

    p.send(Command::PlayEntry(ids[2]));
    always(&p, 300, "to the one with only a file name", |s| {
        let is = if s.current == Some(ids[2]) {
            "Third"
        } else {
            "Second"
        };
        title(s).as_deref() == Some(is) && s.duration.is_some()
    });
    assert_eq!(p.snapshot().current, Some(ids[2]));
    p.send(Command::Quit);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn letting_go_of_the_output_keeps_the_place() {
    let dir = std::env::temp_dir().join(format!("patina-let-go-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let song = tone(&dir, "long.wav", 20.0);
    let open = Arc::new(AtomicBool::new(false));
    let held = open.clone();
    let factory: OutputFactory = Box::new(move |_, renderer| {
        held.store(true, Ordering::SeqCst);
        let output = NullOutput::start(renderer, None);
        Ok(Box::new(Held(Box::new(output), held.clone())))
    });
    let p = Player::spawn_with(
        PlayerConfig {
            fade_ms: 10,
            ..Default::default()
        },
        Hooks {
            output: Some(factory),
            ..Default::default()
        },
    );
    let held = || open.load(Ordering::SeqCst);
    p.send(Command::SetQueue {
        paths: vec![song],
        start: 0,
    });
    until(&p, |s| s.position >= Duration::from_millis(1200));
    assert!(held());
    p.send(Command::LetGo);
    until(&p, |s| s.state == patina_core::PlayState::Paused && !held());
    let at = p.snapshot().position;
    assert!(
        at >= Duration::from_millis(1200),
        "it lost its place: {at:?}"
    );
    assert!(
        p.snapshot().track.is_some(),
        "the song isn't shown any more"
    );
    // Going somewhere else in it doesn't take the output back.
    p.send(Command::Seek(Duration::from_secs(5)));
    until(&p, |s| s.position == Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(200));
    assert!(!held());
    p.send(Command::Play);
    until(&p, |s| s.position > Duration::from_millis(5300));
    let s = p.snapshot();
    assert_eq!(s.state, patina_core::PlayState::Playing);
    assert!(held());
    p.send(Command::Quit);
    std::fs::remove_dir_all(&dir).ok();
}

/// An output that says whether it's still open.
struct Held(Box<dyn Output>, Arc<AtomicBool>);

impl Output for Held {
    fn describe(&self) -> String {
        self.0.describe()
    }
    fn error(&self) -> Option<String> {
        self.0.error()
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.1.store(false, Ordering::SeqCst);
    }
}

fn until(p: &Player, f: impl Fn(&Snapshot) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !f(&p.snapshot()) {
        assert!(Instant::now() < deadline, "timed out: {:?}", p.snapshot());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Another program has the sound card, just now. The song keeps its place
/// and Play tries again.
#[test]
fn an_output_that_wont_open_again_keeps_the_place() {
    let dir = std::env::temp_dir().join(format!("patina-busy-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let song = tone(&dir, "a.flac", 20.0);
    let tries = Arc::new(AtomicUsize::new(0));
    let t2 = tries.clone();
    let p = Player::spawn_with(
        PlayerConfig {
            fade_ms: 0,
            ..Default::default()
        },
        Hooks {
            output: Some(Box::new(move |_, r| {
                if t2.fetch_add(1, Ordering::SeqCst) == 1 {
                    return Err("busy".into());
                }
                Ok(Box::new(NullOutput::start(r, None)) as Box<dyn Output>)
            })),
            ..Default::default()
        },
    );
    p.send(Command::SetQueue {
        paths: vec![song],
        start: 0,
    });
    until(&p, |s| s.position >= Duration::from_millis(1200));
    p.send(Command::LetGo);
    until(&p, |s| s.state == patina_core::PlayState::Paused);
    let at = p.snapshot().position;
    p.send(Command::Play);
    until(&p, |s| s.last_error.is_some());
    let s = p.snapshot();
    assert_eq!(s.state, patina_core::PlayState::Paused);
    assert_eq!(s.position, at);
    p.send(Command::Play);
    until(&p, |s| s.position > at + Duration::from_millis(300));
    p.send(Command::Quit);
    std::fs::remove_dir_all(&dir).ok();
}

/// The queue has ended, and its output is closed. That was waited for.
#[test]
fn a_song_after_the_end_starts_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 0.5);
    let p = player(Arc::new(Mutex::new(Vec::new())));
    let play = Command::SetQueue {
        paths: vec![a],
        start: 0,
    };
    p.send(play.clone());
    wait(&p, 10, |e| matches!(e, Event::Finished));
    let asked = Instant::now();
    p.send(play);
    wait(&p, 10, |e| matches!(e, Event::TrackChanged(Some(_))));
    let took = asked.elapsed();
    assert!(took < Duration::from_millis(400), "it took {took:?}");
    p.send(Command::Quit);
}

/// A seek from a remote control can come after the next song has begun.
#[test]
fn a_late_seek_leaves_the_next_song_alone() {
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 20.0);
    let p = player(Arc::new(Mutex::new(Vec::new())));
    p.send(Command::SetQueue {
        paths: vec![a.clone(), a],
        start: 1,
    });
    wait(&p, 10, |e| matches!(e, Event::TrackChanged(Some(_))));
    let ids = p.queue().play_order().to_vec();
    p.send(Command::SeekIn(ids[0], Duration::from_secs(10)));
    always(&p, 200, "for the one before", |s| {
        s.position < Duration::from_secs(5)
    });
    p.send(Command::SeekIn(ids[1], Duration::from_secs(10)));
    until(&p, |s| s.position >= Duration::from_secs(10));
    p.send(Command::Quit);
}
