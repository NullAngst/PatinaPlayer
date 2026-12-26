//! Changing the queue while it plays, in real time with the null output.
//! Needs the `ffmpeg` command on PATH.

use std::path::{Path, PathBuf};
use std::process::Command as Proc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use patina_core::player::Hooks;
use patina_core::{
    Backend, Command, Event, OutputConfig, PlayState, Player, PlayerConfig, TrackInfo,
};

fn tone(dir: &Path, name: &str, secs: f32) -> PathBuf {
    let p = dir.join(name);
    let st = Proc::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=f=440:r=44100:d={secs}"))
        .arg(&p)
        .status()
        .expect("ffmpeg must be installed");
    assert!(st.success());
    p
}

type Played = Arc<Mutex<Vec<PathBuf>>>;

fn player() -> (Player, Played) {
    let played: Played = Arc::default();
    let heard = played.clone();
    let p = Player::spawn_with(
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
                heard.lock().unwrap().push(t.path.clone())
            })),
            ..Default::default()
        },
    );
    (p, played)
}

fn wait(p: &Player, what: &str, mut f: impl FnMut(&Event) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Ok(e) = p.events().recv_timeout(Duration::from_millis(50))
            && f(&e)
        {
            return;
        }
    }
    panic!("timed out: {what}");
}

fn until(p: &Player, what: &str, f: impl Fn(&Player) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !f(p) {
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn play(p: &Player, paths: &[&PathBuf]) {
    p.send(Command::SetQueue {
        paths: paths.iter().map(|p| p.to_path_buf()).collect(),
        start: 0,
    });
    wait(p, "the first song", |e| {
        matches!(e, Event::TrackChanged(Some(_)))
    });
}

/// The decoder is into the next song well before the one playing ends.
/// Taken out then, that song must not play, and the one after it must.
#[test]
fn a_song_taken_out_near_the_end_doesnt_play() {
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 1.5);
    let b = tone(dir.path(), "b.flac", 1.0);
    let c = tone(dir.path(), "c.flac", 1.0);
    let (p, played) = player();
    play(&p, &[&a, &b, &c]);
    std::thread::sleep(Duration::from_millis(900));
    let next = p.queue().at(1).unwrap().id;
    p.send(Command::RemoveEntry(next));
    wait(&p, "the end", |e| matches!(e, Event::Finished));
    assert_eq!(*played.lock().unwrap(), vec![a, c]);
    p.send(Command::Quit);
}

/// Taking out the song that's paused goes to the next one, still paused.
#[test]
fn taking_out_a_paused_song_stays_paused() {
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 5.0);
    let b = tone(dir.path(), "b.flac", 5.0);
    let (p, _) = player();
    play(&p, &[&a, &b]);
    p.send(Command::Pause);
    until(&p, "a pause", |p| p.snapshot().state == PlayState::Paused);
    let first = p.queue().first().unwrap();
    p.send(Command::RemoveEntry(first));
    until(&p, "the next song", |p| {
        p.snapshot().track.is_some_and(|t| t.path == b)
    });
    std::thread::sleep(Duration::from_millis(300));
    let s = p.snapshot();
    assert_eq!(s.state, PlayState::Paused);
    assert_eq!(s.position, Duration::ZERO);
    p.send(Command::Play);
    until(&p, "it to play", |p| {
        p.snapshot().position > Duration::from_millis(200)
    });
    p.send(Command::Quit);
}

/// With Repeat All, the next song after the only one is itself.
#[test]
fn taking_out_the_only_song_on_repeat_stops() {
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 5.0);
    let (p, _) = player();
    p.send(Command::CycleRepeat);
    play(&p, &[&a]);
    let only = p.queue().first().unwrap();
    p.send(Command::RemoveEntry(only));
    until(&p, "a stop", |p| p.snapshot().state == PlayState::Stopped);
    assert!(p.queue().is_empty());
    p.send(Command::Quit);
}

/// A queue where nothing opens ends, rather than "playing" silence.
#[test]
fn a_queue_of_broken_files_stops() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("bad.flac");
    std::fs::write(&bad, b"not music").unwrap();
    let (p, _) = player();
    p.send(Command::SetQueue {
        paths: vec![bad.clone(), bad],
        start: 0,
    });
    wait(&p, "an error", |e| matches!(e, Event::Error(_)));
    until(&p, "a stop", |p| p.snapshot().state == PlayState::Stopped);
    p.send(Command::Quit);
}

/// The same after something played, when there's an output open already.
#[test]
fn a_broken_file_after_a_song_stops() {
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 5.0);
    let bad = dir.path().join("bad.flac");
    std::fs::write(&bad, b"not music").unwrap();
    let (p, _) = player();
    play(&p, &[&a, &bad]);
    p.send(Command::Next);
    wait(&p, "an error", |e| matches!(e, Event::Error(_)));
    until(&p, "a stop", |p| p.snapshot().state == PlayState::Stopped);
    p.send(Command::Quit);
}

/// Play next, with the decoder already into the song that was next.
#[test]
fn play_next_near_the_end_plays_next() {
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 1.5);
    let b = tone(dir.path(), "b.flac", 1.0);
    let c = tone(dir.path(), "c.flac", 1.0);
    let (p, played) = player();
    play(&p, &[&a, &b]);
    std::thread::sleep(Duration::from_millis(900));
    p.send(Command::PlayNext(vec![TrackInfo::probe(&c).unwrap()]));
    wait(&p, "the end", |e| matches!(e, Event::Finished));
    assert_eq!(*played.lock().unwrap(), vec![a, c, b]);
    p.send(Command::Quit);
}

/// A song added while the last one plays its last second still plays.
#[test]
fn a_song_added_near_the_end_plays() {
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.flac", 1.5);
    let b = tone(dir.path(), "b.flac", 1.0);
    let (p, played) = player();
    play(&p, &[&a]);
    std::thread::sleep(Duration::from_millis(900));
    p.send(Command::Append(vec![b.clone()]));
    wait(&p, "the end", |e| matches!(e, Event::Finished));
    assert_eq!(*played.lock().unwrap(), vec![a, b]);
    p.send(Command::Quit);
}

/// Several at once, the one playing among them: only one that stays is
/// started.
#[test]
fn taking_out_several_goes_to_one_that_stays() {
    let dir = tempfile::tempdir().unwrap();
    let names = ["a.flac", "b.flac", "c.flac", "d.flac"];
    let songs = names.map(|n| tone(dir.path(), n, 3.0));
    let (p, _) = player();
    play(&p, &songs.each_ref());
    let ids = p.queue().play_order().to_vec();
    p.send(Command::RemoveEntries(ids[..3].to_vec()));
    wait(&p, "another song", |e| match e {
        Event::TrackChanged(Some(id)) => {
            assert_eq!(*id, ids[3]);
            true
        }
        _ => false,
    });
    assert_eq!(p.queue().play_order(), &ids[3..]);
    p.send(Command::Quit);
}

/// While a song still opens, the queue goes by that one and not by what
/// played before, so what's put next comes after it.
#[test]
fn play_next_while_a_song_opens_comes_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let songs = ["a", "b", "c", "x"].map(|n| tone(dir.path(), &format!("{n}.wav"), 5.0));
    let [a, b, c, x] = &songs;
    let (p, _) = player();
    p.send(Command::SetQueue {
        paths: vec![a.clone(), b.clone(), c.clone()],
        start: 1,
    });
    p.send(Command::PlayNext(vec![TrackInfo::unprobed(x)]));
    until(&p, "the song", |p| p.queue().len() == 4);
    let order: Vec<PathBuf> = p.queue().paths_in_order();
    assert_eq!(&order, &[a.clone(), b.clone(), x.clone(), c.clone()]);
    p.send(Command::Quit);
}

#[test]
fn taking_out_the_only_song_leaves_nothing_shown() {
    let dir = tempfile::tempdir().unwrap();
    let a = tone(dir.path(), "a.wav", 5.0);
    let (p, _) = player();
    play(&p, &[&a]);
    until(&p, "the song", |p| p.snapshot().track.is_some());
    let id = p.queue().current().unwrap();
    p.send(Command::RemoveEntry(id));
    until(&p, "nothing", |p| {
        let s = p.snapshot();
        s.track.is_none() && s.state == PlayState::Stopped
    });
    p.send(Command::Quit);
}
