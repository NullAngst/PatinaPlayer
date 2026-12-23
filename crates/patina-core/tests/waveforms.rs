//! Waveforms for the seek bar: made ahead for the songs coming up, kept,
//! and shown on a controller too.
//!
//! Needs the `ffmpeg` command on PATH to make the fixtures.

mod far_host;

use std::path::{Path, PathBuf};
use std::process::Command as Proc;
use std::time::Duration;

use far_host::*;
use patina_core::Command;
use patina_core::browse::Browser;
use patina_core::level::{LevelEvent, LevelService};
use patina_core::library::{Library, file_uri};
use patina_core::track::TrackInfo;
use patina_core::waveform::{POINTS, bars};

/// Two seconds quiet, then two loud.
fn quiet_then_loud(path: &Path) {
    let mut cmd = Proc::new("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi"])
        .args(["-i", "sine=f=440:r=44100:d=4"])
        .args(["-af", "volume='if(lt(t,2),0.2,1)':eval=frame"]);
    assert!(cmd.arg(path).status().unwrap().success());
}

fn info(path: &Path) -> TrackInfo {
    TrackInfo {
        path: path.to_path_buf(),
        ..Default::default()
    }
}

#[test]
fn the_song_playing_and_the_next_three_get_one() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("library.db");
    let files: Vec<PathBuf> = (0..5)
        .map(|i| dir.path().join(format!("{i}.flac")))
        .collect();
    files.iter().for_each(|f| quiet_then_loud(f));
    let songs: Vec<TrackInfo> = files.iter().map(|f| info(f)).collect();
    let svc = LevelService::start(&db).unwrap();
    let next = || svc.events().recv_timeout(Duration::from_secs(30)).unwrap();

    // Nothing shows them: only the loudness is worked out.
    svc.ahead(songs[..1].to_vec(), false);
    assert_eq!(next(), LevelEvent::Measured(file_uri(&files[0])));
    let lib = Library::open(&db).unwrap();
    assert_eq!(lib.waveform(&songs[0]).unwrap(), None);

    // The one that's measured gets its waveform, the rest get both.
    svc.ahead(songs.clone(), true);
    let mut waves = Vec::new();
    let mut measured = Vec::new();
    while measured.len() < 4 {
        match next() {
            LevelEvent::Waveform(s) => waves.push(s),
            LevelEvent::Measured(s) => measured.push(s),
            other => panic!("{other:?}"),
        }
    }
    let of = |f: &[PathBuf]| f.iter().map(|f| file_uri(f)).collect::<Vec<_>>();
    assert_eq!((waves, measured), (of(&files[..4]), of(&files[1..])));
    assert_eq!(lib.waveform(&songs[4]).unwrap(), None);

    // It has the song's shape.
    let w = lib.waveform(&songs[1]).unwrap().unwrap();
    assert_eq!(w.len(), POINTS);
    let b = bars(&w, 40);
    assert!(b[5] < 0.4 && b[35] > 0.95, "{b:?}");

    // Once is enough, unless the file is another one now.
    svc.ahead(songs[..4].to_vec(), true);
    assert!(svc.events().recv_timeout(Duration::from_secs(1)).is_err());
    std::fs::copy(&files[4], &files[1]).unwrap();
    make(&files[1], 1, &[]);
    assert_eq!(lib.waveform(&songs[1]).unwrap(), None);

    // One that can't be read isn't tried over and over.
    let bad = dir.path().join("bad.flac");
    std::fs::write(&bad, "not a song").unwrap();
    svc.ahead(vec![info(&bad)], true);
    while next() != LevelEvent::Waveform(file_uri(&bad)) {}
    assert_eq!(lib.waveform(&info(&bad)).unwrap(), Some(Vec::new()));
}

#[test]
fn a_controller_shows_the_other_players() {
    let h = Host::listening();
    play_album(&h);
    let mut c = h.control();
    let shown = |c: &mut Browser| {
        let s = c.player.snapshot();
        c.waveform(&s).map(|w| (s.track.unwrap().title, w.len()))
    };
    let first = Some((Some("Bleach Song 1".to_string()), POINTS));
    until(&mut c, "the first song's", |c| shown(c) == first);
    c.player.send(Command::Next);
    let second = Some((Some("Bleach Song 2".to_string()), POINTS));
    until(&mut c, "the second one's", |c| shown(c) == second);
}
