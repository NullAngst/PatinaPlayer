//! Changing tags in real files of every kind, and what the library makes of
//! it. Needs the `ffmpeg` command on PATH.

use std::path::{Path, PathBuf};
use std::process::Command as Proc;

use patina_core::audio::decoder::Source;
use patina_core::library::tags;
use patina_core::tag_edit::{Change, Field, read, write};

fn make(path: &Path, tags: &[(&str, &str)], extra: &[&str]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut cmd = Proc::new("ffmpeg");
    let source = "sine=f=440:r=44100:d=0.7";
    cmd.args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", source]);
    for (k, v) in tags {
        cmd.args(["-metadata", &format!("{k}={v}")]);
    }
    let done = cmd.args(extra).arg(path).status().expect("ffmpeg");
    assert!(done.success());
}

fn change(field: Field, value: &str) -> Change {
    Change {
        field,
        value: value.into(),
    }
}

/// Every sample, to see that only the tags changed.
fn music(p: &Path) -> Vec<f64> {
    let mut src = Source::open(p).unwrap();
    let mut pcm = Vec::new();
    while src.decode_into(&mut pcm).unwrap() > 0 {}
    pcm
}

#[test]
fn every_kind_of_file_takes_new_tags_and_keeps_its_music() {
    let dir = tempfile::tempdir().unwrap();
    for ext in ["flac", "mp3", "m4a", "ogg", "opus", "wav", "aiff", "wv"] {
        let p = dir.path().join(format!("song.{ext}"));
        let old = [("title", "Old"), ("artist", "Someone"), ("composer", "Me")];
        let codec: &[&str] = match ext {
            "opus" => &["-ar", "48000"],
            "aiff" => &["-write_id3v2", "1"],
            _ => &[],
        };
        make(&p, &old, codec);
        let before = music(&p);
        let all = [
            change(Field::Title, "Jóga"),
            change(Field::Album, "Homogenic"),
            change(Field::AlbumArtist, "Björk"),
            change(Field::Track, "02"),
            change(Field::Disc, "1"),
            change(Field::Year, "1997"),
            change(Field::Genre, "Electronic; Art Pop"),
            change(Field::Composer, ""),
        ];
        write(&p, &all).unwrap_or_else(|e| panic!("{ext}: {e}"));
        let m = tags::read(&p).unwrap();
        assert_eq!(m.title.as_deref(), Some("Jóga"), "{ext}");
        assert_eq!(m.artist.as_deref(), Some("Someone"), "{ext} keeps the rest");
        assert_eq!(m.album.as_deref(), Some("Homogenic"), "{ext}");
        assert_eq!(m.album_artist.as_deref(), Some("Björk"), "{ext}");
        assert_eq!((m.track_no, m.disc_no), (Some(2), Some(1)), "{ext}");
        assert_eq!(m.year, Some(1997), "{ext}");
        assert_eq!(m.genres, ["Electronic", "Art Pop"], "{ext}");
        assert_eq!(m.composer, None, "{ext}");
        assert!(before == music(&p), "{ext}: the music changed");
        // FFmpeg, which plays them, sees the same.
        let seen = patina_core::track::TrackInfo::probe(&p).unwrap();
        assert_eq!(seen.title.as_deref(), Some("Jóga"), "{ext}");
    }
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        8,
        "nothing left behind"
    );
}

/// An MP3 as old programs left it. What it has that isn't shown stays too.
#[test]
fn an_old_mp3_keeps_its_kind_of_tag_and_the_rest_of_them() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.mp3");
    let old = [
        (
            "title",
            "A title that goes on for longer than thirty letters",
        ),
        ("MOOD", "calm"),
        ("replaygain_track_gain", "-6.50 dB"),
    ];
    make(&p, &old, &["-id3v2_version", "3", "-write_id3v1", "1"]);
    write(
        &p,
        &[
            change(Field::Genre, "Rock; Blues"),
            change(Field::Year, "1994"),
        ],
    )
    .unwrap();
    let raw = std::fs::read(&p).unwrap();
    assert!(raw.starts_with(b"ID3\x03"), "still ID3v2.3");
    assert!(raw.windows(4).any(|w| w == b"calm"));
    assert_eq!(&raw[raw.len() - 128..][..3], b"TAG");
    let m = tags::read(&p).unwrap();
    assert_eq!(m.genres, ["Rock", "Blues"]);
    assert_eq!(m.year, Some(1994));
    assert_eq!(m.rg_track_gain, Some(-6.5));
    assert_eq!(m.title.as_deref(), Some(old[0].1));
    // Taken out means out of every tag in the file.
    write(&p, &[change(Field::Title, "")]).unwrap();
    assert_eq!(tags::read(&p).unwrap().title, None);
}

#[test]
fn tags_only_you_know_stay() {
    let dir = tempfile::tempdir().unwrap();
    for ext in ["flac", "mp3", "ogg", "opus", "wv"] {
        let p = dir.path().join(format!("a.{ext}"));
        make(&p, &[("title", "One"), ("LABEL_CODE", "XY-7")], &[]);
        write(&p, &[change(Field::Title, "Two")]).unwrap();
        let raw = std::fs::read(&p).unwrap();
        assert!(raw.windows(4).any(|w| w == b"XY-7"), "{ext}");
    }
}

#[test]
fn a_flac_keeps_its_picture() {
    let dir = tempfile::tempdir().unwrap();
    let (p, cover) = (dir.path().join("a.flac"), dir.path().join("c.png"));
    image::RgbImage::new(16, 16).save(&cover).unwrap();
    let plain = dir.path().join("plain.flac");
    make(&plain, &[("title", "One")], &[]);
    let done = Proc::new("ffmpeg")
        .args(["-loglevel", "error", "-i"])
        .args([&plain, Path::new("-i"), &cover])
        .args(["-map", "0", "-map", "1", "-c", "copy"])
        .args(["-disposition:v", "attached_pic"])
        .arg(&p)
        .status()
        .unwrap();
    assert!(done.success());
    write(&p, &[change(Field::Title, "Two")]).unwrap();
    assert!(patina_core::art::find(&p).is_some());
}

#[test]
fn what_cant_be_changed_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.flac");
    make(&p, &[("title", "One")], &[]);
    let before = std::fs::read(&p).unwrap();
    for (f, v) in [
        (Field::Year, "last year"),
        (Field::Track, "0"),
        (Field::Disc, "A"),
    ] {
        assert!(write(&p, &[change(f, v)]).is_err(), "{v}");
    }
    assert_eq!(std::fs::read(&p).unwrap(), before);
    let junk = dir.path().join("b.mp3");
    std::fs::write(&junk, b"not music at all").unwrap();
    assert!(write(&junk, &[change(Field::Title, "x")]).is_err());
    assert_eq!(std::fs::read(&junk).unwrap(), b"not music at all");
    assert!(write(&dir.path().join("none.flac"), &[]).is_err());
}

#[test]
fn an_album_shows_what_its_songs_share() {
    let dir = tempfile::tempdir().unwrap();
    let songs: Vec<PathBuf> = [("One", "A"), ("Two", "B")]
        .iter()
        .map(|(title, artist)| {
            let p = dir.path().join(format!("{title}.flac"));
            make(
                &p,
                &[("title", title), ("artist", artist), ("album", "X")],
                &[],
            );
            p
        })
        .collect();
    let form = read(&songs, &Field::ALBUM).unwrap();
    let get = |f: Field| form.iter().find(|x| x.field == f).unwrap();
    assert_eq!(get(Field::Album).value, "X");
    assert!(!get(Field::Album).mixed);
    assert!(get(Field::Artist).mixed);
    assert!(get(Field::Artist).value.is_empty());
    let one = read(&songs[..1], &Field::SONG).unwrap();
    assert_eq!(one[0].value, "One");
}

/// From the app: an album's name changes in every file, and the library,
/// the open view, the rating and the queue all have the new one.
#[test]
fn an_album_renamed_from_the_app_is_renamed_everywhere() {
    use patina_core::browse::info::InfoTarget;
    use patina_core::browse::settings::SettingsInfo;
    use patina_core::browse::{Browser, Item, Section, Startup};
    use patina_core::library::Library;

    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap().join("Music");
    for n in ["1", "2"] {
        let tags = [("title", n), ("artist", "Bjork"), ("album", "Homogenik")];
        make(&root.join(format!("{n}.flac")), &tags, &[]);
    }
    let db = dir.path().join("library.db");
    let mut lib = Library::open(&db).unwrap();
    lib.index_folders(std::slice::from_ref(&root)).unwrap();
    let old = lib.albums(Default::default()).unwrap()[0].key.clone();
    lib.set_album_rating(&old, 4, false).unwrap();
    let player = patina_core::Player::spawn(patina_core::PlayerConfig {
        output: patina_core::OutputConfig {
            backend: patina_core::Backend::Null,
            ..Default::default()
        },
        ..Default::default()
    });
    player.send(patina_core::Command::Append(vec![root.join("1.flac")]));
    let mut b = Browser::new(Startup {
        player,
        lib: Some(lib),
        service: None,
        pod: None,
        remote: None,
        cache: None,
        mixes: None,
        level: None,
        scrobble: None,
        listenbrainz: None,
        config: patina_core::config::Config::default(),
        settings_info: SettingsInfo {
            config_path: dir.path().join("config.toml"),
            db_path: db,
            ..Default::default()
        },
    });
    b.switch(Section::Albums);
    b.activate();
    let target = InfoTarget::Album(old.clone());
    let form = b.tag_form(&target).unwrap();
    assert_eq!(form.title, "Homogenik, 2 tracks");
    let mut values: Vec<String> = form.fields.iter().map(|f| f.value.clone()).collect();
    assert_eq!(form.changes(&values), Ok(vec![]));
    values[0] = "Homogenic".into();
    values[1] = "Björk".into();
    let changes = form.changes(&values).unwrap();
    assert_eq!(changes.len(), 2);
    b.save_tags(&target, changes);

    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let in_queue = |b: &Browser| b.player.queue().at(0).and_then(|e| e.info.album.clone());
    while in_queue(&b).as_deref() != Some("Homogenic") {
        assert!(std::time::Instant::now() < end, "{:?}", b.take_notes());
        b.poll();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let new = b.lib.as_ref().unwrap().albums(Default::default()).unwrap();
    assert_eq!((new.len(), new[0].rating), (1, 4));
    assert_eq!(
        (new[0].name.as_str(), new[0].artist.as_str()),
        ("Homogenic", "Björk")
    );
    // Still in it, under its new name.
    let level = b.level().unwrap();
    assert_eq!(level.title, "Homogenic · Björk");
    let songs = level.items.iter().filter(|i| matches!(i, Item::Track(_)));
    assert_eq!(songs.count(), 2);
}
