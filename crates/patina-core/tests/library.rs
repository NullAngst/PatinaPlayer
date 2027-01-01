//! Library index tests against a real folder of FFmpeg-made, tagged files.
//! Needs the `ffmpeg` command on PATH.

use std::path::{Path, PathBuf};
use std::process::Command as Proc;
use std::time::{Duration, Instant};

use patina_core::library::left_out::LeftOut;
use patina_core::library::{
    AlbumSort, ArtistMode, DirEntry, Folders, LibEvent, Library, LibraryService, SongSort,
};

fn make(path: &Path, secs: u32, tags: &[(&str, &str)]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut args: Vec<String> = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "lavfi",
        "-i",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    args.push(format!("sine=f=440:r=44100:d={secs}"));
    for (k, v) in tags {
        args.push("-metadata".into());
        args.push(format!("{k}={v}"));
    }
    args.push(path.to_str().unwrap().into());
    let st = Proc::new("ffmpeg")
        .args(&args)
        .status()
        .expect("ffmpeg must be installed");
    assert!(st.success(), "ffmpeg failed for {}", path.display());
}

fn watching(root: &Path, watch: bool) -> Folders {
    Folders {
        roots: vec![root.to_path_buf()],
        watch,
        ..Default::default()
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap().join("Music");
    let r = |p: &str| root.join(p);
    // Proper album with album artist and two genres.
    for n in 1..=2 {
        make(
            &r(&format!("Nirvana/Bleach/0{n} Song.flac")),
            1,
            &[
                ("title", &format!("Bleach Song {n}")),
                ("artist", "Nirvana"),
                ("ALBUMARTIST", "Nirvana"),
                ("album", "Bleach"),
                ("track", &n.to_string()),
                ("date", "1989"),
                ("genre", "Grunge; Blues Rock"),
            ],
        );
    }
    // Same genre, different spelling.
    make(
        &r("Other/Thing/01.flac"),
        1,
        &[
            ("title", "Other Thing"),
            ("artist", "Someone"),
            ("album", "Thing"),
            ("genre", "blues-rock"),
        ],
    );
    // Compilation with no album artist: groups by folder.
    make(
        &r("Comp/01.mp3"),
        1,
        &[("title", "One"), ("artist", "Band A"), ("album", "Comp")],
    );
    make(
        &r("Comp/02.mp3"),
        1,
        &[("title", "Two"), ("artist", "Band B"), ("album", "Comp")],
    );
    // Two discs in disc folders, no album artist.
    make(
        &r("Double/CD1/01.flac"),
        1,
        &[
            ("title", "D1"),
            ("artist", "X"),
            ("album", "Double"),
            ("disc", "1"),
        ],
    );
    make(
        &r("Double/CD2/01.flac"),
        1,
        &[
            ("title", "D2"),
            ("artist", "X"),
            ("album", "Double"),
            ("disc", "2"),
        ],
    );
    // No tags at all.
    make(&r("Loose/raw take.wav"), 1, &[]);
    // Hidden folder is skipped.
    make(&r(".trash/gone.flac"), 1, &[("title", "Hidden")]);
    Fixture { _dir: dir, root }
}

fn scan(lib: &mut Library, root: &Path) -> patina_core::library::scan::ScanStats {
    lib.index_folders(&[root.to_path_buf()]).unwrap()
}

#[test]
fn scan_groups_albums_artists_and_genres() {
    let fx = fixture();
    let mut lib = Library::open_in_memory().unwrap();
    let st = scan(&mut lib, &fx.root);
    assert_eq!(st.added, 8, "{st:?}");
    assert_eq!(lib.track_count().unwrap(), 8);

    let albums = lib.albums(AlbumSort::Name).unwrap();
    let names: Vec<_> = albums
        .iter()
        .map(|a| (a.name.as_str(), a.artist.as_str()))
        .collect();
    assert_eq!(
        names,
        vec![
            ("Bleach", "Nirvana"),
            ("Comp", "Various Artists"),
            ("Double", "X"),
            ("Loose", "Unknown artist"),
            ("Thing", "Someone"),
        ]
    );
    let bleach = &albums[0];
    assert_eq!(bleach.year, Some(1989));
    assert_eq!(bleach.track_count, 2);

    let double = lib.album_tracks(&albums[2].key).unwrap();
    assert_eq!(
        double.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
        ["D1", "D2"]
    );

    let genres = lib.genres().unwrap();
    let br = genres
        .iter()
        .find(|g| g.norm == "blues-rock")
        .expect("blues-rock");
    assert_eq!(br.tracks, 3, "two spellings, one genre");
    assert_eq!(br.albums, 2);
    assert_eq!(lib.genre_albums("blues-rock").unwrap().len(), 2);

    let artists = lib.artists(ArtistMode::AlbumArtist).unwrap();
    assert!(artists.iter().any(|a| a.name == "Various Artists"));
    let track_artists = lib.artists(ArtistMode::TrackArtist).unwrap();
    assert!(track_artists.iter().any(|a| a.name == "Band A"));
    assert_eq!(
        lib.artist_tracks("Band A", ArtistMode::TrackArtist)
            .unwrap()
            .len(),
        1
    );

    // Folder view.
    let top = lib.folder(&fx.root).unwrap();
    let dirs: Vec<_> = top
        .iter()
        .filter_map(|e| match e {
            DirEntry::Dir { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(dirs, ["Comp", "Double", "Loose", "Nirvana", "Other"]);
    assert_eq!(lib.tracks_under(&fx.root.join("Double")).unwrap().len(), 2);

    // Untagged file shows its file name.
    let loose = lib.folder(&fx.root.join("Loose")).unwrap();
    match &loose[0] {
        DirEntry::Track(t) => assert_eq!(t.title, "raw take"),
        other => panic!("{other:?}"),
    }

    // Search: every word has to match somewhere.
    let res = lib.search("nirv bleach", 50).unwrap();
    assert_eq!(res.albums.len(), 1);
    assert_eq!(res.tracks.len(), 2);
    assert!(
        lib.search("100%", 50).unwrap().tracks.is_empty(),
        "wildcards are escaped"
    );

    assert_eq!(
        lib.songs(SongSort::Title, false).unwrap()[0].title,
        "Bleach Song 1"
    );
}

#[test]
fn rescan_only_touches_changes() {
    let fx = fixture();
    let mut lib = Library::open_in_memory().unwrap();
    scan(&mut lib, &fx.root);
    let again = scan(&mut lib, &fx.root);
    assert!(!again.changed(), "{again:?}");

    // Retag one file: its album moves.
    let f = fx.root.join("Other/Thing/01.flac");
    std::thread::sleep(Duration::from_millis(1100)); // mtime has 1 s granularity
    make(
        &f,
        2,
        &[
            ("title", "Other Thing"),
            ("artist", "Someone"),
            ("album", "Renamed"),
        ],
    );
    let st = scan(&mut lib, &fx.root);
    assert_eq!((st.added, st.updated, st.removed), (0, 1, 0));
    let names: Vec<_> = lib
        .albums(AlbumSort::Name)
        .unwrap()
        .into_iter()
        .map(|a| a.name)
        .collect();
    assert!(names.contains(&"Renamed".to_string()) && !names.contains(&"Thing".to_string()));
    // The old genre left with the old tags.
    assert_eq!(lib.genre_albums("blues-rock").unwrap().len(), 1);

    std::fs::remove_dir_all(fx.root.join("Comp")).unwrap();
    let st = scan(&mut lib, &fx.root);
    assert_eq!(st.removed, 2);
    assert!(
        !lib.albums(AlbumSort::Name)
            .unwrap()
            .iter()
            .any(|a| a.name == "Comp")
    );
}

#[test]
fn playlists_and_play_counts() {
    let fx = fixture();
    let mut lib = Library::open_in_memory().unwrap();
    scan(&mut lib, &fx.root);
    let a = fx.root.join("Nirvana/Bleach/01 Song.flac");
    let b = fx.root.join("Comp/02.mp3");
    let id = lib.create_playlist("Mix").unwrap();
    assert_eq!(
        lib.append_to_playlist(id, &[a.clone(), b.clone()]).unwrap(),
        2
    );
    // A song already in the playlist, or listed twice, goes in once.
    assert_eq!(
        lib.append_to_playlist(id, &[a.clone(), a.clone()]).unwrap(),
        0
    );
    let items = lib.playlist_items(id).unwrap();
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|(_, t)| t.is_some()));

    // Reorder: move the last item to the front.
    let mut uris: Vec<_> = items.into_iter().map(|(u, _)| u).collect();
    let last = uris.pop().unwrap();
    uris.insert(0, last);
    lib.set_playlist_items(id, &uris).unwrap();
    assert_eq!(lib.playlist_items(id).unwrap().len(), 2);

    // A file that leaves the library shows as missing, not vanished.
    std::fs::remove_file(&b).unwrap();
    scan(&mut lib, &fx.root);
    let items = lib.playlist_items(id).unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items.iter().filter(|(_, t)| t.is_none()).count(), 1);

    lib.rename_playlist(id, "Renamed").unwrap();
    assert_eq!(lib.playlists().unwrap()[0].name, "Renamed");

    lib.record_play(&a).unwrap();
    lib.record_play(&a).unwrap();
    assert_eq!(lib.track_by_path(&a).unwrap().unwrap().play_count, 2);
    let most = lib.albums(AlbumSort::MostPlayed).unwrap();
    assert_eq!(most[0].name, "Bleach");

    lib.delete_playlist(id).unwrap();
    assert!(lib.playlists().unwrap().is_empty());
}

fn wait_for(svc: &LibraryService, what: &str, mut f: impl FnMut(&LibEvent) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if let Ok(ev) = svc.events().recv_timeout(Duration::from_millis(200))
            && f(&ev)
        {
            return;
        }
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn watcher_picks_up_new_and_deleted_files() {
    let fx = fixture();
    let dbdir = tempfile::tempdir().unwrap();
    let db = dbdir.path().join("library.db");
    let svc = LibraryService::start(&db, watching(&fx.root, true)).unwrap();
    wait_for(&svc, "first scan", |e| matches!(e, LibEvent::Ready));
    assert!(svc.status().watching);

    // Write the new file outside the tree, then move it in, the way a
    // download or a file manager copy finishes.
    let tmp = fx.root.parent().unwrap().join("incoming.flac");
    make(&tmp, 1, &[("title", "Fresh"), ("album", "New One")]);
    std::fs::create_dir_all(fx.root.join("New")).unwrap();
    let dest = fx.root.join("New/fresh.flac");
    std::fs::rename(&tmp, &dest).unwrap();
    wait_for(
        &svc,
        "added file",
        |e| matches!(e, LibEvent::Changed(s) if s.added >= 1),
    );
    let lib = Library::open(&db).unwrap();
    assert!(lib.track_by_path(&dest).unwrap().is_some());

    std::fs::remove_dir_all(fx.root.join("New")).unwrap();
    wait_for(
        &svc,
        "removed file",
        |e| matches!(e, LibEvent::Changed(s) if s.removed >= 1),
    );
    assert!(lib.track_by_path(&dest).unwrap().is_none());
}

/// A name from an old disk that isn't UTF-8. The song is in the library
/// under it, plays, and doesn't stop those after it.
#[cfg(unix)]
#[test]
fn a_song_whose_name_isnt_text_is_one_like_any_other() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let (odd, plain) = (
        root.join(OsStr::from_bytes(b"Bj\xf6rk.m4a")),
        root.join("Z.flac"),
    );
    make(&root.join("a.m4a"), 1, &[("title", "Hunter")]);
    std::fs::rename(root.join("a.m4a"), &odd).unwrap();
    make(&plain, 1, &[("title", "Zebra")]);

    let mut lib = Library::open_in_memory().unwrap();
    scan(&mut lib, &root);
    let songs = lib.songs(SongSort::Title, false).unwrap();
    let titles: Vec<_> = songs.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["Hunter", "Zebra"]);
    assert_eq!(songs[0].path, odd);
    // What's inside an .m4a is FFmpeg's to say.
    assert_eq!(songs[0].codec, "AAC");

    let mut src = patina_core::audio::decoder::Source::open(&odd).unwrap();
    let mut pcm = Vec::new();
    while src.decode_into(&mut pcm).unwrap() > 0 {}
    assert!(pcm.len() > 40_000, "{}", pcm.len());

    let player = patina_core::Player::spawn(patina_core::PlayerConfig {
        output: patina_core::OutputConfig {
            backend: patina_core::Backend::Null,
            ..Default::default()
        },
        ..Default::default()
    });
    player.send(patina_core::Command::Append(vec![odd, plain]));
    let deadline = Instant::now() + Duration::from_secs(5);
    let known = || {
        let q = player.queue();
        let all = q
            .play_order()
            .iter()
            .filter_map(|i| q.get(*i)?.info.title.clone());
        all.collect::<Vec<_>>()
    };
    while known() != ["Hunter", "Zebra"] {
        assert!(Instant::now() < deadline, "{:?}", known());
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A drive that isn't mounted can leave its mount point behind, an empty
/// folder. That isn't every song being deleted.
#[test]
fn an_unmounted_drive_keeps_its_tracks() {
    let fx = fixture();
    let dbdir = tempfile::tempdir().unwrap();
    let db = dbdir.path().join("library.db");
    let start = || {
        let svc = LibraryService::start(&db, watching(&fx.root, false)).unwrap();
        wait_for(&svc, "scan", |e| matches!(e, LibEvent::Ready));
        svc
    };
    drop(start());
    let lib = Library::open(&db).unwrap();
    let all = lib.track_count().unwrap();
    assert!(all > 0);

    let away = fx.root.with_extension("away");
    std::fs::rename(&fx.root, &away).unwrap();
    std::fs::create_dir(&fx.root).unwrap();
    let svc = start();
    assert_eq!(lib.track_count().unwrap(), all);
    let said = svc.status().last_error.unwrap();
    assert!(said.contains("may not be mounted"), "{said}");
    drop(svc);

    // Back again, with one song fewer: that one is gone.
    std::fs::remove_dir(&fx.root).unwrap();
    std::fs::rename(&away, &fx.root).unwrap();
    std::fs::remove_file(fx.root.join("Nirvana/Bleach/01 Song.flac")).unwrap();
    drop(start());
    assert_eq!(lib.track_count().unwrap(), all - 1);
}

#[test]
fn deleting_every_song_while_its_running_takes_them_out() {
    let fx = fixture();
    let dbdir = tempfile::tempdir().unwrap();
    let db = dbdir.path().join("library.db");
    let svc = LibraryService::start(&db, watching(&fx.root, true)).unwrap();
    wait_for(&svc, "first scan", |e| matches!(e, LibEvent::Ready));
    for e in std::fs::read_dir(&fx.root).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            std::fs::remove_dir_all(p).unwrap();
        } else {
            std::fs::remove_file(p).unwrap();
        }
    }
    let lib = Library::open(&db).unwrap();
    wait_for(&svc, "every song gone", |_| lib.track_count().unwrap() == 0);
}

/// Needs a user who can be refused, so it passes without checking as root.
#[cfg(unix)]
#[test]
fn a_folder_that_cant_be_read_keeps_its_tracks() {
    use std::os::unix::fs::PermissionsExt;
    let fx = fixture();
    let mut lib = Library::open_in_memory().unwrap();
    scan(&mut lib, &fx.root);
    let all = lib.track_count().unwrap();
    let dir = fx.root.join("Nirvana");
    let allow = |mode| std::fs::set_permissions(&dir, PermissionsExt::from_mode(mode)).unwrap();
    allow(0o000);
    let refused = std::fs::read_dir(&dir).is_err();
    let stats = scan(&mut lib, &fx.root);
    allow(0o755);
    if refused {
        assert_eq!(stats.removed, 0);
        assert_eq!(lib.track_count().unwrap(), all);
    }
}

/// Closing the app during a long first scan keeps what was read.
#[test]
fn a_scan_stopped_halfway_goes_on_from_there() {
    use patina_core::library::scan::{Step, scan_tree, sync_sources};
    use std::sync::atomic::{AtomicBool, Ordering};
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    make(
        &root.join("0.flac"),
        1,
        &[("title", "One"), ("album", "Al")],
    );
    for n in 1..2000 {
        std::fs::copy(root.join("0.flac"), root.join(format!("{n}.flac"))).unwrap();
    }
    let db = tempfile::tempdir().unwrap();
    let db = db.path().join("library.db");
    drop(Library::open(&db).unwrap());
    let mut conn = rusqlite::Connection::open(&db).unwrap();
    let source = sync_sources(&mut conn, std::slice::from_ref(&root)).unwrap()[0].0;
    let cancel = AtomicBool::new(false);
    let first = scan_tree(
        &mut conn,
        source,
        &root,
        &LeftOut::default(),
        &|s| {
            if let Step::Stored(st) = s {
                assert!(st.added > 0);
                cancel.store(true, Ordering::Relaxed);
            }
        },
        &cancel,
    )
    .unwrap();
    assert!((1..2000).contains(&first.added), "{}", first.added);

    let mut lib = Library::open(&db).unwrap();
    assert_eq!(lib.track_count().unwrap() as usize, first.added);
    let rest = scan(&mut lib, &root);
    assert_eq!(rest.added, 2000 - first.added);
    assert_eq!(lib.albums(AlbumSort::Name).unwrap()[0].track_count, 2000);
}

#[cfg(unix)]
#[test]
fn a_folder_whose_name_isnt_text_opens() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let odd = root.join(OsStr::from_bytes(b"Bj\xf6rk"));
    make(&root.join("a.flac"), 1, &[("title", "One")]);
    std::fs::create_dir(&odd).unwrap();
    std::fs::rename(root.join("a.flac"), odd.join("a.flac")).unwrap();
    let mut lib = Library::open_in_memory().unwrap();
    scan(&mut lib, &root);
    let top = lib.folder(&root).unwrap();
    let DirEntry::Dir { path, .. } = &top[0] else {
        panic!("expected a folder, got {top:?}");
    };
    assert_eq!(path, &odd);
    assert_eq!(lib.folder(path).unwrap().len(), 1);
}

/// Typed the way most keyboards can, and the song called that is on top.
#[test]
fn searching_finds_accents_and_puts_titles_first() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    for (file, title, artist, album) in [
        ("1", "All Blues", "Miles Davis", "Kind of Blue"),
        ("2", "So What", "Miles Davis", "Kind of Blue"),
        ("3", "Blue", "Joni Mitchell", "Blue"),
        ("4", "Jóga", "Björk", "Homogenic"),
        ("5", "Blue Train", "John Coltrane", "Blue Train"),
    ] {
        let tags = [("title", title), ("artist", artist), ("album", album)];
        make(&root.join(format!("{file}.flac")), 1, &tags);
    }
    let mut lib = Library::open_in_memory().unwrap();
    scan(&mut lib, &root);
    let titles = |q: &str| -> Vec<String> {
        let found = lib.search(q, 50).unwrap().tracks;
        found.into_iter().map(|t| t.title).collect()
    };
    assert_eq!(
        titles("blue"),
        ["Blue", "Blue Train", "All Blues", "So What"]
    );
    assert_eq!(titles("davis kind"), ["All Blues", "So What"]);
    assert_eq!(titles("JOGA"), ["Jóga"]);
    let bjork = lib.search("bjork", 50).unwrap();
    assert_eq!(bjork.artists[0].name, "Björk");
    assert_eq!(bjork.tracks.len(), 1);
    let albums = lib.search("blue", 50).unwrap().albums;
    assert_eq!(albums[0].name, "Blue");
    assert_eq!(albums[2].name, "Kind of Blue");
    assert_eq!(lib.search("blue", 2).unwrap().tracks.len(), 2);
}

/// An Opus file's first page with no channels in it, and its checksum
/// right all the same.
fn without_channels(opus: &Path) {
    let mut b = std::fs::read(opus).unwrap();
    let head = b.windows(8).position(|w| w == b"OpusHead").unwrap();
    b[head + 9] = 0;
    let lens = 27 + b[26] as usize;
    let end = lens + b[27..lens].iter().map(|&n| n as usize).sum::<usize>();
    b[22..26].fill(0);
    let crc = b[..end].iter().fold(0u32, |mut c, &x| {
        c ^= u32::from(x) << 24;
        for _ in 0..8 {
            c = (c << 1) ^ if c >> 31 == 1 { 0x04c1_1db7 } else { 0 };
        }
        c
    });
    b[22..26].copy_from_slice(&crc.to_le_bytes());
    std::fs::write(opus, b).unwrap();
}

/// Each of these once ended the scan of its whole folder.
#[test]
fn a_bad_file_doesnt_stop_the_scan() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    make(&root.join("good.flac"), 1, &[("title", "Good")]);
    make(&root.join("zero.opus"), 1, &[("title", "Zero")]);
    without_channels(&root.join("zero.opus"));
    // Its tags are from before UTF-8.
    let old = root.join("old.wv");
    make(&old, 1, &[("title", "Old"), ("artist", "BjQrk")]);
    let mut b = std::fs::read(&old).unwrap();
    let at = b.windows(5).position(|w| w == b"BjQrk").unwrap();
    b[at + 2] = 0xf6;
    std::fs::write(&old, b).unwrap();
    let mut lib = Library::open_in_memory().unwrap();
    scan(&mut lib, root);
    let old = lib.track_by_path(&old).unwrap().unwrap();
    assert_eq!(old.artist.as_deref(), Some("Björk"));
    // The one without channels can't play, so it isn't a song.
    assert_eq!(lib.track_count().unwrap(), 2);
}

#[test]
fn a_folder_left_out_comes_back_with_its_plays() {
    let fx = fixture();
    let song = fx.root.join("Nirvana/Bleach/01 Song.flac");
    let db = fx.root.parent().unwrap().join("library.db");
    let mut lib = Library::open(&db).unwrap();
    let all = scan(&mut lib, &fx.root).added;
    lib.record_play(&song).unwrap();

    lib.left_out = LeftOut::new(&["bleach".into()]);
    assert_eq!(scan(&mut lib, &fx.root).removed, 2);
    assert_eq!(lib.track_by_path(&song).unwrap(), None);
    assert_eq!(scan(&mut lib, &fx.root).removed, 0);

    lib.left_out = LeftOut::default();
    assert_eq!(scan(&mut lib, &fx.root).added, 2);
    assert_eq!(lib.track_count().unwrap() as usize, all);
    let back = lib.track_by_path(&song).unwrap().unwrap();
    assert_eq!(back.play_count, 1);
}

#[test]
fn a_song_that_changes_in_a_folder_left_out_stays_out() {
    let fx = fixture();
    let db = fx.root.parent().unwrap().join("library.db");
    let folders = Folders {
        left_out: LeftOut::new(&["Nirvana/*".into()]),
        ..watching(&fx.root, true)
    };
    let svc = LibraryService::start(&db, folders).unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while !matches!(svc.events().recv_deadline(end), Ok(LibEvent::Ready)) {
        assert!(Instant::now() < end, "timed out");
    }
    let new = |to: &str| {
        std::fs::copy(fx.root.join("Other/Thing/01.flac"), fx.root.join(to)).unwrap();
    };
    new("Nirvana/Bleach/03.flac");
    new("Other/Thing/02.flac");
    while !matches!(svc.events().recv_deadline(end), Ok(LibEvent::Changed(st)) if st.added > 0) {
        assert!(Instant::now() < end, "timed out");
    }
    let lib = Library::open(&db).unwrap();
    let known = |p: &str| lib.track_by_path(&fx.root.join(p)).unwrap().is_some();
    assert!(known("Other/Thing/02.flac"));
    assert!(!known("Nirvana/Bleach/03.flac"));
    assert!(!known("Nirvana/Bleach/01 Song.flac"));
}

/// A drive that's a library folder of its own, inside another.
#[test]
fn a_library_folder_in_another_is_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let outer = std::fs::canonicalize(dir.path()).unwrap().join("Music");
    let usb = outer.join("usb");
    make(&outer.join("a.flac"), 1, &[("title", "Outer")]);
    make(&usb.join("b.flac"), 1, &[("title", "Inner")]);
    let mut lib = Library::open_in_memory().unwrap();
    assert_eq!(scan(&mut lib, &outer).added, 2);
    let both = [outer.clone(), usb.clone()];
    let st = lib.index_folders(&both).unwrap();
    assert_eq!((st.added, st.removed), (0, 0));

    // Unplugged: the outer folder's scan has no say in it.
    let away = dir.path().join("away");
    std::fs::rename(&usb, &away).unwrap();
    assert_eq!(lib.index_folders(&both).unwrap().removed, 0);
    assert_eq!(lib.track_count().unwrap(), 2);

    // Nor does taking the outer one out.
    lib.index_folders(std::slice::from_ref(&usb)).unwrap();
    let left = lib.songs(SongSort::Title, false).unwrap();
    let left: Vec<_> = left.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(left, ["Inner"]);

    // With the inner one out, its songs are the outer one's again.
    std::fs::rename(&away, &usb).unwrap();
    assert_eq!(lib.index_folders(&both).unwrap().added, 1);
    lib.index_folders(std::slice::from_ref(&outer)).unwrap();
    assert_eq!(lib.track_count().unwrap(), 2);
}

/// What a file manager does with a deleted song on another drive.
#[test]
fn a_song_in_the_drives_trash_isnt_in_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap().join("Music");
    let song = root.join("a.flac");
    make(&song, 1, &[("title", "Gone")]);
    make(&root.join("b.flac"), 1, &[("title", "Here")]);
    let trash = root.join(".Trash-1000/files");
    std::fs::create_dir_all(&trash).unwrap();
    let db = dir.path().join("library.db");
    let svc = LibraryService::start(&db, watching(&root, true)).unwrap();
    wait_for(&svc, "first scan", |e| matches!(e, LibEvent::Ready));
    std::fs::rename(&song, trash.join("a.flac")).unwrap();
    wait_for(&svc, "the change", |e| matches!(e, LibEvent::Changed(_)));
    let lib = Library::open(&db).unwrap();
    assert_eq!(lib.track_count().unwrap(), 1);
}

/// A scan or a sync writing at the same time makes a change wait. It used
/// to fail: "database is locked".
#[test]
fn a_change_waits_for_another_one() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("library.db");
    let mut lib = Library::open(&db).unwrap();
    let id = lib.create_playlist("Mix").unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let other = std::thread::spawn(move || {
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch("BEGIN IMMEDIATE; UPDATE playlists SET updated_at = 1")
            .unwrap();
        tx.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        c.execute_batch("COMMIT").unwrap();
    });
    rx.recv().unwrap();
    let added = lib.append_uris(id, &[b"/a.flac".to_vec()]).unwrap();
    assert_eq!(added, 1);
    other.join().unwrap();
}
